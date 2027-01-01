//! plinth 桌面程序的实现：读取配置和状态，按命令行参数或上次的现场打开文件，创建窗口和事件循环。
//!
//! 入口是 [`run`]，由可执行文件 `plinth` 调用。`app` 模块放 `App` 的状态与各项功能，`view` 绘制并把
//! 几何交给 `layout`，`keymap`、`theme`、`icons` 给出快捷键、配色和尺寸，`field` 是单行输入框，
//! `macos` 放直接调用 `AppKit` 的能力。Windows 上是图形界面程序：从命令行启动时接上该命令行的
//! 控制台，`--help` 和错误信息输出到该控制台（`windows::attach_console`）。

// 测试直接在本机的临时目录中准备和检查文件。
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_methods,
        reason = "tests operate directly on isolated temporary directories"
    )
)]

mod app;
mod bench;
mod cli;
mod crash;
mod extensions;
mod field;
mod font_library;
mod frame_log;
mod icons;
mod instance;
mod keymap;
#[cfg(target_os = "macos")]
mod large_alloc;
mod layout;
#[cfg(target_os = "macos")]
mod macos;
mod plinth;
#[cfg(all(unix, not(target_os = "macos")))]
mod portal;
#[cfg(any(windows, target_os = "macos", test))]
mod recents;
mod release_notes;
mod shell_command;
mod system;
#[cfg(test)]
mod test_zip;
mod theme;
#[cfg(all(unix, not(target_os = "macos")))]
mod trash;
mod ui;
#[cfg(not(target_arch = "wasm32"))]
mod update_feed;
#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "macos"), test)))]
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "called only on non-macOS platforms")
)]
mod updates;
#[cfg(target_arch = "wasm32")]
pub use app::wasm_host::{WebApp, WebKeyDown};
#[cfg_attr(target_arch = "wasm32", path = "usage/browser.rs")]
mod usage;
mod view;
#[cfg(all(unix, not(target_os = "macos")))]
mod wayland;
mod web;
#[cfg(windows)]
mod windows;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11;

/// 大块内存释放后立即归还给系统。
#[cfg(target_os = "macos")]
#[global_allocator]
static ALLOC: large_alloc::LargeAlloc = large_alloc::LargeAlloc;

use std::path::Path;

use plinth_core::Lines;

use plinth_config::{Config, Session, State};
use plinth_editor::Editor;
use winit::event_loop::EventLoop;

use app::App;
use bench::Bench;
use plinth::{Envelope, Plinth};

