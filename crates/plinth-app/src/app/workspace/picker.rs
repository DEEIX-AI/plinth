//! 快速打开面板（`⌘P`）：面板的开关、查询、选择，以及最近打开的文件。
//!
//! 输入框内容以 `>` 开头时进入命令面板（见 `palette.rs`），以 `@` 开头时列出当前文件的符号。

use super::*;
use crate::app::preview::markdown::properties::popup::PropertyPopup;
use crate::layout::PickerParts;

mod headings;
pub(crate) use headings::HeadingHit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnifiedHit {
    /// 最近打开的工作区文件（存 `FileIndex` 下标）。
    RecentFile(usize),
    /// 工作区文件（存 `FileIndex` 下标）。
    File(usize),
    /// 命令面板命令。
    Command(crate::keymap::Action),
    /// 扩展新建文档模板（存 `extensions.templates` 下标）。
    Template(usize),
    /// 设置页与设置项（开关支持就地切换，其余直接定位到设置页）。
    Setting {
        page: crate::layout::SettingsPage,
        setting: crate::layout::Setting,
    },
}

/// 快速打开面板的结果筛选模式（用于「最近打开」及文件夹子列表模式）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PickerFilter {
    #[default]
    All,
    Recent,
    Folders,
}

/// 结果列表中一行的高度（逻辑像素）。
///
/// 取 24：容纳一行正文文字并留出上下留白，与文件树的行高相同。
pub const PICKER_ROW: f32 = 24.0;
/// 结果列表上下的留白（逻辑像素）。
///
/// 第一条与输入框下方的分隔线、最后一条与卡片底边之间留出此距离。
pub const PICKER_PAD: f32 = 6.0;
/// 文件图标左边缘到卡片左边缘的距离（逻辑像素）。
///
/// 输入框行的放大镜与结果行的文件图标在竖直方向上对齐。
pub const PICKER_ICON_X: f32 = 14.0;
/// 文字左边缘到卡片左边缘的距离（逻辑像素）。
///
/// 输入框中输入的文字与结果行的名字在竖直方向上对齐。
pub const PICKER_TEXT_X: f32 = 40.0;

/// 结果列表最多同时显示的行数（行）；结果更多时滚动。
pub const PICKER_MAX_ROWS: usize = 10;
/// 位置浮窗（定义、用法、书签）底栏的高度（逻辑像素）：显示选中项的完整路径。
pub const PLACES_FOOTER: f32 = 28.0;
/// 位置浮窗的宽度（逻辑像素）：放得下文件名、行号和一行代码；窄窗口下随编辑区收窄。
/// 选择面板与浮层里可点击的按钮部件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerPart {
    /// 最近文件夹列表第 `i` 项右侧的遗忘按钮。
    ForgetFolder(usize),
    /// 笔记库搜索卡片右上角的关闭按钮。
    CloseNoteSearch,
    /// 笔记库搜索卡片切换预览按钮。
    NotePreview,
    /// 笔记库搜索卡片切换「仅标题」按钮。
    NoteTitles,
    /// 笔记属性日历控件中的部件。
    PropertyCalendar(crate::app::preview::markdown::properties::popup::CalendarPart),
}
const PLACES_WIDTH: f32 = 720.0;
/// 位置浮窗与名字所在行之间的间距（逻辑像素）。
const PLACES_GAP: f32 = 4.0;

/// 位置浮窗关闭时的状态，淡出动画据此绘制（此时面板状态已清空）。
pub struct PlacesGhost {
    /// 列出的位置。
    pub places: editor::places::Places,
    /// 筛选后留下的条目序号。
    pub hits: Vec<usize>,
    /// 选中项在 `hits` 中的序号。
    pub selected: usize,
    /// 列表的滚动量（逻辑像素）。
    pub scroll: f32,
    /// 筛选文字。
    pub filter: String,
    /// 浮窗的位置。
    pub rect: Rect,
    /// 淡出的动画时钟。
    pub clock: Clock,
}

/// 面板高度的过渡：结果数量变化时，卡片的下边沿从原高度滑向新高度。
///
/// 时长为 [`PICKER_ANIMATION`]，缓动为 [`Clock`] 的三次缓出。
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct PickerMotion {
    /// 起始高度（逻辑像素）。
    pub(in crate::app) from: f32,
    /// 目标高度（逻辑像素）。
    pub(in crate::app) to: f32,
    /// 过渡的时钟。
    pub(in crate::app) clock: Clock,
}

impl PickerMotion {
    /// 返回此刻卡片的高度（逻辑像素）。
    pub(in crate::app) fn height(&self) -> f32 {
        self.clock.between(self.from, self.to)
    }

    /// 创建从此刻的高度滑向 `to` 的过渡。
    ///
    /// 上一段过渡 `motion` 尚未结束时，从该过渡当前的高度继续，不跳回起点；没有过渡时从
    /// 上一次的高度 `last` 开始。
    pub(in crate::app) fn toward(
        motion: Option<PickerMotion>,
        last: f32,
        to: f32,
        clock: Clock,
    ) -> PickerMotion {
        PickerMotion {
            from: motion.map_or(last, |m| m.height()),
            to,
            clock,
        }
    }
}

/// 把快速打开（`⌘P`）的查询拆成文件名和末尾的 `:行[:列]`。
///
/// 例如 `main.rs:42` 拆成（`main.rs`，`42`），`main.rs:42:7` 拆成（`main.rs`，`42:7`），
/// `:42` 拆成（空，`42`）。冒号后面的部分不是数字时不拆分。
pub(super) fn split_goto(query: &str) -> (&str, Option<&str>) {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some((head, last)) = query.rsplit_once(':') else {
        return (query, None);
    };
    if !digits(last) {
        return (query, None);
    }
    match head.rsplit_once(':') {
        Some((file, line)) if digits(line) => (file, Some(&query[file.len() + 1..])),
        _ => (head, Some(last)),
    }
}

fn absolute_picker_path(input: &str) -> Option<PathBuf> {
    if let Some(relative) = input
        .strip_prefix("~/")
        .or_else(|| input.strip_prefix("~\\"))
    {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        return Some(PathBuf::from(home).join(relative));
    }
    let path = PathBuf::from(input);
    path.is_absolute().then_some(path)
}

