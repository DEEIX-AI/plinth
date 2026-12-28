//! 离屏界面的测试：把界面绘制到内存而不是窗口，各子模块共用的辅助函数也定义在这里。
//!
//! 子模块按被测功能划分；本模块提供目录样本、离屏渲染、鼠标与键盘操作、截图等辅助函数。

use std::path::{Path, PathBuf};

use plinth_render::{Image, Rect, Renderer};
use winit::dpi::PhysicalPosition;
use winit::event::{MouseButton, MouseScrollDelta};

use super::input::context_menu::MenuTarget;
use super::*;
use crate::app::workspace::picker::PickerMotion;
use crate::layout::{
    RowAction, Setting, SettingsPage, SettingsPart, SidebarView, StepperParts, row_actions,
};

// 在 libtest 创建工作线程前只设置隔离标志，临时目录在各线程首次解析路径时创建。
// 覆盖所有 App 构造路径，包括未使用 blank_app 的测试。
ctor::declarative::ctor! {
    #[ctor(unsafe)]
    fn isolate_storage() {
        plinth_config::files::isolate_test_storage();
    }
}

mod animation;
mod editor;
mod export;
mod hover_controls;
mod import;
mod input;
mod pictures;
mod preview;
mod settings;
mod status;
mod sync;
mod table;
#[cfg(all(unix, feature = "experimental-modules"))]
mod terminal;
mod tiny;
mod windows;
mod workspace;

/// 离屏渲染的逻辑尺寸（宽、高，逻辑像素）。
///
/// 取新窗口的初始大小，截图的布局与真实窗口一致。
const SIZE: (f32, f32) = (1280.0, 820.0);

/// 离屏渲染的缩放倍数（物理像素每逻辑像素）。
///
/// 取 2：Retina 屏的默认缩放倍数，图片与滚动条的像素断言按这个倍数计算。
const SCALE: f32 = 2.0;

/// 创建测试用的目录并返回其路径。
///
/// 内容固定为一组覆盖常见情形的文件：普通文本、名字很长的文件（文件树里放不下，用于截短与
/// 悬停展开）、几种按名字识别图标的文件、`src` 子目录，以及含 NUL 字节的 `data.bin`（按二进制
/// 打开）。每个测试线程独占上级目录，避免清理时删掉其他线程正在创建的目录。
/// 画面中的项目名仍只用 `name`，保持截图一致。
struct ScratchDirs(Vec<(PathBuf, PathBuf)>);

impl Drop for ScratchDirs {
    fn drop(&mut self) {
        for (dir, parent) in self.0.drain(..) {
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::remove_dir(&parent);
        }
    }
}

std::thread_local! {
    static SCRATCH_DIRS: std::cell::RefCell<ScratchDirs> =
        const { std::cell::RefCell::new(ScratchDirs(Vec::new())) };
}

pub(super) fn empty_folder(name: &str) -> PathBuf {
    let parent = std::env::temp_dir().join(format!(
        "plinth-snapshot-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let dir = parent.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    SCRATCH_DIRS.with(|dirs| dirs.borrow_mut().0.push((dir.clone(), parent)));
    dir
}

pub(super) fn sample_folder(name: &str) -> PathBuf {
    let dir = empty_folder(name);

    let code = "fn main() {\n    println!(\"hello\");\n}\n";
    let files = [
        "a.txt",
        "img_CubLwUlc3Adg-NoCRm7Qz2Kp.txt",
        "img_WNoiTOenBOrb4lcV1xYt8.json",
        "short.rs",
        "Cargo.toml",
        "Dockerfile",
    ];

    for file in files {
        std::fs::write(dir.join(file), code).unwrap();
    }

    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), code).unwrap();

    std::fs::write(dir.join("data.bin"), [1, 0, 2, 3]).unwrap();
    dir
}

