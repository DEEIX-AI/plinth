//! 表单草稿跟随文档与授权。取消、切换文档、变更清单均丢弃未保存值。
use super::*;
use crate::{app::dialog::FormKind, field::TextField, layout::DialogPart};
use plinth_config::plugin::{
    DialogField, DialogFooterButton as Footer, InputType, SettingType, When, setting_text,
};
use plinth_plugin::interface::Target;
use std::collections::VecDeque;

pub(super) struct Draft {
    settings_only: bool,
    entry: LocalCommand,
    stamp: Stamp,
    values: Values,
    fields: VecDeque<(Field, When)>,
    completed: Vec<Field>,
    current: Option<Field>,
    choices: Vec<String>,
    footer: Vec<Footer>,
    title: String,
    description: String,
}

impl Draft {
    fn new(entry: LocalCommand, stamp: Stamp, values: Values, target: Target) -> Self {
        let schema = &entry.schema;
        let mut footer = Vec::new();
        let mut description = String::new();
        let mut fields = VecDeque::new();
        let title = match target {
            Target::Snippet => unreachable!("snippets do not open process forms"),
            Target::Command => {
                fields.extend(
                    schema
                        .required_fields(&entry.command)
                        .into_iter()
                        .map(|f| (f, When::default())),
                );
                entry.command.run.name.clone()
            }
            Target::Settings => {
                fields.extend(
                    schema
                        .settings
                        .iter()
                        .map(|s| (Field::Setting(s.key.clone()), When::default())),
                );
                footer.push(Footer::Apply { title: None });
                t!("plugin-field-confirm").to_owned()
            }
            Target::Dialog(i) => {
                let d = &schema.dialogs[i];
                fields.extend(d.fields.iter().filter_map(|f| match f {
                    DialogField::Setting(k, w) => Some((Field::Setting(k.clone()), w.clone())),
                    DialogField::Input(k, w) => Some((Field::Input(k.clone()), w.clone())),
                    DialogField::Button(_) => None,
                }));
                footer.extend(d.footer.left.iter().chain(&d.footer.right).cloned());
                if footer.is_empty() {
                    footer.push(Footer::Apply { title: None })
                }
                description = d.description.clone();
                d.title.clone()
            }
        };
        Self {
            settings_only: matches!(target, Target::Settings),
            entry,
            stamp,
            values,
            fields,
            completed: Vec::new(),
            current: None,
            choices: Vec::new(),
            footer,
            title,
            description,
        }
    }

    fn summary(&self) -> String {
        let mut lines = vec![self.entry.id.clone()];
        if !self.description.is_empty() {
            lines.push(self.description.clone())
        }
        for f in &self.completed {
            if let Some(v) = f.get(&self.values) {
                lines.push(format!("{} = {}", f.key(), literal(&setting_text(v))));
            }
        }
        lines.join("\n")
    }
}

impl App {
    pub(super) fn begin_plugin_form(&mut self, entry: LocalCommand, target: Target) {
        let values = entry
            .schema
            .values(&self.extensions.state, &entry.id, self.editor.root());
        self.advance_plugin_form(Draft::new(entry, self.plugin_stamp(), values, target));
    }

