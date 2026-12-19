//! 无语法标记（纯净写作）模式在应用层的交互控制：模式切换、待输入行内格式状态同步、
//! 文本增删改查拦截，以及行内链接/公式紧凑编辑浮层（`LinkPopover` / `MathPopover`）。

use std::ops::Range;

use plinth_core::Selection;
use plinth_editor::DocumentId;
use plinth_i18n::t;
use plinth_render::Rect;
use plinth_richtext::seamless::{
    FormatToggleOutcome, analyze_leaf, plan_backspace, plan_delete, plan_format_toggle,
    plan_horizontal_move, plan_insert, plan_link_edit, plan_link_unlink, plan_math_edit,
    plan_settle_caret,
};
use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;

use crate::app::input::keyboard::KeyPress;
use crate::app::{App, Focus, NoticeKind, TextField};

/// 悬停链接轻量操作条上的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkHoverAction {
    /// 打开目标链接。
    Open,
    /// 复制链接地址。
    Copy,
    /// 展开紧凑表单修改文字与链接。
    Edit,
    /// 移除链接外壳，仅保留可见文字。
    Unlink,
}

/// 纯净写作模式下鼠标悬停于行内链接时显示的轻量操作卡（Notion / `quiet-md` 第一层）。
pub(crate) struct LinkHoverCard {
    /// 所属文档标识。
    pub document: DocumentId,
    /// 创建时的文档版本号。
    pub revision: u64,
    /// 链接文本在视口上的锚点矩形。
    pub anchor: Rect,
    /// 若定位到了精确 `[text](url)` 源码范围，记录完整字节区间。
    pub span_bytes: Option<Range<usize>>,
    /// 链接显示文字。
    pub label: String,
    /// 链接目标地址。
    pub url: String,
    /// 是否可原地编辑与移除链接。
    pub editable: bool,
    /// 上一帧绘制的操作条矩形。
    pub card: Rect,
    /// 上一帧绘制的按钮命中列表。
    pub buttons: Vec<(Rect, LinkHoverAction)>,
}

impl LinkHoverCard {
    /// 指针是否位于链接锚点、浮条卡片或两者之间的过渡桥接带内。
    pub(crate) fn bridge_contains(&self, x: f32, y: f32) -> bool {
        if self.anchor.contains(x, y) || self.card.contains(x, y) {
            return true;
        }
        if self.card.w <= 0.0 || self.card.h <= 0.0 {
            return false;
        }
        let (top, bottom) = if self.card.y >= self.anchor.bottom() {
            (self.anchor.bottom(), self.card.y)
        } else {
            (self.card.bottom(), self.anchor.y)
        };
        let left = self.card.x.min(self.anchor.x);
        let right = self.card.right().max(self.anchor.right());
        Rect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0)).contains(x, y)
    }
}

/// 链接编辑浮层中的可聚焦输入槽。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkPopoverField {
    /// 显示文字输入框。
    Label,
    /// 目标地址输入框。
    Url,
}

/// 链接编辑浮层底部操作按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkPopoverAction {
    /// 确认写入或更新链接。
    Apply,
    /// 取消链接，仅保留纯文字。
    Unlink,
    /// 关闭浮层不做修改。
    Cancel,
}

/// 纯净模式下点击行内链接或按 `⌘K` 弹出的紧凑编辑卡。
pub(crate) struct LinkPopover {
    /// 所属文档标识。
    pub document: DocumentId,
    /// 打开时的文档版本号；变化后自动失效。
    pub revision: u64,
    /// 原文待替换字节范围；新建链接时为当前选区或光标字节范围。
    pub span_bytes: Range<usize>,
    /// 是否正在编辑已存在的 Markdown 链接（决定是否显示「打开 / 移除链接」按钮）。
    pub is_existing: bool,
    /// 可见显示文字输入槽。
    pub label: TextField,
    /// 链接地址输入槽。
    pub url: TextField,
    /// 当前获得键盘焦点的输入槽。
    pub active: LinkPopoverField,
    /// 上一帧绘制的浮层卡片矩形。
    pub card: Rect,
    /// 上一帧绘制的「文字」输入框矩形。
    pub label_rect: Rect,
    /// 上一帧绘制的「地址」输入框矩形。
    pub url_rect: Rect,
    /// 上一帧绘制的操作按钮列表。
    pub buttons: Vec<(Rect, LinkPopoverAction)>,
}

