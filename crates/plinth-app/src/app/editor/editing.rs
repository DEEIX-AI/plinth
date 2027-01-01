//! 执行编辑命令，处理剪贴板和光标定位，以及使光标保持在可见范围内的滚动。

use std::collections::HashMap;

use plinth_i18n::t;

use super::*;

use crate::app::scroll::editor::TopRow;

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditTarget {
    Selection,
    SourceRange,
}

/// 括号配对缓存的键：文档、版本号和光标位置都不变时，配对结果不变。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BraceKey {
    /// 缓存对应的文档。
    pub doc: DocumentId,
    /// 缓存对应的文档版本号（`revision`）。
    pub revision: u64,
    /// 缓存对应的光标位置（字符偏移）。
    pub head: usize,
}

/// 返回一行开头 [`MAX_LINE_CHARS`] 个字符占的显示列数。
///
/// 开头全是不含制表符的 ASCII 字符时直接取字节数，无需逐字符测量；
/// 实测一屏数十条超长行逐字符测量约需 1.5 ms。
fn head_cells(line: ropey::RopeSlice<'_>, tab_width: usize) -> usize {
    let Some(text) = line.as_str() else {
        return text::col_to_cell(line, MAX_LINE_CHARS, tab_width);
    };
    let head = &text.as_bytes()[..text.len().min(MAX_LINE_CHARS)];
    if head.is_ascii() && !head.contains(&b'\t') {
        return head.len();
    }
    text::text_cells(text.chars().take(MAX_LINE_CHARS), 0, tab_width)
}

impl App {
    /// 返回行号栏的宽度（逻辑像素）：随行数的位数变化，至少按 2 位计算。
    ///
    /// 不显示行号时只保留两侧供折叠箭头、书签和改动标记使用的空白。
    pub(in crate::app) fn gutter_width(&self) -> f32 {
        let digits = self.line_count().max(1).ilog10() as usize + 1;
        let numbers = if !self.line_numbers_mode().is_shown() {
            0.0
        } else {
            digits.max(2) as f32 * self.metrics.cell
        };
        numbers + 2.0 * GUTTER_PADDING
    }

    /// 返回自动换行时一个显示行可容纳的单元格数，至少 10 格。
    ///
    /// 可用宽度为文本区宽度减去左侧留白 `TEXT_PAD` 和右侧滚动条 `SCROLLBAR_HIT`。
    /// 下限取自调参：窗口极窄时每个显示行仍能显示若干字符。
    fn wrap_cells(&self) -> usize {
        let room = self.layout.text.w - TEXT_PAD - SCROLLBAR_HIT;
        ((room / self.metrics.cell).floor() as usize).max(10)
    }

    /// 文本区宽度是否正在逐帧变化：侧栏或终端面板的动画进行中，或正在拖动两者的分隔条。
    pub(in crate::app) fn text_width_changing(&self) -> bool {
        self.panels.sidebar.motion.is_some()
            || self.panels.right_sidebar.motion.is_some()
            || self.terminal.motion.is_some()
            || self.terminal.grow.is_some()
            || matches!(
                self.pointer.drag,
                Drag::Divider(DividerDrag::Splitter { .. })
                    | Drag::Divider(DividerDrag::RightSplitter { .. })
                    | Drag::Divider(DividerDrag::Terminal { .. })
                    | Drag::Divider(DividerDrag::Split { .. })
                    | Drag::Divider(DividerDrag::Pane { .. })
            )
    }

    /// Source wraps by default, diffs opt in. Menus and layout must use the same view.
    pub(in crate::app) fn effective_word_wrap(&self) -> bool {
        self.config
            .word_wrap
            .unwrap_or_else(|| self.editor.active().is_none_or(|doc| doc.diff.is_none()))
    }