    // A settings-only draft has no inputs, commands or access to the current document.
    fn form_context<'a>(
        &'a self,
        entry: &'a LocalCommand,
        settings_only: bool,
    ) -> Option<Context<'a>> {
        if settings_only && self.settings.open {
            return (self.extensions_enabled()
                && self.extensions.state.is_l1_enabled(&entry.id, &entry.hash))
            .then_some(Context::default());
        }
        self.plugin_context(entry)
    }

    fn draft_current(&self, d: &Draft) -> bool {
        self.plugin_stamp() == d.stamp
            && self.form_context(&d.entry, d.settings_only).is_some()
            && extensions_state_path()
                .and_then(|p| commands::read_state(&p).ok())
                .as_ref()
                == Some(&self.extensions.state)
            && plinth_plugin::inspect(&d.entry.dir).is_ok_and(|pkg| {
                pkg.manifest.id == d.entry.id && pkg.grant.as_ref() == Some(&d.entry.hash)
            })
    }

    pub(super) fn expire_plugin_form(&mut self) {
        if self
            .plugin_runs
            .form
            .as_ref()
            .is_some_and(|d| !self.draft_current(d))
        {
            self.plugin_runs.form = None;
            if self.overlays.form_dialog.as_ref().is_some_and(|d| {
                matches!(
                    d.kind,
                    FormKind::Desktop(crate::app::dialog::DesktopForm::Plugin { .. })
                )
            }) {
                self.close_form_dialog();
            }
            self.flash(t!("plugin-stale"));
        }
    }

    pub(in crate::app) fn plugin_form_closed(&mut self, n: u64) {
        if n == self.plugin_runs.number {
            self.plugin_runs.form = None
        }
    }

    pub(super) fn save_plugin_fields(
        &mut self,
        entry: &LocalCommand,
        values: &Values,
        fields: &[Field],
    ) -> bool {
        let Some(path) = extensions_state_path() else {
            return false;
        };
        let mut next = self.extensions.state.clone();
        entry
            .schema
            .store(&mut next, &entry.id, self.editor.root(), values, fields);
        if next == self.extensions.state {
            return true;
        }
        if !matches!(
            commands::save_state(&path, &self.extensions.state, &next),
            Ok(true)
        ) {
            return false;
        }
        self.extensions.state = next;
        self.relayout();
        true
    }

    fn advance_plugin_form(&mut self, mut draft: Draft) {
        let n = self.plugin_runs.number.wrapping_add(1);
        self.plugin_runs.number = n;
        let Some(ctx) = self.form_context(&draft.entry, draft.settings_only) else {
            return;
        };
        while let Some((field, when)) = draft.fields.pop_front() {
            if !commands::matches_when(&when, ctx, &draft.values) {
                continue;
            }
            let schema = &draft.entry.schema;
            let (label, help, hint, boolean, flags, options) = match &field {
                Field::Setting(k) => {
                    let Some(s) = schema.setting(k) else { return };
                    (
                        &s.title,
                        &s.description,
                        &s.placeholder,
                        s.kind == SettingType::Boolean,
                        s.kind == SettingType::Flags,
                        s.options
                            .iter()
                            .map(|v| (v.clone(), s.label_for(v).to_owned()))
                            .collect::<Vec<_>>(),
                    )
                }
                Field::Input(k) => {
                    let Some(s) = schema.input(k) else { return };
                    if field.get(&draft.values).is_none()
                        && let Some(default) = s.resolve_default(
                            |name| draft.values.settings.get(name).map(setting_text),
                            |text| commands::expand(text, ctx, &draft.values).unwrap_or_default(),
                        )
                    {
                        field.put(&mut draft.values, default);
                    }
                    (
                        &s.title,
                        &s.description,
                        &s.placeholder,
                        s.kind == InputType::Boolean,
                        s.kind == InputType::Flags,
                        s.options
                            .iter()
                            .map(|v| (v.clone(), s.label_for(v).to_owned()))
                            .collect::<Vec<_>>(),
                    )
                }
            };
            let title = format!("{} · {} · {}", draft.entry.id, draft.title, label);
            let initial = field
                .get(&draft.values)
                .map(setting_text)
                .unwrap_or_default();
            draft.current = Some(field);
            let mut hints = vec![help.as_str(), hint.as_str()];
            if flags {
                hints.push(t!("plugin-field-flags"))
            }
            let mut detail = hints
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let options = if boolean {
                vec![
                    ("true".to_owned(), t!("plugin-field-on").into()),
                    ("false".to_owned(), t!("plugin-field-off").into()),
                ]
            } else {
                options
            };
            if !flags && (1..=3).contains(&options.len()) {
                let mut buttons = vec![AlertButton::cancel(t!("common-cancel"))];
                for (v, label) in options {
                    let label = if v == initial {
                        format!("✓ {label}")
                    } else {
                        label
                    };
                    buttons.push(AlertButton::new(&label));
                    draft.choices.push(v);
                }
                if !self.show_alert(&title, &detail, buttons, None, move |i, _| {
                    Some(super::PluginEvent::Choice(n, i).into())
                }) {
                    return;
                }
            } else {
                if !options.is_empty() {
                    detail = format!(
                        "{}  {}",
                        options
                            .into_iter()
                            .map(|(v, _)| v)
                            .collect::<Vec<_>>()
                            .join(" / "),
                        detail
                    );
                }
                if detail.is_empty() {
                    detail = draft.description.clone()
                }
                self.show_form_dialog(
                    FormKind::Desktop(crate::app::dialog::DesktopForm::Plugin {
                        number: n,
                        title,
                        detail,
                    }),
                    TextField::with_text(&initial, false),
                    DialogPart::Branch,
                );
            }
            self.plugin_runs.form = Some(draft);
            return;
        }
        if draft.footer.is_empty() {
            self.request_plugin_run(draft.entry, draft.values, draft.completed);
            return;
        }
        let mut buttons = vec![AlertButton::cancel(t!("common-cancel"))];
        for b in &draft.footer {
            buttons.push(AlertButton::new(match b {
                Footer::Apply { title } => title.as_deref().unwrap_or(t!("plugin-field-apply")),
                Footer::Command { title, .. } => title,
            }));
        }
        if self.show_alert(
            &draft.title,
            &draft.summary(),
            buttons,
            None,
            move |i, _| Some(super::PluginEvent::Choice(n, i).into()),
        ) {
            self.plugin_runs.form = Some(draft);
        }
    }

    pub(in crate::app) fn plugin_submit(&mut self, n: u64, raw: String) {
        if n != self.plugin_runs.number {
            return;
        }
        let Some(d) = self.plugin_runs.form.as_ref() else {
            return;
        };
        let Some(field) = &d.current else { return };
        let Some(v) = d.entry.schema.parse(field, &raw) else {
            if let Some(form) = self.overlays.form_dialog.as_mut() {
                form.error = Some(t!("plugin-field-invalid").into());
                self.request_redraw();
            } else {
                self.plugin_runs.form = None;
                self.flash(t!("plugin-field-invalid"));
            }
            return;
        };
        let mut d = self.plugin_runs.form.take().unwrap();
        self.close_form_dialog();
        if !self.draft_current(&d) {
            self.flash(t!("plugin-stale"));
            return;
        }
        let field = d.current.take().unwrap();
        field.put(&mut d.values, v);
        d.completed.push(field);
        d.choices.clear();
        self.advance_plugin_form(d);
    }

    pub(in crate::app) fn plugin_choice(&mut self, n: u64, i: usize) {
        if n != self.plugin_runs.number {
            return;
        }
        let Some(i) = i.checked_sub(1) else {
            self.plugin_form_closed(n);
            return;
        };
        let Some(d) = &self.plugin_runs.form else {
            return;
        };
        if let Some(v) = d.choices.get(i) {
            self.plugin_submit(n, v.clone());
            return;
        }
        let mut d = self.plugin_runs.form.take().unwrap();
        if !self.draft_current(&d) {
            self.flash(t!("plugin-stale"));
            return;
        }
        let Some(action) = d.footer.get(i) else {
            return;
        };
        match action {
            Footer::Apply { .. } => {
                if !self.save_plugin_fields(&d.entry, &d.values, &d.completed) {
                    self.flash(t!("plugin-changed"))
                }
            }
            Footer::Command { command, .. } => {
                let key = command
                    .strip_prefix(&format!("{}.", d.entry.id))
                    .unwrap_or(command);
                let Some(entry) =
                    self.extensions.commands.iter().find(|c| {
                        c.id == d.entry.id && c.hash == d.entry.hash && c.command.id == key
                    })
                else {
                    return;
                };
                d.entry.command = entry.command.clone();
                d.entry.operation = entry.operation;
                d.fields.extend(
                    d.entry
                        .schema
                        .required_fields(&d.entry.command)
                        .into_iter()
                        .filter(|f| !d.completed.contains(f))
                        .map(|f| (f, When::default())),
                );
                d.footer.clear();
                self.advance_plugin_form(d);
            }
        }
    }
}