/// 公式编辑浮层底部操作按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MathPopoverAction {
    /// 将修改后的 TeX 写回原文。
    Apply,
    /// 关闭浮层不做修改。
    Cancel,
}

/// 纯净模式下点击行内公式后弹出的 LaTeX 编辑浮层（附实时渲染预览）。
pub(crate) struct MathPopover {
    /// 所属文档标识。
    pub document: DocumentId,
    /// 打开时的文档版本号；变化后自动失效。
    pub revision: u64,
    /// 原文完整 `$…$` / `$$…$$` 的字节范围。
    pub span_bytes: Range<usize>,
    /// 是否为显示公式 `$$…$$`。
    pub display: bool,
    /// LaTeX 源码输入槽。
    pub tex: TextField,
    /// 上一帧绘制的浮层卡片矩形。
    pub card: Rect,
    /// 上一帧绘制的输入框矩形。
    pub field_rect: Rect,
    /// 上一帧绘制的操作按钮列表。
    pub buttons: Vec<(Rect, MathPopoverAction)>,
}

impl App {
    /// 命令面板 / 菜单切换「隐藏 Markdown 语法标记」。
    pub(in crate::app) fn toggle_markdown_hide_syntax(&mut self) {
        let next = !self.markdown_hide_syntax();
        self.config.markdown_hide_syntax = Some(next);
        self.on_markdown_hide_syntax_changed();
        self.notify(
            NoticeKind::Info,
            if next {
                t!("preview-syntax-hidden-on")
            } else {
                t!("preview-syntax-hidden-off")
            },
        );
        self.save_config();
        self.request_redraw();
    }

    /// 隐藏语法开关变化后清理瞬态、作废排版缓存，并在启用时把光标落定到可见位置。
    pub(in crate::app) fn on_markdown_hide_syntax_changed(&mut self) {
        if self.markdown_hide_syntax() {
            self.close_source_drawer();
        }
        self.preview.markdown.seamless.clear();
        self.preview.markdown.link_hover = None;
        self.preview.markdown.link_popover = None;
        self.preview.markdown.math_popover = None;
        self.preview.markdown.toolbar = None;
        self.preview.markdown.toolbar_left = None;
        self.preview.markdown.session.layout = None;
        if self.markdown_hide_syntax()
            && self.markdown_live()
            && let Some(head) = self.editor.active().map(|d| d.selection.head)
        {
            self.seamless_settle_caret(head);
        }
        self.request_redraw();
    }

    /// 当前是否打开了纯净模式的链接或公式浮层。
    pub(crate) fn has_seamless_popover(&self) -> bool {
        self.preview.markdown.link_popover.is_some() || self.preview.markdown.math_popover.is_some()
    }

    /// 关闭纯净模式的链接与公式浮层。
    pub(in crate::app) fn close_seamless_popovers(&mut self) {
        let had = self.has_seamless_popover() || self.preview.markdown.link_hover.is_some();
        if had {
            self.preview.markdown.link_hover = None;
            self.preview.markdown.link_popover = None;
            self.preview.markdown.math_popover = None;
            self.request_redraw();
        }
    }