    /// 使当前文档按当前设置和宽度断行；仅在宽度、内容或开关变化时才重新计算。
    ///
    /// 重新断行后，屏幕最上方的文字行保持在原位，不随其上方各行段数的变化而移动。
    pub(in crate::app) fn sync_wrap(&mut self) {
        if self.sync_diff_wrap() {
            return;
        }
        let tab_width = self.editor.active_tab_width();
        let resizing = self.text_width_changing();
        let visible = self.visible_lines();
        let wrap_cells = self.wrap_cells();
        let wrap = self.effective_word_wrap();
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if !doc.shows_text() {
            return;
        }
        let width = wrap.then_some(wrap_cells);
        let before = doc.wrap_width();
        // 整篇断行的耗时与行数成正比（20 万行约 115 ms），不能在宽度逐帧变化时每帧执行。此时沿用
        // 已有的断行宽度，动画结束或松开分隔条后按最终宽度重新断行一次。
        let now = self.frame.resize_wrap_now();
        let resizing = resizing
            || self
                .frame
                .resize_wrap
                .as_ref()
                .is_some_and(|r| r.holds(doc, now));
        let width = match (width, before) {
            (Some(_), Some((cells, _))) if resizing => Some(cells),
            _ => width,
        };
        let place = TopRow::of(doc);
        // 设置「超长行完整显示」的变化在此生效：各行的宽度和段数随之变化。
        let whole = doc.show_whole_lines(self.config.whole_lines == Some(true));
        if whole {
            self.caches.line_widths.1.clear();
            self.caches.max_scroll_x = None;
        }
        doc.ensure_wrap(width, tab_width);
        let job = doc.take_wrap_job().map(|job| (doc.id, job));
        // 大文件在后台断行；完成前先断开屏幕附近两屏的显示行，使换行立即生效。
        if doc.wrap_pending() {
            let top = doc.line_of_row(doc.scroll_line.max(0.0) as usize);
            doc.preview_wrap(top, 2 * visible);
        }
        let wrapping = doc.is_wrapping();
        if doc.wrap_width() != before || whole {
            place.restore(doc, wrapping);
            self.caches.sticky_cache = None;
            self.motion.fold_motion = None;
            self.clamp_scroll();
        }
        if let Some((id, job)) = job {
            let wraps = self.caches.wraps.clone();
            self.spawn_blocking_then(BackgroundJob::Wrapped, move || {
                let result = job.run();
                wraps
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push((id, result));
            });
        }
    }