/// 为多光标、折叠和选区等底层编辑器内核测试安装兼容键位（测试结束后应调用 [`restore_default_keys`]）。
fn install_editor_test_keys() {
    let mut map = std::collections::BTreeMap::new();
    let (cmd, add_cursor, fold, expand, shrink, col_mods) = match crate::keymap::Os::CURRENT {
        crate::keymap::Os::Mac => (
            "cmd",
            "alt+cmd+down",
            "alt+cmd+[",
            "ctrl+shift+cmd+right",
            "ctrl+shift+cmd+left",
            "shift+alt+cmd",
        ),
        crate::keymap::Os::Windows => (
            "ctrl",
            "ctrl+alt+down",
            "ctrl+shift+[",
            "shift+alt+right",
            "shift+alt+left",
            "ctrl+shift+alt",
        ),
        crate::keymap::Os::Linux => (
            "ctrl",
            "shift+alt+down",
            "ctrl+shift+[",
            "shift+alt+right",
            "shift+alt+left",
            "ctrl+shift+alt",
        ),
    };
    map.insert("addCursorBelow".to_owned(), vec![add_cursor.to_owned()]);
    map.insert(
        "removeSecondaryCursors".to_owned(),
        vec!["escape".to_owned()],
    );
    map.insert("addNextOccurrence".to_owned(), vec![format!("{cmd}+d")]);
    map.insert(
        "skipToNextOccurrence".to_owned(),
        vec![format!("{cmd}+k {cmd}+d")],
    );
    map.insert(
        "selectAllOccurrences".to_owned(),
        vec![format!("shift+{cmd}+l")],
    );
    map.insert(
        "addCursorsToLineEnds".to_owned(),
        vec!["shift+alt+i".to_owned()],
    );
    map.insert("cursorUndo".to_owned(), vec![format!("{cmd}+u")]);
    map.insert(
        "columnSelectDown".to_owned(),
        vec![format!("{col_mods}+down")],
    );
    map.insert(
        "columnSelectRight".to_owned(),
        vec![format!("{col_mods}+right")],
    );
    map.insert("selectAllMatches".to_owned(), vec!["alt+enter".to_owned()]);
    map.insert("fold".to_owned(), vec![fold.to_owned()]);
    map.insert("foldAll".to_owned(), vec![format!("{cmd}+k {cmd}+0")]);
    map.insert("unfoldAll".to_owned(), vec![format!("{cmd}+k {cmd}+j")]);
    map.insert("foldLevel2".to_owned(), vec![format!("{cmd}+k {cmd}+2")]);
    map.insert("expandSelection".to_owned(), vec![expand.to_owned()]);
    map.insert("shrinkSelection".to_owned(), vec![shrink.to_owned()]);
    map.insert(
        "trimTrailingWhitespace".to_owned(),
        vec![format!("{cmd}+k {cmd}+x")],
    );
    let (custom, problems) = crate::keymap::Custom::from_config(&map);
    assert!(problems.is_empty(), "{problems:?}");
    crate::keymap::install(&custom);
}

/// 恢复本测试线程的 Plinth 默认快捷键。
fn restore_default_keys() {
    crate::keymap::install(&Default::default());
}

/// 打开 `path`（目录或文件），按给定主题准备好一个画进内存的界面。
///
/// `path` 为文件时，按命令行打开文件的流程先打开其所在目录，再打开该文件。
fn app_with(path: &Path, dark: bool) -> App {
    let mut app = blank_app(dark);
    if !path.is_dir()
        && let Some(parent) = path.parent()
    {
        app.open_path(parent);
    }
    app.open_path(path);
    app
}

/// 复用当前测试线程的默认字体和字形缓存，避免每个离屏用例重复解析系统字体。
pub(super) fn shared_default_glyphs() -> plinth_render::SharedGlyphs {
    std::thread_local! {
        static DEFAULT_GLYPHS: std::cell::RefCell<Option<plinth_render::SharedGlyphs>> =
            const { std::cell::RefCell::new(None) };
    }
    DEFAULT_GLYPHS.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| {
                Renderer::offscreen(1.0, 1.0, 1.0, Palette::for_dark(false).frame_bg, None, None)
                    .unwrap()
                    .shared_glyphs()
            })
            .clone()
    })
}

/// 创建刚启动时的离屏界面：没有打开的目录，没有标签，没有历史记录。
pub(crate) fn blank_app(dark: bool) -> App {
    crate::keymap::install(&Default::default());
    let palette = Palette::for_dark(dark);
    let mut app = App::new(
        Editor::default(),
        None,
        Bench::from_env(),
        Config::default(),
    );
    app.history.local_history_root = plinth_config::files::local_history_dir();
    app.select_theme(dark);
    // The inherited snapshots still cover the underlying Plinth tools. New notebook tests opt into Minc's chrome.
    app.panels.sidebar.legacy_chrome = true;

    let renderer = Renderer::offscreen_with_glyphs(
        SIZE.0,
        SIZE.1,
        SCALE,
        palette.frame_bg,
        shared_default_glyphs(),
    );
    app.frame.renderer = Some(renderer);
    app.measure_fonts();
    app.relayout();
    app
}