    /// 鼠标移动时更新纯净模式的悬停链接操作条（Notion / `quiet-md` 第一层）。
    pub(in crate::app) fn update_seamless_link_hover(&mut self, x: f32, y: f32) {
        let disallowed = !self.markdown_live()
            || !self.markdown_hide_syntax()
            || self.has_seamless_popover()
            || self.dragging()
            || self.settings.open
            || self.overlays.form_dialog.is_some()
            || self.popup().is_some();
        if disallowed {
            if self.preview.markdown.link_hover.take().is_some() {
                self.request_redraw();
            }
            return;
        }

        let active_doc = self.editor.active().map(|d| (d.id, d.revision));
        if let Some(hover) = self.preview.markdown.link_hover.as_ref()
            && Some((hover.document, hover.revision)) == active_doc
            && hover.bridge_contains(x, y)
        {
            if hover.card.contains(x, y) {
                self.request_redraw();
            }
            return;
        }

        let Some((doc_id, doc_rev)) = active_doc else {
            if self.preview.markdown.link_hover.take().is_some() {
                self.request_redraw();
            }
            return;
        };

        let link_idx = self
            .markdown_link_at(x, y)
            .filter(|&i| !self.markdown_link_is_control(i));
        let Some(idx) = link_idx else {
            if self.preview.markdown.link_hover.take().is_some() {
                self.request_redraw();
            }
            return;
        };
        let Some((anchor, raw_url)) = self.hits.markdown_links.get(idx).cloned() else {
            return;
        };
        if raw_url.is_empty() || raw_url.starts_with("#fn") || raw_url.starts_with('\u{1}') {
            if self.preview.markdown.link_hover.take().is_some() {
                self.request_redraw();
            }
            return;
        }

        self.parse_markdown_inline();
        let probe_x = anchor.x + anchor.w * 0.5;
        let probe_y = anchor.y + anchor.h * 0.5;
        let source_byte = self
            .preview
            .markdown
            .source_at(probe_x, probe_y)
            .or_else(|| self.preview.markdown.source_at(x, y));
        let opts = self.markdown_parse_options();
        let mut span_bytes = None;
        let mut label = String::new();
        let mut url = raw_url;
        let mut editable = false;

        if let Some(byte) = source_byte
            && let Some(leaf) = self.live_leaf_at(byte).filter(|l| l.prose)
            && let Some(rope) = self.editor.active().and_then(|d| d.text().rope())
        {
            let end = leaf.leaf.end.min(rope.len_bytes());
            let start = leaf.leaf.start.min(end);
            if byte >= start && byte <= end {
                let leaf_text = rope.byte_slice(start..end).to_string();
                let analysis = analyze_leaf(&leaf_text, opts);
                if let Some(link) = analysis.link_at(byte - start) {
                    span_bytes = Some((start + link.full.start)..(start + link.full.end));
                    label = link.label.clone();
                    if !link.target.is_empty() {
                        url = link.target.clone();
                    }
                    editable = link.editable;
                }
            }
        }

        self.preview.markdown.link_hover = Some(LinkHoverCard {
            document: doc_id,
            revision: doc_rev,
            anchor,
            span_bytes,
            label,
            url,
            editable,
            card: Rect::default(),
            buttons: Vec::new(),
        });
        self.request_redraw();
    }

    /// 返回当前打开的纯净浮层内获得焦点的单行输入框，供通用输入框命令与输入法使用。
    pub(in crate::app) fn seamless_popover_field_mut(&mut self) -> Option<&mut TextField> {
        if let Some(pop) = &mut self.preview.markdown.link_popover {
            return Some(match pop.active {
                LinkPopoverField::Label => &mut pop.label,
                LinkPopoverField::Url => &mut pop.url,
            });
        }
        self.preview
            .markdown
            .math_popover
            .as_mut()
            .map(|pop| &mut pop.tex)
    }

    /// 鼠标在 `(x, y)` 处是否悬停于纯净浮层或链接操作条之上；若是则返回对应的系统指针样式。
    pub(in crate::app) fn seamless_popover_cursor_at(&self, x: f32, y: f32) -> Option<CursorIcon> {
        if let Some(pop) = &self.preview.markdown.link_popover
            && pop.card.contains(x, y)
        {
            if pop.label_rect.contains(x, y) || pop.url_rect.contains(x, y) {
                return Some(CursorIcon::Text);
            }
            if pop.buttons.iter().any(|(r, _)| r.contains(x, y)) {
                return Some(CursorIcon::Pointer);
            }
            return Some(CursorIcon::Default);
        }
        if let Some(pop) = &self.preview.markdown.math_popover
            && pop.card.contains(x, y)
        {
            if pop.field_rect.contains(x, y) {
                return Some(CursorIcon::Text);
            }
            if pop.buttons.iter().any(|(r, _)| r.contains(x, y)) {
                return Some(CursorIcon::Pointer);
            }
            return Some(CursorIcon::Default);
        }
        if let Some(hover) = &self.preview.markdown.link_hover
            && hover.card.contains(x, y)
        {
            if hover.buttons.iter().any(|(r, _)| r.contains(x, y)) {
                return Some(CursorIcon::Pointer);
            }
            return Some(CursorIcon::Default);
        }
        None
    }

