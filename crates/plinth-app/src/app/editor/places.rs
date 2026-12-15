//! 书签位置浮窗：结构体与展示、筛选、跳转方法。

use plinth_core::movement;
use plinth_i18n::t;

use super::*;

/// 一条位置条目（当前用于文档书签列表）。
#[derive(Debug, Clone)]
pub struct Place {
    /// 相对于已打开目录的路径，在列表中显示。
    pub relative: String,
    /// 行号（从 0 起）。
    pub line: usize,
    /// 该行的内容（去掉行首空白）。
    pub preview: String,
    /// 该行中需要高亮的字符范围；书签列表为空。
    pub marks: Vec<std::ops::Range<usize>>,
}

/// 位置浮窗中列出的内容种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacesKind {
    /// 一个文件中的书签。
    Bookmarks,
}

impl PlacesKind {
    /// 返回卡片右上角显示的数量文字，`n` 为条目数。
    pub fn count(self, n: usize) -> String {
        match self {
            PlacesKind::Bookmarks => t!("editor-places-bookmarks-count", count = n),
        }
    }
}

/// 位置浮窗的数据（书签列表）。
#[derive(Debug, Clone)]
pub struct Places {
    /// 列出的内容种类。
    pub kind: PlacesKind,
    /// 列出的各处位置。
    pub items: Vec<Place>,
    /// 发起列表的文件相对于已打开目录的路径，显示在标题行。
    pub origin: String,
    /// 浮窗挂在当前文档中的字符偏移。
    pub anchor: usize,
    /// 全部条目中最宽的「文件名 + 行号」：（界面字号、小字号、宽度），见 [`Places::widest_label`]。
    widest_label: std::cell::Cell<Option<(f32, f32, f32)>>,
}

impl Places {
    /// 返回全部条目中最宽的「文件名 + 行号」的宽度（逻辑像素），由 `measure` 量出。
    pub fn widest_label(&self, sizes: (f32, f32), measure: impl FnOnce(&[Place]) -> f32) -> f32 {
        match self.widest_label.get() {
            Some((ui, small, width)) if (ui, small) == sizes => width,
            _ => {
                let width = measure(&self.items);
                self.widest_label.set(Some((sizes.0, sizes.1, width)));
                width
            }
        }
    }
}

impl App {
    /// 返回当前文档与项目搜索结果同样写法的相对路径；没有路径或没有打开目录时返回文档名。
    fn relative_name(&self) -> String {
        let Some(doc) = self.editor.active() else {
            return String::new();
        };
        match (doc.path.as_deref(), self.editor.workspace.as_ref()) {
            (Some(path), Some(workspace)) => workspace.labelled_path(path),
            _ => doc.name().into_owned(),
        }
    }

    /// 在挂在光标附近的浮窗中列出 `items`，直接打字可以筛选。
    pub(super) fn show_places(&mut self, kind: PlacesKind, items: Vec<Place>) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let anchor = movement::word_at(doc.text(), doc.selection.head).0;
        let origin = self.relative_name();
        self.finish_name_input();
        self.overlays.picker.places_out = None;
        self.overlays.picker.places_wheel = 0.0;
        self.overlays.picker.places_in = self.clock(POPUP_IN);
        self.overlays.picker.folders = false;
        self.overlays.picker.languages = false;
        self.overlays.picker.themes = false;
        self.overlays.picker.theme_rows.clear();
        self.overlays.picker.templates = false;
        self.overlays.picker.template_entries.clear();
        self.overlays.picker.places = Some(Places {
            kind,
            items,
            origin,
            anchor,
            widest_label: Default::default(),
        });
        self.overlays.picker.open = true;
        self.overlays.picker.doc = self.editor.active().map(|d| d.id);
        self.overlays.picker.input.set_text("");
        self.focus = Focus::Picker;
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
    }

    /// 按输入框的文字筛选列表：路径或所在行的内容包含输入的文字（不区分大小写）即保留。
    pub(in crate::app) fn places_refresh(&mut self) {
        let query = self.overlays.picker.input.text().trim().to_lowercase();
        let Some(places) = &self.overlays.picker.places else {
            return;
        };
        self.overlays.picker.hits = places
            .items
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                query.is_empty()
                    || p.relative.to_lowercase().contains(&query)
                    || p.preview.to_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();
    }

    /// 处理列表中的回车：关闭面板并跳转到所选的一处。
    pub(in crate::app) fn places_accept(&mut self) {
        let Some(&i) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(mut places) = self.overlays.picker.places.take_if(|p| i < p.items.len()) else {
            return;
        };
        let place = places.items.swap_remove(i);
        self.close_picker();
        match places.kind {
            PlacesKind::Bookmarks => {
                // 书签只跳转到所在行，不选中文字。
                self.jump_to(place.line, 0, 0);
            }
        }
    }

    /// 跳转到当前文件第 `line` 行、第 `col` 列；文档还在加载时等载入完成后再跳，
    /// 如果用户期间切到别的文件则取消。`len > 0` 时选中目标名称。
    pub(crate) fn jump_to(&mut self, line: usize, col: usize, len: usize) {
        if self.editor.active().is_none() {
            return;
        }
        self.focus = Focus::Editor;
        self.when_loaded(move |app| app.go_to(line, col, len));
    }

    /// 跳转到指定行并触发短暂的强调色底纹脉冲，便于外部 Agent 唤起定位后一眼扫到目标行。
    pub(crate) fn jump_to_with_pulse(&mut self, line: usize, col: usize, len: usize) {
        if self.editor.active().is_none() {
            return;
        }
        self.focus = Focus::Editor;
        self.when_loaded(move |app| {
            app.go_to(line, col, len);
            let is_md_preview = app.editor.active().is_some_and(|d| {
                d.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                    && d.preview_mode() != plinth_editor::PreviewMode::Source
            });
            if is_md_preview {
                app.jump_to_markdown_line(line, col, len, true);
            }
            let doc_id = app.editor.active().map(|d| d.id);
            if let Some(id) = doc_id
                && let Some(clock) = app.clock(crate::app::animation::JUMP_PULSE)
            {
                app.motion.jump_pulse = Some((id, line, clock));
                app.request_redraw();
            }
        });
    }
}