/// 运行 plinth：按命令行参数或上次的现场打开文件，创建窗口并运行事件循环，直到全部窗口关闭。
///
/// 无需窗口的情形（输出用法或版本、把目标交给已在运行的 plinth、参数有误）直接返回或退出进程。
pub fn run() {
    let started = web_time::Instant::now();
    shell_command::enter_real_path();
    crash::install();
    #[cfg(windows)]
    windows::attach_console();
    // `--help` 和无法识别的选项不需要窗口，先处理参数；用法与错误信息按系统语言输出。
    plinth_i18n::set_locale(plinth_i18n::Locale::system());
    let args = match cli::dispatch(std::env::args_os().skip(1)) {
        Ok(None) => return,
        Ok(Some(args)) => args,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    if args.help {
        println!("{}", cli::usage());
        return;
    }
    if args.version {
        println!("plinth {}", plinth_version::diagnostic_version());
        return;
    }

    let bench = Bench::from_env();
    bench.on_start();

    // 便携版首次运行时导入用户目录中的配置和状态，须在读取配置之前；测量时不读写状态，不导入。
    if !bench.silent() {
        plinth_config::files::import_into_portable();
        #[cfg(not(target_arch = "wasm32"))]
        plinth_config::files::maintain_storage();
        #[cfg(not(target_arch = "wasm32"))]
        if !args.one_off()
            && let (Some(config), Some(state), Some(workspaces)) = (
                plinth_config::config_path(),
                plinth_config::state_path(),
                plinth_config::workspaces_path(),
            )
            && let Err(e) = seed_image_folder(&config, &state, &workspaces)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            eprintln!("plinth: {}: {e}", config.display());
        }
    }

    // 配置必须在加载字体之前读出，第一帧即使用用户指定的字体和字号。读入配置时的问题按系统语言
    // 描述（语言已在处理参数之前设定），界面语言随后按配置设定。
    let (config, mut problems) = Config::load();
    set_locale(config.language.unwrap_or_default().resolve());
    problems.extend(keymap::install_from(&config));
    for problem in &problems {
        eprintln!("plinth: {problem}");
    }

    // 非 UTF-8 文件按内容推测编码；内容很短、特征不足时参考用户的语言（简体中文倾向 GBK）。
    // 必须在打开文件之前设置。
    set_encoding_region();

    // 最近打开的目录和上次的现场。测量时不读也不写：测量对象只能是命令行给出的样本文件，
    // 且样本目录不能进入用户的最近列表。
    let state_path = (!bench.silent()).then(plinth_config::state_path).flatten();
    let state = state_path
        .as_deref()
        .map(State::load_from)
        .unwrap_or_default();

    let backup_root = (!bench.silent())
        .then(plinth_config::files::backups_dir)
        .flatten();

    // 已经有 plinth 在运行：交给它打开并切到前台，本进程不再启动。
    // 临时打开（`--wait`、`-`）要等标签关闭或读标准输入，总是自己打开；测量时、指定了
    // `--new-instance` 时也不交出去。
    // 读不了的目标现在就报告：之后可能交给其他进程，错误不再回到这个终端。
    let mut args = args;
    let failed = shell_command::report_unreadable(&mut args);
    if failed && args.targets.is_empty() {
        std::process::exit(1);
    }
    if !args.one_off() && !args.new_instance && !bench.silent() && hand_over(&args) {
        std::process::exit(i32::from(failed));
    }
    // 从终端启动时窗口进程转到后台，命令立即返回。
    if !bench.silent() && shell_command::detach(&args) {
        std::process::exit(i32::from(failed));
    }

    let silent = bench.silent();
    if !silent && !args.one_off() && problems.is_empty() {
        usage::begin(started);
        usage::configure(config.telemetry_enabled != Some(false));
    }
    let mut builder = EventLoop::<Envelope>::with_user_event();

    // 测量时静默运行：`Accessory` 策略下应用不出现在程序坞和 ⌘Tab 中，也不占用菜单栏；
    // 不调用 `activateIgnoringOtherApps`，键盘焦点保留在当前前台应用上。
    #[cfg(target_os = "macos")]
    if silent {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder
            .with_activation_policy(ActivationPolicy::Accessory)
            .with_activate_ignoring_other_apps(false)
            .with_default_menu(false);
    }

    bench.startup_checkpoint("event_loop_start");
    let event_loop = match builder.build() {
        Ok(event_loop) => event_loop,
        Err(e) => {
            eprintln!(
                "plinth: {}",
                plinth_i18n::t!("cmd-cli-event-loop-failed", error = e.to_string())
            );
            std::process::exit(1);
        }
    };

    bench.startup_checkpoint("event_loop_ready");
    #[cfg(target_os = "macos")]
    let _ = macos::prepare_window_graphics();

    let paths = plinth::Template {
        config_path: plinth_config::config_path(),
        state_path,
        backup_root,
    };
    let template = (!args.one_off() && !silent).then(|| paths.clone());
    let mut plinth = Plinth::new(Some(event_loop.create_proxy()), template);

    #[cfg(target_os = "macos")]
    let file_open = config.external_file_open.unwrap_or_default();
    let open = move |plinth: &mut Plinth, args| {
        open_initial_window(plinth, args, config, state, bench, paths);
    };
    #[cfg(target_os = "macos")]
    plinth.start_macos(args, silent, file_open, open);
    #[cfg(not(target_os = "macos"))]
    open(&mut plinth, args);
    if let Err(e) = event_loop.run_app(&mut plinth) {
        eprintln!("plinth: {e}");
        std::process::exit(1);
    }
    #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
    updates::after_exit(plinth.restart_after_update());
}