impl App {
    /// 返回文件列表第 `i` 行（`Picker::hits` 中的下标）路径里命中查询的字符下标，绘制时标出
    /// 这些字符；末尾的 `:行:列` 不参与匹配。
    pub(crate) fn picker_matched(&self, i: usize) -> Vec<usize> {
        let (query, _) = split_goto(self.overlays.picker.input.text());
        self.overlays
            .picker
            .hits
            .get(i)
            .map_or_else(Vec::new, |&index| {
                self.overlays.picker.index.matched(query, index)
            })
    }

    /// 打开面板；没有打开目录时在状态栏提示。
    ///
    /// 文件表由 `picker_refresh` 在需要时建立；通常已在打开目录时由 `index_folder` 预先建好。
    pub(in crate::app) fn open_picker(&mut self) {
        let selected = self
            .markdown_selected_text()
            .or_else(|| {
                let doc = self.editor.active()?;
                let selection = doc.selection;
                if selection.is_empty() || selection.to() - selection.from() >= 200 {
                    return None;
                }
                doc.text_range(selection.from(), selection.to())
            })
            .filter(|text| {
                !text.is_empty() && text.chars().count() < 200 && !text.contains(['\n', '\r'])
            });
        self.open_picker_mode(None);
        if let Some(selected) = selected {
            self.overlays.picker.input.set_text(&selected);
            self.overlays.picker.input.select_all();
            self.picker_refresh();
        }
    }

    pub(in crate::app) fn open_recent_files(&mut self) {
        if self.editor.root().is_none() {
            self.flash(plinth_i18n::t!("workspace-open-folder-first"));
            return;
        }
        self.start_picker(None, None);
        self.overlays.picker.recent_only = true;
        self.overlays.picker.filter = PickerFilter::Recent;
        self.picker_refresh();
    }

    pub(super) fn open_picker_mode(&mut self, notebook: Option<super::note_search::NoteSearch>) {
        if notebook.is_some() && self.editor.root().is_none() {
            self.flash(plinth_i18n::t!("workspace-open-folder-first"));
            return;
        }

        self.start_picker(notebook, None);
    }

    pub(in crate::app) fn start_property_picker(&mut self, popup: PropertyPopup) {
        self.activate_markdown_control(plinth_richtext::overlay::ControlOverlay::Picker, false);
        self.overlays.context_menu = None;
        self.start_picker(None, Some(popup));
    }

