//! AI 内容归属生命周期、粘贴交互与被动来源弱提示。
//!
//! 读写 `.plinth/` 一律经由 `plinth_config::{WorkspaceLayout, AttributionDocument, Config}`，
//! 编辑区渲染只读取文档内存中的 `AttributionMap` 与本模块缓存的项目开关，不在绘制路径做任何磁盘访问。

use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;

use plinth_config::{AttributionDocument, Config, WorkspaceLayout};
use plinth_core::attribution::{AttributionSource, Contributor, ContributorKind};
use plinth_i18n::t;

use super::*;

/// 窗口级 AI 内容归属运行时状态。
#[derive(Debug, Default)]
pub(crate) struct AttributionState {
    /// 当前工作区 `.plinth/config.json` 中缓存的 `attribution.enabled`；未设置或无工作区时为 `None`。
    pub(crate) project_enabled: Option<bool>,
    /// 当前工作区 `.plinth/config.json` 中缓存的 `attribution.showHighlights`。
    pub(crate) project_show_highlights: Option<bool>,
    /// 用户在当前会话中临时隐藏归属视觉标记的文档集合。
    pub(crate) doc_hidden: HashSet<DocumentId>,
    /// 已发出过“检测到 AI 改动”轻提示的 `(文档 ID, 指纹)`，避免重复刷屏。
    pub(crate) ai_prompted_docs: HashSet<(DocumentId, String)>,
    /// 最近一次普通粘贴对应的文档、版本号与插入字符范围，供「将刚粘贴内容标为 AI」快速切换。
    pub(crate) last_paste: Option<(DocumentId, u64, Range<usize>)>,
}

/// 在用户执行粘贴的瞬间，根据剪贴板自带来源线索判断高置信度 AI 来源名称；不命中时返回 `None`。
///
/// 仅用于非侵入式弱提示，绝不静默修改归属数据，也不做后台剪贴板监控或正文文本猜词。
pub(crate) fn detect_clipboard_ai_hint(
    source_bundle: Option<&str>,
    html: Option<&str>,
    text: &str,
) -> Option<&'static str> {
    if let Some(bundle) = source_bundle.map(str::trim) {
        let lower = bundle.to_ascii_lowercase();
        if lower.contains("com.openai.chat") {
            return Some("ChatGPT");
        }
        if lower.contains("com.anthropic.claudefordesktop") {
            return Some("Claude");
        }
        if lower.contains("com.todesktop.230313mzl4w4u92") {
            return Some("Cursor");
        }
    }

    if let Some(html) = html {
        let lower = html.to_ascii_lowercase();
        for (domain, label) in [
            ("chatgpt.com", "ChatGPT"),
            ("chat.openai.com", "ChatGPT"),
            ("claude.ai", "Claude"),
            ("gemini.google.com", "Gemini"),
            ("perplexity.ai", "Perplexity"),
            ("chat.deepseek.com", "DeepSeek"),
        ] {
            if lower.contains(domain) {
                return Some(label);
            }
        }
    }

    let has_user = text.starts_with("You\n")
        || text.starts_with("You:\n")
        || text.contains("\nYou\n")
        || text.contains("\nYou:\n");
    if has_user {
        if text.contains("\nChatGPT\n") || text.contains("\nChatGPT:\n") {
            return Some("ChatGPT");
        }
        if text.contains("\nClaude\n") || text.contains("\nClaude:\n") {
            return Some("Claude");
        }
    }

    None
}

impl App {
    /// 返回读写工作区 `.plinth/config.json` 所用的根目录（独立设置窗口优先取关联项目）。
    pub(crate) fn workspace_config_root(&self) -> Option<&Path> {
        if self.settings.standalone {
            self.settings.project.0.as_deref()
        } else {
            self.editor.root()
        }
    }