/// A missing imageFolder already means "beside the document" in existing profiles.
/// Seed an explicit value once, without changing the meaning of a missing key.
#[cfg(not(target_arch = "wasm32"))]
fn seed_image_folder(config: &Path, state: &Path, workspaces: &Path) -> std::io::Result<()> {
    use plinth_backend::fs;
    use plinth_config::files;
    use std::io::Write;

    for path in [config, state, workspaces] {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Ok(()),
        }
    }
    let Some(dir) = config.parent() else {
        return Ok(());
    };
    if !fs::is_dir(dir) {
        files::ensure_private_dir(dir)?;
    }
    let (temp, mut file) = files::create_temporary(dir, "config.json", true)?;
    let result = (|| {
        file.write_all(br#"{"markdown":{"imageFolder":"assets"}}"#)?;
        files::sync_file(&file)?;
        drop(file);
        files::rename_no_replace(&temp, config)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn open_initial_window(
    plinth: &mut Plinth,
    args: cli::Args,
    config: Config,
    state: State,
    bench: Bench,
    paths: plinth::Template,
) {
    let plinth::Template {
        config_path,
        state_path,
        backup_root,
    } = paths;
    // 在创建窗口之前读入文件，使第一帧即可显示内容。
    let mut editor = Editor::default();
    editor.tab_width = config.tab_width.unwrap_or(editor.tab_width);
    editor.set_markdown_indent(
        config
            .markdown_indent_size
            .map(plinth_config::MarkdownIndentSize::spaces),
    );

    App::apply_preview_state(&mut editor, &state);
    App::apply_markdown_default_view(&mut editor, &config, &state);
    let (problems, restored) =
        open_launch_targets(&mut editor, &args, &config, &state, backup_root.as_deref());
    for problem in problems {
        eprintln!("plinth: {problem}");
    }
    // `--wait` 给的全是打不开的目标（例如目录）时没有标签可等，窗口在命令行目标处理完之后
    // 不会自行退出，调用 plinth 的程序（如 `git`）会一直等待。此时直接以失败状态退出。
    if args.wait && !args.stdin && editor.documents.is_empty() {
        eprintln!(
            "plinth: {}",
            plinth_i18n::t!("cmd-cli-wait-needs-openable-file")
        );
        std::process::exit(1);
    }
    // 上次退出时其他窗口开着的目录：仅在启动行为为恢复文件夹（或文件和文件夹）且无命令行目标时恢复，各占一个窗口。
    let others = if args.targets.is_empty()
        && !args.one_off()
        && config.effective_startup_behavior() != plinth_config::StartupBehavior::StartPage
    {
        state.others.clone()
    } else {
        Vec::new()
    };

    let (key, proxy) = plinth.reserve();
    let mut app = App::new(editor, proxy, bench, config);
    plinth_editor::proxy::set_proxy_mode(plinth_editor::proxy::mode_from_config(
        app.config.system_proxy,
        app.config.network_proxy.as_deref(),
    ));
    app.sync_update_settings();
    app.store.config_path = config_path;
    #[cfg(not(target_arch = "wasm32"))]
    app.ensure_config_watcher();
    app.editor.diff_unified = app.config.diff_inline == Some(true);
    if let Some(root) = app.editor.root().map(Path::to_owned) {
        app.restore_folder_order(&root, state.session_for(&root));
    }
    app.state = state;
    app.restore_panel_width();
    app.restore_right_sidebar_state();
    // 临时打开（`--wait`、`-`）时不记录现场、不加入最近列表、不备份，下次启动的状态不受影响。
    if args.one_off() {
        app.start_one_off(&args);
    } else {
        app.store.state_path = state_path;
        app.backup.root = backup_root;
        app.adopt_restored(restored);
        // 测量时没有状态文件，不记录版本。
        if app.store.state_path.is_some() {
            app.note_version(args.targets.is_empty());
        }
        // 从命令行打开的目录同样记入「最近打开」。
        app.remember_workspace();
        app.ensure_default_home_tab();
    }
    let standalone_cold_launch = !args.one_off()
        && args.targets.len() == 1
        && !plinth_backend::fs::is_dir(&args.targets[0].path)
        && app.editor.root().is_none()
        && !app.editor.documents.is_empty()
        && app.config.external_file_open.unwrap_or_default()
            == plinth_config::ExternalFileOpen::Standalone;
    if standalone_cold_launch {
        app.init_standalone_doc();
    }

    plinth.add(key, app);
    if !standalone_cold_launch {
        plinth.restore_windows(&others);
    }
    // 指定了 `--new-instance` 的进程不接收之后启动的 plinth 交来的目录和文件，这些仍交给原来
    // 运行着的 plinth。
    if !args.new_instance {
        plinth.listen_for_launches();
    }
}

/// 双击已登记目录里的文件，仅在有待恢复的工作区草稿时一并打开目录。
/// 不读取备份正文，也不碰半写入的临时文件。恢复时仍由 `restore_tabs_with` 加锁处理。
fn workspace_needs_recovery(backup_root: Option<&Path>, folder: &Path, file: &Path) -> bool {
    use plinth_editor::backup::{Backups, FOLDERLESS_SLOTS};
    let Some(root) = backup_root else {
        return false;
    };
    let backups = Backups::new(root, Some(folder));
    let pending = match plinth_backend::fs::read_dir(backups.dir()) {
        Ok(mut entries) => entries.any(|e| {
            let Ok(entry) = e else {
                return true;
            };
            !entry.kind.is_dir()
                && !entry.name.as_encoded_bytes().starts_with(b".")
                && entry.path().extension().is_none_or(|ext| ext != "tmp")
        }),
        Err(err) => err.kind() != std::io::ErrorKind::NotFound,
    };
    if !pending {
        return false;
    }
    // 目标自己的单文件草稿优先于同目录其他文件的备份。
    let path = plinth_editor::canonical_path(file);
    plinth_backend::fs::is_file(backups.file_for_path(&path))
        || !(0..FOLDERLESS_SLOTS).any(|slot| {
            plinth_backend::fs::is_file(Backups::folderless(root, slot).file_for_path(&path))
        })
}

pub(crate) fn open_launch_targets(
    editor: &mut Editor,
    args: &cli::Args,
    config: &Config,
    state: &State,
    backup_root: Option<&Path>,
) -> (Vec<String>, app::Restored) {
    if args.one_off() {
        return (open_targets(editor, args), Default::default());
    }
    let has_dir = args
        .targets
        .iter()
        .any(|t| plinth_backend::fs::is_dir(&t.path));
    if !args.targets.is_empty()
        && !has_dir
        && let Some(ws_root) = args
            .targets
            .iter()
            .find_map(|t| state.recorded_workspace_for(&t.path))
        && (args.targets.len() != 1
            || config.external_file_open.unwrap_or_default()
                != plinth_config::ExternalFileOpen::Standalone
            || workspace_needs_recovery(backup_root, &ws_root, &args.targets[0].path))
    {
        let session = state.session_for(&ws_root);
        let opened_ws = if let Some(session) = session {
            open_session_folder(editor, session)
        } else {
            editor.open_folder(&ws_root).is_ok()
        };
        if opened_ws {
            // 点击文件启动时只打开这个文件：不重新打开上次已保存的标签，只恢复未保存的内容。
            let restored = app::restore_at_launch_with(editor, session, backup_root, false);
            let problems = open_targets(editor, args);
            if let (Some(file), Some(ws)) = (
                editor.active().and_then(|d| d.path.clone()),
                &mut editor.workspace,
            ) {
                ws.reveal(&file);
            }
            return (problems, restored);
        }
    }
    let problems = open_targets(editor, args);
    if args.targets.is_empty() {
        let restored = match config.effective_startup_behavior() {
            plinth_config::StartupBehavior::RestoreFilesAndFolders => {
                let session = state
                    .last_session()
                    .filter(|session| open_session_folder(editor, session))
                    .or(state.folderless_session.as_ref());
                app::restore_at_launch(editor, session, backup_root)
            }
            plinth_config::StartupBehavior::RestoreFolders => {
                let session = state
                    .last_session()
                    .filter(|session| open_session_folder(editor, session))
                    .or(state.folderless_session.as_ref());
                app::restore_at_launch_with(editor, session, backup_root, false)
            }
            plinth_config::StartupBehavior::StartPage => {
                if let Some(dir) = config.default_file_location.as_deref()
                    && plinth_backend::fs::is_dir(Path::new(dir))
                {
                    let _ = editor.open_folder(Path::new(dir));
                }
                restore_explicit_folder(editor, state, backup_root)
            }
        };
        return (problems, restored);
    }
    let restored = restore_explicit_folder(editor, state, backup_root);
    (problems, restored)
}

/// Explicit targets keep their own tabs and focus, but inherit the folder's tree and lock.
fn restore_explicit_folder(
    editor: &mut Editor,
    state: &State,
    backup_root: Option<&Path>,
) -> app::Restored {
    let session = editor.root().and_then(|root| state.session_for(root));
    if let (Some(session), Some(ws)) = (session, &mut editor.workspace) {
        ws.restore_expanded_folders(&session.expanded_folders);
        ws.set_pinned_notes(session.pinned_notes.iter().cloned());
    }
    let restored = app::restore_at_launch_with(editor, None, backup_root, false);
    if session.is_some_and(|s| s.readonly_all) {
        editor.set_all_locked(true);
    }
    restored
}

/// 按命令行参数打开目录和文件，返回需要提示用户的 `Vec<String>`。
///
/// 只给出文件时不打开其所在的目录；`文件:行` 形式的目标会跳到对应行（行号和列号从 0 起）。
/// 临时打开（`--wait`、`-`）时不接受目录。
pub(crate) fn open_targets(editor: &mut Editor, args: &cli::Args) -> Vec<String> {
    let mut problems = Vec::new();
    let mut first_file = None;
    for target in &args.targets {
        if plinth_backend::fs::is_dir(&target.path) {
            if args.one_off() {
                let path = target.path.display().to_string();
                problems.push(plinth_i18n::t!("cmd-cli-wait-folder", path = path));
                continue;
            }
            if let Err(e) = editor.open_folder(&target.path) {
                let (path, error) = (target.path.display().to_string(), e.to_string());
                problems.push(plinth_i18n::t!(
                    "cmd-cli-open-failed",
                    path = path,
                    error = error
                ));
            }
            continue;
        }
        let index = editor.open(&target.path);
        if let Some(line) = target.line {
            let doc = &mut editor.documents[index];
            let text = doc.text();
            let line = line.min(text.line_count().saturating_sub(1));
            let pos = text.line_col_to_pos(line, target.col.unwrap_or(0));
            doc.selection = plinth_core::Selection::point(pos);
        }
        first_file.get_or_insert(index);
    }

    if let Some(index) = first_file {
        editor.active = Some(index);
    }
    problems
}

/// 是否已将要打开的目录和文件交给正在运行的 plinth，由该进程切到打开该目录的窗口、新建窗口或
/// 切到前台。
fn hand_over(args: &cli::Args) -> bool {
    let targets: Vec<cli::Target> = args
        .targets
        .iter()
        .map(|t| cli::Target {
            path: instance::absolute(&t.path),
            ..t.clone()
        })
        .collect();
    instance::forward_to_app(&targets, instance::launch_token().as_deref())
}

/// 设置界面语言，并让汉字按界面语言的字形显示，返回字形所用的语言是否发生变化。
///
/// 界面为中文时使用简体中文字形，界面文字与字形一致；界面为英文时界面上没有汉字，文件中的
/// 汉字按系统语言选择字形（繁体中文、日文、韩文的地区各用本地字形）。返回值为 `true` 时
/// 已有的渲染器需要重新加载字体。
pub(crate) fn set_locale(locale: plinth_i18n::Locale) -> bool {
    plinth_i18n::set_locale(locale);
    refresh_cjk_language()
}

fn refresh_cjk_language() -> bool {
    if let Some(tag) = plinth_i18n::external_locale() {
        return plinth_render::set_cjk_language(match tag.split('-').next() {
            Some("ja") => Some("ja"),
            Some("ko") => Some("ko"),
            Some("zh") if tag.contains("Hant") || tag.ends_with("-TW") || tag.ends_with("-HK") => {
                Some("zh-tw")
            }
            Some("zh") => Some("zh-cn"),
            _ => None,
        });
    }
    plinth_render::set_cjk_language(match plinth_i18n::locale() {
        plinth_i18n::Locale::ZhCn => Some("zh-cn"),
        plinth_i18n::Locale::EnUs => None,
    })
}

/// 按系统语言设置推测编码时参考的地区。
///
/// macOS 上向系统查询首选语言（从图形界面启动的应用没有 `LANG`），其他系统读取环境变量。
fn set_encoding_region() {
    #[cfg(target_os = "macos")]
    let language = crate::macos::preferred_language();
    #[cfg(not(target_os = "macos"))]
    let language = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()));
    if let Some(language) = language {
        plinth_editor::encoding::set_region_from_language(&language);
    }
}

/// 打开上次退出时的项目目录，返回是否打开成功。
///
/// 目录已不存在时不做任何事，开始页的最近列表仍保留该条目。标签由 `app::restore_tabs_with`
/// 按现场恢复。
pub(crate) fn open_session_folder(editor: &mut Editor, session: &Session) -> bool {
    if !plinth_backend::fs::is_dir(&session.folder) || editor.open_folder(&session.folder).is_err()
    {
        return false;
    }
    if !session.pinned_notes.is_empty()
        && let Some(ws) = &mut editor.workspace
    {
        ws.set_pinned_notes(session.pinned_notes.iter().cloned());
    }
    true
}