    fn start_picker(
        &mut self,
        notebook: Option<super::note_search::NoteSearch>,
        property: Option<PropertyPopup>,
    ) {
        self.finish_name_input();
        self.hits.picker_parts.clear();
        self.overlays.picker.places = None;
        self.overlays.picker.places_out = None;
        self.overlays.picker.folders = false;
        self.overlays.picker.languages = false;
        self.overlays.picker.themes = false;
        self.overlays.picker.theme_rows.clear();
        self.overlays.picker.recent_only = false;
        self.overlays.picker.local_history = false;
        self.overlays.picker.history_entries.clear();
        self.overlays.picker.templates = false;
        self.overlays.picker.template_entries.clear();
        self.overlays.picker.filter = PickerFilter::All;
        self.overlays.picker.heading_hits.clear();
        self.overlays.picker.folder_hits.clear();
        self.overlays.picker.unified.clear();
        self.overlays.picker.armed_confirm = None;
        self.overlays.picker.notebook = notebook;
        self.overlays.picker.open = true;
        self.overlays.picker.doc = self.editor.active().map(|d| d.id);
        if let Some(popup) = &property {
            use crate::app::preview::markdown::properties::popup::PropertyInput;
            let source = popup.input == PropertyInput::Source;
            let text = if popup.choices() { "" } else { &popup.original };
            let mut field = crate::field::TextField::with_text(text, source);
            if source {
                field.set_caret(0, false);
            } else if popup.calendar()
                && plinth_preview::markdown::properties::date_parts(text).is_some()
            {
                field.set_caret(text.len() - 2, false);
                field.set_caret(text.len(), true);
            }
            self.overlays.picker.input = field;
        } else {
            self.overlays.picker.input.set_text("");
        }
        self.overlays.picker.property = property;
        self.overlays.picker.selected = 0;
        self.overlays.picker.scroll = 0.0;
        self.focus = Focus::Picker;
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    /// 关闭面板：释放符号列表和上一次查询的命中列表，清除输入法组字，并将焦点交还编辑区。
    ///
    /// 位置浮窗关闭后淡出：按关闭时的状态再绘制 100 ms（见 [`PlacesGhost`]）。
    pub(in crate::app) fn close_picker(&mut self) {
        self.drop_symbols();
        self.overlays.picker.index.forget_query();
        self.overlays.picker.open = false;
        self.overlays.picker.notebook = None;
        if self.overlays.picker.property.take().is_some() {
            self.overlays.picker.input = crate::field::TextField::default();
        }
        self.overlays.picker.folders = false;
        self.overlays.picker.languages = false;
        self.overlays.picker.themes = false;
        self.overlays.picker.theme_rows.clear();
        self.overlays.picker.recent_only = false;
        self.overlays.picker.local_history = false;
        self.overlays.picker.history_entries.clear();
        self.overlays.picker.templates = false;
        self.overlays.picker.template_entries.clear();
        self.overlays.picker.filter = PickerFilter::All;
        self.overlays.picker.heading_hits.clear();
        self.overlays.picker.folder_hits.clear();
        self.overlays.picker.unified.clear();
        self.overlays.picker.armed_confirm = None;
        self.hits.picker_parts.clear();
        self.overlays.picker.places_in = None;
        if let Some(places) = self.overlays.picker.places.take()
            && let Some(clock) = self.clock(POPUP_OUT)
        {
            self.overlays.picker.places_out = Some(PlacesGhost {
                places,
                hits: self.overlays.picker.hits.clone(),
                selected: self.overlays.picker.selected,
                scroll: self.overlays.picker.scroll,
                filter: self.overlays.picker.input.text().to_owned(),
                rect: self.layout.picker,
                clock,
            });
        }
        self.ime.field_preedit.clear();

        if self.focus == Focus::Picker {
            self.focus = Focus::Editor;
        }

        self.relayout();
        self.request_redraw();
    }

    /// 布局完成后调用：面板的目标高度变化时，从当前高度滑向新高度；动画期间用此刻的高度
    /// 替换布局中的面板高度。
    ///
    /// `size` 为窗口尺寸。
    ///
    /// 刚打开面板、窗口大小变化时直接到位：拖动窗口时每帧尺寸都在变，动画无法跟随。
    pub(in crate::app) fn animate_picker(&mut self, size: (f32, f32)) {
        if !self.overlays.picker.open {
            self.overlays.picker.height = None;
            self.overlays.picker.motion = None;
            return;
        }

        let target = self.layout.picker.h;
        // 位置浮窗依附于触发位置，筛选时高度直接到位：卡片边沿的滑动会使列表看起来在滚动。
        if self.overlays.picker.places.is_some() || self.overlays.picker.property.is_some() {
            self.overlays.picker.motion = None;
            self.overlays.picker.height = Some((target, size));
            return;
        }
        match self.overlays.picker.height {
            Some((last, at)) if at == size && last != target => {
                let motion = self.overlays.picker.motion;
                self.overlays.picker.motion = self
                    .clock(PICKER_ANIMATION)
                    .map(|clock| PickerMotion::toward(motion, last, target, clock));
            }
            Some((_, at)) if at != size => self.overlays.picker.motion = None,
            _ => {}
        }
        self.overlays.picker.height = Some((target, size));

        if let Some(motion) = self.overlays.picker.motion {
            self.layout.picker.h = motion.height();
        }
    }

    /// 列出位置（定义、用法、书签）时，将面板改为位于名字旁边的浮窗：在名字所在行的下方，
    /// 左边缘比名字所在的列靠左 12 逻辑像素，使文件图标落在名字下方附近；下方放不下全部行、
    /// 上方空间更多时放在上方。
    ///
    /// 左右不超出编辑区，名字不在屏幕上时贴着编辑区顶部居中。
    pub(in crate::app) fn place_places(&mut self) {
        self.overlays.picker.places_bottom = None;
        let Some(places) = self
            .overlays
            .picker
            .places
            .as_ref()
            .filter(|_| self.overlays.picker.open)
        else {
            return;
        };
        let editor = self.layout.editor;
        let w = PLACES_WIDTH.min(editor.w - 24.0).max(0.0);
        let chrome = BAR_HEIGHT + 2.0 * PICKER_PAD + PLACES_FOOTER;
        let fit = |space: f32| ((space - chrome) / PICKER_ROW).floor().max(0.0) as usize;
        let wanted = self.overlays.picker.hits.len().clamp(1, PICKER_MAX_ROWS);
        let line_h = self.fonts.line_height;

        let (x, top) = self
            .anchor_point(places.anchor)
            .filter(|&(_, y)| y >= editor.y && y + line_h <= editor.bottom())
            .unwrap_or((
                editor.x + (editor.w - w) / 2.0 + 12.0,
                editor.y + 8.0 - line_h,
            ));
        let below = editor.bottom() - 8.0 - (top + line_h + PLACES_GAP);
        let above = top - PLACES_GAP - (editor.y + 8.0);
        let up = fit(below) < wanted && above > below;
        let rows = wanted.min(fit(if up { above } else { below })).max(1);
        let h = chrome + rows as f32 * PICKER_ROW;
        let right = editor.right() - SCROLLBAR_HIT - 8.0;
        let x = (x - 12.0).min(right - w).max(editor.x + 8.0).round();
        let y = if up {
            self.overlays.picker.places_bottom = Some(top - PLACES_GAP);
            top - PLACES_GAP - h
        } else {
            top + line_h + PLACES_GAP
        };
        self.layout.picker = Rect::new(x, y.round(), w, h);
    }

    /// 点了选择面板里的 `part`。
    pub(in crate::app) fn press_picker_part(&mut self, part: PickerPart) {
        match part {
            PickerPart::NoteTitles => {
                if let Some(search) = &mut self.overlays.picker.notebook {
                    search.titles_only = !search.titles_only;
                    self.picker_refresh();
                    self.request_redraw();
                }
            }
            PickerPart::NotePreview => {
                if let Some(search) = &mut self.overlays.picker.notebook {
                    search.preview = !search.preview;
                    self.request_redraw();
                }
            }
            PickerPart::CloseNoteSearch => self.close_picker(),
            PickerPart::PropertyCalendar(part) => self.press_property_calendar(part),
            PickerPart::ForgetFolder(row) => self.forget_picker_folder(row),
        }
        self.request_redraw();
    }

    /// 快速打开输入含 `#` 且不在命令/当前文件符号/跳转行模式下，检索工作区及已打开 Markdown 的标题。
    pub(crate) fn picker_lists_headings(&self) -> bool {
        let p = &self.overlays.picker;
        let text = p.input.text();
        p.open
            && self.editor.root().is_some()
            && !p.folders
            && !p.languages
            && !p.themes
            && p.places.is_none()
            && p.notebook.is_none()
            && p.property.is_none()
            && !self.picker_lists_commands()
            && !self.picker_lists_symbols()
            && !text.trim_start().starts_with(':')
            && text.contains('#')
    }

    /// 位置浮窗是否在名字上方。
    pub(crate) fn places_above(&self) -> bool {
        self.overlays.picker.places_bottom.is_some()
    }

    /// 返回当前文档中位置 `pos` 在窗口中的横坐标，以及它所在显示行的顶边纵坐标（逻辑像素）。
    pub(crate) fn anchor_point(&self, pos: usize) -> Option<(f32, f32)> {
        let doc = self.editor.active()?;
        let text = self.layout.text;
        let row = doc.row_at(pos) as f64;
        let y = text.y + (row - doc.scroll_line) as f32 * self.fonts.line_height;
        let (line, col) = doc.text().pos_to_line_col(pos);
        let cell = doc.col_to_cell(line, col, self.editor.active_tab_width());
        let x = text.x + TEXT_PAD - doc.scroll_x + cell as f32 * self.metrics.cell;
        Some((x, y))
    }

    pub(crate) fn picker_scrollbar(&self) -> Option<(Rect, f32)> {
        let picker = &self.overlays.picker;
        if !picker.open
            || picker.property.is_some()
            || picker.notebook.is_some()
            || picker.places.is_some()
            || picker.folders
            || picker.languages
            || picker.themes
            || self.picker_lists_symbols()
        {
            return None;
        }
        let list = crate::layout::PickerParts::new(self.picker_rect()).list;
        let len = if !picker.unified.is_empty() {
            picker.unified.len()
        } else {
            picker.hits.len()
        };
        let content = len as f32 * PICKER_ROW;
        (content > list.h).then_some((list, content))
    }

    /// 返回面板布局完成后的位置；动画期间高度取动画终点的高度。
    ///
    /// 滚动范围按该位置计算，不随动画逐帧变化。
    pub(crate) fn picker_rect(&self) -> Rect {
        let mut rect = self.layout.picker;
        if let Some((height, _)) = self.overlays.picker.height {
            rect.h = height;
        }
        rect
    }

    /// 按输入框中的文字重新生成结果列表，每次键入都调用。
    pub(in crate::app) fn picker_refresh(&mut self) {
        self.overlays.picker.selected = 0;
        self.overlays.picker.scroll = 0.0;
        self.overlays.picker.recent = 0;
        self.overlays.picker.armed_confirm = None;
        self.overlays.picker.unified.clear();
        if self.overlays.picker.property.is_some() {
            self.refresh_property_picker();
            return;
        }
        if self.overlays.picker.notebook.is_some() {
            self.refresh_notebook_search();
            return;
        }
        if self.overlays.picker.places.is_some() {
            self.overlays.picker.goto = None;
            self.places_refresh();
            return;
        }
        if self.overlays.picker.folders {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.folder_picker_refresh();
            return;
        }
        if self.overlays.picker.local_history {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.local_history_picker_refresh();
            return;
        }
        if self.overlays.picker.templates {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.template_picker_refresh();
            return;
        }
        if self.overlays.picker.languages {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.language_picker_refresh();
            return;
        }
        if self.overlays.picker.themes {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.theme_picker_refresh();
            return;
        }
        if self.picker_lists_symbols() {
            self.overlays.picker.goto = None;
            self.symbols_refresh();
            return;
        }
        self.drop_symbols();
        if self.picker_lists_commands() {
            self.overlays.picker.goto = None;
            self.palette_refresh();
            return;
        }
        self.overlays.picker.heading_hits.clear();
        self.overlays.picker.folder_hits.clear();

        if self.editor.root().is_some() {
            self.prepare_index();
            if self.picker_lists_headings() {
                self.overlays.picker.goto = None;
                let headings =
                    headings::search_workspace_headings(self, self.overlays.picker.input.text());
                let len = headings.len();
                self.overlays.picker.heading_hits = headings;
                self.overlays.picker.hits = (0..len).collect();
                return;
            }
        }

        let input_text = self.overlays.picker.input.text().to_owned();
        let (query, goto) = split_goto(&input_text);
        let query = query.to_owned();
        self.overlays.picker.goto = goto.map(str::to_owned);

        // 只写了 `:行` 时在当前文件内跳转，不列出结果。
        if query.trim().is_empty() && self.overlays.picker.goto.is_some() {
            self.overlays.picker.hits.clear();
            self.overlays.picker.index.forget_query();
            return;
        }

        if self.editor.root().is_some() {
            let excludes = self.effective_file_filters().1.to_vec();
            self.overlays.picker.index.set_excludes(&excludes);
            if self.overlays.picker.filter == PickerFilter::Folders {
                let folders = headings::collect_workspace_folders(self, &query);
                let len = folders.len();
                self.overlays.picker.folder_hits = folders;
                self.overlays.picker.hits = (0..len).collect();
                return;
            }
            if self.overlays.picker.recent_only
                || self.overlays.picker.filter == PickerFilter::Recent
            {
                let mut file_hits = self.overlays.picker.index.search(&query);
                let index = &self.overlays.picker.index;
                file_hits = self
                    .history
                    .files
                    .iter()
                    .filter_map(|p| index.position_of(p))
                    .filter(|i| query.trim().is_empty() || file_hits.contains(i))
                    .collect();
                self.overlays.picker.recent = file_hits.len();
                self.overlays.picker.hits = file_hits;
                return;
            }
        }

        self.refresh_unified_picker(&query);
    }

    /// 组装统一单栏 `⌘P` 面板的结果列表（文档 + 命令 + 设置，兼容空工作区与拼音/首字母检索）。
    fn refresh_unified_picker(&mut self, query: &str) {
        let trimmed = query.trim();
        let mut unified = Vec::new();
        let mut hits = Vec::new();

        if trimmed.is_empty() {
            if self.editor.root().is_some() {
                let mut file_hits = self.overlays.picker.index.search("");
                let active = self.editor.active().and_then(|d| d.path.as_deref());
                let recent: Vec<usize> = self
                    .history
                    .files
                    .iter()
                    .filter(|p| Some(p.as_path()) != active)
                    .filter_map(|p| self.overlays.picker.index.position_of(p))
                    .collect();
                file_hits.retain(|i| !recent.contains(i));
                self.overlays.picker.recent = recent.len();
                for &idx in &recent {
                    if unified.len() >= plinth_editor::PICKER_MAX_RESULTS {
                        break;
                    }
                    unified.push(UnifiedHit::RecentFile(idx));
                    hits.push(idx);
                }
                for &idx in &file_hits {
                    if unified.len() >= plinth_editor::PICKER_MAX_RESULTS {
                        break;
                    }
                    unified.push(UnifiedHit::File(idx));
                    hits.push(idx);
                }
            } else {
                // 无工作区时依然可直接从 ⌘P 启动常用命令与设置。
                let mut seen = Vec::new();
                for &action in &self.history.commands {
                    if self.action_available(action) && !seen.contains(&action) {
                        seen.push(action);
                    }
                }
                for &action in crate::app::palette() {
                    if seen.len() >= 10 {
                        break;
                    }
                    if self.action_available(action) && !seen.contains(&action) {
                        seen.push(action);
                    }
                }
                for action in seen {
                    hits.push(unified.len());
                    unified.push(UnifiedHit::Command(action));
                }
                for (page, setting) in [
                    (
                        crate::layout::SettingsPage::Appearance,
                        crate::layout::Setting::Theme,
                    ),
                    (
                        crate::layout::SettingsPage::Editor,
                        crate::layout::Setting::WordWrap,
                    ),
                    (
                        crate::layout::SettingsPage::Keys,
                        crate::layout::Setting::KeySearch,
                    ),
                ] {
                    hits.push(unified.len());
                    unified.push(UnifiedHit::Setting { page, setting });
                }
            }
            self.overlays.picker.hits = hits;
            self.overlays.picker.unified = unified;
            return;
        }

        // 1. 匹配的文档（含英文路径与中文拼音/首字母兜底）。
        if self.editor.root().is_some() {
            let mut file_hits = self.overlays.picker.index.search(query);
            let q = crate::app::input::palette::needle(trimmed);
            if !q.is_empty() && file_hits.len() < 16 {
                let mut extra: Vec<(u32, usize)> = (0..self.overlays.picker.index.len())
                    .filter(|i| !file_hits.contains(i))
                    .filter_map(|i| {
                        let file = self.overlays.picker.index.file(i)?;
                        let score =
                            crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, file.path)?;
                        Some((score, i))
                    })
                    .collect();
                extra.sort_unstable();
                for (_, i) in extra {
                    file_hits.push(i);
                    if file_hits.len() >= 24 {
                        break;
                    }
                }
            }
            file_hits.truncate(24);
            for idx in file_hits {
                unified.push(UnifiedHit::File(idx));
                hits.push(idx);
            }
        }

        // 无 `:line` 跳转后缀时追加匹配的命令与设置项。
        if self.overlays.picker.goto.is_none() {
            let palette_list = crate::app::palette();
            let mut cmd_count = 0usize;
            for ci in crate::app::input::palette::search_palette(trimmed) {
                let Some(&action) = palette_list.get(ci) else {
                    continue;
                };
                if !self.action_available(action) {
                    continue;
                }
                hits.push(unified.len());
                unified.push(UnifiedHit::Command(action));
                cmd_count += 1;
                if cmd_count >= 8 {
                    break;
                }
            }

            if self.extensions_enabled() && !self.extensions.templates.is_empty() {
                let q = crate::app::input::palette::needle(trimmed);
                if !q.is_empty() {
                    let mut tpl_hits: Vec<(u32, usize)> = self
                        .extensions
                        .templates
                        .iter()
                        .enumerate()
                        .filter_map(|(i, tpl)| {
                            let score = [tpl.title.as_str(), tpl.extension_id.as_str()]
                                .into_iter()
                                .filter_map(|s| {
                                    crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, s)
                                })
                                .min()?;
                            Some((score, i))
                        })
                        .collect();
                    tpl_hits.sort_unstable();
                    for (_, ti) in tpl_hits.into_iter().take(4) {
                        hits.push(unified.len());
                        unified.push(UnifiedHit::Template(ti));
                    }
                }
            }

            for (page, setting) in self.search_unified_settings(trimmed, 8) {
                hits.push(unified.len());
                unified.push(UnifiedHit::Setting { page, setting });
            }
        }