    /// 重新读取当前工作区 `.plinth/config.json` 中的项目级配置缓存（`attribution` 与附件目录）。
    pub(in crate::app) fn refresh_project_attribution(&mut self) {
        let Some(root) = self.workspace_config_root() else {
            self.attribution.project_enabled = None;
            self.attribution.project_show_highlights = None;
            self.panels.project_image_folder = None;
            self.panels.project_markdown = Default::default();
            return;
        };
        if let Some((project, _)) = Config::load_project(root) {
            self.attribution.project_enabled = project.attribution_enabled;
            self.attribution.project_show_highlights = project.attribution_show_highlights;
            self.panels.project_image_folder = project.markdown_image_folder;
            self.panels.project_markdown = crate::app::workspace::ProjectMarkdownOverrides {
                image_name: project.markdown_image_name,
                image_insert_action: project.markdown_image_insert_action,
                image_path_style: project.markdown_image_path_style,
                escape_image_url: project.markdown_escape_image_url,
                localize_remote_images: project.markdown_image_localize_remote,
                drop_file_action: project.markdown_drop_file_action,
            };
        } else {
            self.attribution.project_enabled = None;
            self.attribution.project_show_highlights = None;
            self.panels.project_image_folder = None;
            self.panels.project_markdown = Default::default();
        }
    }

    /// 是否启用「连接 Agent 与 AI 内容归属」模块（`v0.1.0` 默认构建未开启 `experimental-modules` 时一律关闭）。
    pub(crate) fn agent_enabled(&self) -> bool {
        cfg!(feature = "experimental-modules") && self.config.experimental_agent != Some(false)
    }

    /// 当前是否启用了 AI 归属记录与能力（默认关闭，需用户在设置中显式开启；项目配置优先于用户配置）。
    pub(crate) fn attribution_enabled(&self) -> bool {
        self.agent_enabled()
            && self
                .attribution
                .project_enabled
                .or(self.config.attribution_enabled)
                .unwrap_or(false)
    }

    /// 文档 `id` 当前是否应绘制 AI 归属视觉标记（默认关闭，检测到 AI 改动时提示用户按需开启）。
    pub(crate) fn attribution_highlights_visible(&self, id: DocumentId) -> bool {
        self.attribution_enabled()
            && self
                .attribution
                .project_show_highlights
                .or(self.config.attribution_show_highlights)
                .unwrap_or(false)
            && !self.attribution.doc_hidden.contains(&id)
    }

    /// 为文档 `id` 从工作区 `.plinth/attribution/` 加载并重映射归属数据（未显式开启时不读写、不提示）。
    pub(in crate::app) fn load_document_attribution(&mut self, id: DocumentId) {
        if !self.attribution_enabled() {
            return;
        }
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        if doc.is_pending() {
            return;
        }
        let Some(path) = doc.path.as_deref().filter(|p| is_markdown_file(p)) else {
            return;
        };
        let layout = WorkspaceLayout::new(&root);
        let Some(rel) = layout.normalize_relative(path) else {
            return;
        };
        let Some(text) = doc.text_range(0, usize::MAX) else {
            return;
        };
        let loaded = AttributionDocument::load_for_file(&layout, &rel, &text);
        let hint_author = loaded
            .as_ref()
            .filter(|d| !d.map.spans().is_empty())
            .and_then(|d| {
                if self.attribution_highlights_visible(id)
                    || !self
                        .attribution
                        .ai_prompted_docs
                        .insert((id, d.fingerprint.clone()))
                {
                    return None;
                }
                let span = d
                    .map
                    .spans()
                    .iter()
                    .find(|s| s.contributor.kind == ContributorKind::Ai)
                    .or_else(|| d.map.spans().first())?;
                Some(match (&span.contributor.agent, &span.contributor.model) {
                    (Some(a), Some(m)) => format!("{a} · {m}"),
                    (Some(a), None) => a.clone(),
                    (None, Some(m)) => m.clone(),
                    (None, None) => "AI".to_owned(),
                })
            });
        if let Some(doc) = self.editor.document_mut(id) {
            doc.set_attribution(loaded.map(|d| d.map).unwrap_or_default());
        }
        if let Some(author) = hint_author
            && self.editor.active().is_some_and(|d| d.id == id)
        {
            self.flash(t!("editor-attribution-detected-hint", author = author));
        }
    }