/// 返回文件树中第一个名字以 `prefix` 开头的行的行号（从 0 起）。
///
/// # Panics
///
/// 没有工作区或没有匹配的行时 panic。
fn row_of(app: &App, prefix: &str) -> usize {
    let rows = app.editor.workspace.as_ref().unwrap().rows();
    rows.iter()
        .position(|e| e.name.starts_with(prefix))
        .unwrap()
}

/// 绘制一帧。
///
/// 第一次绘制会记录各可点击区域的位置，据此重新计算鼠标悬停状态；仅当悬停目标或文件树横向
/// 滚动位置发生变化时才补绘第二帧。与 `App::redraw` 相同，绘制前先声明底色矩形。
pub(super) fn paint(app: &mut App) {
    let prev_hover = app.pointer.hover;
    let prev_tree_scroll_x = app.panels.tree.scroll_x;
    paint_once(app);
    if app.pointer.hover != prev_hover || app.panels.tree.scroll_x != prev_tree_scroll_x {
        let mut renderer = app.frame.renderer.take().unwrap();
        app.declare_base(&mut renderer);
        renderer.draw(|frame| view::draw(app, frame));
        app.frame.renderer = Some(renderer);
    }
}

/// 重复等待后台 Markdown 任务并绘制，直到布局与绘制状态收敛或达到 `max_passes`。
pub(super) fn settle_markdown(app: &mut App, max_passes: usize) {
    #[derive(PartialEq, Eq)]
    struct SettleState {
        area: [u32; 4],
        offset: u32,
        content: u32,
        tops: Option<Vec<u32>>,
        images_rev: u64,
        cursor: Option<(u32, u32)>,
    }

    fn state(app: &App) -> SettleState {
        let md = &app.preview.markdown;
        let metrics = md.drawn.metrics();
        SettleState {
            area: [
                md.area.x.to_bits(),
                md.area.y.to_bits(),
                md.area.w.to_bits(),
                md.area.h.to_bits(),
            ],
            offset: metrics.offset.to_bits(),
            content: metrics.content.to_bits(),
            tops: md
                .session
                .layout
                .as_ref()
                .map(|l| l.tops().iter().copied().map(f32::to_bits).collect()),
            images_rev: md.images.paint_rev(),
            cursor: app.ime.cursor.map(|r| (r.x.to_bits(), r.y.to_bits())),
        }
    }

    for _ in 0..max_passes {
        app.wait_for_markdown();
        let before = state(app);
        paint(app);
        app.advance_markdown();
        let md = &app.preview.markdown;
        if !md.is_busy()
            && md.pending_anchor.is_none()
            && md.pending_source_jump.is_none()
            && !md.property_layout_dirty
            && !md.animating()
            && state(app) == before
        {
            break;
        }
    }
}

/// 绘制单帧（不重绘悬停态），用于只测布局与状态而不对比悬停像素的用例。
pub(super) fn paint_once(app: &mut App) {
    app.relayout();
    let mut renderer = app.frame.renderer.take().unwrap();
    app.declare_base(&mut renderer);
    renderer.draw(|frame| view::draw(app, frame));
    app.pointer.hover = app.hover_at(app.pointer.mouse.0, app.pointer.mouse.1);
    app.frame.renderer = Some(renderer);
}

/// 直接删除 `path`（文件或目录），不移入废纸篓，避免测试在用户的废纸篓中留下内容。
fn delete_for_test(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// 在 `(x, y)` 处按下并释放右键。
///
/// 测试中没有窗口，系统菜单不会真正弹出；菜单内容保存在 `app.overlays.context_menu` 中，
/// 可用 [`menu_commands`] 读取。
fn right_click(app: &mut App, (x, y): (f32, f32)) {
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Right);
    app.on_mouse_up(MouseButton::Right);
}

