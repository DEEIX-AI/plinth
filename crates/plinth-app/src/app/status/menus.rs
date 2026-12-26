//! 状态栏交互弹窗的菜单构建、勾选判定、动态文案与命令执行。

use plinth_core::{LineEnding, Selection};
use plinth_editor::encoding::CHOICES;
use plinth_editor::symbols::{self, Symbol, SymbolKind};
use plinth_i18n::t;
use plinth_preview::markdown::words::{Unit, count as count_words, count_unit};
use plinth_richtext::DecorationLayer;

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuLabel, MenuTarget};
use crate::layout::Setting;

impl App {
    /// 以缓存的当前文档标题列表（按 `(doc.id, doc.revision)` 失效）执行只读回调，
    /// 避免每帧重复扫描整篇文档并分配向量。
    fn with_active_headings<R>(&self, f: impl FnOnce(&[Symbol]) -> R) -> R {
        let Some(doc) = self.editor.active().filter(|d| {
            !d.is_large() && d.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
        }) else {
            let mut cache = self.status.headings.borrow_mut();
            cache.key = None;
            cache.headings.clear();
            return f(&[]);
        };
        let key = (doc.id, doc.revision);
        {
            let cache = self.status.headings.borrow();
            if cache.key == Some(key) {
                return f(&cache.headings);
            }
        }
        let headings = doc
            .text()
            .rope()
            .map(|rope| {
                symbols::symbols(rope, doc.highlighter.language())
                    .into_iter()
                    .filter(|sym| sym.kind == SymbolKind::Heading || sym.heading > 0)
                    .collect()
            })
            .unwrap_or_default();
        let mut cache = self.status.headings.borrow_mut();
        cache.key = Some(key);
        cache.headings = headings;
        f(&cache.headings)
    }

    /// 返回状态栏左侧「标题大纲」或弹出菜单使用的当前文档标题列表。
    pub(crate) fn active_document_headings(&self) -> Vec<Symbol> {
        self.with_active_headings(<[Symbol]>::to_vec)
    }

    /// 返回当前光标所在（或之前最近）的标题名称与位置下标。
    pub(crate) fn active_heading_summary(&self) -> Option<(usize, String)> {
        let doc = self.editor.active()?;
        let (caret_line, _) = doc.text().pos_to_line_col(doc.selection.head);
        self.with_active_headings(|headings| {
            if headings.is_empty() {
                return None;
            }
            let idx = headings
                .iter()
                .rposition(|h| h.line <= caret_line)
                .unwrap_or(0);
            Some((idx, headings[idx].name.clone()))
        })
    }

    /// 返回当前文档的拼写问题数量（未启用或尚未扫描完成时返回 0）。
    pub(crate) fn active_spell_issue_count(&self) -> usize {
        let Some(doc) = self.editor.active() else {
            return 0;
        };
        if self.markdown_live() {
            self.preview
                .markdown
                .session
                .decorations
                .in_layer(DecorationLayer::SpellCheck)
                .count()
        } else if self.source_spell.visible_doc == Some(doc.id) {
            self.source_spell.issues.len()
        } else {
            0
        }
    }