    /// 若文档 `id` 属于当前工作区内的 Markdown 文档，则将归属记录持久化到 `.plinth/attribution/`。
    pub(in crate::app) fn save_document_attribution(
        &mut self,
        id: DocumentId,
        save_lock: Option<&plinth_config::WorkspaceLock>,
    ) {
        if !self.agent_enabled() {
            return;
        }
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        if doc.is_pending()
            || !(self.attribution_enabled() || !doc.attribution.is_empty() || doc.attribution_dirty)
        {
            return;
        }
        let Some(path) = doc.path.as_deref().filter(|p| is_markdown_file(p)) else {
            return;
        };
        let layout = WorkspaceLayout::new(&root);
        let Some(rel) = layout.normalize_relative(path) else {
            return;
        };
        let Some(text) = doc.text_range(0, usize::MAX) else {
            return;
        };
        let map = doc.attribution.clone();
        let _lock = if save_lock.is_some() {
            None
        } else {
            let Ok(Some(lock)) = layout.try_acquire_lock() else {
                return;
            };
            Some(lock)
        };
        if AttributionDocument::save_for_file(&layout, &rel, &text, &map).is_ok()
            && let Some(doc) = self.editor.document_mut(id)
        {
            doc.attribution_dirty = false;
        }
    }

    /// 切换 AI 归属展示（全局未开启时先开启并加载当前工作区归属，已开启时切换高亮显隐）。
    pub(in crate::app) fn toggle_attribution_display(&mut self) {
        if !self.agent_enabled() {
            return;
        }
        if !self.attribution_enabled() {
            self.config.attribution_enabled = Some(true);
            self.config.attribution_show_highlights = Some(true);
            if let Some(id) = self.editor.active().map(|d| d.id) {
                self.attribution.doc_hidden.remove(&id);
            }
            self.save_config();
            let ids: Vec<DocumentId> = self.editor.documents.iter().map(|d| d.id).collect();
            for id in ids {
                self.load_document_attribution(id);
            }
            self.flash(t!("editor-attribution-shown"));
            self.request_redraw();
            return;
        }

        let Some(id) = self.editor.active().map(|d| d.id) else {
            return;
        };
        let currently_visible = self.attribution_highlights_visible(id);
        let shown = !currently_visible;
        if shown {
            self.attribution.doc_hidden.remove(&id);
            self.config.attribution_show_highlights = Some(true);
            self.save_config();
        } else if self.attribution.project_show_highlights == Some(true) {
            self.attribution.doc_hidden.insert(id);
        } else {
            self.config.attribution_show_highlights = Some(false);
            self.save_config();
        }
        self.flash(if shown {
            t!("editor-attribution-shown")
        } else {
            t!("editor-attribution-hidden")
        });
        self.request_redraw();
    }

    /// 显式「粘贴为 AI 生成内容」：插入剪贴板文本并将新插入范围标为 AI。
    pub(in crate::app) fn paste_as_ai(&mut self) {
        if !self.agent_enabled() {
            return;
        }
        let Some(content) = self.clipboard_text().filter(|text| !text.is_empty()) else {
            return;
        };
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.edits_text() {
            return;
        }
        if let Some(reason) = doc.edit_blocked(&Command::Paste(String::new())) {
            self.flash(reason);
            return;
        }
        let id = doc.id;
        let start = doc.selection.from();
        let inserted_chars = content.chars().count();

        self.ensure_attribution_active();
        self.run(Command::Paste(content));
        if let Some(doc) = self.editor.document_mut(id) {
            doc.mark_attribution(
                start..start + inserted_chars,
                Contributor {
                    kind: ContributorKind::Ai,
                    agent: Some("clipboard".to_owned()),
                    model: None,
                    vendor: None,
                },
            );
            let rev = doc.revision;
            self.attribution.last_paste = Some((id, rev, start..start + inserted_chars));
        }
        self.flash(t!("editor-attribution-marked-ai"));
        self.request_redraw();
    }

