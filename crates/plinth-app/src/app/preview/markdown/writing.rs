//! Markdown 的写作命令适配器：通过 `plinth_richtext::commands::plan_writing` 统一分发。

use std::ops::Range;

use plinth_richtext::commands::ParagraphKind as Kind;
pub(super) use plinth_richtext::line_text;
use plinth_richtext::{WritingCommand, commands};

use super::*;

impl App {
    /// 可编辑的预览中光标在代码块、公式、表格等按原文显示的块里，写作命令不改动它。
    fn in_raw_block(&mut self) -> bool {
        if !self.markdown_live() {
            return false;
        }
        self.parse_markdown_inline();
        self.live_leaf().is_some_and(|l| !l.prose)
    }

    /// 统一执行由内核规划的写作命令；`skip_raw_block` 为真时在代码块/公式/表格内不生效。
    fn run_writing_command(&mut self, skip_raw_block: bool, command: WritingCommand<'_>) {
        if skip_raw_block && self.in_raw_block() {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        if skip_raw_block && !doc.extra_selections().is_empty() {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(plan) = commands::plan_writing(rope, doc.selection, command, crlf) else {
            return;
        };
        self.apply_writing_plan(plan);
    }

    /// 把选中的各行（没有选区时是光标所在的一行）改成 `kind`。
    pub(in crate::app) fn markdown_paragraph(&mut self, kind: Kind) {
        self.run_writing_command(
            true,
            WritingCommand::ParagraphWithBullet {
                kind,
                bullet_marker: self.markdown_bullet_marker().as_char(),
            },
        );
    }

    /// 把选中的各行放进 `fence` 围起的块里（代码块、公式块）。
    pub(in crate::app) fn markdown_fenced(&mut self, fence: &str) {
        self.run_writing_command(true, WritingCommand::Fenced(fence));
    }

    /// 插入两列的表格：光标在空行上时换掉这一行，否则插在这一行下面。
    pub(in crate::app) fn markdown_table(&mut self) {
        self.run_writing_command(true, WritingCommand::Table);
    }

    /// 把选中的文字（一行之内）做成链接或图片（`image`）；剪贴板里是网址时作为地址。
    pub(in crate::app) fn markdown_link(&mut self, image: bool) {
        if self.in_raw_block() {
            return;
        }
        if !image && self.open_link_popover_for_selection() {
            return;
        }
        let url = self.clipboard_text();
        self.run_writing_command(
            true,
            WritingCommand::Link {
                clipboard_url: url.as_deref(),
                image,
            },
        );
    }

    /// 插入或切换指定类型的 Callout 提示块。
    pub(in crate::app) fn markdown_callout(&mut self, alert: plinth_preview::markdown::Alert) {
        self.run_writing_command(true, WritingCommand::Callout(alert));
    }

    /// 清除选区或当前行的行内样式（无选区时一并还原块级前缀为普通正文）。
    pub(in crate::app) fn markdown_clear_formatting(&mut self) {
        self.run_writing_command(true, WritingCommand::ClearFormatting);
    }

    /// 在当前块或当前行的上方或下方插入空白段落。
    pub(in crate::app) fn markdown_insert_paragraph(&mut self, above: bool) {
        let block_lines = if self.markdown_live() {
            self.parse_markdown_inline();
            let leaf = self.live_leaf().filter(|l| !l.prose || l.table);
            leaf.and_then(|l| {
                let rope = self.editor.active()?.text().rope()?;
                let start = rope.byte_to_line(l.leaf.start.min(rope.len_bytes()));
                let end = rope.byte_to_line(
                    l.leaf
                        .end
                        .saturating_sub(1)
                        .max(l.leaf.start)
                        .min(rope.len_bytes()),
                );
                Some(start..end)
            })
        } else {
            None
        };
        self.run_writing_command(
            false,
            WritingCommand::InsertParagraph { above, block_lines },
        );
    }

    /// 插入水平分割线 `---`。
    pub(in crate::app) fn markdown_horizontal_rule(&mut self) {
        self.run_writing_command(true, WritingCommand::HorizontalRule);
    }

    /// 插入 `[TOC]` 目录占位。
    pub(in crate::app) fn markdown_toc(&mut self) {
        self.run_writing_command(true, WritingCommand::Toc);
    }

    /// 插入本地当前日期 `YYYY-MM-DD`。
    pub(in crate::app) fn markdown_insert_date(&mut self) {
        let (year, month, day, ..) = crate::system::local_time();
        let date = format!("{year:04}-{month:02}-{day:02}");
        self.run_writing_command(false, WritingCommand::InsertText(&date));
    }

    /// 插入自动递增编号的脚注定义及文末跳转位置。
    pub(in crate::app) fn markdown_insert_footnote(&mut self) {
        if self.in_raw_block() {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.extra_selections().is_empty()
            || !doc.edits_text()
            || doc.readonly_reason().is_some()
        {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let tx = commands::plan_insert_footnote(rope, doc.selection, crlf);
        let live = self.markdown_live();
        if live {
            self.commit_live_transaction(tx, false);
            self.finish_live_edit_reset_line();
        } else if let Some(doc) = self.editor.active_mut() {
            doc.collapse_selections();
            doc.apply(tx);
        }
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
    }

    /// 聚焦或插入 YAML Front Matter 属性头。
    pub(in crate::app) fn markdown_front_matter(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.readonly_reason().is_some() || !doc.edits_text() {
            return;
        }
        let live_panel = self.markdown_live()
            && self.markdown_front_matter_view() == plinth_config::FrontMatterView::Properties;
        if live_panel {
            self.parse_markdown_inline();
            let has_props = self
                .preview
                .markdown
                .session
                .parsed
                .as_ref()
                .and_then(|p| p.properties.as_ref())
                .is_some();
            if has_props {
                self.set_property_panel_open(true);
                self.set_active_scroll(0.0);
                self.scroll_markdown_to(0.0);
                self.request_redraw();
            } else {
                self.start_add_property_kind(
                    plinth_preview::markdown::properties::path::ValueKind::String,
                );
            }
            return;
        }

        let Some(rope) = doc.text().rope() else {
            return;
        };
        let source = rope.to_string();
        if plinth_preview::markdown::properties::source_range(&source).is_some() {
            let line_char = rope.line_to_char(1.min(rope.len_lines().saturating_sub(1)));
            if self.markdown_live() {
                if let Some(doc) = self.editor.active_mut() {
                    doc.collapse_selections();
                    doc.selection = plinth_core::Selection::point(line_char);
                }
                self.finish_live_edit_reset_line();
            } else if let Some(doc) = self.editor.active_mut() {
                doc.collapse_selections();
                doc.selection = plinth_core::Selection::point(line_char);
            }
            self.ensure_caret_visible();
            self.reset_blink();
            self.request_redraw();
            return;
        }

        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let nl = if crlf { "\r\n" } else { "\n" };
        let prefix = if source.is_empty() {
            format!("---{nl}{nl}---")
        } else {
            format!("---{nl}{nl}---{nl}{nl}")
        };
        let caret = format!("---{nl}").chars().count();
        let tx = plinth_core::Transaction::new(
            vec![plinth_core::Change {
                start: 0,
                removed: String::new(),
                inserted: prefix,
            }],
            doc.selection,
            plinth_core::Selection::point(caret),
            plinth_core::EditKind::Other,
        );
        if self.markdown_live() {
            self.commit_live_transaction(tx, false);
            self.finish_live_edit_reset_line();
        } else if let Some(doc) = self.editor.active_mut() {
            doc.collapse_selections();
            doc.apply(tx);
        }
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
    }

    /// 提取当前选中正文内容创建新的未命名笔记。
    pub(in crate::app) fn new_note_from_selection(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.selection.is_empty() {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let chars = rope.len_chars();
        let (from, to) = (
            doc.selection.from().min(chars),
            doc.selection.to().min(chars),
        );
        if from >= to {
            return;
        }
        let selected = rope.slice(from..to).to_string();
        if selected.is_empty() {
            return;
        }
        self.new_file_with_text(&selected);
    }

    /// 选中的各行（首行、末行）；只有光标、没有选区时另给出光标在行中的位置（字节偏移）。
    /// 有多个光标时为 `None`。
    pub(super) fn selected_lines(&self) -> Option<(usize, usize, Option<usize>)> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        if !doc.extra_selections().is_empty() {
            return None;
        }
        Some(commands::selected_lines(rope, doc.selection))
    }

    /// 把第 `first` 到 `last` 行（不含末行的换行符）换成 `text`，之后选中 `select`（字节偏移）。
    pub(super) fn replace_lines(
        &mut self,
        first: usize,
        last: usize,
        text: &str,
        select: Range<usize>,
    ) {
        self.run_writing_command(
            false,
            WritingCommand::ReplaceLines {
                first,
                last,
                text,
                select,
            },
        );
    }

    /// 在第 `line` 行下面隔一个空行插入块 `block`，光标放在块中的 `at`（字节偏移）。
    pub(super) fn insert_below(&mut self, line: usize, block: &str, at: usize) {
        self.run_writing_command(
            false,
            WritingCommand::InsertBelow {
                line,
                block,
                caret_byte: at,
            },
        );
    }

    fn apply_writing_plan(&mut self, plan: plinth_richtext::EditPlan) {
        self.apply_edit_plan(plan, false);
        if self.markdown_live() {
            self.finish_live_edit_reset_line();
            self.reset_blink();
        }
        self.ensure_caret_visible();
        self.request_redraw();
    }

    /// 当前标签是否在编辑 Markdown：可以修改的 Markdown 文件，显示着源代码，或者是可编辑的预览。
    pub(crate) fn markdown_writing(&self) -> bool {
        self.markdown_live()
            || self.editor.active().is_some_and(|d| {
                d.preview_kind() == Some(PreviewKind::Markdown)
                    && d.edits_text()
                    && d.readonly_reason().is_none()
                    && d.preview_mode() != PreviewMode::Preview
            })
    }

    /// 从 Markdown `source` 编辑区拦截中文实时排版规则（直角引号、中文括号引号配对与跳过、
    /// 中英文/数字自动加空格）；返回 `true` 表示已应用并接管本次插入。
    pub(in crate::app) fn live_cjk_insert(&mut self, text: &str) -> bool {
        if !self.markdown_live() || !self.preedit_at(Focus::Editor).is_empty() {
            return false;
        }
        let auto_pair_cjk = self.config.markdown_auto_pair_cjk != Some(false);
        let corner_quotes = self.config.markdown_corner_quotes == Some(true);
        let auto_space_cjk = self.config.markdown_auto_space_cjk == Some(true);
        if !auto_pair_cjk && !corner_quotes && !auto_space_cjk {
            return false;
        }
        self.parse_markdown_inline();
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() || !doc.edits_text() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if text.chars().count() == 1
            && let Some(ch) = text.chars().next()
            && let Some(next_sel) = plinth_richtext::plan_cjk_pair_skip(
                rope,
                doc.selection,
                leaf.as_ref(),
                ch,
                auto_pair_cjk,
                corner_quotes,
            )
        {
            if let Some(doc) = self.editor.active_mut() {
                doc.goal_cell = None;
                doc.collapse_selections();
                doc.selection = next_sel;
            }
            self.finish_live_edit();
            self.reset_blink();
            self.request_redraw();
            return true;
        }
        let opts = plinth_richtext::CjkInsertOptions {
            auto_pair_cjk,
            corner_quotes,
            auto_space_cjk,
        };
        let Some(rule) =
            plinth_richtext::plan_cjk_insert_rule(rope, doc.selection, leaf.as_ref(), text, opts)
        else {
            return false;
        };
        self.apply_input_rule(rule)
    }

    /// 一键整理当前文档正文中的中英文与数字间空格（跳过代码块、链接与公式），可单步撤销。
    pub(in crate::app) fn format_cjk_spacing(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.readonly_reason().is_some() || !doc.edits_text() {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let source = rope.to_string();
        let Some(formatted) = plinth_richtext::format_cjk_spacing(&source) else {
            self.flash(plinth_i18n::t!("editor-cjk-spacing-clean"));
            return;
        };
        // 计算最小字符差异区间，保证撤销记录紧凑且不丢失光标附近上下文。
        let old_chars: Vec<char> = source.chars().collect();
        let new_chars: Vec<char> = formatted.chars().collect();
        let mut prefix = 0usize;
        while prefix < old_chars.len()
            && prefix < new_chars.len()
            && old_chars[prefix] == new_chars[prefix]
        {
            prefix += 1;
        }
        let mut suffix = 0usize;
        while prefix + suffix < old_chars.len()
            && prefix + suffix < new_chars.len()
            && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
        {
            suffix += 1;
        }
        let old_end = old_chars.len() - suffix;
        let new_end = new_chars.len() - suffix;
        let removed: String = old_chars[prefix..old_end].iter().collect();
        let inserted: String = new_chars[prefix..new_end].iter().collect();
        let head = doc.selection.head.min(old_chars.len());
        let new_head = if head <= prefix {
            head
        } else if head >= old_end {
            head + new_chars.len() - old_chars.len()
        } else {
            new_end
        };
        let tx = plinth_core::Transaction::new(
            vec![plinth_core::Change {
                start: prefix,
                removed,
                inserted,
            }],
            doc.selection,
            plinth_core::Selection::point(new_head),
            plinth_core::EditKind::Other,
        );
        if !doc.fits_edit(prefix, old_end) {
            return;
        }
        if self.markdown_live() {
            self.commit_live_transaction(tx, false);
            self.finish_live_edit_reset_line();
        } else if let Some(doc) = self.editor.active_mut() {
            doc.collapse_selections();
            doc.apply(tx);
            self.ensure_caret_visible();
        }
        self.reset_blink();
        self.flash(plinth_i18n::t!("editor-cjk-spacing-formatted"));
        self.request_redraw();
    }

    /// 返回当前生效的专注模式范围（关闭 / 当前句 / 当前段）。
    pub(crate) fn markdown_focus_mode(&self) -> plinth_config::FocusMode {
        if self.markdown_writing() {
            self.config.markdown_focus_mode()
        } else {
            plinth_config::FocusMode::Off
        }
    }

    /// 是否淡化光标所在段落或句子以外的文字（专注模式，`markdown.focusMode`）。
    pub(crate) fn markdown_focus(&self) -> bool {
        self.markdown_focus_mode().is_on()
    }

    /// 是否让光标所在的行停在编辑区中间（打字机模式，`markdown.typewriterMode`）。
    pub(crate) fn markdown_typewriter(&self) -> bool {
        self.config.markdown_typewriter == Some(true) && self.markdown_writing()
    }

    /// 编辑区是否使用写作命令的快捷键：可编辑的预览中总是使用，Markdown 文件的源代码在
    /// `markdown.shortcuts` 开着时使用。
    pub(crate) fn markdown_keys(&self) -> bool {
        self.markdown_live()
            || (self.config.markdown_shortcuts != Some(false) && self.markdown_writing())
    }
}