    /// 纯净模式下拦截字符/中文输入：应用待输入行内格式或执行跨边界选区配平替换。
    pub(in crate::app) fn seamless_insert(&mut self, text: &str) -> bool {
        if !self.markdown_live() || !self.markdown_hide_syntax() || text.is_empty() {
            return false;
        }
        let Some((doc_id, doc_rev, selection)) = self
            .editor
            .active()
            .filter(|d| d.extra_selections().is_empty())
            .map(|d| (d.id, d.revision, d.selection))
        else {
            return false;
        };
        self.close_seamless_popovers();
        self.parse_markdown_inline();
        let leaf = self.live_leaf();
        let opts = self.markdown_parse_options();
        let pending = self
            .preview
            .markdown
            .seamless
            .active_pending(doc_id, doc_rev, selection.head)
            .to_vec();
        let plan = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            plan_insert(rope, leaf.as_ref(), selection, text, &pending, opts)
        };
        let Some(plan) = plan else {
            self.preview.markdown.seamless.clear();
            return false;
        };
        self.preview.markdown.seamless.clear();
        self.apply_edit_plan(plan, false);
        self.parse_markdown_inline();
        self.finish_live_edit_reset_line();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 纯净模式下的退格处理：行首块前缀降级、跨过闭合定界符删末字并自动消除空包裹，以及跨边界选区删除。
    pub(in crate::app) fn seamless_backspace(&mut self) -> bool {
        if !self.markdown_live() || !self.markdown_hide_syntax() {
            return false;
        }
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        self.close_seamless_popovers();
        self.preview.markdown.seamless.clear();
        self.parse_markdown_inline();
        let body_start = self.property_body_start().unwrap_or(0);
        let leaf = self.live_leaf();
        let opts = self.markdown_parse_options();
        let plan = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            let parsed = self
                .preview
                .markdown
                .doc
                .filter(|&id| id == doc.id)
                .and(self.preview.markdown.session.parsed.as_deref());
            plan_backspace(rope, parsed, leaf.as_ref(), doc.selection, body_start, opts)
        };
        let Some(plan) = plan else {
            return false;
        };
        self.apply_edit_plan(plan, false);
        self.parse_markdown_inline();
        self.finish_live_edit_reset_line();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 纯净模式下的向前删除处理：跨过前置语法标记并消除被掏空的包裹或原子公式/单字链接。
    pub(in crate::app) fn seamless_delete(&mut self) -> bool {
        if !self.markdown_live() || !self.markdown_hide_syntax() {
            return false;
        }
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        self.close_seamless_popovers();
        self.preview.markdown.seamless.clear();
        self.parse_markdown_inline();
        let leaf = self.live_leaf();
        let opts = self.markdown_parse_options();
        let plan = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            let parsed = self
                .preview
                .markdown
                .doc
                .filter(|&id| id == doc.id)
                .and(self.preview.markdown.session.parsed.as_deref());
            plan_delete(rope, parsed, leaf.as_ref(), doc.selection, opts)
        };
        let Some(plan) = plan else {
            return false;
        };
        self.apply_edit_plan(plan, false);
        self.parse_markdown_inline();
        self.finish_live_edit_reset_line();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 纯净模式下 `←` / `→` 按视觉可见位置步进，自动略过隐藏的前缀、行内定界符、链接壳与公式源码。
    pub(in crate::app) fn seamless_horizontal(&mut self, right: bool) -> bool {
        if !self.markdown_live() || !self.markdown_hide_syntax() {
            return false;
        }
        self.close_seamless_popovers();
        self.parse_markdown_inline();
        let extend = self.pointer.modifiers.shift_key();
        let body_start = self.property_body_start().unwrap_or(0);
        let leaf = self.live_leaf();
        let opts = self.markdown_parse_options();
        let target = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            if !doc.extra_selections().is_empty() {
                return false;
            }
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            let preview = &self.preview.markdown;
            let fresh = preview.doc == Some(doc.id) && preview.checked == Some(doc.revision);
            plan_horizontal_move(
                rope,
                preview.session.parsed.as_deref(),
                preview.session.layout.as_ref(),
                fresh,
                leaf.as_ref(),
                doc.selection,
                right,
                extend,
                body_start,
                opts,
            )
        };
        let Some(next) = target else {
            return false;
        };
        if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.collapse_selections();
            doc.selection = next;
            self.preview
                .markdown
                .seamless
                .prune(doc.id, doc.revision, next);
        }
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 光标由通用移动命令改变位置后，在纯净模式下把光标从隐藏语法区间移到最近的可见位置。
    pub(in crate::app) fn seamless_settle_caret(&mut self, before: usize) -> bool {
        if !self.markdown_live() || !self.markdown_hide_syntax() {
            return false;
        }
        self.parse_markdown_inline();
        let body_start = self.property_body_start().unwrap_or(0);
        let leaf = self.live_leaf();
        let opts = self.markdown_parse_options();
        let (doc_id, doc_rev, current_sel, settled) = {
            let Some(doc) = self.editor.active() else {
                return true;
            };
            if !doc.extra_selections().is_empty() {
                return true;
            }
            let Some(rope) = doc.text().rope() else {
                return true;
            };
            let preview = &self.preview.markdown;
            let fresh = preview.doc == Some(doc.id) && preview.checked == Some(doc.revision);
            let settled = plan_settle_caret(
                rope,
                preview.session.parsed.as_deref(),
                preview.session.layout.as_ref(),
                fresh,
                leaf.as_ref(),
                before,
                doc.selection,
                body_start,
                opts,
            );
            (doc.id, doc.revision, doc.selection, settled)
        };
        if let Some(next) = settled {
            if let Some(doc) = self.editor.active_mut() {
                doc.selection = next;
            }
            self.preview.markdown.seamless.prune(doc_id, doc_rev, next);
            self.request_redraw();
        } else {
            self.preview
                .markdown
                .seamless
                .prune(doc_id, doc_rev, current_sel);
        }
        true
    }

    /// 纯净模式下响应行内格式快捷键（`⌘B` / `⌘I` / `` ` `` / `~~` / `==`）：
    /// 非空选区回退标准包裹；空选区且位于闭合定界符前时跳出格式外；否则切换待输入格式态。
    pub(in crate::app) fn seamless_format(&mut self, mark: &str) -> bool {
        if !self.markdown_live() || !self.markdown_hide_syntax() {
            return false;
        }
        let static_mark: &'static str = match mark {
            "**" => "**",
            "*" => "*",
            "`" => "`",
            "~~" => "~~",
            "==" => "==",
            _ => return false,
        };
        let leaf = self.live_leaf();
        let opts = self.markdown_parse_options();
        let (doc_id, doc_rev, selection) = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            if !doc.extra_selections().is_empty() {
                return false;
            }
            (doc.id, doc.revision, doc.selection)
        };
        let outcome = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            plan_format_toggle(
                rope,
                leaf.as_ref(),
                selection,
                static_mark,
                &mut self.preview.markdown.seamless,
                doc_id,
                doc_rev,
                opts,
            )
        };
        match outcome {
            FormatToggleOutcome::UseStandardFormat => false,
            FormatToggleOutcome::MoveCaret(pos) => {
                let next = Selection::point(pos);
                if let Some(doc) = self.editor.active_mut() {
                    doc.goal_cell = None;
                    doc.collapse_selections();
                    doc.selection = next;
                }
                self.preview.markdown.seamless.prune(doc_id, doc_rev, next);
                self.finish_live_edit();
                self.reset_blink();
                self.request_redraw();
                true
            }
            FormatToggleOutcome::UpdatedPending => {
                self.reset_blink();
                self.request_redraw();
                true
            }
        }
    }

    /// 纯净模式下按下 `⌘K` 插入或编辑链接时打开紧凑编辑浮层。
    pub(in crate::app) fn open_link_popover_for_selection(&mut self) -> bool {
        if !self.markdown_live() || !self.markdown_hide_syntax() {
            return false;
        }
        self.parse_markdown_inline();
        let leaf = self.live_leaf();
        let opts = self.markdown_parse_options();
        let clipboard = self.clipboard_text();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let chars = rope.len_chars();
        let sel = Selection::new(
            doc.selection.anchor.min(chars),
            doc.selection.head.min(chars),
        );
        let from_byte = rope.char_to_byte(sel.from());
        let to_byte = rope.char_to_byte(sel.to());

        if let Some(leaf) = leaf.as_ref().filter(|l| l.prose) {
            let end = leaf.leaf.end.min(rope.len_bytes());
            let start = leaf.leaf.start.min(end);
            if from_byte >= start && to_byte <= end {
                let leaf_text = rope.byte_slice(start..end).to_string();
                let analysis = analyze_leaf(&leaf_text, opts);
                if let Some(link) = analysis.link_at(from_byte - start) {
                    let mut label = TextField::with_text(&link.label, false);
                    let mut url = TextField::with_text(&link.target, false);
                    url.select_all();
                    if link.label.is_empty() {
                        label.select_all();
                    }
                    self.preview.markdown.link_hover = None;
                    self.preview.markdown.math_popover = None;
                    self.preview.markdown.link_popover = Some(LinkPopover {
                        document: doc.id,
                        revision: doc.revision,
                        span_bytes: (start + link.full.start)..(start + link.full.end),
                        is_existing: link.editable,
                        label,
                        url,
                        active: LinkPopoverField::Url,
                        card: Rect::default(),
                        label_rect: Rect::default(),
                        url_rect: Rect::default(),
                        buttons: Vec::new(),
                    });
                    self.request_redraw();
                    return true;
                }
            }
        }

        let selected = rope.slice(sel.from()..sel.to()).to_string();
        if selected.contains('\n') {
            return false;
        }
        let url_initial = clipboard
            .as_deref()
            .map(str::trim)
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .unwrap_or("");
        let label = TextField::with_text(&selected, false);
        let mut url = TextField::with_text(url_initial, false);
        if !url_initial.is_empty() {
            url.select_all();
        }
        let active = if selected.is_empty() {
            LinkPopoverField::Label
        } else {
            LinkPopoverField::Url
        };
        self.preview.markdown.link_hover = None;
        self.preview.markdown.math_popover = None;
        self.preview.markdown.link_popover = Some(LinkPopover {
            document: doc.id,
            revision: doc.revision,
            span_bytes: from_byte..to_byte,
            is_existing: false,
            label,
            url,
            active,
            card: Rect::default(),
            label_rect: Rect::default(),
            url_rect: Rect::default(),
            buttons: Vec::new(),
        });
        self.request_redraw();
        true
    }

    /// 单击正文后：
    /// - 链接遵循 Notion / `quiet-md` 习惯，普通单击只放置光标改字（悬停条负责操作/进入编辑），不主动弹出表单；
    /// - 行内公式 `$…$` 单击后立即打开 `MathPopover`。
    pub(in crate::app) fn open_seamless_popover_after_click(&mut self) {
        if !self.markdown_live() || !self.markdown_hide_syntax() {
            return;
        }
        self.parse_markdown_inline();
        let leaf = self.live_leaf();
        let opts = self.markdown_parse_options();
        let Some(doc) = self.editor.active() else {
            self.close_seamless_popovers();
            return;
        };
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            self.close_seamless_popovers();
            return;
        }
        let Some(rope) = doc.text().rope() else {
            self.close_seamless_popovers();
            return;
        };
        let Some(leaf) = leaf.filter(|l| l.prose) else {
            self.close_seamless_popovers();
            return;
        };
        let end = leaf.leaf.end.min(rope.len_bytes());
        let start = leaf.leaf.start.min(end);
        let head = doc.selection.head.min(rope.len_chars());
        let byte = rope.char_to_byte(head);
        if byte < start || byte > end {
            self.close_seamless_popovers();
            return;
        }
        let leaf_text = rope.byte_slice(start..end).to_string();
        let analysis = analyze_leaf(&leaf_text, opts);
        let rel = byte - start;

        if let Some(math) = analysis.math_at(rel) {
            let mut tex = TextField::with_text(&math.tex_text, false);
            tex.select_all();
            self.preview.markdown.link_hover = None;
            self.preview.markdown.link_popover = None;
            self.preview.markdown.math_popover = Some(MathPopover {
                document: doc.id,
                revision: doc.revision,
                span_bytes: (start + math.full.start)..(start + math.full.end),
                display: math.display,
                tex,
                card: Rect::default(),
                field_rect: Rect::default(),
                buttons: Vec::new(),
            });
            self.request_redraw();
            return;
        }

        self.close_seamless_popovers();
    }

    /// 应用链接编辑浮层中的文字和 URL 改动到 Markdown 源码。
    pub(in crate::app) fn apply_link_popover(&mut self) {
        let Some(pop) = self.preview.markdown.link_popover.take() else {
            return;
        };
        let label = pop.label.text().to_owned();
        let url = pop.url.text().to_owned();
        if !pop.is_existing && url.trim().is_empty() {
            self.request_redraw();
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.id != pop.document || doc.revision != pop.revision {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let plan = plan_link_edit(rope, pop.span_bytes, &label, &url);
        self.preview.markdown.seamless.clear();
        self.apply_edit_plan(plan, false);
        self.parse_markdown_inline();
        self.finish_live_edit_reset_line();
        self.reset_blink();
        self.request_redraw();
    }

    /// 取消链接编辑浮层中的链接外壳，只保留可见文字。
    pub(in crate::app) fn unlink_link_popover(&mut self) {
        let Some(pop) = self.preview.markdown.link_popover.take() else {
            return;
        };
        let label = pop.label.text().to_owned();
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.id != pop.document || doc.revision != pop.revision {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let plan = plan_link_unlink(rope, pop.span_bytes, &label);
        self.preview.markdown.seamless.clear();
        self.apply_edit_plan(plan, false);
        self.parse_markdown_inline();
        self.finish_live_edit_reset_line();
        self.reset_blink();
        self.request_redraw();
    }

    /// 应用公式编辑浮层中的 LaTeX 源码修改。
    pub(in crate::app) fn apply_math_popover(&mut self) {
        let Some(pop) = self.preview.markdown.math_popover.take() else {
            return;
        };
        let tex = pop.tex.text().to_owned();
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.id != pop.document || doc.revision != pop.revision {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let plan = plan_math_edit(rope, pop.span_bytes, &tex, pop.display);
        self.preview.markdown.seamless.clear();
        self.apply_edit_plan(plan, false);
        self.parse_markdown_inline();
        self.finish_live_edit_reset_line();
        self.reset_blink();
        self.request_redraw();
    }

    /// 浮层打开时优先接管键盘输入；返回 `true` 表示事件已消化。
    pub(in crate::app) fn seamless_popover_key(
        &mut self,
        event: &KeyPress,
        base: &str,
        cmd: bool,
    ) -> bool {
        if self.focus != Focus::Editor || !self.has_seamless_popover() {
            return false;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.close_seamless_popovers();
                return true;
            }
            Key::Named(NamedKey::Enter) => {
                if self.preview.markdown.link_popover.is_some() {
                    self.apply_link_popover();
                } else if self.preview.markdown.math_popover.is_some() {
                    self.apply_math_popover();
                }
                return true;
            }
            Key::Named(NamedKey::Tab) => {
                if let Some(pop) = &mut self.preview.markdown.link_popover {
                    pop.active = match pop.active {
                        LinkPopoverField::Label => {
                            pop.url.select_all();
                            LinkPopoverField::Url
                        }
                        LinkPopoverField::Url => {
                            pop.label.select_all();
                            LinkPopoverField::Label
                        }
                    };
                    self.request_redraw();
                }
                return true;
            }
            _ => {}
        }
        if cmd && base == "v" {
            if let Some(content) = self.clipboard_text() {
                self.edit_field(|field| field.insert(&content));
            }
            return true;
        }
        self.on_key_field(event, base, cmd);
        true
    }

    /// 浮层或链接悬停条打开时处理鼠标左键按下：卡片内处理输入框聚焦与按钮点击，卡片外自动关闭并放行下层点击。
    pub(in crate::app) fn seamless_popover_mouse_down(&mut self, x: f32, y: f32) -> bool {
        if let Some(mut pop) = self.preview.markdown.link_popover.take() {
            if pop.card.contains(x, y) {
                if let Some(&(_, action)) = pop.buttons.iter().find(|(r, _)| r.contains(x, y)) {
                    match action {
                        LinkPopoverAction::Apply => {
                            self.preview.markdown.link_popover = Some(pop);
                            self.apply_link_popover();
                        }
                        LinkPopoverAction::Unlink => {
                            self.preview.markdown.link_popover = Some(pop);
                            self.unlink_link_popover();
                        }
                        LinkPopoverAction::Cancel => {
                            self.request_redraw();
                        }
                    }
                    return true;
                }
                if pop.label_rect.contains(x, y) {
                    pop.active = LinkPopoverField::Label;
                    let pos = pop.label.view.position_at(x);
                    pop.label.set_caret(pos, false);
                } else if pop.url_rect.contains(x, y) {
                    pop.active = LinkPopoverField::Url;
                    let pos = pop.url.view.position_at(x);
                    pop.url.set_caret(pos, false);
                }
                self.preview.markdown.link_popover = Some(pop);
                self.request_redraw();
                return true;
            }
            self.request_redraw();
            return false;
        }

        if let Some(mut pop) = self.preview.markdown.math_popover.take() {
            if pop.card.contains(x, y) {
                if let Some(&(_, action)) = pop.buttons.iter().find(|(r, _)| r.contains(x, y)) {
                    match action {
                        MathPopoverAction::Apply => {
                            self.preview.markdown.math_popover = Some(pop);
                            self.apply_math_popover();
                        }
                        MathPopoverAction::Cancel => {
                            self.request_redraw();
                        }
                    }
                    return true;
                }
                if pop.field_rect.contains(x, y) {
                    let pos = pop.tex.view.position_at(x);
                    pop.tex.set_caret(pos, false);
                }
                self.preview.markdown.math_popover = Some(pop);
                self.request_redraw();
                return true;
            }
            self.request_redraw();
            return false;
        }

        if let Some(hover) = self.preview.markdown.link_hover.take() {
            if hover.card.contains(x, y) {
                if let Some(&(_, action)) = hover.buttons.iter().find(|(r, _)| r.contains(x, y)) {
                    match action {
                        LinkHoverAction::Open => {
                            self.open_markdown_link_target(&hover.url);
                        }
                        LinkHoverAction::Copy => {
                            self.set_clipboard(hover.url, false);
                            self.notify(NoticeKind::Done, t!("popover-link-copied"));
                        }
                        LinkHoverAction::Edit => {
                            if let Some(span_bytes) = hover.span_bytes
                                && hover.editable
                            {
                                let mut url = TextField::with_text(&hover.url, false);
                                url.select_all();
                                let label = TextField::with_text(&hover.label, false);
                                self.preview.markdown.link_popover = Some(LinkPopover {
                                    document: hover.document,
                                    revision: hover.revision,
                                    span_bytes,
                                    is_existing: true,
                                    label,
                                    url,
                                    active: LinkPopoverField::Url,
                                    card: Rect::default(),
                                    label_rect: Rect::default(),
                                    url_rect: Rect::default(),
                                    buttons: Vec::new(),
                                });
                            }
                        }
                        LinkHoverAction::Unlink => {
                            if let Some(span_bytes) = hover.span_bytes
                                && hover.editable
                                && let Some(doc) = self.editor.active()
                                && doc.id == hover.document
                                && doc.revision == hover.revision
                                && let Some(rope) = doc.text().rope()
                            {
                                let plan = plan_link_unlink(rope, span_bytes, &hover.label);
                                self.preview.markdown.seamless.clear();
                                self.apply_edit_plan(plan, false);
                                self.parse_markdown_inline();
                                self.finish_live_edit_reset_line();
                                self.reset_blink();
                            }
                        }
                    }
                    self.request_redraw();
                    return true;
                }
                self.preview.markdown.link_hover = Some(hover);
                return true;
            }
            self.request_redraw();
        }

        false
    }
}