    /// 显式「粘贴自 AI 的修改（Paste Edits From AI）」：与原文按词 diff，仅将改写/新增词标为 AI。
    pub(in crate::app) fn paste_edits_from_ai(&mut self) {
        if !self.agent_enabled() {
            return;
        }
        let Some(pasted) = self.clipboard_text().filter(|text| !text.is_empty()) else {
            return;
        };
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.edits_text() {
            return;
        }
        if let Some(reason) = doc.edit_blocked(&Command::Paste(String::new())) {
            self.flash(reason);
            return;
        }

        let id = doc.id;
        let range = if doc.selection.is_empty() {
            let line = doc.text().line_of(doc.selection.head);
            doc.text().line_span(line)
        } else {
            doc.selection.range()
        };
        let old_slice = doc.text_range(range.start, range.end).unwrap_or_default();
        let mut next_map = doc.attribution.clone();
        let had_selection = !doc.selection.is_empty();

        self.ensure_attribution_active();
        if !had_selection && let Some(doc) = self.editor.document_mut(id) {
            doc.selection = Selection::new(range.start, range.end);
        }
        self.run(Command::Paste(pasted.clone()));

        if let Some(doc) = self.editor.document_mut(id) {
            let full_new = doc.text_range(0, usize::MAX);
            next_map.apply_paste_edits(
                range.clone(),
                &old_slice,
                &pasted,
                AttributionSource {
                    contributor: Contributor {
                        kind: ContributorKind::Ai,
                        agent: Some("clipboard".to_owned()),
                        model: None,
                        vendor: None,
                    },
                    conversation_id: None,
                    updated_at: None,
                },
                full_new.as_deref(),
            );
            doc.attribution = next_map;
            doc.attribution_dirty = true;
            let rev = doc.revision;
            let pasted_chars = pasted.chars().count();
            self.attribution.last_paste = Some((id, rev, range.start..range.start + pasted_chars));
        }
        self.flash(t!("editor-attribution-marked-edits"));
        self.request_redraw();
    }

    /// 将当前选区（或刚粘贴的文本范围）标记为 AI / 摘录，或清除归属恢复为人类撰写。
    pub(in crate::app) fn mark_selection_attribution(&mut self, kind: Option<ContributorKind>) {
        if !self.agent_enabled() {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        let id = doc.id;
        let range = if !doc.selection.is_empty() {
            doc.selection.range()
        } else if let Some((paste_id, paste_rev, paste_range)) = &self.attribution.last_paste
            && *paste_id == id
            && *paste_rev == doc.revision
        {
            paste_range.clone()
        } else {
            self.flash(t!("editor-attribution-needs-selection"));
            return;
        };

        let clean_on_disk = !doc.is_dirty() && doc.path.is_some();
        if let Some(kind) = kind {
            self.ensure_attribution_active();
            if let Some(doc) = self.editor.document_mut(id) {
                doc.mark_attribution(
                    range,
                    Contributor {
                        kind,
                        agent: Some("manual".to_owned()),
                        model: None,
                        vendor: None,
                    },
                );
            }
            self.flash(t!("editor-attribution-marked-ai"));
        } else {
            if let Some(doc) = self.editor.document_mut(id) {
                doc.clear_attribution(range);
            }
            self.flash(t!("editor-attribution-marked-human"));
        }
        if clean_on_disk {
            self.save_document_attribution(id, None);
        }
        self.request_redraw();
    }

    /// 供普通粘贴后调用：记录最近粘贴范围，并在开启归属功能时提供被动剪贴板来源弱提示。
    pub(in crate::app) fn note_normal_paste(
        &mut self,
        doc_id: DocumentId,
        before_start: usize,
        source_bundle: Option<&str>,
        html: Option<&str>,
        pasted_text: &str,
    ) {
        if !self.agent_enabled() {
            return;
        }
        let Some(doc) = self.editor.document(doc_id) else {
            return;
        };
        let end = doc.selection.head;
        if before_start < end {
            self.attribution.last_paste = Some((doc_id, doc.revision, before_start..end));
        }
        if self.attribution_enabled()
            && let Some(origin) = detect_clipboard_ai_hint(source_bundle, html, pasted_text)
        {
            self.flash(t!("editor-attribution-paste-hint", origin = origin));
        }
    }

    /// 确保用户在主动使用 AI 标记动作时开启归属展示，避免标记后看不到视觉反馈。
    fn ensure_attribution_active(&mut self) {
        let mut save = false;
        if !self.attribution_enabled() {
            self.config.attribution_enabled = Some(true);
            save = true;
        }
        if let Some(id) = self.editor.active().map(|d| d.id) {
            self.attribution.doc_hidden.remove(&id);
            if !self.attribution_highlights_visible(id)
                && self.attribution.project_show_highlights != Some(false)
            {
                self.config.attribution_show_highlights = Some(true);
                save = true;
            }
        }
        if save {
            self.save_config();
        }
    }
}

fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown"))
}