        self.overlays.picker.hits = hits;
        self.overlays.picker.unified = unified;
    }

    fn search_unified_settings(
        &self,
        query: &str,
        limit: usize,
    ) -> Vec<(crate::layout::SettingsPage, crate::layout::Setting)> {
        let q = crate::app::input::palette::needle(query);
        if q.is_empty() {
            return Vec::new();
        }
        let lower = query.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let mut scored: Vec<(
            u32,
            usize,
            usize,
            crate::layout::SettingsPage,
            crate::layout::Setting,
        )> = Vec::new();
        let mut seen = Vec::new();
        for (page_i, page) in
            crate::layout::SettingsPage::listed(self.settings_modules()).enumerate()
        {
            let page_title = page.title();
            let page_lower = page_title.to_lowercase();
            let mut item_i = 0usize;
            for section in page.sections() {
                let group_lower = section.title.unwrap_or_default().to_lowercase();
                for setting in section.items {
                    item_i += 1;
                    if setting.is_sync_form_input() || seen.contains(&setting) {
                        continue;
                    }
                    let label_score =
                        crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, setting.label());
                    let desc_score = setting
                        .description()
                        .and_then(|d| crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, d))
                        .map(|s| s + 250);
                    let page_score =
                        crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, page_title)
                            .map(|s| s + 350);
                    let debug_key = format!("{setting:?}");
                    let key_score =
                        crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, &debug_key)
                            .map(|s| s + 150);
                    let word_score = (!words.is_empty()
                        && words.iter().all(|w| {
                            page_lower.contains(w) || group_lower.contains(w) || setting.matches(w)
                        }))
                    .then_some(400);
                    let Some(best) = [label_score, desc_score, page_score, key_score, word_score]
                        .into_iter()
                        .flatten()
                        .min()
                    else {
                        continue;
                    };
                    seen.push(setting);
                    scored.push((best, page_i, item_i, page, setting));
                }
            }
        }
        scored.sort_unstable_by_key(|entry| (entry.0, entry.1, entry.2));
        scored
            .into_iter()
            .take(limit)
            .map(|(_, _, _, page, setting)| (page, setting))
            .collect()
    }

    /// 是否应显示「正在索引文件…」：首次建立文件表且还没有可列出的文件时为 `true`。
    ///
    /// 重新遍历目录时旧表仍然存在，继续列出旧表中的结果（面板高度也按这些结果计算），
    /// 避免只显示一行文字而下方留出大片空白。
    pub(crate) fn picker_indexing(&self) -> bool {
        !self.overlays.picker.index.is_ready() && self.overlays.picker.index.is_empty()
    }

    /// 打开目录之后，在后台建立 `⌘P` 面板的文件表，使第一次按 `⌘P` 时即可列出文件。
    ///
    /// 目录处于监视状态时，文件表建好后随变化增量更新，不需要重新遍历。建表耗时：大目录约
    /// 1 至 2 秒，整个主目录约 3 秒以上。基准测试模式和没有事件循环时不建立，
    /// 避免干扰启动耗时和内存的测量。
    pub(super) fn index_folder(&mut self) {
        if !self.frame.bench.silent() && self.link.proxy.is_some() {
            self.prepare_index();
        }
    }

    /// 在列出文件之前确保文件表可用。
    ///
    /// 打开的目录还没有文件表，或窗口失去过焦点（文件可能被增删，`Picker::stale`）时，
    /// 在后台建立新表。
    pub(in crate::app) fn prepare_index(&mut self) {
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };

        if self.overlays.picker.stale && self.overlays.picker.index.root() == Some(root.as_path()) {
            self.picker_invalidate();
        }

        if !self
            .overlays
            .picker
            .index
            .covers(&root, &self.extra_folders())
        {
            self.overlays.picker.index.cancel();
            self.build_index(&root);
        }
    }

    /// 后台的文件表建好后调用：换用新表。
    ///
    /// 面板打开时按新表重新列出结果，并保持原来选中的文件（用户可能已用 `↓` 选好，正要按 `↩`）；
    /// 新表中没有该文件时才回到第一条。
    pub(in crate::app) fn picker_indexed(&mut self) {
        // 结果下标只对旧表有效，换表之前先按旧表取出选中项的路径。
        let selected = self
            .overlays
            .picker
            .hits
            .get(self.overlays.picker.selected)
            .and_then(|&i| self.overlays.picker.index.absolute(i));

        if !self.overlays.picker.index.poll() {
            return;
        }

        let files = self.overlays.picker.property.is_none()
            && !self.picker_lists_commands()
            && !self.picker_lists_symbols()
            && !self.overlays.picker.folders
            && !self.overlays.picker.languages
            && !self.overlays.picker.themes;
        if self.overlays.picker.open && files && self.overlays.picker.places.is_none() {
            let scroll = self.overlays.picker.scroll;
            self.picker_refresh();

            let at = selected
                .and_then(|path| self.overlays.picker.index.position_of(&path))
                .and_then(|position| {
                    self.overlays
                        .picker
                        .hits
                        .iter()
                        .position(|&i| i == position)
                });
            if let Some(at) = at {
                self.overlays.picker.selected = at;
                self.overlays.picker.scroll = scroll;
                self.picker_reveal();
            }
        }
        self.request_redraw();
    }

    /// 把当前文件记入最近打开列表，供 `⌘P` 面板的「最近打开」使用。
    pub(super) fn note_recent_file(&mut self) {
        // 最多记录的文件数（个）：取一屏行数 `PICKER_MAX_ROWS` 的 3 倍。
        const MAX_RECENT_FILES: usize = 30;

        let Some(path) = self.editor.active().and_then(|d| d.path.clone()) else {
            return;
        };
        self.history.files.retain(|p| *p != path);
        self.history.files.insert(0, path);
        self.history.files.truncate(MAX_RECENT_FILES);
    }

    /// 上下移动选中项，`down` 为 `true` 时向下；到达两端后停止，不绕回。
    pub(in crate::app) fn picker_move(&mut self, down: bool) {
        if self.overlays.picker.hits.is_empty() {
            return;
        }

        if let Some(search) = &mut self.overlays.picker.notebook {
            search.keyboard_mouse = self.pointer.mouse;
        }
        let last = self.overlays.picker.hits.len() - 1;
        self.overlays.picker.default = None;
        self.overlays.picker.armed_confirm = None;
        self.overlays.picker.selected = if down {
            (self.overlays.picker.selected + 1).min(last)
        } else {
            self.overlays.picker.selected.saturating_sub(1)
        };

        self.picker_reveal();
        if self.picker_lists_symbols() {
            self.symbols_preview();
        }
        if !self.picker_lists_symbols() && self.picker_backdrop_eligible() {
            self.request_overlay_redraw();
        } else {
            self.request_redraw();
        }
    }

    /// 滚动结果列表，使选中项进入可见范围。
    pub(in crate::app) fn picker_reveal(&mut self) {
        let parts = picker_parts(self, self.picker_rect());
        let height = parts.list.h;
        if height <= 0.0 {
            return;
        }

        let top = self.overlays.picker.selected as f32 * parts.row_height;
        self.overlays.picker.scroll = scroll_to_show(
            self.overlays.picker.scroll,
            top,
            top + parts.row_height,
            height,
        );
    }

    /// 确认选中项。
    ///
    /// 文件列表中打开选中的文件（已有标签则切换过去，否则新开一个）；命令面板中执行选中的命令；
    /// 符号列表和位置列表中跳转到选中的位置；最近目录列表中打开选中的目录。
    pub(in crate::app) fn picker_accept(&mut self) {
        if self.overlays.picker.property.is_some() {
            self.accept_property_picker();
            return;
        }
        if self.overlays.picker.notebook.is_some() {
            self.accept_notebook_search();
            return;
        }
        if self.overlays.picker.places.is_some() {
            self.places_accept();
            return;
        }
        if self.overlays.picker.folders {
            self.folder_picker_accept();
            return;
        }
        if self.overlays.picker.local_history {
            self.local_history_picker_accept();
            return;
        }
        if self.overlays.picker.templates {
            self.template_picker_accept();
            return;
        }
        if self.overlays.picker.languages {
            self.language_picker_accept();
            return;
        }
        if self.overlays.picker.themes {
            self.theme_picker_accept();
            return;
        }
        if self.picker_lists_commands() {
            self.palette_accept();
            return;
        }
        if self.picker_lists_symbols() {
            self.symbols_accept();
            return;
        }
        if self.picker_lists_headings() {
            if let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected)
                && let Some(hit) = self.overlays.picker.heading_hits.get(idx).cloned()
            {
                self.close_picker();
                self.open_path_then(&hit.path, move |app| {
                    app.goto_line(&format!("{}:{}", hit.line + 1, hit.col + 1));
                });
            }
            self.request_redraw();
            return;
        }
        if self.overlays.picker.filter == PickerFilter::Folders {
            if let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected)
                && let Some((dir, _)) = self.overlays.picker.folder_hits.get(idx).cloned()
            {
                self.close_picker();
                if self.notebook_sidebar() {
                    self.browse_library_folder(dir, Focus::Editor);
                } else {
                    self.set_sidebar(true);
                    if let Some(ws) = &mut self.editor.workspace {
                        ws.reveal(&dir);
                    }
                    self.relayout();
                    self.request_redraw();
                }
            }
            return;
        }
        let input = self.overlays.picker.input.text().trim();
        if !self.overlays.picker.recent_only {
            let (path, goto) = split_goto(input);
            let direct = absolute_picker_path(input)
                .filter(|p| self.may_be_file(p))
                .map(|path| (path, None))
                .or_else(|| absolute_picker_path(path).map(|path| (path, goto.map(str::to_owned))));
            if let Some((path, goto)) = direct {
                if self.may_be_file(&path) {
                    self.close_picker();
                    self.open_path_then(&path, move |app| {
                        if let Some(goto) = goto {
                            app.goto_line(&goto);
                        }
                    });
                } else {
                    self.flash(plinth_i18n::t!("workspace-picker-path-not-found"));
                }
                return;
            }
        }
        let selected = self.overlays.picker.selected;
        if let Some(hit) = self.overlays.picker.unified.get(selected).copied() {
            match hit {
                UnifiedHit::RecentFile(index) | UnifiedHit::File(index) => {
                    let goto = self.overlays.picker.goto.take();
                    if let Some(path) = self.overlays.picker.index.absolute(index) {
                        self.close_picker();
                        self.open_path_then(&path, move |app| {
                            if let Some(goto) = goto {
                                app.goto_line(&goto);
                            }
                        });
                    }
                }
                UnifiedHit::Command(action) => {
                    if crate::app::input::palette::action_requires_confirm(action)
                        && self.overlays.picker.armed_confirm != Some(selected)
                    {
                        self.overlays.picker.armed_confirm = Some(selected);
                        self.request_redraw();
                        return;
                    }
                    self.overlays.picker.armed_confirm = None;
                    self.close_picker();
                    self.history.commands.retain(|&a| a != action);
                    self.history.commands.insert(0, action);
                    self.history.commands.truncate(5);
                    self.run_action(action);
                }
                UnifiedHit::Template(ti) => {
                    if let Some(tpl) = self.extensions.templates.get(ti).cloned() {
                        self.close_picker();
                        self.new_file_from_template(&tpl.content);
                    }
                }
                UnifiedHit::Setting { page, setting } => {
                    if setting.control() == crate::layout::SettingControl::Switch {
                        self.settings_toggle(setting);
                        let state = if self.switch_on(setting) {
                            plinth_i18n::t!("workspace-picker-setting-on")
                        } else {
                            plinth_i18n::t!("workspace-picker-setting-off")
                        };
                        self.close_picker();
                        self.flash(plinth_i18n::t!(
                            "workspace-picker-setting-toggled",
                            label = setting.label(),
                            state = state
                        ));
                    } else {
                        self.close_picker();
                        self.open_settings_page(Some(page));
                        self.settings_open_result(setting);
                    }
                }
            }
            self.request_redraw();
            return;
        }
        let goto = self.overlays.picker.goto.take();
        let path = self
            .overlays
            .picker
            .hits
            .get(self.overlays.picker.selected)
            .and_then(|&index| self.overlays.picker.index.absolute(index));

        match (path, goto) {
            (Some(path), goto) => {
                self.close_picker();
                self.open_path_then(&path, move |app| {
                    if let Some(goto) = goto {
                        app.goto_line(&goto);
                    }
                });
            }
            // 只写了 `:行` 时，在当前文件内跳转。
            (None, Some(goto)) if self.editor.active.is_some() => {
                self.close_picker();
                self.focus = Focus::Editor;
                self.goto_line(&goto);
            }
            (None, _) => return,
        }

        self.request_redraw();
    }

    /// 通知文件表：`paths` 中的路径在本程序内被新建、删除、改名或另存为。
    ///
    /// 文件表在后台只更新这几项，不等待目录监视的通知，也不重新遍历整个目录。
    pub(in crate::app) fn picker_touched(&mut self, paths: Vec<PathBuf>) {
        self.overlays.picker.index.apply(plinth_editor::Changes {
            paths,
            rescan: false,
        });
    }

    /// 让文件表失效并重新遍历整个目录。
    ///
    /// 用户点击刷新目录，或没有监视目录时需要使用 `⌘P`，都会调用。
    pub(super) fn picker_invalidate(&mut self) {
        self.overlays.picker.stale = false;
        let Some(root) = self.overlays.picker.index.root().map(Path::to_path_buf) else {
            return;
        };

        self.build_index(&root);

        if self.overlays.picker.open {
            self.picker_refresh();
        }
    }

    /// 在后台为 `root` 建立文件表，建好后发送 [`UserEvent::Indexed`]。
    ///
    /// 已有旧表时保留旧表，新表建好之前面板仍可使用，不会变空。测试中没有事件循环，同步建立。
    fn build_index(&mut self, root: &Path) {
        let extra = self.extra_folders();
        let Some(proxy) = self.link.proxy.clone() else {
            self.overlays.picker.index = FileIndex::collect_now_with(root, &extra);
            return;
        };
        if self.overlays.picker.index.covers(root, &extra) {
            self.overlays.picker.index.refresh();
        } else {
            self.overlays.picker.index = FileIndex::spawn_with(root, &extra, move || {
                let _ = proxy.send_event(UserEvent::Indexed);
            });
        }
    }

    /// `⌘P`、笔记库搜索或属性弹层稳定打开、且下方主区不会随面板交互变化时返回 `true`，
    /// 允许复用底层静态主区快照（[`FrameState::backdrop`]），仅重绘浮层卡片本身。
    pub(crate) fn picker_backdrop_eligible(&self) -> bool {
        let p = &self.overlays.picker;
        p.open
            && p.places.is_none()
            && p.symbols.is_none()
            && p.card.motion.is_none()
            && p.places_out.is_none()
            && self.bars.goto_input.is_none()
            && self.overlays.form_dialog.is_none()
            && self.overlays.alert.is_none()
            && self.popup().is_none()
            && !self.settings.open
            && self.settings.motion.is_none()
            && self.notice.text.is_none()
            && self.notice.leaving.is_none()
            && self.hits.conflict_card.is_none()
            && !self.dragging()
    }
}