    /// 展开第 `line` 行，此后显示整行；屏幕顶部的文字位置保持不变。
    pub(in crate::app) fn show_whole_line(&mut self, line: usize) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let place = TopRow::of(doc);
        doc.show_whole_line(line);
        let wrapping = doc.is_wrapping();
        place.restore(doc, wrapping);
        self.caches.line_widths.1.remove(&line);
        self.caches.max_scroll_x = None;
        self.caches.sticky_cache = None;
        self.motion.fold_motion = None;
        self.clamp_scroll();
        self.request_redraw();
    }

    /// 采用后台完成的大文件断行结果，屏幕顶部的文字位置保持不变。
    pub(in crate::app) fn poll_wraps(&mut self) {
        let results = std::mem::take(
            &mut *self
                .caches
                .wraps
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let active = self.editor.active().map(|d| d.id);
        let mut changed = false;
        for (id, result) in results {
            let Some(doc) = self.editor.documents.iter_mut().find(|d| d.id == id) else {
                continue;
            };
            let place = TopRow::of(doc);
            if doc.finish_wrap(result) {
                place.restore(doc, true);
                changed |= Some(id) == active;
            }
        }
        if changed {
            self.scroll.glide = None;
            self.caches.sticky_cache = None;
            self.motion.fold_motion = None;
            self.clamp_scroll();
            self.request_redraw();
        }
    }

    /// 处理自动换行开关的变化：重新断行，视图顶部的文本行保持不动，并在状态栏提示结果。
    pub(in crate::app) fn word_wrap_changed(&mut self) {
        // 正在进行的平滑滚动按断行前的显示行计算，断行后已不再对应原先的内容。
        self.scroll.glide = None;
        self.relayout();
        let message = match (self.effective_word_wrap(), self.editor.active()) {
            (true, Some(doc)) if doc.diff.as_deref().is_some_and(|v| !v.is_wrapping()) => {
                t!("editor-word-wrap-on-large")
            }
            (true, Some(doc)) if doc.diff.is_some() => t!("editor-word-wrap-on"),
            (true, Some(doc)) if doc.wrap_pending() => t!("editor-word-wrap-on-pending"),
            (true, Some(doc)) if !doc.is_wrapping() => t!("editor-word-wrap-on-table"),
            (true, _) => t!("editor-word-wrap-on"),
            (false, _) => t!("editor-word-wrap-off"),
        };
        self.flash(message);
    }

    /// 返回缩略图最上方显示的行和滑块的位置。
    fn minimap_place(&self) -> (usize, Rect) {
        let area = self.layout.minimap;
        let scroll = self.editor.active().map_or(0.0, |doc| doc.scroll_line);
        let shown = (area.h / MINIMAP_ROW).ceil() as usize;
        let first = crate::layout::minimap_first_row(
            self.row_count(),
            shown,
            scroll,
            self.max_scroll_line(),
        );
        let slider = Rect::new(
            area.x,
            area.y + (scroll - first as f64) as f32 * MINIMAP_ROW,
            area.w,
            self.visible_lines() as f32 * MINIMAP_ROW,
        );
        (first, slider)
    }

    /// 返回绘制缩略图所需的状态：最上方显示的行、滑块的位置，以及滑块是否加深。
    pub(crate) fn minimap_view(&self) -> (usize, Rect, bool) {
        let active = self.pointer.hover == Hover::Editor(EditorHover::Minimap)
            || matches!(self.pointer.drag, Drag::Editor(EditorDrag::Minimap { .. }));
        let (first, slider) = self.minimap_place();
        (first, slider, active)
    }

    /// 在缩略图上按下，开始拖动滑块。
    ///
    /// 点在滑块外时视为按在滑块中心：滑块移到指针下方，之后按指针的位移继续拖动。
    pub(in crate::app) fn press_minimap(&mut self, y: f32) {
        let (_, slider) = self.minimap_place();
        let scroll = self.editor.active().map_or(0.0, |doc| doc.scroll_line);
        let from = if y < slider.y || y >= slider.bottom() {
            slider.y + slider.h / 2.0
        } else {
            y
        };
        self.pointer.drag = Drag::Editor(EditorDrag::Minimap { from, scroll });
        self.drag_minimap(y, from, scroll);
    }

    /// 处理缩略图滑块的拖动：滚动位置从按下时的 `scroll` 起，按指针相对按下点 `from` 的位移变化，
    /// 指针不动时滚动位置不变。
    ///
    /// 滑块的可移动距离等于滚动到底时滑块的位置，因此滑块与指针同步移动。
    pub(in crate::app) fn drag_minimap(&mut self, y: f32, from: f32, scroll: f64) {
        let total = self.row_count();
        let shown = (self.layout.minimap.h / MINIMAP_ROW).ceil() as usize;
        let max = self.max_scroll_line();
        let first = crate::layout::minimap_first_row(total, shown, max, max);
        let room = (max - first as f64) as f32 * MINIMAP_ROW;
        if room > 0.0 {
            self.set_minimap_scroll(scroll + f64::from((y - from) / room) * max);
        }
    }

    /// 把当前文档滚动到第 `line` 行（可为小数），不播放平滑滚动。
    fn set_minimap_scroll(&mut self, line: f64) {
        let max = self.max_scroll_line();
        self.scroll.glide = None;
        self.set_active_scroll(line.clamp(0.0, max));
        self.clamp_scroll();
        self.request_redraw();
    }

    /// 返回当前文档的文件行数；没有打开文档时为 0。
    pub(super) fn line_count(&self) -> usize {
        self.editor.active().map_or(0, |d| d.text().line_count())
    }

    /// 返回当前文档的显示行数；已折叠的行不计入。
    pub(in crate::app) fn row_count(&self) -> usize {
        self.editor.active().map_or(0, |d| d.row_count())
    }

    /// 返回翻页时移动的行数：可见行数减 1，至少为 1。
    fn page_lines(&self) -> usize {
        self.visible_lines().saturating_sub(1).max(1)
    }

    /// 返回编辑区内容的总高度（逻辑像素），供滚动条使用：可滚动的距离加一屏高度。
    pub(in crate::app) fn content_height(&self) -> f32 {
        if self.typewriter_inset() > 0.0 {
            return self.scroll_track().h
                + self.max_scroll_line() as f32 * self.editor_line_height();
        }
        editor_content_height(
            self.row_count(),
            self.scroll_track().h,
            self.editor_line_height(),
        )
    }

    /// 返回编辑区竖直滚动条的轨道，供绘制和点击共用。
    ///
    /// 差异标签让出顶部的标题栏，滑块、概览标尺和点击范围都不延伸到标题栏中的按钮旁边。
    pub(crate) fn scroll_track(&self) -> Rect {
        let editor = self.layout.editor;
        if let Some(view) = self.editor.active().and_then(|d| d.diff.as_deref()) {
            crate::app::diff::diff_body(editor, view)
        } else {
            editor
        }
    }

    /// 返回窗口坐标 (`x`, `y`)（逻辑像素）对应的文档位置（字符偏移）。
    ///
    /// 位置在最后一个显示行之下时返回文档末尾；没有打开文档时返回 `None`。
    pub(in crate::app) fn pos_at(&self, x: f32, y: f32) -> Option<usize> {
        let doc = self.editor.active()?;
        let t = self.layout.text;
        let row = self.editor_row_at(doc, y);

        if row >= doc.row_count() {
            return Some(doc.text().end_pos());
        }
        let cell = ((f64::from(x) - f64::from(t.x + TEXT_PAD) + f64::from(doc.scroll_x))
            / f64::from(self.metrics.cell))
        .round()
        .max(0.0) as usize;
        if doc.is_wrapping() {
            return Some(doc.pos_in_row(row, cell, self.editor.active_tab_width()));
        }
        let line = doc.line_of_row(row);
        let col = doc.cell_to_col(line, cell, self.editor.active_tab_width());
        let pos = doc.text().line_col_to_pos(line, col);
        Some(plinth_core::movement::snap_to_grapheme(doc.text(), pos))
    }

    /// 是否将键入送往编辑区：焦点位于编辑区，且窗口在前台。
    ///
    /// 返回 `false` 时选区按 `Palette::selection_inactive` 绘制。
    pub(crate) fn editor_focused(&self) -> bool {
        self.focus == Focus::Editor && self.window.focused
    }

    /// 返回编辑区水平滚动条的轨道：文字区，右端让出竖直滚动条。
    pub(crate) fn text_hscroll_track(&self) -> Rect {
        let t = self.layout.text;
        Rect::new(t.x, t.y, (t.w - SCROLLBAR_HIT).max(0.0), t.h)
    }

    /// 返回当前文档文字的最大横向滚动量（逻辑像素）；差异视图和自动换行时为 0。
    ///
    /// 范围只按可见行中最长的一行计算。
    pub(crate) fn text_max_scroll_x(&mut self) -> f32 {
        let width = self.layout.text.w;
        let visible = self.visible_lines() + 1;
        let cell = self.metrics.cell;
        let tab_width = self.editor.active_tab_width();
        let Some(doc) = self.editor.active_mut() else {
            return 0.0;
        };
        if doc.diff.is_some() || doc.is_wrapping() {
            return 0.0;
        }

        let segments =
            doc.folds()
                .segments(doc.scroll_line as usize, visible, doc.text().line_count());
        // 绘制滚动条与限制滚动位置每帧都会调用；可见行和宽度不变时复用上次的结果。
        // 每条超长行需测量前 `MAX_LINE_CHARS` 个字符，逐帧重算开销过大。
        let key = MaxScrollKey {
            doc: doc.id,
            revision: doc.revision,
            segments: segments.clone(),
            tab_width,
            width: width.to_bits(),
            cell: cell.to_bits(),
            epoch: doc.long_lines_epoch(),
        };
        if let Some((cached, max_x)) = &self.caches.max_scroll_x
            && *cached == key
        {
            return *max_x;
        }
        let mut widest = 0;
        // CSV 按列对齐时，行宽按最后一列的起始位置加上该行自身的宽度估算，结果可能偏大，
        // 仅用于限制滚动范围。
        let columns = doc.columns(tab_width);
        let shift = columns
            .as_ref()
            .map_or(0, |c| c.starts.last().copied().unwrap_or(0));

        // 行宽按行缓存：滚动时每帧通常只有少数行新进入可见范围。
        let widths = &mut self.caches.line_widths;
        let widths_key = (doc.id, doc.revision, tab_width);
        if widths.0 != widths_key {
            // 编辑不影响改动之上的行，这些行宽仍然有效：在超长行中输入时无需每次按键重新测量整屏。
            let (id, revision, tab) = widths.0;
            let kept = match (id, tab) == (doc.id, tab_width) {
                true => doc.unchanged_lines_since(revision),
                false => 0,
            };
            widths.1.retain(|&line, _| line < kept);
            widths.0 = widths_key;
        }
        if widths.1.len() > LINE_WIDTHS_MAX {
            widths.1.clear();
        }
        // 截断的行之后有一句说明和「显示整行」，滚动范围为它们留出位置；遇到截断的行时才测量。
        let (renderer, size) = (&self.frame.renderer, self.fonts.ui_small);
        let mut note = None;
        let mut note_cells = || {
            *note.get_or_insert_with(|| {
                let note = t!("editor-line-truncated", count = MAX_LINE_CHARS);
                let text = format!("{note}{}", t!("editor-line-show-whole"));
                let estimate = text.chars().count() as f32 * size;
                let measured = renderer
                    .as_ref()
                    .map(|r| r.measure(FontKind::Ui, size, &text));
                ((measured.unwrap_or(estimate) + 24.0) / cell).ceil() as usize
            })
        };
        for line in segments.into_iter().flatten() {
            let cells = match widths.1.get(&line) {
                Some(&cells) => cells,
                None => {
                    let (cells, exact) = match doc.whole_line_cells(line, tab_width) {
                        Some(width) => width,
                        None => {
                            let content = doc.text().line_prefix(line, MAX_LINE_BYTES);
                            let slice = content.slice();
                            let cut = slice.len_chars() > MAX_LINE_CHARS;
                            let note = if cut { note_cells() } else { 0 };
                            (head_cells(slice, tab_width) + note, true)
                        }
                    };
                    // 展开的行在列索引延伸到行尾之前只有估计的宽度，不缓存。
                    if exact {
                        widths.1.insert(line, cells);
                    }
                    cells
                }
            };
            widest = widest.max(shift + cells);
        }
        let max_x = (widest as f32 * cell - width + TEXT_PAD + cell * 8.0).max(0.0);
        self.caches.max_scroll_x = Some((key, max_x));
        max_x
    }

    /// 复制选区（`cut` 为 `true` 时剪切）；没有选区时操作光标所在的整行。
    pub(in crate::app) fn copy(&mut self, cut: bool) {
        // 表格：复制选中的单元格（表格只读，剪切也只复制）。
        if self.table_focused() {
            self.copy_table();
            return;
        }
        // 预览中只复制选中的文字（预览只读，剪切也只复制）。
        if self.markdown_focused() {
            if let Some(text) = self.markdown_selected_text() {
                if !self.set_clipboard(text, false) {
                    return;
                }
                self.flash(t!("editor-selection-copied"));
            }
            return;
        }
        if self.markdown_live()
            && self.focus == Focus::Editor
            && let Some(sel) = self.active_table_selection()
        {
            if let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) {
                let end = sel.range.end.min(rope.len_bytes());
                let text = rope.byte_slice(sel.range.start..end).to_string();
                if let Some(tsv) = plinth_preview::markdown::cells::copy_cells(
                    self.markdown_parse_options(),
                    &text,
                    sel.rows(),
                    sel.cols(),
                ) && self.set_clipboard(tsv, false)
                {
                    self.flash(t!("editor-selection-copied"));
                    if cut {
                        self.clear_table_selection(sel);
                    }
                }
            }
            return;
        }
        if self.focus == Focus::Editor && self.selected_rule().is_some() {
            // The selected marker line owns neither adjacent line ending.
            let Some(content) = self
                .editor
                .active()
                .and_then(|doc| doc.text_range(doc.selection.from(), doc.selection.to()))
            else {
                self.flash(t!(
                    "editor-selection-too-large-to-copy",
                    size = COPY_LIMIT >> 20
                ));
                return;
            };
            if self.copy_editor_text(content, false) && cut {
                self.run(Command::Delete { word: false });
            }
            return;
        }
        if self.markdown_live() && self.focus == Focus::Editor && self.copy_block_selection(cut) {
            return;
        }
        if !cut
            && self.markdown_live()
            && self.focus == Focus::Editor
            && self.copy_note_selection(self.config.markdown_copy_as_markdown != Some(false))
        {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.has_cursors() {
            self.copy_each(cut);
            return;
        }
        let selection = doc.selection;
        let whole_line = selection.is_empty();
        let range = if whole_line {
            doc.text().line_span(doc.text().line_of(selection.head))
        } else if cut && self.focus == Focus::Editor {
            self.markdown_operation_range()
                .unwrap_or_else(|| selection.range())
        } else {
            selection.range()
        };

        let Some(mut content) = doc.text_range(range.start, range.end) else {
            self.flash(t!(
                "editor-selection-too-large-to-copy",
                size = COPY_LIMIT >> 20
            ));
            return;
        };

        // 整行复制到文件最后一行（末尾没有换行符）时补上行尾换行符，使粘贴时仍是完整的一行。
        if whole_line && range.end == doc.text().end_pos() {
            content.push_str(doc.line_ending.as_str());
        }

        if self.copy_editor_text(content, whole_line) && cut {
            self.run(if whole_line {
                Command::DeleteLine
            } else {
                Command::Delete { word: false }
            });
        }
    }

    /// 剪切只在写入成功后删除原文，跨文档粘贴的来源也必须与剪贴板内容一致。
    fn copy_editor_text(&mut self, content: String, whole_line: bool) -> bool {
        let source = (self.focus == Focus::Editor).then(|| content.clone());
        if !self.set_clipboard(content, whole_line) {
            return false;
        }
        if let Some(key) = source {
            self.sync_markdown_copy_source(&[&key]);
        }
        true
    }

    /// 多光标时复制（`cut` 为 `true` 时剪切）：各选区的文字按位置顺序以换行符连接；
    /// 全部为光标时复制各光标所在的整行（同一行只复制一次）。
    ///
    /// 粘贴时若剪贴板的行数等于光标个数，每个光标各插入一行，见 `Document::execute`。
    fn copy_each(&mut self, cut: bool) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let (all, _) = doc.selections();
        let text = doc.text();
        let ending = doc.line_ending.as_str();
        let whole_line = all.iter().all(|s| s.is_empty());
        let mut parts = Vec::with_capacity(all.len());
        let mut copied = 0;
        let mut last_line = None;
        for selection in &all {
            let range = if whole_line {
                let line = text.line_of(selection.head);
                if last_line.replace(line) == Some(line) {
                    continue;
                }
                text.line_span(line)
            } else {
                selection.range()
            };
            copied += text.byte_len(range.start, range.end);
            let part = (copied <= COPY_LIMIT)
                .then(|| doc.text_range(range.start, range.end))
                .flatten();
            let Some(mut part) = part else {
                self.flash(t!(
                    "editor-selection-too-large-to-copy",
                    size = COPY_LIMIT >> 20
                ));
                return;
            };
            if whole_line && range.end == text.end_pos() {
                part.push_str(ending);
            }
            parts.push(part);
        }

        // 整行各自带有行尾换行符，直接相连；选中的文字之间补充换行符。
        let content = parts.join(if whole_line { "" } else { ending });
        if self.copy_editor_text(content, whole_line) && cut {
            // 剪切只删除选中的文字：空选区（光标）替换为空串不算修改。
            self.run(if whole_line {
                Command::DeleteLine
            } else {
                Command::Insert(String::new())
            });
        }
    }

    /// 处理文本键入（含输入法提交），命中启用的智能标点/替换规则时拆分为两步可撤销事务。
    pub(in crate::app) fn insert_typed_text(&mut self, text: String) {
        use plinth_richtext::input_rules;

        if self.selected_rule().is_some()
            || self.virtual_tail_active()
            || self.caret_in_source_drawer()
            || self.selected_missing_cell().is_some()
            || text.is_empty()
            || !self.preedit_at(Focus::Editor).is_empty()
        {
            self.run(Command::Insert(text));
            return;
        }

        let live = self.markdown_live();
        if live {
            self.parse_markdown_inline();
        }
        let leaf = live.then(|| self.live_leaf()).flatten();
        // 上一行末尾和折到下一行的图片左侧共享一个原文位置。继续键入（含 IME 提交）
        // 后文档版本已变，保留点击时选择的文字行归属。
        let before_wrapped_image = live
            && self
                .live_upstream()
                .is_some_and(|at| self.live_image_starting_at(at).is_some());
        let property_start = self.property_body_start();
        let smart_quotes = self.smart_quotes();
        let auto_pair_brackets = self.markdown_auto_pair();
        let text_replacements = self.text_replacements();
        let smart_dashes = self.smart_dashes();
        let spell_auto_correct = self.spell_auto_correct();

        enum TypedOutcome {
            Skip(Selection),
            Rule(Box<plinth_richtext::InputRulePlan>),
            Fallback,
        }

        let outcome = if !smart_quotes && !text_replacements && !smart_dashes && !spell_auto_correct
        {
            TypedOutcome::Fallback
        } else {
            match self.editor.active() {
                Some(doc)
                    if doc.edits_text()
                        && !doc.has_cursors()
                        && doc.selection.is_empty()
                        && doc.readonly_reason().is_none() =>
                {
                    let is_prose = matches!(doc.highlighter.language().id, "markdown" | "text")
                        || doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown);
                    if !is_prose || property_start.is_some_and(|start| doc.selection.head < start) {
                        TypedOutcome::Fallback
                    } else if let Some(rope) = doc.text().rope() {
                        let sel = doc.selection;
                        if smart_quotes
                            && let Some(next_sel) = input_rules::plan_smart_quote_skip(
                                rope,
                                sel,
                                leaf.as_ref(),
                                &text,
                                true,
                                auto_pair_brackets,
                            )
                        {
                            TypedOutcome::Skip(next_sel)
                        } else if let Some(plan) = smart_quotes
                            .then(|| {
                                input_rules::plan_smart_quote_rule(
                                    rope,
                                    sel,
                                    leaf.as_ref(),
                                    &text,
                                    true,
                                    auto_pair_brackets,
                                )
                            })
                            .flatten()
                            .or_else(|| {
                                text_replacements
                                    .then(|| {
                                        input_rules::plan_text_replacement_rule(
                                            rope,
                                            sel,
                                            leaf.as_ref(),
                                            &text,
                                            true,
                                        )
                                    })
                                    .flatten()
                            })
                            .or_else(|| {
                                smart_dashes
                                    .then(|| {
                                        input_rules::plan_smart_dash_rule(
                                            rope,
                                            sel,
                                            leaf.as_ref(),
                                            &text,
                                            true,
                                        )
                                    })
                                    .flatten()
                            })
                            .or_else(|| {
                                spell_auto_correct
                                    .then(|| {
                                        self.plan_auto_correct_rule(rope, sel, leaf.as_ref(), &text)
                                    })
                                    .flatten()
                            })
                        {
                            TypedOutcome::Rule(Box::new(plan))
                        } else {
                            TypedOutcome::Fallback
                        }
                    } else {
                        TypedOutcome::Fallback
                    }
                }
                _ => TypedOutcome::Fallback,
            }
        };

        match outcome {
            TypedOutcome::Skip(next_sel) => {
                let before = self.markdown_point();
                if let Some(doc) = self.editor.active_mut() {
                    doc.goal_cell = None;
                    doc.collapse_selections();
                    doc.selection = next_sel;
                }
                if live {
                    self.finish_live_edit();
                    self.finish_document_navigation(before);
                }
                self.ensure_caret_visible();
                self.reset_blink();
                self.request_redraw();
            }
            TypedOutcome::Rule(plan) => self.apply_typing_input_rule(*plan, live),
            TypedOutcome::Fallback => self.run(Command::Insert(text)),
        }
        if before_wrapped_image
            && let Some(doc) = self.editor.active()
            && doc.selection.is_empty()
        {
            self.preview
                .markdown
                .session
                .live
                .set_line_end(true, doc.selection.head, doc.revision);
        }
    }

    fn apply_typing_input_rule(&mut self, rule: plinth_richtext::InputRulePlan, live: bool) {
        if live {
            self.apply_input_rule(rule);
            return;
        }
        let Some((start, end)) = rule.raw_range() else {
            return;
        };
        let lines_before = self.line_count();
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if !doc.fits_edit(start, end) {
            return;
        }
        doc.collapse_selections();
        doc.goal_cell = None;
        doc.apply(rule.raw);
        doc.apply(rule.transform);
        if self.line_count() != lines_before {
            self.relayout();
        }
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
    }

    /// 编辑器核心 · 界面到文档：执行 `command`，再更新布局、滚动和光标闪烁。
    ///
    /// 普通文本与排版视图都经这里改同一份原文。界面层保护 YAML 和跨格式选区，
    /// 实际写入及撤销由 `Document::execute` / `Document::apply` 负责。只读时提示原因。
    pub(in crate::app) fn run(&mut self, command: Command) {
        if matches!(command, Command::Undo | Command::Redo) {
            self.prepare_previous_follow();
        }
        if !self.edit_selected_rule(&command) {
            self.execute_text_command(command, EditTarget::Selection);
        }
    }

    /// 工作区命令直接作用于源码选区，跳过 Markdown 输入规则。
    pub(in crate::app) fn run_source_edit(&mut self, command: Command) {
        self.execute_text_command(command, EditTarget::SourceRange);
    }

    pub(in crate::app) fn auto_pair_options(&self) -> plinth_editor::AutoPairOptions {
        plinth_editor::AutoPairOptions {
            brackets: self.markdown_auto_pair(),
            smart_quotes: self.smart_quotes(),
        }
    }

    fn execute_text_command(&mut self, mut command: Command, target: EditTarget) {
        let property_start = (target == EditTarget::Selection
            && command.is_edit()
            && !matches!(command, Command::Undo | Command::Redo))
        .then(|| self.prepare_body_input())
        .flatten();
        if target == EditTarget::Selection
            && self.focus == Focus::Editor
            && let Command::Insert(text) | Command::Paste(text) = &command
            && self.fill_missing_cell(text)
        {
            return;
        }
        if target == EditTarget::Selection
            && self.focus == Focus::Editor
            && !self.virtual_tail_active()
            && !self.caret_in_source_drawer()
            && let Command::Insert(ref text) = command
        {
            if self.seamless_insert(text) {
                return;
            }
            if self.live_cjk_insert(text) {
                return;
            }
        }
        let keep_selection = self
            .editor
            .active()
            .is_some_and(|doc| doc.history_keeps_selection(&command));
        if !keep_selection && self.virtual_tail_active() {
            let materialize = if self.focus == Focus::Editor {
                match &command {
                    Command::Insert(_) | Command::Paste(_) => {
                        self.editor.active().and_then(|doc| {
                            let rope = doc.text().rope()?;
                            plinth_richtext::commands::plan_open_paragraph_below_body(
                                rope,
                                doc.selection,
                            )
                        })
                    }
                    _ => None,
                }
            } else {
                None
            };
            self.preview.markdown.session.live.clear_virtual_tail();
            if let Some((_, mut prefix)) = materialize {
                match &mut command {
                    Command::Insert(text) => {
                        prefix.push_str(text);
                        *text = prefix;
                    }
                    Command::Paste(text) => {
                        prefix.push_str(text);
                        *text = prefix;
                    }
                    _ => {}
                }
            }
        }
        let page = self.page_lines();
        let tab_width = self.editor.active_tab_width();
        if matches!(command, Command::Undo | Command::Redo) {
            self.clear_markdown_trigger();
        }
        let lines_before = self.line_count();
        let mut consume_image_delete = false;
        let repair = if target == EditTarget::Selection && self.focus == Focus::Editor {
            use crate::app::preview::markdown::source_drawer::ImageSourceDelete;
            match self.image_source_delete(&command, tab_width) {
                ImageSourceDelete::Apply(tx) => Some(tx),
                ImageSourceDelete::Consume => {
                    consume_image_delete = true;
                    None
                }
                ImageSourceDelete::PassThrough => {
                    self.markdown_selection_replacement(&command, tab_width)
                }
            }
        } else {
            None
        };
        let auto_pair = self.auto_pair_options();

        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        doc.auto_pair = auto_pair;

        if let Some(start) = property_start
            && matches!(
                command,
                Command::Backspace { .. } | Command::DeleteToLineStart
            )
            && std::iter::once(&doc.selection)
                .chain(doc.extra_selections())
                .any(|s| s.is_empty() && s.head <= start)
        {
            // 一个光标越过正文边界时，整笔多光标删除都不执行。
            return;
        }
        // 没有可编辑文本的文档（无法打开的文件、图片、SVG 的预览）不处理编辑命令；Markdown 的
        // 预览可以直接编辑，`.base` 预览允许通过撤销/重做回退可视化写回。
        let base_history = matches!(command, Command::Undo | Command::Redo)
            && doc.preview_kind() == Some(plinth_editor::PreviewKind::Base);
        if !doc.edits_text() && !base_history {
            return;
        }

        if let Some(reason) = doc.edit_blocked(&command) {
            self.flash(reason);
            return;
        }
        if consume_image_delete {
            return;
        }

        // Input rules and table edits above have their own planned commit.
        // Capture the ordinary path here, only when it will really execute.
        let before = if keep_selection {
            self.before_markdown_in_place(Some(&command))
        } else if target == EditTarget::Selection && command.is_edit() {
            self.before_markdown_command(&command)
        } else {
            None
        };
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if let Some(repair) = repair {
            doc.goal_cell = None;
            doc.apply(repair);
        } else {
            doc.execute(command, page, tab_width);
        }
        self.after_markdown_commit(before);
        if base_history {
            self.preview.base.embed_rev = self.preview.base.embed_rev.wrapping_add(1);
            self.advance_base();
        }

        // 行数变化可能改变行号的位数，因此需要重新布局行号栏。
        if self.line_count() != lines_before {
            self.relayout();
        }

        if !keep_selection {
            self.ensure_caret_visible();
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 把当前文档的选区设为从 `from` 到 `to`（字符偏移），并滚动到光标。
    pub(in crate::app) fn select(&mut self, from: usize, to: usize) {
        let before = self.markdown_point();
        self.clear_rule_target();
        if let Some(doc) = self.editor.active_mut() {
            doc.selection = Selection::new(from, to);
            doc.goal_cell = None;
        }
        self.finish_document_navigation(before);

        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
    }
}

/// [`App::text_max_scroll_x`] 的结果所依据的条件；条件相同时结果不变。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MaxScrollKey {
    doc: DocumentId,
    revision: u64,
    /// 可见的各段行（行号，左闭右开）。
    segments: Vec<std::ops::Range<usize>>,
    tab_width: usize,
    /// 文字区宽度和单元格宽度（逻辑像素）的位表示。
    width: u32,
    cell: u32,
    /// 超长行列索引的计数：展开的行的宽度随之变化，见 `Document::long_lines_epoch`。
    epoch: u64,
}

/// [`App::text_max_scroll_x`] 缓存行宽的最大行数（行）；超出时清空。
///
/// 只需覆盖近期滚动经过的行，取值远大于一屏的行数。
const LINE_WIDTHS_MAX: usize = 8192;

/// 各行的显示宽度（显示列），以行号为键；第一项为（文档，版本号，Tab 宽度），变化时清空。
pub(crate) type LineWidths = ((DocumentId, u64, usize), HashMap<usize, usize>);
