//! 只读与分栏 Markdown 预览的键鼠交互、选区、跳转及文档内查找。

use super::*;
use crate::app::MarkdownDrag;

impl App {
    /// 在编辑器中打开预览里链接指向的本地文件。
    ///
    /// 目标同为 Markdown 时直接显示可编辑的排版视图；`其他.md#标题` 在排版完成后滚到该标题。
    pub(in crate::app) fn open_markdown_file(&mut self, path: &Path, url: &str) {
        self.open_markdown_file_at(path, url, None);
    }

    pub(super) fn open_markdown_file_at(
        &mut self,
        path: &Path,
        url: &str,
        place: Option<(usize, usize)>,
    ) {
        let source = self.editor.active().map(|doc| doc.id);
        let mode = self
            .editor
            .active()
            .map(plinth_editor::Document::preview_mode);
        let anchor = url
            .split_once('#')
            .map(|(_, anchor)| anchor.to_owned())
            .filter(|a| !a.is_empty());
        self.open_path_then(path, move |app| {
            let Some(doc) = app.editor.active() else {
                return;
            };
            let id = doc.id;
            if let Some(source) =
                source.filter(|source| *source != id && app.editor.index_of(*source).is_some())
            {
                app.preview.markdown.link_sources.insert(id, source);
            }
            if let Some((line, col)) = place {
                app.set_preview_mode(PreviewMode::Source);
                app.go_to(line, col, 0);
                return;
            }
            match doc.preview_kind() {
                Some(PreviewKind::Markdown) => {
                    let preferred = app.preferred_markdown_mode();
                    if doc.preview_mode() != preferred {
                        app.set_preview_mode(preferred);
                    }
                }
                Some(
                    PreviewKind::Svg
                    | PreviewKind::Table
                    | PreviewKind::Json
                    | PreviewKind::Mermaid,
                ) if doc.preview_mode() == PreviewMode::Source => {
                    if let Some(mode) = mode {
                        app.set_preview_mode(mode);
                    }
                }
                _ => {}
            }
            if let Some(anchor) = anchor {
                app.preview.markdown.pending_anchor = Some((id, anchor));
            }
        });
    }