/// 返回卡片 `card` 的各部件：列出位置（定义、用法、书签）时是带底栏的位置浮窗，否则是快速
/// 打开面板。
///
/// 绘制、点击和滚动都用这里的几何。
pub(crate) fn picker_parts(app: &App, card: Rect) -> PickerParts {
    if let Some(property) = &app.overlays.picker.property {
        property.parts(card)
    } else if let Some(search) = &app.overlays.picker.notebook {
        super::note_search::search_parts(card, search.preview)
    } else if app.overlays.picker.places.is_some() {
        PickerParts::places(card)
    } else {
        PickerParts::new(card)
    }
}

/// One selectable theme entry in the installed themes quick-switcher.
#[derive(Clone, Debug)]
pub(crate) struct ThemePickerRow {
    /// Whether this theme targets the dark appearance.
    pub(crate) dark: bool,
    /// Custom/extension theme index when not built-in.
    pub(crate) custom_index: Option<usize>,
    /// Built-in theme index within `ThemeRegistry::builtins(dark)` when built-in.
    pub(crate) builtin_index: Option<usize>,
    /// Stable theme identifier.
    pub(crate) id: String,
    /// Human-readable theme display name.
    pub(crate) name: String,
}

/// 快速打开面板与位置浮窗的状态：文件索引、查询、结果列表，以及符号、位置、分支等列表模式。
pub struct Picker {
    /// 工作区中各文件的路径与匹配用的索引。
    pub(crate) index: FileIndex,
    /// 快速打开面板是否打开。
    pub(crate) open: bool,
    /// 面板打开时的当前文档；当前文档变化后关闭面板（见 `relayout`）。
    pub(crate) doc: Option<DocumentId>,
    /// 快速打开面板中的查询输入。
    pub(crate) input: TextField,
    pub(crate) notebook: Option<super::note_search::NoteSearch>,
    pub(crate) notebook_cache: super::note_search::CachedNoteIndex,
    pub(crate) property: Option<PropertyPopup>,
    /// 当前查询命中的文件索引下标。
    pub(crate) hits: Vec<usize>,
    /// 统一 `⌘P` 面板的结果明细（文档、命令、模板、设置）；专用子列表时为空。
    pub(crate) unified: Vec<UnifiedHit>,
    /// 危险操作二次回车确认已解锁的行号。
    pub(crate) armed_confirm: Option<usize>,
    /// 当前选中的结果在 `Picker::hits` 中的序号（从 0 起）。
    pub(crate) selected: usize,
    /// 分支选择器打开时自动选中的行（`Picker::selected` 的值）；移动选中项或输入查询后为 `None`。
    ///
    /// 自动选中的行不一定是当前分支：只列出最近使用的分支时，默认选中上一个用过的分支，
    /// 回车即切回。该行因此以浅色底显示，避免强调色底被误认为当前分支；当前分支由行首的对勾标出。
    pub(crate) default: Option<usize>,
    /// 结果开头属于「最近打开」的条数（未输入查询时列在最前面）。
    pub(crate) recent: usize,
    pub(crate) recent_only: bool,
    pub(crate) filter: PickerFilter,
    pub(crate) heading_hits: Vec<HeadingHit>,
    pub(crate) folder_hits: Vec<(PathBuf, String)>,
    /// 查询末尾的 `:行` 或 `:行:列`，打开文件后跳转到该位置。
    pub(crate) goto: Option<String>,
    /// 是否需要在下次打开 ⌘P 时于后台重新扫描文件表。
    ///
    /// 目录监视不可用时，窗口重新获得焦点后目录内容可能已有增删。
    pub(crate) stale: bool,
    /// 结果列表的滚动位置（像素）。
    pub(crate) scroll: f32,
    /// 在快速打开中输入 `@` 时列出的当前文件的符号。
    pub(crate) symbols: Option<crate::app::editor::symbols::SymbolList>,
    /// 转到定义找到多个位置时，卡片中列出的位置。
    pub(crate) places: Option<crate::app::editor::places::Places>,
    /// 面板是否列出最近打开的目录（`⌃R`）；为真时 `Picker::hits` 是最近列表中的下标。
    pub(crate) folders: bool,
    /// 面板是否列出语言（更改文件的语言）；为真时 `Picker::hits` 的含义见
    /// `status::language_picker::LanguageRow::of`。
    pub(crate) languages: bool,
    /// Whether the picker is listing installed themes (`ThemePickerRow` in `theme_rows`).
    pub(crate) themes: bool,
    /// Snapshot of installed themes populated while `themes` is true.
    pub(crate) theme_rows: Vec<ThemePickerRow>,
    /// 面板是否列出当前文档的本地版本历史快照。
    pub(crate) local_history: bool,
    /// 当前加载的本地版本历史条目，`Picker::hits` 保存筛选后的下标。
    pub(crate) history_entries: Vec<super::local_history::HistorySnapshot>,
    /// 面板是否列出新建笔记模板。
    pub(crate) templates: bool,
    /// 当前加载的新建笔记模板条目，`Picker::hits` 保存筛选后的下标。
    pub(crate) template_entries: Vec<super::templates::TemplateEntry>,
    /// ⌘P 面板上次排版时的高度，以及当时的窗口大小。
    pub(crate) height: Option<(f32, (f32, f32))>,
    pub(in crate::app) motion: Option<PickerMotion>,
    /// `⌘P` 面板出现、消失的动画。
    pub(crate) card: crate::app::animation::CardFx,
    /// 位置浮窗（定义、用法、书签）位于名字上方时浮窗底边的纵坐标。
    ///
    /// 高度变化时底边保持不动、顶边移动；浮窗位于下方或未打开时为 `None`。
    pub(in crate::app) places_bottom: Option<f32>,
    /// 位置浮窗中尚未累计满一行的滚轮滚动量（逻辑像素）；浮窗按整行滚动。
    pub(in crate::app) places_wheel: f32,
    /// 位置浮窗出现的动画（滑出并淡入）；动画结束后为 `None`。
    pub(crate) places_in: Option<crate::app::animation::Clock>,
    /// 位置浮窗关闭后的淡出状态；不在淡出时为 `None`。
    pub(crate) places_out: Option<PlacesGhost>,
}

impl Default for Picker {
    fn default() -> Self {
        Picker {
            index: FileIndex::default(),
            open: false,
            doc: None,
            input: TextField::default(),
            notebook: None,
            notebook_cache: Default::default(),
            property: None,
            hits: Vec::new(),
            unified: Vec::new(),
            armed_confirm: None,
            selected: 0,
            default: None,
            recent: 0,
            recent_only: false,
            filter: PickerFilter::All,
            heading_hits: Vec::new(),
            folder_hits: Vec::new(),
            goto: None,
            stale: false,
            scroll: 0.0,
            symbols: None,
            places: None,
            folders: false,
            languages: false,
            themes: false,
            theme_rows: Vec::new(),
            local_history: false,
            history_entries: Vec::new(),
            templates: false,
            template_entries: Vec::new(),
            height: None,
            motion: None,
            card: Default::default(),
            places_bottom: None,
            places_wheel: 0.0,
            places_in: None,
            places_out: None,
        }
    }
}