/// 返回当前菜单中的全部命令及其是否可用，按显示顺序排列，包含子菜单中的命令。
///
/// # Panics
///
/// 当前没有菜单时 panic。
fn menu_commands(app: &App) -> Vec<(MenuCommand, bool)> {
    fn flatten(
        entries: &[crate::app::input::context_menu::MenuEntry],
        out: &mut Vec<(MenuCommand, bool)>,
    ) {
        for entry in entries {
            match entry {
                crate::app::input::context_menu::MenuEntry::Item(c, enabled)
                | crate::app::input::context_menu::MenuEntry::Alternate(c, enabled) => {
                    out.push((*c, *enabled))
                }
                crate::app::input::context_menu::MenuEntry::Submenu(_, _, items)
                | crate::app::input::context_menu::MenuEntry::More { items, .. } => {
                    flatten(items, out)
                }
                crate::app::input::context_menu::MenuEntry::Separator
                | crate::app::input::context_menu::MenuEntry::Heading(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    flatten(
        &app.overlays.context_menu.as_ref().unwrap().entries,
        &mut out,
    );
    out
}

/// 返回文件树第 `index` 行（从 0 起）的点击位置：垂直居中，横向距树区域左边缘 80 逻辑像素。
fn tree_row_center(app: &App, index: usize) -> (f32, f32) {
    let tree = app.layout.tree;
    (
        tree.x + 80.0,
        app.tree_row_top(index) + app.tree_row_height() / 2.0,
    )
}

/// 始终绘制以更新布局和命中区域。仅在指定导出目录时编码诊断图片。
pub(super) fn shoot(app: &mut App, name: &str) {
    paint(app);
    let Some(dir) = std::env::var_os("PLINTH_SNAPSHOT_DIR").filter(|dir| !dir.is_empty()) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let renderer = app.frame.renderer.as_ref().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.png"));
    write_png(&path, renderer.image().unwrap()).unwrap();
    eprintln!("{}", path.display());
}

/// 创建全局搜索测试用的目录：在 [`sample_folder`] 的基础上，`src/main.rs`、`src/config.rs`、
/// `Cargo.toml` 都含有 `config`（`Config` 在不区分大小写时匹配）。
fn search_folder(name: &str) -> PathBuf {
    let dir = sample_folder(name);
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    let config = load_config();\n    println!(\"{config:?}\");\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/config.rs"),
        "pub struct Config;\n\npub fn load_config() -> Config {\n    Config\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"config-demo\"\n",
    )
    .unwrap();
    dir
}

/// 等待后台搜索完成，接收结果并绘制一帧。
fn finish_search(app: &mut App) {
    app.panels.global.engine.wait();
    app.poll_global();
    paint(app);
}

/// 返回设置浮层中 `part` 的中心点。
///
/// 几何数据来自 `settings_layout`，与绘制、点击使用同一份布局。
fn settings_point(app: &App, part: SettingsPart) -> (f32, f32) {
    let layout = app.settings_layout();
    let rect = match part {
        SettingsPart::Modified
        | SettingsPart::AllCategories
        | SettingsPart::UndoReset
        | SettingsPart::ConfirmReset => {
            layout
                .reset_actions
                .iter()
                .find(|(p, _)| *p == part)
                .unwrap()
                .1
        }
        SettingsPart::ResetOne(s, workspace) => {
            app.reset_rect(layout.row(s).unwrap(), workspace).unwrap()
        }
        SettingsPart::Preview(s) => layout.row(s).unwrap().preview.unwrap(),
        SettingsPart::PreviewBody => layout
            .preview(app.settings.preview.as_ref().unwrap().setting)
            .unwrap(),
        SettingsPart::Close => layout.close,
        SettingsPart::EditActiveTheme => layout.edit_theme.unwrap(),
        SettingsPart::SubpageBack => layout.subpage_back.unwrap(),
        SettingsPart::About(action) => layout
            .about_layout
            .as_ref()
            .unwrap()
            .action_rect(action)
            .unwrap(),
        SettingsPart::NavSection(page, idx) => {
            layout
                .nav_sections
                .iter()
                .find(|(p, i, _, _)| *p == page && *i == idx)
                .unwrap()
                .3
        }
        SettingsPart::FontChainReset => layout.font_subpage_layout.as_ref().unwrap().reset_button,
        SettingsPart::TypographyReset => layout.typography_reset.unwrap(),
        SettingsPart::SourceDiffReset => layout.source_diff_reset.unwrap(),
        SettingsPart::MotionReset => layout.motion_reset.unwrap(),
        SettingsPart::FontChainDrag(i) => {
            layout.font_subpage_layout.as_ref().unwrap().chain_rows[i].grip
        }
        SettingsPart::FontChainRemove(i) => {
            layout.font_subpage_layout.as_ref().unwrap().chain_rows[i].remove
        }
        SettingsPart::FontFilters => layout.font_subpage_layout.as_ref().unwrap().filter_toggle,
        SettingsPart::FontSample => layout.font_subpage_layout.as_ref().unwrap().sample,
        SettingsPart::FontSampleClear => layout
            .font_subpage_layout
            .as_ref()
            .unwrap()
            .sample_clear
            .unwrap(),
        SettingsPart::FontCatalogSearch => layout.font_subpage_layout.as_ref().unwrap().search,
        SettingsPart::FontCatalogSearchClear => layout
            .font_subpage_layout
            .as_ref()
            .unwrap()
            .search_clear
            .unwrap(),
        SettingsPart::FontImport
        | SettingsPart::FontCatalogRefresh
        | SettingsPart::FontCatalogFilter(_)
        | SettingsPart::FontFacet(_)
        | SettingsPart::FontTab(_) => {
            let panel = layout
                .font_subpage_layout
                .as_ref()
                .unwrap()
                .panel
                .as_ref()
                .unwrap();
            match part {
                SettingsPart::FontImport => panel.import,
                SettingsPart::FontCatalogRefresh => panel.refresh,
                SettingsPart::FontCatalogFilter(crate::app::settings::FontFilter::All) => {
                    panel.reset
                }
                _ => panel.chips.iter().find(|(p, _)| *p == part).unwrap().1,
            }
        }
        SettingsPart::FontPackageAction(idx) => {
            let row = layout
                .font_subpage_layout
                .as_ref()
                .unwrap()
                .catalog_rows
                .iter()
                .find(|(i, _)| *i == idx)
                .unwrap()
                .1;
            crate::layout::FontSubpageLayout::package_button(row)
        }
        SettingsPart::FontCatalogRow(idx) => {
            layout
                .font_subpage_layout
                .as_ref()
                .unwrap()
                .catalog_rows
                .iter()
                .find(|(i, _)| *i == idx)
                .unwrap()
                .1
        }
        SettingsPart::SearchField => layout.search,
        SettingsPart::Page(page) => layout.pages.iter().find(|(p, _)| *p == page).unwrap().1,
        SettingsPart::NavToggle(page) => {
            let r = layout.pages.iter().find(|(p, _)| *p == page).unwrap().1;
            Rect::new(r.x, r.y, 22.0, r.h)
        }
        SettingsPart::Result(setting) => {
            let row = layout.row(setting).unwrap().row;
            Rect::new(row.x, row.y, crate::theme::SETTINGS_INSET, row.h)
        }
        SettingsPart::StatusBarReset => layout.status_bar_reset.unwrap(),
        SettingsPart::Field(s) | SettingsPart::Switch(s) | SettingsPart::Action(s) => {
            if layout.page == SettingsPage::Extensions && !layout.searching {
                app.extensions_layout(layout.body)
                    .parts
                    .iter()
                    .find(|(_, p)| *p == part)
                    .unwrap()
                    .0
            } else if matches!(part, SettingsPart::Field(_)) && s.is_typography_slider() {
                crate::layout::TickSliderParts::new(layout.row(s).unwrap().control).value
            } else {
                layout.row(s).unwrap().control
            }
        }
        SettingsPart::Copy(s) | SettingsPart::Link(s) => {
            if layout.page == SettingsPage::Extensions && !layout.searching {
                app.extensions_layout(layout.body)
                    .parts
                    .iter()
                    .find(|(_, p)| *p == part)
                    .unwrap()
                    .0
            } else {
                app.settings_value_area(&layout, s).unwrap()
            }
        }
        SettingsPart::FontMenu(s) => {
            crate::layout::font_menu_button(layout.row(s).unwrap().control)
        }
        SettingsPart::SearchClear => layout.search_clear.unwrap(),
        SettingsPart::SidebarTransparency => {
            crate::layout::SliderParts::new(
                layout.row(Setting::SidebarTransparency).unwrap().control,
            )
            .track
        }
        SettingsPart::Slider(s) => {
            crate::layout::TickSliderParts::new(layout.row(s).unwrap().control).track
        }
        SettingsPart::Decrease(s) => StepperParts::new(layout.row(s).unwrap().control).minus,
        SettingsPart::Increase(s) => StepperParts::new(layout.row(s).unwrap().control).plus,
        SettingsPart::Segment(s, i) => layout.segment_rects(s).unwrap()[i],
        SettingsPart::Colorway(dark, action) => layout.colorways[dark as usize]
            .unwrap()
            .button(action)
            .unwrap(),
        SettingsPart::ThemeMixShuffle => layout.theme_bar.shuffle,
        SettingsPart::ThemeMixSave => layout.theme_bar.save.unwrap(),
        SettingsPart::ThemeMixReset => layout.theme_bar.reset.unwrap(),
        SettingsPart::ThemeStudio(_) => {
            unreachable!("Theme Studio subpage uses ThemeStudioLayout directly")
        }
        SettingsPart::SyncFolderOpen(i) => layout.sync_folders.rows[i].row,
        SettingsPart::SyncFolderRename(i) => layout.sync_folders.rows[i].rename,
        SettingsPart::SyncFolderPin(i) => layout.sync_folders.rows[i].pin,
        SettingsPart::SyncFolderRemove(i) => layout.sync_folders.rows[i].remove,
        #[cfg(not(target_arch = "wasm32"))]
        SettingsPart::ExtensionToggle(_) | SettingsPart::Plugin(_) => {
            app.extensions_layout(layout.body)
                .parts
                .iter()
                .find(|(_, p)| *p == part)
                .unwrap()
                .0
        }
        SettingsPart::KeySearch => app.keys_layout().header.search,
        SettingsPart::KeySearchClear => app.keys_layout().header.clear.unwrap(),
        SettingsPart::Record => app.keys_layout().header.record,
        SettingsPart::KeyResetAll => app.keys_layout().header.reset_all.unwrap(),
        // 取一行左端名称前的空白，右侧的胶囊和按钮不会挡住。
        SettingsPart::KeyRow(action) => {
            let keys = app.keys_layout();
            let row = keys.rows().find(|(_, row)| row.action == action).unwrap().0;
            Rect::new(
                row.x,
                row.y,
                crate::theme::SETTINGS_INSET,
                crate::theme::KEYS_ROW,
            )
        }
        // 按钮、链接和 × 的位置在绘制时才确定，调用前需要先绘制一帧。
        SettingsPart::KeyClear
        | SettingsPart::KeyReset(_)
        | SettingsPart::KeySave
        | SettingsPart::KeyCancel => app.hits.keys_parts.rect_of(&part).expect("先绘制一帧"),
    };
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

pub(super) fn click_part(app: &mut App, part: SettingsPart) {
    let point = settings_point(app, part);
    click(app, point);
}

/// 主修饰键（macOS 上是 ⌘，其他系统上是 Ctrl）按下时的修饰键状态：⌘ 单击、⌘ 悬停用。
fn command_modifiers() -> winit::keyboard::ModifiersState {
    if cfg!(target_os = "macos") {
        winit::keyboard::ModifiersState::SUPER
    } else {
        winit::keyboard::ModifiersState::CONTROL
    }
}

/// 测试中的界面文字中回收站的叫法（中文）：macOS 上叫「废纸篓」，其他系统叫「回收站」。
fn trash_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "废纸篓"
    } else {
        "回收站"
    }
}

/// 在 `(x, y)` 处按下并释放左键。
pub(super) fn click(app: &mut App, (x, y): (f32, f32)) {
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
}

/// 将 `image` 写成未压缩的 PNG 文件。
///
/// zlib 流只使用存储块（stored block，每块最多 `0xffff` 字节），无需压缩库；截图文件体积因此较大，
/// 但测试场景可以接受。
pub(crate) fn write_png(path: &Path, image: &Image) -> std::io::Result<()> {
    let (w, h) = (image.width as usize, image.height as usize);
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);

    for row in image.pixels.chunks(w).take(h) {
        // 每行扫描线以滤波类型 0（不滤波）开头。
        raw.push(0);

        for &px in row {
            raw.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, px as u8, 0xff]);
        }
    }

    let mut zlib = vec![0x78, 0x01];

    for (i, block) in raw.chunks(0xffff).enumerate() {
        let last = (i + 1) * 0xffff >= raw.len();
        let len = block.len() as u16;
        zlib.push(u8::from(last));
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }

    let (mut a, mut b) = (1u32, 0u32);

    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }

    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut header = Vec::new();
    header.extend_from_slice(&image.width.to_be_bytes());
    header.extend_from_slice(&image.height.to_be_bytes());
    // IHDR 的后五个字节：位深 8、颜色类型 6（RGBA）、压缩方法 0、滤波方法 0、不隔行扫描（0）。
    header.extend_from_slice(&[8, 6, 0, 0, 0]);

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();

    for (kind, data) in [(b"IHDR", &header), (b"IDAT", &zlib), (b"IEND", &Vec::new())] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    }

    std::fs::write(path, png)
}