#[cfg(all(test, feature = "experimental-modules"))]
mod tests;

#[cfg(all(test, not(feature = "experimental-modules")))]
mod deferred_tests {
    use plinth_config::Config;
    use plinth_editor::Editor;

    use crate::app::App;
    use crate::app::input::desktop_menu::spec::{self, DesktopEntry};
    use crate::bench::Bench;
    use crate::keymap::{Action, Module};

    fn has_agent_action(entries: &[DesktopEntry]) -> bool {
        entries.iter().any(|entry| match entry {
            DesktopEntry::Command(action) => action.module() == Some(Module::Agent),
            DesktopEntry::Group(_, _, actions) => {
                actions.iter().any(|a| a.module() == Some(Module::Agent))
            }
            DesktopEntry::Submenu(_, _, children) => has_agent_action(children),
            DesktopEntry::Link(..) | DesktopEntry::ToggleFullscreen | DesktopEntry::Divider => {
                false
            }
        })
    }

    #[test]
    fn deferred_agent_attribution_and_extensions_stay_disabled_in_default_build() {
        let dir = std::env::temp_dir().join(format!(
            "plinth-deferred-modules-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".plinth")).unwrap();
        std::fs::write(dir.join("note.md"), "# Hello\n").unwrap();
        std::fs::write(
            dir.join(".plinth/config.json"),
            "{\"attribution\":{\"enabled\":true,\"showHighlights\":true}}\n",
        )
        .unwrap();

        let config = Config {
            experimental_agent: Some(true),
            experimental_extensions: Some(true),
            attribution_enabled: Some(true),
            attribution_show_highlights: Some(true),
            ..Config::default()
        };
        let mut app = App::new(Editor::default(), None, Bench::from_env(), config);
        app.open_path(&dir);

        assert!(!app.agent_enabled());
        assert!(!app.attribution_enabled());
        assert!(!app.extensions_enabled());

        for action in [
            Action::ToggleAttribution,
            Action::PasteAsAi,
            Action::PasteEditsFromAi,
            Action::MarkSelectionAsAi,
            Action::ClearSelectionAttribution,
        ] {
            assert!(!action.available_in_build(), "{action:?} should be gated");
            assert!(!app.action_available(action), "{action:?} should be off");
        }

        assert!(!has_agent_action(&spec::edit_entries()));
        assert!(!has_agent_action(&spec::view_entries(false)));
        assert!(!has_agent_action(&spec::view_entries(true)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