    /// 目录属于这台设备，展开菜单只读内存，不检查磁盘或解析工作区路径。
    #[cfg(not(target_arch = "wasm32"))]
    fn recovery_menu(&self) -> MenuEntry {
        let mut items = vec![
            MenuEntry::Item(
                MenuCommand::DesktopAction(crate::keymap::Action::ReopenClosed),
                !self.history.closed.is_empty(),
            ),
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::RecoverDrafts, true),
            MenuEntry::Item(MenuCommand::RecoverFiles, true),
        ];
        // 已停用的同步通道也可能留下待找回的副本。
        if !self.registries.sync_profiles.profiles.is_empty() {
            items.push(MenuEntry::Item(MenuCommand::RecoverSync, true));
        }
        MenuEntry::Submenu(t!("workspace-status-recovery").to_owned(), None, items)
    }

    /// 构建状态栏各可点击条目对应的弹出菜单条目。
    pub(in crate::app) fn status_menu_entries(
        &self,
        target: &MenuTarget,
    ) -> Option<Vec<MenuEntry>> {
        match target {
            MenuTarget::StatusWords => {
                let mut entries = vec![
                    MenuEntry::Item(MenuCommand::StatusInfo(0), false),
                    MenuEntry::Item(MenuCommand::StatusInfo(1), false),
                    MenuEntry::Item(MenuCommand::StatusInfo(2), false),
                    MenuEntry::Item(MenuCommand::StatusInfo(3), false),
                    MenuEntry::Item(MenuCommand::StatusInfo(4), false),
                    MenuEntry::Separator,
                ];
                entries.extend(crate::app::input::context_menu::word_count_unit_menu());
                Some(entries)
            }
            MenuTarget::StatusHeadingOutline => {
                let headings = self.active_document_headings();
                if headings.is_empty() {
                    Some(vec![MenuEntry::Item(MenuCommand::StatusInfo(8), false)])
                } else {
                    Some(
                        (0..headings.len())
                            .map(|i| MenuEntry::Item(MenuCommand::StatusJumpHeading(i), true))
                            .collect(),
                    )
                }
            }
            MenuTarget::StatusSaveState(id) => {
                let Some(doc) = self.editor.document(*id) else {
                    return Some(Vec::new());
                };
                let mut entries = vec![MenuEntry::Item(MenuCommand::StatusInfo(5), false)];
                if doc.path.is_some() {
                    entries.push(MenuEntry::Item(MenuCommand::StatusInfo(6), false));
                    let dates = &self.status.file_dates;
                    if dates.path == doc.path && dates.generation == self.status.file_date_gen {
                        if dates.modified_secs.is_some() {
                            entries.push(MenuEntry::Item(MenuCommand::StatusInfo(9), false));
                        }
                        if dates.created_secs.is_some() {
                            entries.push(MenuEntry::Item(MenuCommand::StatusInfo(10), false));
                        }
                    }
                }
                entries.push(MenuEntry::Separator);
                entries.push(MenuEntry::Item(
                    MenuCommand::StatusOpenHistory,
                    doc.path.is_some(),
                ));
                #[cfg(not(target_arch = "wasm32"))]
                {
                    entries.push(self.recovery_menu());
                    entries.push(MenuEntry::Item(
                        MenuCommand::StatusRevealFile,
                        doc.path.is_some(),
                    ));
                }
                entries.push(MenuEntry::Item(
                    MenuCommand::StatusToggleReadOnly,
                    doc.title.is_none(),
                ));
                Some(entries)
            }
            MenuTarget::StatusEncodingEol(id) => {
                let Some(doc) = self.editor.document(*id) else {
                    return Some(Vec::new());
                };
                let editable = doc.title.is_none() && doc.readonly_reason().is_none();
                let reopen: Vec<MenuEntry> = (0..CHOICES.len())
                    .map(|i| MenuEntry::Item(MenuCommand::ReopenEncoding(i), editable))
                    .collect();
                let save: Vec<MenuEntry> = (0..CHOICES.len())
                    .map(|i| MenuEntry::Item(MenuCommand::SaveEncoding(i), editable))
                    .collect();
                Some(vec![
                    MenuEntry::Item(MenuCommand::StatusInfo(7), false),
                    MenuEntry::Separator,
                    MenuEntry::Item(MenuCommand::LineEnding(LineEnding::Lf), editable),
                    MenuEntry::Item(MenuCommand::LineEnding(LineEnding::CrLf), editable),
                    MenuEntry::Separator,
                    MenuEntry::Submenu(
                        t!("workspace-status-reopen-encoding").to_owned(),
                        None,
                        reopen,
                    ),
                    MenuEntry::Submenu(t!("workspace-status-save-encoding").to_owned(), None, save),
                ])
            }
            MenuTarget::StatusSpellCheck => {
                let issues = self.active_spell_issue_count();
                let checkable = self.spell_checkable_document();
                Some(vec![
                    MenuEntry::Item(MenuCommand::StatusSpellJumpFirst, issues > 0),
                    MenuEntry::Item(MenuCommand::StatusSpellRecheck, checkable),
                    MenuEntry::Separator,
                    MenuEntry::Item(MenuCommand::StatusSpellToggle, true),
                ])
            }
            MenuTarget::StatusTextDirection => Some(
                (0..plinth_config::TextDirection::ALL.len())
                    .map(|i| MenuEntry::Item(MenuCommand::StatusTextDirection(i), true))
                    .collect(),
            ),
            _ => None,
        }
    }

    /// 返回状态栏菜单项的动态显示文案。
    pub(in crate::app) fn status_menu_label(&self, command: MenuCommand) -> Option<MenuLabel> {
        match command {
            MenuCommand::StatusInfo(kind @ (9 | 10)) => {
                let dates = &self.status.file_dates;
                let (title, secs) = if kind == 9 {
                    (t!("workspace-status-modified"), dates.modified_secs)
                } else {
                    (t!("workspace-status-created"), dates.created_secs)
                };
                let time = format_status_timestamp(
                    secs?,
                    now_unix_secs(),
                    StatusBarDateFormat::FullDateTime,
                );
                Some(MenuLabel::with_detail(title, time))
            }
            MenuCommand::StatusInfo(kind) => {
                let text = self.status_info_text(kind);
                if (0..=4).contains(&kind)
                    && let Some((left, right)) =
                        text.split_once("：").or_else(|| text.split_once(": "))
                {
                    return Some(MenuLabel::with_detail(left.trim(), right.trim().to_owned()));
                }
                Some(MenuLabel::plain(&text))
            }
            MenuCommand::StatusJumpHeading(i) => {
                let headings = self.active_document_headings();
                let text = headings
                    .get(i)
                    .map(|h| {
                        let indent = "  ".repeat(usize::from(h.heading.saturating_sub(1)));
                        format!("{indent}{}", h.name)
                    })
                    .unwrap_or_default();
                Some(MenuLabel::plain(&text))
            }
            MenuCommand::StatusOpenHistory => {
                Some(MenuLabel::plain(t!("workspace-status-open-history")))
            }
            MenuCommand::StatusRevealFile => Some(MenuLabel::plain(crate::system::reveal_label())),
            MenuCommand::StatusToggleReadOnly => {
                Some(MenuLabel::plain(t!("workspace-status-toggle-readonly")))
            }
            MenuCommand::StatusSpellJumpFirst => {
                Some(MenuLabel::plain(t!("workspace-status-spell-jump-first")))
            }
            MenuCommand::StatusSpellRecheck => {
                Some(MenuLabel::plain(t!("workspace-status-spell-check-now")))
            }
            MenuCommand::StatusSpellToggle => {
                Some(MenuLabel::plain(t!("workspace-status-spell-as-you-type")))
            }
            MenuCommand::StatusTextDirection(i) => {
                let text = plinth_config::TextDirection::ALL
                    .get(i)
                    .map(|&d| match d {
                        plinth_config::TextDirection::Auto => t!("workspace-status-direction-auto"),
                        plinth_config::TextDirection::Ltr => t!("workspace-status-direction-ltr"),
                        plinth_config::TextDirection::Rtl => t!("workspace-status-direction-rtl"),
                    })
                    .unwrap_or_default();
                Some(MenuLabel::plain(text))
            }
            MenuCommand::LineEnding(eol)
                if matches!(
                    self.overlays.context_menu.as_ref().map(|m| &m.target),
                    Some(MenuTarget::StatusEncodingEol(_))
                ) =>
            {
                let text = match eol {
                    LineEnding::Lf => t!("workspace-status-eol-lf"),
                    LineEnding::CrLf => t!("workspace-status-eol-crlf"),
                    LineEnding::Cr => eol.label(),
                };
                Some(MenuLabel::plain(text))
            }
            _ => None,
        }
    }

    fn status_info_text(&self, kind: u8) -> String {
        match kind {
            0..=4 => {
                let Some(doc) = self.editor.active() else {
                    return String::new();
                };
                let lines = doc.text().line_count();
                let Some(rope) = doc.text().rope().filter(|_| !doc.is_large()) else {
                    return match kind {
                        3 => t!("workspace-status-stats-lines", value = lines),
                        _ => "—".to_owned(),
                    };
                };
                match kind {
                    0 => {
                        let words = self
                            .read_word_count()
                            .unwrap_or_else(|| count_words(rope.chunks()));
                        t!("workspace-status-stats-words", value = words)
                    }
                    1 => {
                        let chars = count_unit(rope.chunks(), Unit::Characters);
                        t!("workspace-status-stats-chars", value = chars)
                    }
                    2 => {
                        let chars = count_unit(rope.chunks(), Unit::CharactersWithSpaces);
                        t!("workspace-status-stats-chars-spaces", value = chars)
                    }
                    3 => t!("workspace-status-stats-lines", value = lines),
                    4 => {
                        let words = self
                            .read_word_count()
                            .unwrap_or_else(|| count_words(rope.chunks()));
                        let minutes = crate::app::status::words::reading_minutes(words);
                        t!("workspace-status-stats-read-time", minutes = minutes)
                    }
                    _ => String::new(),
                }
            }
            5 => {
                let Some(doc) = self.editor.active() else {
                    return String::new();
                };
                if self.saving(doc.id) {
                    return t!("workspace-status-saving").to_owned();
                }
                if doc.is_deleted_on_disk() {
                    return t!("workspace-deleted-banner", name = doc.name());
                }
                if doc.in_conflict() {
                    return t!("workspace-status-save-conflict").to_owned();
                }
                match (doc.path.is_some(), self.draft_backed_up(doc)) {
                    (false, true) => t!("workspace-status-save-backed-up-local"),
                    (false, false) => t!("workspace-status-save-unsaved-local"),
                    (true, true) => t!("workspace-status-save-backed-up"),
                    (true, false) if doc.is_dirty() => t!("workspace-status-save-unsaved-title"),
                    (true, false) => t!("workspace-status-save-saved-title"),
                }
                .to_owned()
            }
            6 => self
                .editor
                .active()
                .and_then(|d| d.path.as_deref())
                .map(|p| plinth_editor::display_path(p, None))
                .unwrap_or_default(),
            7 => {
                let encoding = self.editor.active().map_or("UTF-8", |d| d.encoding.label());
                t!("workspace-status-encoding-header", encoding = encoding)
            }
            8 => t!("workspace-status-outline-empty").to_owned(),
            _ => String::new(),
        }
    }

    /// 返回状态栏菜单项的勾选状态。
    pub(in crate::app) fn status_menu_checked(&self, command: MenuCommand) -> bool {
        match command {
            MenuCommand::StatusJumpHeading(i) => self
                .active_heading_summary()
                .is_some_and(|(active, _)| active == i),
            MenuCommand::StatusToggleReadOnly => {
                self.editor.active().is_some_and(|doc| doc.is_locked())
            }
            MenuCommand::StatusSpellToggle => self.config.markdown_spell_check == Some(true),
            MenuCommand::StatusTextDirection(i) => {
                plinth_config::TextDirection::ALL.get(i) == Some(&self.markdown_text_direction())
            }
            _ => false,
        }
    }

    /// 执行状态栏新交互菜单命令；若命令属于此处返回 `true`。
    pub(in crate::app) fn run_status_popover_command(&mut self, command: MenuCommand) -> bool {
        match command {
            MenuCommand::StatusJumpHeading(i) => {
                let headings = self.active_document_headings();
                if let Some(h) = headings.get(i) {
                    self.jump_to_markdown_heading(h.line, h.col, h.name.chars().count());
                }
                true
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::DesktopAction(crate::keymap::Action::ReopenClosed) => {
                self.reopen_closed();
                true
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::RecoverDrafts => {
                self.open_discarded_drafts_dir();
                true
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::RecoverFiles => {
                self.open_recovery_folder(plinth_config::files::FILE_RECOVERY);
                true
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::RecoverSync => {
                self.open_recovery_folder(plinth_config::files::SYNC_RECOVERY);
                true
            }
            MenuCommand::StatusOpenHistory => {
                self.open_local_history();
                true
            }
            #[cfg(not(target_arch = "wasm32"))]
            MenuCommand::StatusRevealFile => {
                if let Some(path) = self.editor.active().and_then(|d| d.path.clone()) {
                    let _ = crate::system::reveal_in_file_manager(&path);
                }
                true
            }
            #[cfg(target_arch = "wasm32")]
            MenuCommand::StatusRevealFile => true,
            MenuCommand::StatusToggleReadOnly => {
                if let Some(doc) = self.editor.active() {
                    let id = doc.id;
                    let on = !doc.is_locked();
                    self.set_read_only(id, on);
                }
                true
            }
            MenuCommand::StatusSpellJumpFirst => {
                self.jump_to_first_spell_issue();
                true
            }
            MenuCommand::StatusSpellRecheck => {
                self.check_spelling_now();
                true
            }
            MenuCommand::StatusSpellToggle => {
                self.settings_toggle(Setting::SpellCheck);
                true
            }
            MenuCommand::StatusTextDirection(i) => {
                if let Some(&dir) = plinth_config::TextDirection::ALL.get(i) {
                    self.set_markdown_text_direction(dir);
                }
                true
            }
            _ => false,
        }
    }

    fn jump_to_first_spell_issue(&mut self) {
        let range = if self.markdown_live() {
            let first = self
                .preview
                .markdown
                .session
                .decorations
                .in_layer(DecorationLayer::SpellCheck)
                .min_by_key(|d| d.range.start.0);
            first.and_then(|dec| {
                let rope = self.editor.active()?.text().rope()?;
                let len = rope.len_bytes();
                let s = rope.byte_to_char(dec.range.start.0.min(len));
                let e = rope.byte_to_char(dec.range.end.0.min(len).max(dec.range.start.0.min(len)));
                Some((s, e))
            })
        } else {
            let id = self.editor.active().map(|d| d.id);
            (self.source_spell.visible_doc == id)
                .then(|| self.source_spell.issues.first())
                .flatten()
                .map(|i| (i.start_char, i.end_char))
        };
        let Some((start, end)) = range else {
            return;
        };
        self.track_navigation();
        if let Some(doc) = self.editor.active_mut() {
            doc.collapse_selections();
            doc.goal_cell = None;
            doc.selection = Selection::new(start, end);
        }
        self.ensure_caret_visible();
        self.request_redraw();
    }
}