/// 返回 `data` 的 CRC-32，用于 PNG 数据块的校验（多项式 `0xEDB88320`，反射形式）。
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;

    for &byte in data {
        crc ^= u32::from(byte);

        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }

    !crc
}

#[test]
fn direct_app_tests_isolate_all_storage_layers_and_clean_up() {
    use plinth_config::files;
    let root = std::thread::spawn(|| {
        let config = files::config_dir().unwrap();
        let root = config.parent().unwrap().to_owned();
        assert!(root.starts_with(std::env::temp_dir()));
        assert_eq!(config, root.join("config"));
        assert_eq!(files::data_dir().unwrap(), root.join("state"));
        assert_eq!(
            plinth_config::state_path().unwrap(),
            root.join("state/state.json")
        );
        assert_eq!(
            plinth_config::workspaces_path().unwrap(),
            root.join("state/workspaces.json")
        );
        assert_eq!(files::cache_dir().unwrap(), root.join("cache"));
        assert_eq!(files::logs_dir().unwrap(), root.join("logs"));
        assert_eq!(
            files::local_history_dir().unwrap(),
            root.join("state/local-history")
        );
        assert_eq!(files::locks_dir().unwrap(), root.join("runtime/locks"));
        let layout = plinth_config::WorkspaceLayout::new(&root);
        let lock = layout.acquire_lock().unwrap();
        assert!(lock.path().starts_with(&root));
        root
    })
    .join()
    .unwrap();
    assert!(!root.exists());
}

