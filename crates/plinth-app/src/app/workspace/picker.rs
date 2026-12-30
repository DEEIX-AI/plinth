//! 快速打开面板（`⌘P`）：面板的开关、查询、选择，以及最近打开的文件。
//!
//! 输入框内容以 `>` 开头时进入命令面板（见 `palette.rs`），以 `@` 开头时列出当前文件的符号。

use super::*;
use crate::app::preview::markdown::properties::popup::PropertyPopup;
use crate::layout::PickerParts;

mod dialog;
mod headings;
#[cfg(test)]
mod passage_tests;
mod quick;
pub(crate) use dialog::is_ephemeral_temp_path;
pub(crate) use headings::HeadingHit;
pub(crate) use quick::QuickHit;

/// 快速打开面板的结果筛选模式（用于「最近打开」及文件夹子列表模式）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PickerFilter {
    #[default]
    All,
    Recent,
    Folders,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchField {
    #[default]
    All,
    Name,
    Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchGroup {
    Recent,
    Documents,
    Attachments,
    Workspaces,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SearchScope {
    #[default]
    CurrentWorkspace,
    Folder(String),
    AllWorkspaces,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModifiedFilter {
    Days7,
    Days30,
}

impl ModifiedFilter {
    pub const fn seconds(self) -> u64 {
        match self {
            Self::Days7 => 7 * 86_400,
            Self::Days30 => 30 * 86_400,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct WikiLinkChoice {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) title_key: String,
    pub(crate) folder: String,
}

pub(crate) struct SearchSection {
    pub row: usize,
    pub group: SearchGroup,
    pub more: bool,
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
    /// 笔记属性日历控件中的部件。
    PropertyCalendar(crate::app::preview::markdown::properties::popup::CalendarPart),
    /// 产品化搜索弹框：主搜索输入框区域（点击聚焦并定位光标，悬停显示文本 I-beam 光标）。
    SearchInput,
    /// 产品化搜索弹框：清空搜索词按钮。
    ClearSearchInput,
    /// 产品化搜索弹框：展开或收起筛选栏。
    ToggleFilterBar,
    /// 产品化搜索弹框：切换「仅搜索标题」。
    ToggleTitleOnly,
    /// 产品化搜索弹框：展开或收起 `+ 筛选` 菜单。
    ToggleAddFilterMenu,
    /// 产品化搜索弹框：设置修改时间筛选。
    SetModifiedFilter(Option<ModifiedFilter>),
    /// 产品化搜索弹框：清除文件类型筛选。
    ClearSearchType,
    /// 产品化搜索弹框：清除修改时间筛选。
    ClearModifiedFilter,
    #[cfg_attr(not(test), allow(dead_code, reason = "used by search mode tests"))]
    SearchField(SearchField),
    ToggleQuickPreview,
    SearchType(Option<SearchGroup>),
    /// 产品化搜索弹框：展开/收起文件夹范围下拉菜单。
    ToggleFolderDropdown,
    /// 产品化搜索弹框：清除当前限定的范围并回到当前工作区。
    ClearFolderScope,
    /// 产品化搜索弹框：范围下拉气泡中选择当前工作区。
    SelectScopeCurrent,
    /// 产品化搜索弹框：范围下拉气泡中选择全部工作区。
    SelectScopeAllWorkspaces,
    /// 产品化搜索弹框：子文件夹下拉气泡顶部搜索框（点击保持下拉框开启）。
    FolderDropdownInput,
    /// 产品化搜索弹框：子文件夹下拉气泡内部空白处（阻止冒泡关闭）。
    FolderDropdownNoop,
    /// 产品化搜索弹框：点击弹出框其余区域关闭子文件夹下拉气泡。
    DismissFolderDropdown,
    /// 产品化搜索弹框：选中子文件夹下拉气泡中的第 `i` 个子目录（从 0 起）。
    SelectFolderOption(usize),
    /// 产品化搜索弹框：展开或收起子文件夹树节点第 `i` 项。
    ToggleFolderNode(usize),
    /// 产品化搜索弹框：右侧预览卡片复制路径。
    PreviewCopyPath,
    /// 产品化搜索弹框：右侧预览卡片在编辑器中打开。
    PreviewOpen,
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
    /// 打开快速打开面板；没有目录时从工作区列表与最近文件中检索。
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

    /// 综合结果使用两行，专用命令、符号选择器仍使用紧凑行高。
    pub(in crate::app) fn compact_picker_row_height(&self) -> f32 {
        let picker = &self.overlays.picker;
        if picker.is_folders()
            || picker.is_wiki_links()
            || (picker.is_search()
                && picker.places.is_none()
                && picker.property.is_none()
                && picker.filter != PickerFilter::Folders
                && !self.picker_lists_commands()
                && !self.picker_lists_symbols()
                && !self.picker_lists_headings())
        {
            crate::layout::SEARCH_LOCATION_ROW_H
        } else {
            PICKER_ROW
        }
    }

    pub(in crate::app) fn open_recent_files(&mut self) {
        if self.editor.root().is_none() {
            self.flash(plinth_i18n::t!("workspace-open-folder-first"));
            return;
        }
        self.start_picker(None);
        self.overlays.picker.filter = PickerFilter::Recent;
        self.picker_refresh();
    }

    pub(in crate::app) fn open_picker_for_notes(&mut self) {
        if self.editor.root().is_none() {
            self.flash(plinth_i18n::t!("workspace-open-folder-first"));
            return;
        }
        self.enter_picker(PickerMode::Search);
        self.overlays.picker.height = None;
        self.overlays.picker.motion = None;
        self.overlays.picker.search_field = SearchField::All;
        self.overlays.picker.search_type = Some(SearchGroup::Documents);
        self.overlays.picker.search_scope = SearchScope::CurrentWorkspace;
        self.overlays.picker.filters_open = true;
        if self.product_search_shows_filters() && self.state.quick_search_preview {
            self.ensure_notebook_search_cache();
        }
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    pub(super) fn open_picker_mode(&mut self, _legacy: Option<()>) {
        self.start_picker(None);
    }

    pub(in crate::app) fn start_property_picker(&mut self, popup: PropertyPopup) {
        self.activate_markdown_control(plinth_richtext::overlay::ControlOverlay::Picker, false);
        self.overlays.context_menu = None;
        self.start_picker(Some(popup));
    }

    // 切换子面板和关闭共用清理路径。文件索引、笔记索引和关闭动画跨次复用。
    fn reset_picker_state(&mut self) {
        self.drop_symbols();
        self.hits.picker_parts.clear();
        self.ime.field_preedit.clear();
        let picker = &mut self.overlays.picker;
        picker.index.forget_query();
        picker.mode = PickerMode::Search;
        picker.property = None;
        picker.places = None;
        picker.places_in = None;
        picker.doc = None;
        picker.input = TextField::default();
        picker.hits.clear();
        picker.commands.clear();
        picker.template_target = None;
        picker.command_rows_pending = false;
        picker.quick.clear();
        picker.quick_pin = None;
        picker.cancel_body_search();
        picker.passage_jump = None;
        picker.default = None;
        picker.goto = None;
        picker.filter = PickerFilter::All;
        picker.heading_hits.clear();
        picker.folder_hits.clear();
        picker.locations.clear();
        picker.armed_confirm = None;
        picker.search_field = SearchField::All;
        picker.search_type = None;
        picker.modified_filter = None;
        picker.filters_open = false;
        picker.add_filter_menu = None;
        picker.sections.clear();
        picker.search_scope = SearchScope::CurrentWorkspace;
        picker.folder_dropdown_open = false;
        picker.folder_query.set_text("");
        picker.folder_options.clear();
        picker.folder_expanded.clear();
        picker.folder_selected = 0;
        picker.folder_scroll = 0.0;
        picker.preview_scroll = 0.0;
        picker.preview_cache = None;
        picker.preview_copied = None;
        picker.indexing_delay = IndexingDelay::Idle;
        picker.pending_files = None;
        picker.modified = None;
    }

    pub(in crate::app) fn enter_picker(&mut self, mode: PickerMode) {
        self.finish_name_input();
        self.reset_picker_state();
        // 在打开面板时获取快照，输入时只匹配候选。清空历史后不会再回退到已注册的目录。
        if matches!(mode, PickerMode::Search) {
            self.overlays.picker.locations = self.quick_locations();
            self.overlays.picker.template_target = self.plugin_template_target();
        }
        let picker = &mut self.overlays.picker;
        picker.mode = mode;
        picker.places_out = None;
        picker.open = true;
        picker.doc = self.editor.active().map(|d| d.id);
        self.focus = Focus::Picker;
    }

    fn start_picker(&mut self, property: Option<PropertyPopup>) {
        self.enter_picker(PickerMode::Search);
        let is_plain_picker = property.is_none();
        if is_plain_picker && self.writing_workspace() {
            self.overlays.picker.height = None;
            self.overlays.picker.motion = None;
        }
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
        }
        self.overlays.picker.property = property;
        if is_plain_picker && self.product_search_shows_filters() && self.state.quick_search_preview
        {
            self.ensure_notebook_search_cache();
        }
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    /// 优先收起二级筛选浮层；没有打开的浮层时关闭搜索弹窗。
    pub(in crate::app) fn dismiss_picker_or_popover(&mut self) {
        if self.overlays.picker.dismiss_active_popover() {
            self.request_redraw();
            return;
        }
        self.close_picker();
    }

    /// 关闭面板：释放符号列表和上一次查询的命中列表，清除输入法组字，并将焦点交还编辑区。
    ///
    /// 位置浮窗关闭后淡出：按关闭时的状态再绘制 100 ms（见 [`PlacesGhost`]）。
    pub(in crate::app) fn close_picker(&mut self) {
        self.overlays.picker.open = false;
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
        self.reset_picker_state();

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
        // 位置浮窗、属性弹出面板与居中搜索对话框固定尺寸直接到位，避免筛选时卡片高度跳动。
        if self.overlays.picker.places.is_some()
            || self.overlays.picker.property.is_some()
            || self.product_search_dialog()
        {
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
            PickerPart::SearchInput => {}
            PickerPart::PropertyCalendar(part) => self.press_property_calendar(part),
            PickerPart::ForgetFolder(row) => self.forget_picker_folder(row),
            PickerPart::ClearSearchInput => {
                self.overlays.picker.input.set_text("");
                self.picker_refresh();
            }
            PickerPart::ToggleFilterBar => {
                let p = &mut self.overlays.picker;
                p.filters_open = !p.filters_open;
                if !p.filters_open {
                    p.dismiss_active_popover();
                }
                self.relayout();
                self.picker_reveal();
            }
            PickerPart::ToggleTitleOnly => {
                let p = &mut self.overlays.picker;
                p.search_field = if p.search_field == SearchField::Name {
                    SearchField::All
                } else {
                    SearchField::Name
                };
                self.picker_refresh();
            }
            PickerPart::ToggleAddFilterMenu => {
                let p = &mut self.overlays.picker;
                p.folder_dropdown_open = false;
                p.add_filter_menu = if p.add_filter_menu.is_some() {
                    None
                } else {
                    Some(0)
                };
            }
            PickerPart::SetModifiedFilter(filter) => {
                let p = &mut self.overlays.picker;
                p.modified_filter = if p.modified_filter == filter {
                    None
                } else {
                    filter
                };
                p.add_filter_menu = None;
                self.picker_refresh();
            }
            PickerPart::ClearSearchType => {
                self.overlays.picker.search_type = None;
                self.overlays.picker.add_filter_menu = None;
                self.picker_refresh();
            }
            PickerPart::ClearModifiedFilter => {
                self.overlays.picker.modified_filter = None;
                self.overlays.picker.add_filter_menu = None;
                self.picker_refresh();
            }
            PickerPart::SearchField(field) => {
                self.overlays.picker.search_field = field;
                self.picker_refresh();
            }
            PickerPart::ToggleQuickPreview => {
                let enabled = !self.state.quick_search_preview;
                self.update_preference(|state| state.quick_search_preview = enabled);
                if enabled && self.product_search_shows_filters() {
                    self.ensure_notebook_search_cache();
                }
                self.relayout();
                let parts = picker_parts(self, self.picker_rect());
                let picker = &mut self.overlays.picker;
                let max = (parts.extent(picker.hits.len()) - parts.list.h).max(0.0);
                picker.scroll = picker.scroll.min(max);
                self.picker_reveal();
                self.request_redraw();
            }
            PickerPart::SearchType(kind) => {
                let p = &mut self.overlays.picker;
                p.search_type = if p.add_filter_menu.is_some() && p.search_type == kind {
                    None
                } else {
                    kind
                };
                p.add_filter_menu = None;
                self.picker_refresh();
            }
            PickerPart::ToggleFolderDropdown => {
                let open = !self.overlays.picker.folder_dropdown_open;
                self.overlays.picker.add_filter_menu = None;
                self.overlays.picker.folder_dropdown_open = open;
                if open {
                    self.overlays.picker.folder_query.set_text("");
                    if let SearchScope::Folder(dir) = &self.overlays.picker.search_scope {
                        let mut cur = dir.as_str();
                        while let Some((parent, _)) = cur.rsplit_once('/') {
                            if parent.is_empty() {
                                break;
                            }
                            self.overlays
                                .picker
                                .folder_expanded
                                .insert(parent.to_owned());
                            cur = parent;
                        }
                    }
                    self.refresh_folder_dropdown_options();
                    let sel = match &self.overlays.picker.search_scope {
                        SearchScope::CurrentWorkspace => 0,
                        SearchScope::AllWorkspaces => 1,
                        SearchScope::Folder(dir) => self
                            .overlays
                            .picker
                            .folder_options
                            .iter()
                            .position(|opt| opt.path == *dir)
                            .map_or(0, |i| i + 2),
                    };
                    self.overlays.picker.folder_selected = sel;
                }
            }
            PickerPart::ClearFolderScope => {
                self.overlays.picker.search_scope = SearchScope::CurrentWorkspace;
                self.overlays.picker.folder_dropdown_open = false;
                self.picker_refresh();
            }
            PickerPart::SelectScopeCurrent => {
                self.overlays.picker.search_scope = SearchScope::CurrentWorkspace;
                self.overlays.picker.folder_dropdown_open = false;
                self.picker_refresh();
            }
            PickerPart::SelectScopeAllWorkspaces => {
                self.overlays.picker.search_scope = SearchScope::AllWorkspaces;
                self.overlays.picker.folder_dropdown_open = false;
                self.picker_refresh();
            }
            PickerPart::FolderDropdownInput | PickerPart::FolderDropdownNoop => {
                self.overlays.picker.folder_dropdown_open = true;
            }
            PickerPart::DismissFolderDropdown => {
                self.overlays.picker.folder_dropdown_open = false;
            }
            PickerPart::SelectFolderOption(idx) => {
                self.overlays.picker.search_scope = self
                    .overlays
                    .picker
                    .folder_options
                    .get(idx)
                    .map(|opt| opt.path.clone())
                    .map_or(SearchScope::CurrentWorkspace, SearchScope::Folder);
                self.overlays.picker.folder_dropdown_open = false;
                self.picker_refresh();
            }
            PickerPart::ToggleFolderNode(idx) => {
                self.toggle_folder_dropdown_node(idx);
            }
            PickerPart::PreviewCopyPath => {
                let _ = self.picker_copy_selected_path();
            }
            PickerPart::PreviewOpen => {
                self.picker_accept();
                return;
            }
        }
        self.request_redraw();
    }

    /// 快速打开输入含 `#` 且不在命令/当前文件符号/跳转行模式下，检索工作区及已打开 Markdown 的标题。
    pub(crate) fn picker_lists_headings(&self) -> bool {
        let p = &self.overlays.picker;
        let text = p.input.text();
        p.open
            && self.editor.root().is_some()
            && p.is_search()
            && p.places.is_none()
            && p.property.is_none()
            && !self.picker_lists_commands()
            && !self.picker_lists_symbols()
            && !text.trim_start().starts_with(':')
            && !p.literal_body()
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
        let y = text.y + (row - doc.scroll_line) as f32 * self.editor_line_height();
        let (line, col) = doc.text().pos_to_line_col(pos);
        let cell = doc.col_to_cell(line, col, self.editor.active_tab_width());
        let x = text.x + TEXT_PAD - doc.scroll_x + cell as f32 * self.metrics.cell;
        Some((x, y))
    }

    pub(crate) fn picker_scrollbar(&self) -> Option<(Rect, f32)> {
        let picker = &self.overlays.picker;
        if !picker.open
            || picker.property.is_some()
            || picker.places.is_some()
            || (!picker.is_search() && !picker.is_wiki_links())
            || picker.has_open_popover()
            || self.picker_lists_symbols()
        {
            return None;
        }
        let parts = picker_parts(self, self.picker_rect());
        let list = parts.list;
        let len = picker.hits.len();
        let content = parts.extent(len);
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
        self.reset_body_delay();
        self.refresh_with_pin(None);
    }

    fn refresh_with_pin(&mut self, pin: Option<QuickHit>) {
        if !self.picker_lists_commands() {
            self.overlays.picker.commands.clear();
            self.overlays.picker.command_rows_pending = false;
        }
        self.overlays.picker.selected = 0;
        self.overlays.picker.scroll = 0.0;
        self.overlays.picker.recent = 0;
        self.overlays.picker.armed_confirm = None;
        self.overlays.picker.quick.clear();
        self.overlays.picker.quick_pin = pin;
        self.overlays.picker.pending_files = None;
        self.overlays.picker.body_search = None;
        self.overlays.picker.waiting_for_index = None;
        self.overlays.picker.sections.clear();
        if self.overlays.picker.property.is_some() {
            self.refresh_property_picker();
            return;
        }
        if self.overlays.picker.is_wiki_links() {
            self.wiki_links_refresh();
            return;
        }
        if self.overlays.picker.places.is_some() {
            self.overlays.picker.goto = None;
            self.places_refresh();
            return;
        }
        if self.overlays.picker.is_folders() {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.folder_picker_refresh();
            return;
        }
        if self.overlays.picker.is_local_history() {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.local_history_picker_refresh();
            return;
        }
        if self.overlays.picker.is_languages() {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.language_picker_refresh();
            return;
        }
        if self.overlays.picker.is_themes() {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.theme_picker_refresh();
            return;
        }
        if self.overlays.picker.is_templates() {
            self.overlays.picker.goto = None;
            self.drop_symbols();
            self.template_picker_refresh();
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
        let (query, goto) = self.overlays.picker.search_query(&input_text);
        self.overlays.picker.goto = goto.map(str::to_owned);

        // 只写了 `:行` 时在当前文件内跳转，不列出结果。
        if query.trim().is_empty() && self.overlays.picker.goto.is_some() {
            self.overlays.picker.hits.clear();
            self.overlays.picker.index.forget_query();
            return;
        }

        if self.editor.root().is_some() {
            let rules = self.effective_visibility_rules();
            let excludes = self.effective_file_filters().1.to_vec();
            self.overlays.picker.index.set_visibility_rules(rules);
            self.overlays.picker.index.set_excludes(&excludes);
            if self.overlays.picker.filter == PickerFilter::Folders {
                let folders = headings::collect_workspace_folders(self, query);
                let len = folders.len();
                self.overlays.picker.folder_hits = folders;
                self.overlays.picker.hits = (0..len).collect();
                return;
            }
        }

        self.refresh_quick_open(query);
        let _ = self.sync_picker_indexing_delay(Instant::now());
    }

    pub(crate) fn search_preview_area(&self, parts: &PickerParts) -> Option<Rect> {
        if !self.product_search_shows_preview() {
            return None;
        }
        parts.search_preview_area()
    }

    /// 是否应显示「正在索引文件…」：首次建立文件表且还没有可列出的文件时为 `true`。
    ///
    /// 重新遍历目录时旧表仍然存在，继续列出旧表中的结果（面板高度也按这些结果计算），
    /// 避免只显示一行文字而下方留出大片空白。
    pub(crate) fn picker_indexing(&self) -> bool {
        !self.overlays.picker.index.is_ready() && self.overlays.picker.index.is_empty()
    }

    pub(crate) fn picker_indexing_active(&self) -> bool {
        self.overlays.picker.open
            && self.overlays.picker.hits.is_empty()
            && (self.picker_indexing()
                || self.overlays.picker.pending_files.is_some()
                || (self.overlays.picker.notebook_cache.response.is_some()
                    && self.quick_uses_notes()))
    }

    pub(crate) fn picker_show_indexing_skeleton(&self) -> bool {
        self.picker_indexing_active() && self.overlays.picker.indexing_delay == IndexingDelay::Shown
    }

    pub(in crate::app) fn sync_picker_indexing_delay(&mut self, now: Instant) -> Option<Instant> {
        const INDEXING_SKELETON_GRACE: Duration = Duration::from_millis(250);
        let active = self.picker_indexing_active()
            || (self.overlays.picker.open
                && self.product_search_shows_filters()
                && self.overlays.picker.notebook_cache.response.is_some());
        if !active {
            self.overlays.picker.indexing_delay = IndexingDelay::Idle;
            return None;
        }
        match self.overlays.picker.indexing_delay {
            IndexingDelay::Idle => {
                let due = now + INDEXING_SKELETON_GRACE;
                self.overlays.picker.indexing_delay = IndexingDelay::Waiting(due);
                Some(due)
            }
            IndexingDelay::Waiting(due) if now >= due => {
                self.overlays.picker.indexing_delay = IndexingDelay::Shown;
                if self.picker_backdrop_eligible() {
                    self.request_overlay_redraw();
                } else {
                    self.request_redraw();
                }
                None
            }
            IndexingDelay::Waiting(due) => Some(due),
            IndexingDelay::Shown => None,
        }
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
        let p = &self.overlays.picker;
        let selected = p.pinned_hit();
        let file = selected
            .and_then(QuickHit::file)
            .and_then(|i| p.index.absolute(i));
        if !self.overlays.picker.index.poll() {
            return;
        }

        self.overlays.picker.modified = None;
        let files = self.overlays.picker.property.is_none()
            && !self.picker_lists_commands()
            && !self.picker_lists_symbols()
            && self.overlays.picker.is_search();
        if self.overlays.picker.open && files && self.overlays.picker.places.is_none() {
            let wanted = match selected {
                Some(QuickHit::File(_)) => file
                    .and_then(|path| self.overlays.picker.index.position_of(&path))
                    .map(QuickHit::File),
                other => other,
            };
            self.refresh_indexed_hits(wanted);
        }
        self.request_redraw();
    }

    /// 后台索引到达时，已移到的行跟随目标，默认首行则跟随新的排序。
    pub(super) fn refresh_indexed_hits(&mut self, wanted: Option<QuickHit>) {
        let picker = &self.overlays.picker;
        let scroll = picker.scroll;
        self.refresh_with_pin(wanted);
        let picker = &mut self.overlays.picker;
        if wanted.is_some() && !picker.pin_missing() {
            picker.scroll = scroll;
            self.picker_reveal();
        } else if !picker.body_search_pending() && picker.notebook_cache.response.is_none() {
            picker.quick_pin = None;
        }
    }

    /// 把当前文件记入最近打开列表，供 `⌘P` 面板的「最近打开」使用。
    pub(super) fn note_recent_file(&mut self) {
        // 最多记录的文件数（个）：取一屏行数 `PICKER_MAX_ROWS` 的 3 倍。
        const MAX_RECENT_FILES: usize = 30;

        let Some(path) = self.editor.active().and_then(|d| d.path.clone()) else {
            return;
        };
        self.history.files.retain(|p| *p != path);
        self.history.files.insert(0, path.clone());
        self.history.files.truncate(MAX_RECENT_FILES);
        self.remember_recent_file(&path);
    }

    /// 上下移动选中项，`down` 为 `true` 时向下；到达两端后停止，不绕回。
    pub(in crate::app) fn picker_move(&mut self, down: bool) {
        if self.overlays.picker.hits.is_empty() {
            return;
        }

        self.overlays.picker.default = None;
        self.overlays.picker.armed_confirm = None;
        if let Some(next) = crate::ui::headless::step_index(
            Some(self.overlays.picker.selected),
            if down { 1 } else { -1 },
            self.overlays.picker.hits.len(),
            false,
            |_| false,
        ) {
            self.overlays.picker.select_quick_row(next);
        }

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

        let row = self.overlays.picker.selected;
        let top = parts.extent(row);
        self.overlays.picker.scroll = scroll_to_show(
            self.overlays.picker.scroll,
            top,
            parts.extent(row + 1),
            height,
        );
    }

    /// 普通回车、新标签页与最近文件共用同样的行列跳转，等文稿读取完成后再定位。
    pub(super) fn open_file_at(&mut self, file: &Path, goto: Option<String>) {
        self.open_path_then(file, move |app| {
            if let Some(goto) = goto {
                app.goto_line(&goto);
            }
        });
    }

    fn open_search_result(
        &mut self,
        file: &Path,
        goto: Option<String>,
        passage: Option<plinth_preview::markdown::SearchPassage>,
    ) {
        let Some(passage) = passage.filter(|_| goto.is_none()) else {
            self.open_file_at(file, goto);
            return;
        };
        self.open_path_then(file, move |app| {
            let Some(doc) = app.editor.active() else {
                return;
            };
            let Some(rope) = doc.text().rope().cloned() else {
                return;
            };
            let Some(send) = app.begin_passage_jump() else {
                return;
            };
            // A rope snapshot is cheap to clone. Re-parse visible Markdown off the UI
            // thread so front matter, image paths and earlier hidden links cannot steal the jump.
            app.spawn_then(BackgroundJob::QuickPassageLocated, move || {
                let end = rope.byte_to_char(
                    rope.len_bytes()
                        .min(super::note_search::PER_NOTE as usize * 3),
                );
                let source = rope.slice(..end).to_string();
                let _ = send.send(passage.source_line(&source));
            });
        });
    }

    fn begin_passage_jump(&mut self) -> Option<std::sync::mpsc::Sender<Option<usize>>> {
        self.cancel_pending_text_jump();
        let doc = self.editor.active()?;
        let (send, reply) = std::sync::mpsc::channel();
        self.overlays.picker.passage_jump = Some(PassageJump {
            pane: self.editor.panes.focused,
            point: crate::app::editor::edit_point(doc, false),
            path: doc.path.clone(),
            reply,
        });
        Some(send)
    }

    pub(in crate::app) fn poll_passage_jump(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let Some(jump) = self.overlays.picker.passage_jump.take() else {
            return;
        };
        match jump.reply.try_recv() {
            Err(TryRecvError::Empty) => self.overlays.picker.passage_jump = Some(jump),
            Ok(Some(line))
                if self.editor.active().is_some_and(|doc| {
                    self.editor.panes.focused == jump.pane
                        && crate::app::editor::edit_point(doc, false) == jump.point
                        && doc.path == jump.path
                }) && !self.overlays.picker.open =>
            {
                self.jump_to_with_pulse(line, 0, 0);
                self.request_redraw();
            }
            _ => {}
        }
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
        if self.overlays.picker.is_wiki_links() {
            self.wiki_links_accept();
            return;
        }
        if self.overlays.picker.places.is_some() {
            self.places_accept();
            return;
        }
        if self.overlays.picker.is_folders() {
            self.folder_picker_accept();
            return;
        }
        if self.overlays.picker.is_local_history() {
            self.local_history_picker_accept();
            return;
        }
        if self.overlays.picker.is_languages() {
            self.language_picker_accept();
            return;
        }
        if self.overlays.picker.is_themes() {
            self.theme_picker_accept();
            return;
        }
        if self.overlays.picker.is_templates() {
            self.template_picker_accept();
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
                self.set_sidebar(true);
                self.reveal_path(&dir);
                self.relayout();
                self.request_redraw();
            }
            return;
        }
        let input = self.overlays.picker.input.text().trim();
        if self.overlays.picker.filter != PickerFilter::Recent
            && !self.overlays.picker.literal_body()
        {
            let (path, goto) = split_goto(input);
            let direct = absolute_picker_path(input)
                .filter(|p| self.may_be_file(p))
                .map(|path| (path, None))
                .or_else(|| absolute_picker_path(path).map(|path| (path, goto.map(str::to_owned))));
            if let Some((path, goto)) = direct {
                // 粘贴最近工作区的完整路径时，也要按目录打开。
                if self
                    .overlays
                    .picker
                    .locations
                    .iter()
                    .any(|item| matches!(item, Recent::Folder(dir) if *dir == path))
                {
                    self.close_picker();
                    self.open_recent_folder(&path);
                } else if self.may_be_file(&path) {
                    self.close_picker();
                    self.open_file_at(&path, goto);
                } else {
                    self.flash(plinth_i18n::t!("workspace-picker-path-not-found"));
                }
                return;
            }
        }
        self.accept_quick_hit();
    }

    fn wiki_links_refresh(&mut self) {
        let picker = &mut self.overlays.picker;
        let query = picker.input.text().trim().to_lowercase();
        let hits = {
            let Some((notes, _)) = picker.wiki_links() else {
                return;
            };
            notes
                .iter()
                .enumerate()
                .filter(|(_, note)| query.is_empty() || note.title_key.contains(&query))
                .map(|(i, _)| i)
                .collect()
        };
        picker.goto = None;
        picker.hits = hits;
    }

    fn wiki_links_accept(&mut self) {
        let picker = &self.overlays.picker;
        let Some((notes, anchor)) = picker.wiki_links() else {
            return;
        };
        let Some(choice) = picker.hits.get(picker.selected).and_then(|&i| notes.get(i)) else {
            return;
        };
        let path = choice.path.clone();
        let anchor = anchor.map(String::as_str).unwrap_or_default().to_owned();
        self.close_picker();
        if self.note_in_library(&path) {
            self.open_markdown_file(&path, &anchor);
        }
    }

    /// 通知文件表：`paths` 中的路径在本程序内被新建、删除、改名或另存为。
    ///
    /// 文件表在后台只更新这几项，不等待目录监视的通知，也不重新遍历整个目录。
    pub(in crate::app) fn picker_touched(&mut self, paths: Vec<PathBuf>) {
        self.picker_times_changed(&paths);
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

    /// 在后台为 `root` 建立文件表，建好后发送 [`BackgroundJob::Indexed`]。
    ///
    /// 已有旧表时保留旧表，新表建好之前面板仍可使用，不会变空。测试中没有事件循环，同步建立。
    fn build_index(&mut self, root: &Path) {
        self.overlays.picker.modified = None;
        let extra = self.extra_folders();
        let Some(proxy) = self.link.proxy.clone() else {
            self.overlays.picker.index = FileIndex::collect_now_with(root, &extra);
            return;
        };
        if self.overlays.picker.index.covers(root, &extra) {
            self.overlays.picker.index.refresh();
        } else {
            self.overlays.picker.index = FileIndex::spawn_with(root, &extra, move || {
                let _ = proxy.send_event(BackgroundJob::Indexed.into());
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
            && self.hits.conflict_card.is_empty()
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
    } else if app.overlays.picker.places.is_some() {
        PickerParts::places(card)
    } else if app.product_search_dialog() {
        let recent = app
            .quick_open_recents()
            .then_some(app.overlays.picker.hits.len());
        let show_filters = app.product_search_shows_filters() && app.overlays.picker.filters_open;
        let mut parts = PickerParts::search_dialog(
            card,
            crate::layout::SearchDialogLayout {
                show_filters,
                recent,
                double_line_rows: app.product_search_shows_filters() || recent.is_some(),
            },
        );
        let picker = &app.overlays.picker;
        if app.state.quick_search_preview
            && let Some(preview) = app.search_preview_area(&parts)
        {
            if preview.x > parts.list.x {
                parts.list.w = preview.x - parts.list.x;
            } else {
                parts.list.h -= preview.h;
            }
            parts.preview = Some(preview);
        }
        for (at, section) in parts.sections.iter_mut().zip(&picker.sections) {
            *at = section.row;
        }
        parts
    } else {
        PickerParts {
            row_height: app.compact_picker_row_height(),
            ..PickerParts::new(card)
        }
    }
}

/// One selectable theme entry in the installed themes quick-switcher.
#[derive(Clone, Debug)]
pub(crate) struct ThemePickerRow {
    /// Whether this theme targets the dark appearance.
    pub(crate) dark: bool,
    /// Custom/extension theme index when not built-in.
    pub(crate) custom_index: Option<usize>,
    /// Built-in theme index within `ThemeRegistry::builtins()` when built-in.
    pub(crate) builtin_index: Option<usize>,
    /// Stable theme identifier.
    pub(crate) id: String,
    /// Human-readable theme display name.
    pub(crate) name: String,
}

/// 专用列表互斥，列表数据随模式一起释放。搜索范围和标题筛选仍可同时使用。
pub(in crate::app) enum PickerMode {
    Search,
    WikiLinks {
        notes: Vec<WikiLinkChoice>,
        anchor: Option<String>,
    },
    Folders,
    Languages,
    Themes(Vec<ThemePickerRow>),
    Templates(Box<super::templates::TemplatePicker>),
    History(Vec<super::local_history::HistorySnapshot>),
}

impl Picker {
    pub(in crate::app) fn cancel_passage_jump(&mut self, pane: plinth_editor::panes::PaneId) {
        self.passage_jump.take_if(|jump| jump.pane == pane);
    }

    // An intermediate filename-only page may lack the selected body hit.
    // Never promote its temporary first row to a user selection.
    pub(super) fn pinned_hit(&self) -> Option<QuickHit> {
        self.quick_pin.or_else(|| {
            (self.selected > 0)
                .then(|| self.quick_hit(self.selected))
                .flatten()
        })
    }

    fn pin_missing(&self) -> bool {
        self.quick_pin.is_some() && self.quick_pin != self.quick_hit(self.selected)
    }

    pub(in crate::app) fn select_quick_row(&mut self, row: usize) {
        self.selected = row;
        self.quick_pin = self.quick_hit(row);
    }

    pub(crate) fn literal_body(&self) -> bool {
        self.search_field == SearchField::Body
    }

    fn search_query<'a>(&self, input: &'a str) -> (&'a str, Option<&'a str>) {
        if self.literal_body() {
            (input, None)
        } else {
            split_goto(input)
        }
    }

    pub(super) fn cancel_body_search(&mut self) {
        self.body_due = None;
        self.body_search = None;
        self.waiting_for_index = None;
    }

    pub(crate) fn body_search_pending(&self) -> bool {
        self.pending_files.is_some() || self.body_due.is_some() || self.body_search.is_some()
    }

    pub(crate) fn has_open_popover(&self) -> bool {
        self.folder_dropdown_open || self.add_filter_menu.is_some()
    }

    pub(crate) fn dismiss_active_popover(&mut self) -> bool {
        if self.folder_dropdown_open {
            self.folder_dropdown_open = false;
            true
        } else if self.add_filter_menu.is_some() {
            self.add_filter_menu = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn scope_folder(&self) -> Option<&str> {
        match &self.search_scope {
            SearchScope::Folder(dir) => Some(dir.as_str()),
            _ => None,
        }
    }

    pub(crate) fn has_active_filters(&self) -> bool {
        self.search_field != SearchField::All
            || self.search_scope != SearchScope::CurrentWorkspace
            || self.search_type.is_some()
            || self.modified_filter.is_some()
    }

    pub(crate) fn is_search(&self) -> bool {
        matches!(self.mode, PickerMode::Search)
    }
    pub(crate) fn is_wiki_links(&self) -> bool {
        matches!(self.mode, PickerMode::WikiLinks { .. })
    }
    pub(crate) fn wiki_links(&self) -> Option<(&[WikiLinkChoice], Option<&String>)> {
        match &self.mode {
            PickerMode::WikiLinks { notes, anchor } => Some((notes, anchor.as_ref())),
            _ => None,
        }
    }
    pub(crate) fn is_folders(&self) -> bool {
        matches!(self.mode, PickerMode::Folders)
    }
    pub(crate) fn is_languages(&self) -> bool {
        matches!(self.mode, PickerMode::Languages)
    }
    pub(crate) fn is_themes(&self) -> bool {
        matches!(self.mode, PickerMode::Themes(_))
    }
    pub(crate) fn is_templates(&self) -> bool {
        matches!(self.mode, PickerMode::Templates(_))
    }
    pub(crate) fn template_picker(&self) -> Option<&super::templates::TemplatePicker> {
        match &self.mode {
            PickerMode::Templates(payload) => Some(payload),
            _ => None,
        }
    }
    pub(crate) fn is_local_history(&self) -> bool {
        matches!(self.mode, PickerMode::History(_))
    }

    pub(crate) fn theme_rows(&self) -> &[ThemePickerRow] {
        match &self.mode {
            PickerMode::Themes(rows) => rows,
            _ => &[],
        }
    }

    pub(crate) fn history_entries(&self) -> &[super::local_history::HistorySnapshot] {
        match &self.mode {
            PickerMode::History(rows) => rows,
            _ => &[],
        }
    }
}

/// ⌘P 子文件夹下拉树中的一项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FolderOption {
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) parent: String,
    pub(crate) depth: usize,
    pub(crate) has_children: bool,
    pub(crate) expanded: bool,
}

/// ⌘P 右侧预览卡片的内容形态。
pub(crate) enum PreviewContent {
    Blocks {
        blocks: Vec<plinth_typeset::LaidBlock>,
        offsets: Vec<f32>,
        total_height: f32,
    },
    Image(plinth_preview::image::Pixels),
    EmptyNote,
    Attachment,
}

/// ⌘P 右侧预览卡片缓存的正文排版与元数据结果。
pub(crate) struct PickerPreviewCache {
    pub(crate) path: PathBuf,
    pub(crate) width_px: u32,
    pub(crate) theme_rev: u64,
    pub(crate) base_bits: u32,
    pub(crate) open_doc_rev: Option<(DocumentId, u64)>,
    pub(crate) file_size: Option<u64>,
    pub(crate) modified_secs: Option<u64>,
    pub(crate) content: PreviewContent,
}

impl PickerPreviewCache {
    pub(crate) fn total_height(&self) -> f32 {
        match &self.content {
            PreviewContent::Blocks { total_height, .. } => *total_height,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum IndexingDelay {
    #[default]
    Idle,
    Waiting(Instant),
    Shown,
}

/// 快速打开面板与位置浮窗的状态，包括文件索引、查询和结果列表。
pub struct Picker {
    passage_jump: Option<PassageJump>,
    /// 工作区中各文件的路径与匹配用的索引。
    pub(crate) index: FileIndex,
    /// 快速打开面板是否打开。
    pub(crate) open: bool,
    /// 面板打开时的当前文档；当前文档变化后关闭面板（见 `relayout`）。
    pub(crate) doc: Option<DocumentId>,
    /// 快速打开面板中的查询输入。
    pub(crate) input: TextField,
    pub(crate) notebook_cache: super::note_search::CachedNoteIndex,
    pub(crate) property: Option<PropertyPopup>,
    /// 当前列表的行下标。普通快速搜索指向 quick，其他专用列表仍使用各自的索引。
    pub(crate) hits: Vec<usize>,
    /// 命令列表的快照。搜索、绘制、执行共用同一份，不能用行号直接查新注册表。
    pub(crate) commands: Vec<PaletteCommand>,
    pub(in crate::app) template_target: Option<super::templates::PluginTemplateTarget>,
    /// 重新加载后，绘制新行之前忽略指向旧布局的点击。
    pub(crate) command_rows_pending: bool,
    quick: Vec<quick::QuickRow>,
    quick_pin: Option<QuickHit>,
    body_due: Option<Instant>,
    body_search: Option<quick::PendingBody>,
    waiting_for_index: Option<quick::WaitingForIndex>,
    /// 本次搜索的最近项目快照。
    pub(crate) locations: Vec<Recent<PathBuf>>,
    /// 危险操作二次回车确认已解锁的行号。
    pub(crate) armed_confirm: Option<usize>,
    pub(crate) search_field: SearchField,
    pub(crate) search_type: Option<SearchGroup>,
    pub(crate) modified_filter: Option<ModifiedFilter>,
    pub(crate) filters_open: bool,
    pub(crate) add_filter_menu: Option<usize>,
    pub(crate) sections: Vec<SearchSection>,
    /// 产品化搜索对话框：当前搜索作用域（默认当前工作区）。
    pub(crate) search_scope: SearchScope,
    /// 产品化搜索对话框：子文件夹筛选气泡是否处于展开状态。
    pub(crate) folder_dropdown_open: bool,
    /// 产品化搜索对话框：子文件夹筛选气泡顶部的搜索词输入框。
    pub(crate) folder_query: TextField,
    /// 产品化搜索对话框：经筛选后的子文件夹选项列表。
    pub(crate) folder_options: Vec<FolderOption>,
    /// 产品化搜索对话框：子文件夹树当前展开的目录相对路径集合。
    pub(crate) folder_expanded: std::collections::HashSet<String>,
    /// 产品化搜索对话框：下拉列表中当前键盘选中的条目（0 当前工作区，1 全部工作区，2+ 子目录）。
    pub(crate) folder_selected: usize,
    /// 产品化搜索对话框：下拉列表滚动偏移量（逻辑像素）。
    pub(crate) folder_scroll: f32,
    /// 产品化搜索对话框：右侧预览卡片正文滚动偏移量（逻辑像素）。
    pub(crate) preview_scroll: f32,
    /// 产品化搜索对话框：右侧预览卡片当前文件的 Markdown / 代码排版缓存。
    pub(crate) preview_cache: Option<PickerPreviewCache>,
    /// 产品化搜索对话框：刚刚复制路径后的按钮对勾反馈 `(copied_path, expires_at)`。
    pub(crate) preview_copied: Option<(String, Instant)>,
    /// 产品化搜索对话框：索引超过宽限期后再展示轻骨架占位，避免快库闪屏。
    pub(crate) indexing_delay: IndexingDelay,
    // File IDs are valid only until the current index is replaced.
    modified: Option<quick::Modified>,
    pending_files: Option<quick::PendingFiles>,
    /// 当前选中的结果在 `Picker::hits` 中的序号（从 0 起）。命令被移除时用列表长度表示未选中。
    pub(crate) selected: usize,
    pub(crate) default: Option<usize>,
    /// 结果开头属于「最近打开」的条数（未输入查询时列在最前面）。
    pub(crate) recent: usize,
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
    mode: PickerMode,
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
            notebook_cache: Default::default(),
            property: None,
            hits: Vec::new(),
            commands: Vec::new(),
            template_target: None,
            command_rows_pending: false,
            quick: Vec::new(),
            quick_pin: None,
            body_due: None,
            body_search: None,
            waiting_for_index: None,
            passage_jump: None,
            locations: Vec::new(),
            armed_confirm: None,
            search_field: SearchField::All,
            search_type: None,
            modified_filter: None,
            filters_open: false,
            add_filter_menu: None,
            sections: Vec::new(),
            search_scope: SearchScope::CurrentWorkspace,
            folder_dropdown_open: false,
            folder_query: TextField::default(),
            folder_options: Vec::new(),
            folder_expanded: std::collections::HashSet::new(),
            folder_selected: 0,
            folder_scroll: 0.0,
            preview_scroll: 0.0,
            preview_cache: None,
            preview_copied: None,
            indexing_delay: IndexingDelay::Idle,
            modified: None,
            pending_files: None,
            selected: 0,
            default: None,
            recent: 0,
            filter: PickerFilter::All,
            heading_hits: Vec::new(),
            folder_hits: Vec::new(),
            goto: None,
            stale: false,
            scroll: 0.0,
            symbols: None,
            places: None,
            mode: PickerMode::Search,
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

struct PassageJump {
    pane: plinth_editor::panes::PaneId,
    point: plinth_richtext::lifecycle::EditPoint<DocumentId>,
    path: Option<PathBuf>,
    reply: std::sync::mpsc::Receiver<Option<usize>>,
}