    /// 键盘焦点在预览上时（只看预览，或分栏时点击了右侧）按键滚动预览，返回是否处理了该键。
    ///
    /// ↑↓ 滚动一小段，`PageUp` / `PageDown`、空格（加 ⇧ 向上）滚动一屏，Home / End、
    /// ⌘↑ / ⌘↓ 滚动到开头、末尾；Esc 清除选区。分栏时在预览上输入、回车、删除：焦点回到
    /// 左侧的文字，按普通编辑处理。可编辑的预览中按键作用于文档，见 [`App::live_key`]。
    pub(in crate::app) fn markdown_key(&mut self, key: &Key, cmd: bool) -> bool {
        // 分栏没有常驻模式切换器。先让查找框、选区等原有交互处理 Esc。
        if *key == Key::Named(NamedKey::Escape)
            && !cmd
            && !self.bars.find.open
            && self.preview.markdown.selection.is_none()
            && self.editor.active().is_some_and(|doc| {
                doc.preview_kind() == Some(PreviewKind::Markdown)
                    && doc.preview_mode() == PreviewMode::Split
                    && doc.selection.is_empty()
                    && doc.extra_selections().is_empty()
            })
        {
            self.switch_editor_mode(PreviewMode::Preview);
            return true;
        }
        let Some(area) = self.markdown_shown_area() else {
            return false;
        };
        if self.markdown_live() {
            return self.live_key(key, cmd, area);
        }
        if !self.markdown_focused() {
            return false;
        }
        if *key == Key::Named(NamedKey::Escape) {
            if self.preview.markdown.selection.take().is_some() {
                self.request_redraw();
                return true;
            }
            return false;
        }
        let split = area == self.layout.split;
        let typing = matches!(
            key,
            Key::Character(c) if c != " "
        ) || matches!(
            key,
            Key::Named(NamedKey::Enter | NamedKey::Backspace | NamedKey::Delete | NamedKey::Tab)
        );
        if split && typing {
            self.preview.markdown.focused = false;
            self.preview.markdown.selection = None;
            return false;
        }
        let step = self.fonts.line_height * 2.0;
        let page = (area.h * 0.9).max(step);
        let back = self.pointer.modifiers.shift_key();
        let y = self.preview.markdown.scroll();
        // 方向键逐段滚动，直接到达；翻页和到两端的跳转平滑滚动。
        let small = matches!(key, Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)) && !cmd;
        let to = match key {
            Key::Named(NamedKey::ArrowUp) if cmd => 0.0,
            Key::Named(NamedKey::ArrowDown) if cmd => f32::MAX,
            Key::Named(NamedKey::ArrowUp) => y - step,
            Key::Named(NamedKey::ArrowDown) => y + step,
            Key::Named(NamedKey::PageUp) => y - page,
            Key::Named(NamedKey::PageDown) => y + page,
            Key::Named(NamedKey::Space) if back => y - page,
            Key::Named(NamedKey::Space) => y + page,
            Key::Character(c) if c == " " && back => y - page,
            Key::Character(c) if c == " " => y + page,
            Key::Named(NamedKey::Home) => 0.0,
            Key::Named(NamedKey::End) => f32::MAX,
            _ => return false,
        };
        if small {
            self.scroll_markdown_to(to);
        } else {
            self.glide_pane_to(ScrollTarget::Markdown, to);
        }
        true
    }

    /// 键盘与查找当前是否作用于预览排版后的文字（选中、复制、查找）。
    ///
    /// 分栏时取决于最近一次点击是否在预览上。只看预览时预览可以直接编辑，键盘作用于文档
    /// （见 [`App::markdown_live`]）；只读文档仍然作用于预览。
    pub(crate) fn markdown_focused(&self) -> bool {
        self.markdown_shown_area().is_some_and(|a| {
            if a == self.layout.editor {
                !self.markdown_live()
            } else {
                self.preview.markdown.focused
            }
        })
    }

    /// 处理预览上的鼠标按下：获取焦点并从该处开始选择文字；双击选中一个词，按住 ⇧ 时扩展选区。
    ///
    /// 可编辑的预览中改为放置文档的光标，见 [`App::click_live`]。
    pub(in crate::app) fn click_markdown(
        &mut self,
        x: f32,
        y: f32,
        native_click_count: Option<u8>,
    ) {
        self.clear_markdown_trigger();
        self.focus = crate::app::Focus::Editor;
        // 内容一栏两侧的空白：分栏时将键盘焦点交给预览，但不放置光标、不开始选择，保留已有选区。
        if !self.preview.markdown.in_content_at(x, y) {
            if self.markdown_live() {
                self.click_live_margin(x, y);
            } else {
                self.preview.markdown.focused = true;
                self.request_redraw();
            }
            return;
        }
        if self.markdown_live() {
            self.click_live(x, y, native_click_count);
            return;
        }
        self.preview.markdown.focused = true;
        self.request_redraw();
        let Some(at) = self.preview.markdown.offset_at(x, y) else {
            self.preview.markdown.selection = None;
            return;
        };
        let count = self.click_count(x, y);
        let shift = self.pointer.modifiers.shift_key();
        self.preview.markdown.selection = match self.preview.markdown.selection {
            _ if count >= 2 => self.markdown_word(at),
            Some((anchor, _)) if shift => Some((anchor, at)),
            _ => Some((at, at)),
        };
        self.pointer.drag = crate::app::Drag::Markdown(MarkdownDrag::Text);
        // 分栏时左侧的光标移到点中的字上：随后输入的文字（输入时焦点回到左侧）插入在此处。只看
        // 预览时光标不可见，不移动。
        if count == 1
            && !shift
            && self
                .markdown_shown_area()
                .is_some_and(|a| a == self.layout.split)
            && let Some(source) = self.current_source_at(x, y)
        {
            self.place_caret_at_source(source);
            // 预览不随左侧滚动：点中的字保持在鼠标下方。
            if let (Some(laid), Some(doc)) = (
                self.preview.markdown.session.layout.as_ref(),
                self.editor.active(),
            ) {
                self.preview.markdown.synced = Some((doc.id, doc.scroll_line, laid.height()));
            }
        }
    }

    /// 文字光标在原文中的位置（字节偏移）；解析结果不是当前版本时为 `None`。
    pub(crate) fn markdown_caret_source(&self) -> Option<usize> {
        let doc = self.editor.active()?;
        if !self.preview.markdown.is_checked(doc) {
            return None;
        }
        let rope = doc.text().rope()?;
        Some(rope.char_to_byte(doc.selection.head.min(rope.len_chars())))
    }

    /// 返回预览上 `(x, y)` 处的字在原文中的位置（字节偏移）；解析结果不是当前版本时为 `None`
    /// （刚输入的文字尚未解析，位置可能已错开）。
    fn current_source_at(&self, x: f32, y: f32) -> Option<usize> {
        let doc = self.editor.active()?;
        // docx 的预览由转换得到，位置不对应文档中的文字。
        if doc.unsupported.is_some() || !self.preview.markdown.is_checked(doc) {
            return None;
        }
        self.preview.markdown.source_at(x, y)
    }

    /// 将文字光标放到原文第 `source` 个字节处；光标所在行不可见时滚动到距顶部三分之一处。
    fn place_caret_at_source(&mut self, source: usize) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let pos = rope.byte_to_char(source.min(rope.len_bytes()));
        doc.goal_cell = None;
        doc.record_cursors();
        doc.collapse_selections();
        doc.selection = plinth_core::Selection::point(pos);
        let line = doc.text().pos_to_line_col(pos).0;
        self.scroll_to_line(line, 1.0 / 3.0, true);
        self.request_redraw();
    }

    /// 处理预览上不在链接上的右键点击，返回是否点在预览上。
    ///
    /// 预览获得焦点，点击位置在选区外时取消选区。可编辑的预览中改为将文档的光标移到该处
    /// （点在文档的选区内时不移动）。
    pub(in crate::app) fn markdown_context_target(&mut self, x: f32, y: f32) -> bool {
        let md = &mut self.preview.markdown;
        md.menu_link = None;
        md.menu_picture = None;
        md.menu_image = None;
        md.menu_spell = None;
        if !md.area.contains(x, y) {
            return false;
        }
        let live = self.markdown_live();
        let current = self.markdown_hits_current();
        let picture = self
            .hits
            .markdown_pictures
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y));
        let link = self.markdown_link_at(x, y);
        // 链接文字即使没动，目标地址也可能已改。控件和图片同样需要
        // 当前帧。普通文字可以通过旧帧追踪没有被触及的那一个原文点。
        if !current
            && (!live || link.is_some() || picture.is_some() || self.image_at(x, y).is_some())
        {
            return false;
        }
        let source = if live {
            let Some(hit) = self.frame_hit(x, y) else {
                return false;
            };
            hit.source.and_then(|at| self.live_click_source(Some(at)))
        } else {
            self.preview.markdown.source_at(x, y)
        };
        self.preview.markdown.menu_picture = picture.map(|(_, path)| path.clone());
        let link = link.filter(|&index| !self.markdown_link_is_control(index));
        self.preview.markdown.menu_link = link.and_then(|index| {
            let target = self.hits.link_target(index)?.clone();
            let text = source
                .and_then(|source| {
                    let parsed = self.preview.markdown.session.parsed.as_ref()?;
                    parsed
                        .links_with_text()
                        .into_iter()
                        .find(|(range, candidate, _)| {
                            *candidate == target && range.start <= source && source <= range.end
                        })
                        .map(|(_, _, text)| text.to_owned())
                })
                .unwrap_or_default();
            Some((target, text))
        });
        self.focus = crate::app::Focus::Editor;
        if live {
            let before = self.markdown_point();
            self.preview.markdown.menu_image = self.image_at(x, y);
            if let Some(source) = source {
                let spell_hit = self
                    .editor
                    .active()
                    .filter(|doc| current && doc.readonly_reason().is_none() && doc.edits_text())
                    .and_then(|doc| {
                        let dec = self
                            .preview
                            .markdown
                            .session
                            .decorations
                            .in_layer(plinth_richtext::DecorationLayer::SpellCheck)
                            .into_iter()
                            .find(|d| d.range.start.0 <= source && source <= d.range.end.0)?;
                        let rope = doc.text().rope()?;
                        let len = rope.len_bytes();
                        let s0 = dec.range.start.0.min(len);
                        let s1 = dec.range.end.0.min(len).max(s0);
                        let word = rope.get_byte_slice(s0..s1)?;
                        (s0 < s1).then(|| (s0..s1, word.to_string()))
                    });
                if let Some((range, word)) = spell_hit {
                    let suggestions = self.spell_suggestions(&word);
                    self.preview.markdown.menu_spell = Some(super::spell::SpellContextMenu {
                        range,
                        word,
                        suggestions,
                    });
                }
                if let Some(doc) = self.editor.active_mut()
                    && let Some(rope) = doc.text().rope()
                {
                    let pos = rope.byte_to_char(source.min(rope.len_bytes()));
                    if !(doc.selection.from()..=doc.selection.to()).contains(&pos) {
                        doc.collapse_selections();
                        doc.selection = plinth_core::Selection::point(pos);
                        doc.goal_cell = None;
                        self.clear_rule_target();
                    }
                }
            }
            self.finish_markdown_navigation(before);
            self.request_redraw();
            return true;
        }
        self.preview.markdown.focused = true;
        let at = self.preview.markdown.offset_at(x, y);
        let inside = self
            .preview
            .markdown
            .selection
            .zip(at)
            .is_some_and(|((a, b), at)| (a.min(b)..=a.max(b)).contains(&at));
        if !inside {
            self.preview.markdown.selection = None;
        }
        self.request_redraw();
        true
    }

    /// 返回双击处的词：连续的字母数字、连续的中日韩文字，或单个其他字符。
    fn markdown_word(
        &self,
        VisualOffset(at): VisualOffset,
    ) -> Option<(VisualOffset, VisualOffset)> {
        let laid = self.preview.markdown.session.layout.as_ref()?;
        const REACH: usize = 64;
        let from = at.saturating_sub(REACH);
        let text: Vec<char> = laid
            .text(from, (at + REACH).min(laid.chars()))
            .chars()
            .collect();
        let i = at - from;
        let class = |c: char| {
            if c.is_alphanumeric() && (c as u32) < 0x2E80 || c == '_' {
                1
            } else if c.is_alphanumeric() {
                2
            } else {
                0
            }
        };
        let kind = class(*text.get(i)?);
        if kind == 0 {
            return Some((VisualOffset(at), VisualOffset(at + 1)));
        }
        let start = text[..i]
            .iter()
            .rposition(|&c| class(c) != kind)
            .map_or(0, |p| p + 1);
        let end = text[i..]
            .iter()
            .position(|&c| class(c) != kind)
            .map_or(text.len(), |p| i + p);
        Some((VisualOffset(from + start), VisualOffset(from + end)))
    }

    /// 处理拖动选择文字：拖出上下边缘时随之滚动。
    pub(in crate::app) fn drag_markdown(&mut self, x: f32, y: f32) {
        self.scroll_markdown_while_dragging(y);
        let area = self.preview.markdown.area;
        let edge = y.clamp(area.y, (area.bottom() - 1.0).max(area.y));
        // 自动滚动后，选区要延伸到新视口边缘。把该点映射回已绘制的布局，
        // 使文字、折行和表格共用一次换算，同时保留正常点击所需的帧快照。
        let y = if y < area.y || y > area.bottom() {
            self.preview
                .markdown
                .drawn
                .screen_y(self.markdown_viewport().content_y(edge))
        } else {
            edge
        };
        if self.markdown_live() {
            self.drag_live(x, y);
            self.request_redraw();
            return;
        }
        if let Some(at) = self.preview.markdown.offset_at(x, y)
            && let Some((anchor, _)) = self.preview.markdown.selection
        {
            self.preview.markdown.selection = Some((anchor, at));
        }
        self.request_redraw();
    }

    /// 返回预览中选中的文字；没有选中时返回 `None`。
    pub(crate) fn markdown_selected_text(&self) -> Option<String> {
        let (a, b) = self.preview.markdown.selected_offsets()?;
        let text = self.preview.markdown.session.layout.as_ref()?.text(a, b);
        (!text.is_empty()).then_some(text)
    }

    /// 选中预览中的全部文字（⌘A）。
    pub(crate) fn markdown_select_all(&mut self) {
        let chars = self
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .map_or(0, |l| l.chars());
        self.preview.markdown.selection = Some((VisualOffset(0), VisualOffset(chars)));
        self.request_redraw();
    }

    /// 返回查找用的预览文字（见 [`MarkdownPreview::find_doc`]），尚未装入时立即装入。
    ///
    /// 尚未排版时返回 `None`。
    pub(crate) fn markdown_find_doc(&mut self) -> Option<&plinth_editor::Document> {
        if self.preview.markdown.find_doc.is_none() {
            let text = self.preview.markdown.full_text()?;
            let md = &mut self.preview.markdown;
            md.find_serial += 1;
            // 与实际文档、差异所用的标识互不重叠。
            let id = DocumentId(u64::MAX - 1 - md.find_serial);
            md.find_doc = Some(plinth_editor::Document::from_text(id, &text));
        }
        self.preview.markdown.find_doc.as_ref()
    }

    /// 选中预览中第 `from` 到 `to` 个字符（查找跳转到的匹配）并滚动使其可见：已在屏幕内时
    /// 不滚动，否则滚动到距顶部三分之一屏处。
    pub(crate) fn select_in_markdown(&mut self, from: usize, to: usize) {
        self.preview.markdown.selection = Some((VisualOffset(from), VisualOffset(to)));
        if let Some(y) = self.preview.markdown.offset_top(from) {
            let md = &mut self.preview.markdown;
            let scroll = md.scroll();
            if y < scroll || y + 40.0 > scroll + md.area.h {
                let y = y - md.area.h / 3.0;
                self.glide_pane_to(ScrollTarget::Markdown, y);
            }
        }
        self.request_redraw();
    }
}
