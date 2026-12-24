//! 本机插件命令。启用、单次执行、输出写回分别核对授权和文档。
use super::lifecycle::alert::AlertButton;
use super::{App, Command, DocumentId, Lines, NoticeKind, Selection, UserEvent};
use crate::extensions::registry::LocalCommand;
use plinth_config::files::extensions_state_path;
use plinth_config::plugin::{CommandOutput as Out, CommandStdin as Input};
use plinth_editor::shell::{Cancel, PLUGIN_TEXT_LIMIT, Shell, capture_background};
use plinth_i18n::t;
use plinth_plugin::commands::{self, Context, Invocation};
use plinth_plugin::fields::{Field, Values};
pub(crate) mod catalog;
mod language;
pub(super) mod languages;
mod manager;
mod snippets;
use plinth_plugin::tools::Operation;
mod controls;
mod forms;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

#[cfg(all(test, unix, feature = "resource-extensions"))]
mod language_tests;
#[cfg(all(
    test,
    unix,
    feature = "resource-extensions",
    not(feature = "experimental-modules")
))]
mod resource_tests;
#[cfg(all(test, unix, feature = "resource-extensions"))]
mod store_tests;
#[cfg(all(test, unix, feature = "experimental-modules"))]
mod tests;

/// 插件与扩展子系统送回事件循环的事件。
#[derive(Debug)]
pub enum PluginEvent {
    /// 用户扩展目录有变化。
    #[cfg_attr(
        not(feature = "experimental-modules"),
        allow(
            dead_code,
            reason = "called only when experimental-modules or resource-extensions is enabled"
        )
    )]
    FilesChanged,
    /// 选择本机目录、压缩包或 Git 源。
    Source(Option<String>, usize),
    /// 已验证的公共扩展索引。
    Catalog(Result<Vec<plinth_plugin::catalog::Release>, String>),
    /// 已校验的副本和实际来源。
    Prepared(Result<(Box<plinth_plugin::Change>, String), String>),
    /// 单次确认后提交暂存的副本。
    Approved(Box<plinth_plugin::Change>),
    /// 文件系统操作完成。
    Finished(Result<String, String>),
    /// 用户同意启用指定版本的本机插件。
    Grant(String, String),
    /// 授权只适用于这个编号对应的单次调用。
    Decision {
        /// 本次授权调用的编号。
        number: u64,
        /// 用户是否允许本次调用。
        decision: crate::app::ConfirmDecision,
    },
    /// 插件表单的原生弹窗回传当前步骤所选的选项。
    Choice(u64, usize),
    /// 已收齐命令输出，主线程重新核对文档和授权。
    Output(u64),
}

impl From<PluginEvent> for UserEvent {
    fn from(event: PluginEvent) -> Self {
        Self::Plugin(event)
    }
}

impl App {
    pub(in crate::app) fn handle_plugin_event(&mut self, event: PluginEvent) {
        match event {
            PluginEvent::FilesChanged => self.reload_extensions(),
            PluginEvent::Source(target, index) => self.plugin_source(target, index),
            PluginEvent::Catalog(result) => self.finish_catalog(result),
            PluginEvent::Prepared(result) => self.review_plugin_change(result),
            PluginEvent::Approved(change) => self.apply_plugin_change(*change),
            PluginEvent::Finished(result) => self.finish_plugin_change(result),
            PluginEvent::Grant(id, hash) => self.set_plugin_grant(&id, Some(&hash)),
            PluginEvent::Decision { number, decision } => {
                self.plugin_decision(number, decision.confirmed());
            }
            PluginEvent::Choice(n, i) => self.plugin_choice(n, i),
            PluginEvent::Output(n) => self.plugin_output(n),
        }
    }
}

#[derive(Default)]
pub(super) struct Runs {
    transferring: bool,
    auto_enable_id: Option<String>,
    #[cfg(test)]
    defer_completion: Option<mpsc::Sender<UserEvent>>,
    browser: catalog::Browser,
    number: u64,
    task: Option<Task>,
    form: Option<forms::Draft>,
    snippet: Option<Box<snippets::Session>>,
}
#[derive(PartialEq, Eq)]
struct Stamp {
    doc: Option<(DocumentId, u64, Selection, Option<PathBuf>)>,
    root: Option<PathBuf>,
}
struct Task {
    entry: LocalCommand,
    stamp: Stamp,
    call: Invocation,
    values: Values,
    original: Values,
    changes: Vec<Field>,
    program: PathBuf,
    stage: Stage,
    cancel: Cancel,
}
enum Stage {
    Asking,
    Terminal,
    Background(mpsc::Receiver<Result<String, String>>),
}
impl Drop for Task {
    fn drop(&mut self) {
        self.cancel.cancel()
    }
}