/// 推进到当前控件的悬停操作出现，不依赖测试机器的绘制速度。
fn settle_hover(app: &mut App) {
    app.hover_tools_tick(web_time::Instant::now() + web_time::Duration::from_secs(1));
}

/// 在矩形 `area` 内按 `step` 逻辑像素网格采样，逐点比对声明式 `HitMap` 与旧命中判定函数的输出。
pub(super) fn assert_same_hits<T>(
    area: Rect,
    step: f32,
    new_hits: &plinth_cpui::HitMap<T>,
    old_at: impl Fn(f32, f32) -> Option<T>,
) where
    T: Copy + PartialEq + std::fmt::Debug,
{
    assert!(step > 0.0, "step 必须为正数，实际为 {step}");
    let mut y = area.y;
    while y <= area.bottom() {
        let mut x = area.x;
        while x <= area.right() {
            assert_eq!(new_hits.at(x, y).copied(), old_at(x, y), "({x}, {y})");
            x += step;
        }
        y += step;
    }
}

#[test]
fn assert_same_hits_matches_entries_and_occluders() {
    let mut hits = plinth_cpui::HitMap::new();
    let back = Rect::new(0.0, 0.0, 40.0, 20.0);
    let occ = Rect::new(10.0, 0.0, 10.0, 20.0);
    let front = Rect::new(15.0, 5.0, 10.0, 10.0);
    hits.push(back, 1u8);
    hits.push_occlude(occ);
    hits.push(front, 2u8);

    assert_same_hits(Rect::new(0.0, 0.0, 40.0, 20.0), 2.5, &hits, |x, y| {
        if front.contains(x, y) {
            Some(2)
        } else if occ.contains(x, y) {
            None
        } else if back.contains(x, y) {
            Some(1)
        } else {
            None
        }
    });
}

#[test]
#[should_panic(expected = "assertion `left == right` failed")]
fn assert_same_hits_panics_on_mismatch() {
    let mut hits = plinth_cpui::HitMap::new();
    hits.push(Rect::new(0.0, 0.0, 10.0, 10.0), 1u8);
    assert_same_hits(Rect::new(0.0, 0.0, 10.0, 10.0), 5.0, &hits, |_, _| None);
}