// 不能让插件提供的参数、标签或文件名给确认框插入假字段、换行或方向控制字符。
fn literal(s: &str) -> String {
    format!("{s:?}")
}

fn io_description(cmd: &plinth_config::plugin::Command) -> String {
    let from = match cmd.stdin {
        Input::None => plinth_i18n::trusted!("plugin-none"),
        Input::Selection => plinth_i18n::trusted!("plugin-selection"),
        Input::Document => plinth_i18n::trusted!("plugin-document"),
    };
    let to = match cmd.output {
        _ if cmd.terminal => plinth_i18n::trusted!("plugin-terminal"),
        Out::ReplaceSelection => plinth_i18n::trusted!("plugin-selection"),
        Out::ReplaceDocument => plinth_i18n::trusted!("plugin-document"),
        Out::Insert => plinth_i18n::trusted!("plugin-cursor"),
        _ => plinth_i18n::trusted!("plugin-notification"),
    };
    plinth_i18n::trusted!("plugin-io", from = from, to = to)
}

impl App {
    pub(super) fn review_plugin(&mut self, id: &str, on: bool) {
        if crate::extensions::RESOURCES_ONLY || !self.extensions_enabled() {
            return;
        }
        if !on {
            self.set_plugin_grant(id, None);
            return;
        }
        let Some(entry) = self.extensions.commands.iter().find(|e| e.id == id) else {
            return;
        };
        let Ok(package) = plinth_plugin::inspect(&entry.dir) else {
            self.flash(plinth_i18n::trusted!("plugin-changed"));
            return;
        };
        if package.grant.as_ref() != Some(&entry.hash) {
            self.flash(plinth_i18n::trusted!("plugin-changed"));
            return;
        }
        let permissions = package
            .manifest
            .permissions
            .iter()
            .map(|p| literal(&p.label()))
            .collect::<Vec<_>>()
            .join(", ");
        let programs = package
            .actions()
            .map(|(_, cmd)| {
                format!(
                    "{} {:?} · {}",
                    literal(&cmd.run.command),
                    cmd.run.args,
                    io_description(cmd)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let detail = plinth_i18n::trusted!(
            "plugin-enable-detail",
            folder = literal(&entry.dir.to_string_lossy()),
            permissions = permissions,
            commands = programs
        );
        let id = entry.id.clone();
        let hash = entry.hash.clone();
        self.show_alert(
            &plinth_i18n::trusted!("plugin-enable-title", id = id.as_str()),
            &detail,
            vec![
                AlertButton::cancel(plinth_i18n::trusted!("common-cancel")),
                AlertButton::new(plinth_i18n::trusted!("plugin-enable")),
            ],
            None,
            move |i, _| (i == 1).then(|| PluginEvent::Grant(id.clone(), hash.clone()).into()),
        );
    }

    pub(super) fn set_plugin_grant(&mut self, id: &str, grant: Option<&str>) {
        if crate::extensions::RESOURCES_ONLY || !self.extensions_enabled() {
            return;
        }
        let save = || -> Option<bool> {
            let entry = self.extensions.commands.iter().find(|c| c.id == id)?;
            let pkg = plinth_plugin::inspect(&entry.dir).ok()?;
            if pkg.manifest.id != id || pkg.grant.as_ref() != Some(&entry.hash) {
                return None;
            }
            let mut next = self.extensions.state.clone();
            pkg.set_enabled(&mut next, grant.is_some(), grant).ok()?;
            commands::save_state(&extensions_state_path()?, &self.extensions.state, &next).ok()
        };
        if save() != Some(true) {
            self.flash(t!("plugin-changed"))
        }
        self.sync_extensions();
    }

    pub(super) fn reset_plugin_runs(&mut self) {
        self.end_snippet();
        if self
            .plugin_runs
            .task
            .as_ref()
            .is_some_and(|t| !self.plugin_current(t))
        {
            self.plugin_runs.task = None;
        }
        self.expire_plugin_form();
        if !self.extensions.items.is_empty() && self.overlays.context_menu.is_some() {
            self.overlays.context_menu = None;
            self.overlays.menu_button = None;
        }
        if self.overlays.picker.open
            && self.picker_lists_commands()
            && !self.extensions.items.is_empty()
        {
            self.close_picker();
        }
    }

    fn plugin_stamp(&self) -> Stamp {
        Stamp {
            doc: self
                .editor
                .active()
                .map(|d| (d.id, d.revision, d.selection, d.path.clone())),
            root: self.editor.root().map(Path::to_path_buf),
        }
    }

    // 切走再切回来也不能让旧结果通过。
    pub(super) fn check_plugin_document(&mut self) {
        if self
            .plugin_runs
            .snippet
            .as_ref()
            .is_some_and(|s| self.editor.active().is_none_or(|doc| doc.id != s.doc))
        {
            self.end_snippet()
        }
        self.expire_plugin_form();
        if self
            .plugin_runs
            .task
            .as_ref()
            .is_some_and(|task| task.stamp != self.plugin_stamp())
        {
            self.plugin_runs.task = None;
            self.flash(t!("plugin-stale"));
        }
    }

    fn plugin_context<'a>(&'a self, entry: &'a LocalCommand) -> Option<Context<'a>> {
        if crate::extensions::RESOURCES_ONLY
            || !self.extensions_enabled()
            || !self.extensions.state.is_l1_enabled(&entry.id, &entry.hash)
            || self.settings.standalone
            || self.settings.open
            || self.diff_active()
        {
            return None;
        }
        let active = self.editor.active();
        let project = self.editor.root();
        let original = active.and_then(|d| d.path.as_deref());
        let file = entry.target_file.as_deref().or(original);
        if project
            .into_iter()
            .chain(file)
            .chain(original)
            .any(plinth_backend::is_remote)
        {
            return None;
        }
        let doc = active.filter(|_| file == original);
        Some(Context {
            file,
            project,
            selected: doc.is_some_and(|d| !d.selection.is_empty()),
            language: doc.map(|d| d.highlighter.language().id),
            line: doc
                .filter(|d| !d.is_pending() && !d.is_large())
                .map(|d| d.text().line_of(d.selection.head) + 1),
        })
    }

    fn plugin_call(&self, entry: &LocalCommand, values: &Values) -> Option<Invocation> {
        let ctx = self.plugin_context(entry)?;
        let cmd = &entry.command;
        if matches!(entry.operation, Operation::Lsp(_)) && ctx.file.is_none() {
            return None;
        }
        let doc = self.editor.active();
        let edit = matches!(
            cmd.output,
            Out::Insert | Out::ReplaceSelection | Out::ReplaceDocument
        );
        if cmd.stdin != Input::None || edit {
            let d = doc?;
            if ctx.file != d.path.as_deref()
                || d.is_pending()
                || d.is_large()
                || !d.edits_text()
                || d.has_cursors()
                || (edit && (d.readonly_reason().is_some() || !self.ime.preedit.is_empty()))
            {
                return None;
            }
        }
        let call = commands::resolve_with(cmd, ctx, &entry.schema, values)?;
        (!plinth_backend::is_remote(&call.cwd)).then_some(call)
    }

    pub(super) fn plugin_available(&self, entry: &LocalCommand) -> bool {
        let mut values = entry
            .schema
            .values(&self.extensions.state, &entry.id, self.editor.root());
        // 只判断命令是否可展示，实际调用必须经过表单校验和完整参数展开。
        for input in &entry.schema.inputs {
            values
                .inputs
                .entry(input.key.clone())
                .or_insert_with(|| plinth_config::Json::String(String::new()));
        }
        self.plugin_call(entry, &values).is_some()
    }

    fn plugin_current(&self, task: &Task) -> bool {
        let e = &task.entry;
        if self.plugin_stamp() != task.stamp
            || self.plugin_call(e, &task.values).as_ref() != Some(&task.call)
            || !self
                .extensions
                .commands
                .iter()
                .any(|c| c.id == e.id && c.hash == e.hash && c.command == e.command)
        {
            return false;
        }
        let Some(path) = extensions_state_path() else {
            return false;
        };
        let Ok(state) = commands::read_state(&path) else {
            return false;
        };
        if !state.is_l1_enabled(&e.id, &e.hash)
            || e.schema.values(&state, &e.id, self.editor.root()) != task.original
        {
            return false;
        }
        plinth_plugin::inspect(&e.dir).is_ok_and(|p| {
            p.grant.as_ref() == Some(&e.hash)
                && p.manifest.id == e.id
                && p.actions()
                    .any(|(op, c)| op == e.operation && *c == e.command)
        })
    }

    fn request_plugin_run(&mut self, entry: LocalCommand, values: Values, changes: Vec<Field>) {
        if self.plugin_runs.task.is_some() {
            self.flash(t!("plugin-running"));
            return;
        }
        if entry.command.terminal && !self.terminal_enabled() {
            self.flash(t!("plugin-terminal-disabled"));
            return;
        }
        let Some(call) = self.plugin_call(&entry, &values) else {
            self.flash(t!("plugin-stale"));
            return;
        };
        let shell = Shell::with_vars(std::env::vars_os().collect());
        let Some(program) = shell.find(&call.program).filter(|p| {
            p.is_absolute()
                && (!cfg!(windows) || p.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe")))
        }) else {
            self.flash(t!("plugin-program-missing", name = call.program.as_str()));
            return;
        };
        let info = io_description(&entry.command);
        let detail = plinth_i18n::trusted!(
            "plugin-run-detail",
            folder = literal(&entry.dir.to_string_lossy()),
            program = literal(&program.to_string_lossy()),
            args = format!("{:?}", call.args),
            cwd = literal(&call.cwd.to_string_lossy()),
            io = info
        );
        let detail = if let Some(msg) = &entry.command.confirm {
            format!("{detail}\n{}", literal(msg))
        } else {
            detail
        };
        if detail.chars().count() > 1600 {
            self.flash(plinth_i18n::trusted!("plugin-review-long"));
            return;
        }
        let number = self.plugin_runs.number.wrapping_add(1);
        let title = plinth_i18n::trusted!(
            "plugin-run-title",
            id = entry.id.as_str(),
            name = literal(&entry.command.run.name)
        );
        if self.show_alert(
            &title,
            &detail,
            vec![
                AlertButton::cancel(plinth_i18n::trusted!("common-cancel")),
                AlertButton::destructive(plinth_i18n::trusted!("plugin-run-once")),
            ],
            None,
            move |i, _| {
                let decision = if i == 1 {
                    crate::app::ConfirmDecision::Confirm
                } else {
                    crate::app::ConfirmDecision::Cancel
                };
                Some(PluginEvent::Decision { number, decision }.into())
            },
        ) {
            self.plugin_runs.number = number;
            self.plugin_runs.task = Some(Task {
                original: entry.schema.values(
                    &self.extensions.state,
                    &entry.id,
                    self.editor.root(),
                ),
                entry,
                call,
                values,
                changes,
                program,
                stamp: self.plugin_stamp(),
                stage: Stage::Asking,
                cancel: Cancel::default(),
            });
        }
    }

    fn plugin_input(&self, kind: Input) -> Option<Vec<u8>> {
        if kind == Input::None {
            return Some(Vec::new());
        }
        let doc = self.editor.active()?;
        let range = match kind {
            Input::Document => 0..doc.text().rope()?.len_chars(),
            _ => doc.selection.range(),
        };
        doc.text()
            .text_range(range.start, range.end, PLUGIN_TEXT_LIMIT as u64)
            .map(String::into_bytes)
    }

    pub(super) fn plugin_decision(&mut self, number: u64, ok: bool) {
        if number != self.plugin_runs.number
            || !self
                .plugin_runs
                .task
                .as_ref()
                .is_some_and(|t| matches!(t.stage, Stage::Asking))
        {
            return;
        }
        let Some(mut task) = self.plugin_runs.task.take() else {
            return;
        };
        if !ok {
            return;
        }
        if !self.plugin_current(&task) {
            self.flash(t!("plugin-stale"));
            return;
        }
        if !task.changes.is_empty() {
            if !self.save_plugin_fields(&task.entry, &task.values, &task.changes) {
                self.flash(t!("plugin-changed"));
                return;
            }
            task.original = task.entry.schema.values(
                &self.extensions.state,
                &task.entry.id,
                self.editor.root(),
            );
        }
        if task.entry.command.terminal {
            if !self.terminal_enabled() {
                self.flash(t!("plugin-terminal-disabled"));
                return;
            }
            self.start_terminal();
            if let Some(reason) = self.terminal.error.clone() {
                self.flash(reason);
                return;
            }
            task.stage = Stage::Terminal;
            self.plugin_runs.task = Some(task);
            self.resume_plugin_terminal();
            return;
        }
        let (job, input) = match task.entry.operation {
            Operation::Lsp(q) => {
                let Some(job) = language::Job::new(self, q, &task.call.cwd) else {
                    self.flash(t!("plugin-input-too-large"));
                    return;
                };
                (Some(job), Vec::new())
            }
            _ => {
                let Some(input) = self.plugin_input(task.entry.command.stdin) else {
                    self.flash(t!("plugin-input-too-large"));
                    return;
                };
                (None, input)
            }
        };
        let mut process = std::process::Command::new(&task.program);
        process.args(&task.call.args).current_dir(&task.call.cwd);
        let cancel = task.cancel.clone();
        let proxy = self.link.proxy.clone();
        let (send, recv) = mpsc::channel();
        task.stage = Stage::Background(recv);
        match std::thread::Builder::new()
            .name("plugin-command".into())
            .spawn(move || {
                let output = match job {
                    Some(job) => job.run(process, &cancel),
                    None => capture_background(&mut process, input, &cancel),
                };
                if send.send(output).is_ok()
                    && let Some(proxy) = proxy
                {
                    let _ = proxy.send_event(PluginEvent::Output(number).into());
                }
            }) {
            Ok(_) => {
                self.plugin_runs.task = Some(task);
                self.flash(t!("plugin-running"))
            }
            Err(e) => self.notify(NoticeKind::Error, e.to_string()),
        }
    }

    pub(super) fn resume_plugin_terminal(&mut self) {
        if !self.terminal.ready
            || !self
                .plugin_runs
                .task
                .as_ref()
                .is_some_and(|t| matches!(t.stage, Stage::Terminal))
        {
            return;
        }
        let Some(task) = self.plugin_runs.task.take() else {
            return;
        };
        if !self.terminal_enabled() || !self.plugin_current(&task) {
            self.flash(t!("plugin-stale"));
            return;
        }
        self.spawn_plugin_terminal(&task.entry, &task.program, &task.call)
    }

    pub(super) fn discard_waiting_terminal(&mut self) {
        if self
            .plugin_runs
            .task
            .as_ref()
            .is_some_and(|t| matches!(t.stage, Stage::Terminal))
        {
            self.plugin_runs.task = None
        }
    }

    pub(super) fn plugin_output(&mut self, n: u64) {
        if self.plugin_runs.number != n {
            return;
        }
        let Some(task) = self.plugin_runs.task.as_ref() else {
            return;
        };
        let Stage::Background(recv) = &task.stage else {
            return;
        };
        let result = match recv.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(t!("plugin-stale").to_owned()),
        };
        let Some(task) = self.plugin_runs.task.take() else {
            return;
        };
        if !self.plugin_current(&task) {
            self.flash(t!("plugin-stale"));
            return;
        }
        let text = match result {
            Ok(text) => text,
            Err(e) => {
                self.notify(NoticeKind::Error, e);
                return;
            }
        };
        let cmd = &task.entry.command;
        if matches!(cmd.output, Out::Notify | Out::NotifyPlain) {
            let text: String = text.trim().chars().take(1024).collect();
            if matches!(task.entry.operation, Operation::Lsp(_)) {
                self.show_alert(
                    &cmd.run.name,
                    &text,
                    vec![AlertButton::cancel(t!("common-close"))],
                    None,
                    |_, _| None,
                );
                return;
            }
            let label = if cmd.output == Out::NotifyPlain && !text.is_empty() {
                text
            } else {
                format!("{}\n{text}", cmd.run.name)
            };
            self.notify(NoticeKind::Done, label);
            return;
        }
        let width = self.editor.active_tab_width();
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let range = match cmd.output {
            Out::ReplaceSelection => doc.selection.range(),
            Out::Insert => doc.selection.head..doc.selection.head,
            Out::ReplaceDocument => 0..doc.text().rope().map_or(0, |r| r.len_chars()),
            _ => return,
        };
        let tool = task.entry.operation != Operation::Direct;
        if tool && let Some(rope) = doc.text().rope() {
            if text.is_empty() && rope.len_bytes() != 0 {
                self.flash(t!("plugin-tool-empty"));
                return;
            }
            if rope == text.as_str() {
                self.flash_done(t!("plugin-tool-unchanged"));
                return;
            }
        }
        let edit = Command::Paste(text);
        if let Some(reason) = doc.edit_blocked(&edit) {
            self.flash(reason);
            return;
        }
        let Some(mut transaction) = doc.transaction_with_range(&edit, width, range) else {
            self.flash(t!("plugin-stale"));
            return;
        };
        if tool {
            transaction.after = doc.selection
        }
        doc.goal_cell = None;
        doc.apply(transaction);
        self.relayout();
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
        self.flash_done(t!("plugin-applied"));
    }
}
