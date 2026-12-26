//! 浮在编辑区上的几样东西的几何：查找条、跳转条、快速打开面板。

use super::*;
use plinth_i18n::t;

/// 查找条中的按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchButton {
    /// 展开或收起替换。
    Expand,
    /// 区分大小写。
    Case,
    /// 全字匹配。
    Word,
    /// 使用正则表达式。
    Regex,
    /// 跳到上一个匹配。
    Prev,
    /// 跳到下一个匹配。
    Next,
    /// 只显示有匹配的行。
    Filter,
    /// 关闭查找条。
    Close,
    /// 替换当前匹配。
    ReplaceOne,
    /// 替换全部匹配。
    ReplaceAll,
}

impl SearchButton {
    /// 返回查找条和全局搜索面板按钮的简洁悬停提示文字。
    pub fn label(self) -> String {
        match self {
            SearchButton::Expand => t!("workspace-tip-replace"),
            SearchButton::Case => t!("workspace-find-match-case"),
            SearchButton::Word => t!("workspace-find-whole-word"),
            SearchButton::Regex => t!("workspace-find-use-regex"),
            SearchButton::Prev => t!("workspace-find-previous"),
            SearchButton::Next => t!("workspace-find-next"),
            SearchButton::Filter => t!("workspace-find-filter-lines"),
            SearchButton::Close => t!("workspace-find-close"),
            SearchButton::ReplaceOne => t!("workspace-find-replace"),
            SearchButton::ReplaceAll => t!("workspace-find-replace-all"),
        }
        .to_owned()
    }
}

/// 产品化居中搜索弹框（Notion 风格 `⌘P`）顶部搜索框、筛选胶囊行、结果行与底栏尺寸。
pub const SEARCH_DIALOG_BAR_H: f32 = 50.0;
pub const SEARCH_DIALOG_FILTERS_H: f32 = 38.0;
pub const SEARCH_DIALOG_FOOTER_H: f32 = 34.0;
pub const SEARCH_DIALOG_ROW_H: f32 = 36.0;
pub(crate) const SEARCH_LOCATION_ROW_H: f32 = 48.0;
pub const SEARCH_DIALOG_PAD: f32 = 6.0;
pub const FOLDER_POPOVER_HEADER_H: f32 = 34.0;
pub const FOLDER_POPOVER_ROW_H: f32 = 28.0;

/// 分支、位置选择器顶部一行的高度（逻辑像素）：`BUTTON_SMALL` 高的搜索框，上面留 6、下面留 4。
pub const MENU_PICKER_BAR: f32 = 34.0;
/// 分支、位置选择器列表下方的留白（逻辑像素）：和搜索框下面留的一样。
pub const MENU_PICKER_PAD: f32 = 4.0;

/// 产品化居中搜索弹窗的布局模式开关。
#[derive(Debug, Clone, Copy)]
pub struct SearchDialogLayout {
    pub show_filters: bool,
    pub recent: Option<usize>,
    pub double_line_rows: bool,
}

/// 快速打开面板（⌘P）的几何：上方是输入框所在的一行，下方是结果列表。
///
/// 绘制、点击和滚动都用这份几何，保证绘制位置与点击位置一致。列表上下各留 [`PICKER_PAD`] 的留白，
/// 滚动的行裁剪在留白以内。
#[derive(Debug, Clone, Copy)]
pub struct PickerParts {
    /// 输入框所在的一行；位置浮窗中是标题行。
    pub bar: Rect,
    /// 分支选择器输入框下面拉取、推送、获取的一行；其他面板没有，高度为 0。
    pub actions: Rect,
    /// 结果列表区域，不含上下留白。
    pub list: Rect,
    /// 写作搜索可展开的正文区域，不参与结果行命中和滚动。
    pub(crate) preview: Option<Rect>,
    /// Height of each result row.
    pub row_height: f32,
    /// Up to three section headers, identified by the first result under each.
    pub(crate) sections: [usize; 3],
    /// 位置浮窗底部显示完整路径的一栏；快速打开面板没有，高度为 0。
    pub footer: Rect,
}

impl PickerParts {
    /// 根据面板卡片的矩形 `card` 计算各部件的位置。
    pub fn new(card: Rect) -> PickerParts {
        Self::with_footer(card, 0.0)
    }

    /// 根据位置浮窗（定义、用法、书签）的矩形 `card` 计算各部件的位置：比快速打开面板多一条
    /// 高 [`PLACES_FOOTER`] 的底栏。
    pub fn places(card: Rect) -> PickerParts {
        Self::with_footer(card, PLACES_FOOTER)
    }

    /// 根据分支、位置选择器的矩形 `card` 计算各部件的位置：顶部是内嵌搜索框的一行，下面是高
    /// `actions` 的一行操作（没有时为 0），列表紧接在下面，再往下是高 `footer` 的底栏。
    pub fn menu(card: Rect, actions: f32, footer: f32) -> PickerParts {
        let bar = MENU_PICKER_BAR.min(card.h);
        let actions = actions.min((card.h - bar).max(0.0));
        let top = bar + actions;
        let footer = footer.min((card.h - top).max(0.0));
        let list = (card.h - top - MENU_PICKER_PAD - footer).max(0.0);
        PickerParts {
            sections: [usize::MAX; 3],
            preview: None,
            bar: Rect::new(card.x, card.y, card.w, bar),
            actions: Rect::new(card.x, card.y + bar, card.w, actions),
            list: Rect::new(card.x, card.y + top, card.w, list),
            row_height: PICKER_ROW,
            footer: Rect::new(card.x, card.bottom() - footer, card.w, footer),
        }
    }

    /// 最近项目使用双行排版，按完整行数收短面板。没有项目时保留一行空状态。
    pub fn recent_height(available: f32, count: usize, headers: usize) -> f32 {
        let footer = if count == 0 {
            0.0
        } else {
            SEARCH_DIALOG_FOOTER_H
        };
        let chrome = SEARCH_DIALOG_BAR_H + footer + 2.0 * SEARCH_DIALOG_PAD;
        let header_h = headers as f32 * Self::HEADER_H;
        let capacity = ((available - chrome - header_h) / SEARCH_LOCATION_ROW_H)
            .floor()
            .max(1.0) as usize;
        (chrome + header_h + count.clamp(1, capacity) as f32 * SEARCH_LOCATION_ROW_H).min(available)
    }

    /// 计算主搜索弹窗的理想高度，使列表高度恰好为「分组标题高度 + 整数个双行结果行高度」，
    /// 避免首屏未滚动时最后一行副标题被底栏水平裁切。
    pub fn dialog_height(available: f32, show_filters: bool, initial_headers: usize) -> f32 {
        let filters_h = if show_filters {
            SEARCH_DIALOG_FILTERS_H
        } else {
            0.0
        };
        let chrome =
            SEARCH_DIALOG_BAR_H + filters_h + SEARCH_DIALOG_FOOTER_H + 2.0 * SEARCH_DIALOG_PAD;
        let header_h = initial_headers as f32 * Self::HEADER_H;
        let rows = ((available - chrome - header_h) / SEARCH_LOCATION_ROW_H)
            .floor()
            .max(1.0);
        (chrome + header_h + rows * SEARCH_LOCATION_ROW_H).min(available)
    }

    /// 搜索框、可选筛选栏、列表和底栏共用同一份布局，可独立指定是否采用双行结果行高。
    pub fn search_dialog(card: Rect, layout: SearchDialogLayout) -> PickerParts {
        let bar_h = SEARCH_DIALOG_BAR_H.min(card.h);
        let filters_h = if layout.show_filters {
            SEARCH_DIALOG_FILTERS_H.min((card.h - bar_h).max(0.0))
        } else {
            0.0
        };
        let top = bar_h + filters_h;
        let footer_h = if layout.recent == Some(0) {
            0.0
        } else {
            SEARCH_DIALOG_FOOTER_H.min((card.h - top).max(0.0))
        };
        let list_y = card.y + top + SEARCH_DIALOG_PAD;
        let footer_y = card.bottom() - footer_h;
        let list_h = (footer_y - SEARCH_DIALOG_PAD - list_y).max(0.0);
        PickerParts {
            sections: [usize::MAX; 3],
            preview: None,
            bar: Rect::new(card.x, card.y, card.w, bar_h),
            actions: Rect::new(card.x, card.y + bar_h, card.w, filters_h),
            list: Rect::new(card.x, list_y, card.w, list_h),
            row_height: if layout.double_line_rows {
                SEARCH_LOCATION_ROW_H
            } else {
                SEARCH_DIALOG_ROW_H
            },
            footer: Rect::new(card.x, footer_y, card.w, footer_h),
        }
    }

    /// Keep at least one header and one complete result even in short windows.
    pub(crate) fn search_preview_area(&self) -> Option<Rect> {
        if self.preview.is_some() {
            return self.preview;
        }
        // Leave space for the filename and a readable excerpt. On compact
        // cards the preview stays below the rows instead.
        if self.list.w >= 660.0 && self.list.h >= 120.0 {
            let left = (self.list.w * 0.53).round();
            return Some(Rect::new(
                self.list.x + left,
                self.list.y,
                self.list.w - left,
                self.list.h,
            ));
        }
        let space = self.footer.y - self.list.y - SEARCH_DIALOG_PAD;
        let h = (space - Self::HEADER_H - self.row_height).min(144.0);
        (h >= 84.0).then(|| Rect::new(self.list.x, self.footer.y - h, self.list.w, h))
    }

    fn with_footer(card: Rect, footer: f32) -> PickerParts {
        let footer = footer.min((card.h - BAR_HEIGHT).max(0.0));
        PickerParts {
            sections: [usize::MAX; 3],
            preview: None,
            bar: Rect::new(card.x, card.y, card.w, BAR_HEIGHT.min(card.h)),
            actions: Rect::new(card.x, card.y + BAR_HEIGHT.min(card.h), card.w, 0.0),
            row_height: PICKER_ROW,
            list: Rect::new(
                card.x,
                card.y + BAR_HEIGHT + PICKER_PAD,
                card.w,
                (card.h - BAR_HEIGHT - 2.0 * PICKER_PAD - footer).max(0.0),
            ),
            footer: Rect::new(card.x, card.bottom() - footer, card.w, footer),
        }
    }

    pub(crate) const HEADER_H: f32 = 28.0;

    /// Vertical extent of the first n selectable rows, including their headers.
    pub(crate) fn extent(&self, n: usize) -> f32 {
        let count = self.sections.iter().take_while(|&&at| at < n).count();
        n as f32 * self.row_height + count as f32 * Self::HEADER_H
    }

    /// 返回第 `index` 条结果（从 0 起）所在行的矩形，`scroll` 是列表的滚动量（像素）。
    ///
    /// 矩形可能只有一部分在列表内，或完全在列表之外；绘制时需要裁剪到 `list`。
    pub fn row(&self, index: usize, scroll: f32) -> Rect {
        let y = self.list.y + self.extent(index + 1) - self.row_height - scroll;
        Rect::new(self.list.x, y, self.list.w, self.row_height)
    }

    /// 返回列表中纵坐标 `y` 处的结果序号（从 0 起），不检查实际是否有这条结果；`y` 不在列表内
    /// 时返回 `None`。
    pub fn row_at(&self, y: f32, scroll: f32) -> Option<usize> {
        let list = self.list;
        if y < list.y || y >= list.bottom() {
            return None;
        }
        let mut offset = y - list.y + scroll;
        for at in self.sections {
            let header = at as f32 * self.row_height;
            if offset < header {
                break;
            }
            if offset < header + Self::HEADER_H {
                return None;
            }
            offset -= Self::HEADER_H;
        }
        Some((offset / self.row_height).floor() as usize)
    }

    /// 返回滚动量为 `scroll`、共 `count` 条结果时，列表中可见（包括只露出一部分）的结果序号范围，
    /// 不含末尾。
    pub fn visible(&self, scroll: f32, count: usize) -> std::ops::Range<usize> {
        // A writing search has at most three short non-selectable headers.
        let headers = self.sections.iter().take_while(|&&i| i < count).count() as f32;
        let first = (((scroll - headers * Self::HEADER_H) / self.row_height)
            .floor()
            .max(0.0) as usize)
            .min(count);
        let last = (((scroll + self.list.h) / self.row_height).ceil() as usize).min(count);
        first..last.max(first)
    }
}

/// 查找条的宽度（逻辑像素）。
///
/// 按 `SearchParts::new` 的排布，三个选项开关和四个按钮占用后，查找文字区域（含右端的匹配计数）
/// 宽 243 像素。
pub const SEARCH_WIDTH: f32 = 488.0;

/// 查找条中各部件的位置，绘制和点击判断共用。
///
/// 第一行依次是：展开按钮、查找文字（右端是匹配计数）、三个选项开关、竖线、上一个、下一个、
/// 「只显示匹配的行」、关闭。
///
/// 展开时有第二行：替换文字、「替换」「全部替换」两个按钮。收起时第二行的部件尺寸为 0。
#[derive(Debug, Clone, Copy)]
pub struct SearchParts {
    /// 展开或收起替换的按钮。
    pub expand: Rect,
    /// 查找文字和匹配计数所在的区域。
    pub field: Rect,
    /// 「区分大小写」开关。
    pub case_toggle: Rect,
    /// 「全字匹配」开关。
    pub word_toggle: Rect,
    /// 「使用正则表达式」开关。
    pub regex_toggle: Rect,
    /// 选项开关和翻页按钮之间的竖线。
    pub divider: Rect,
    /// 「上一个匹配」按钮。
    pub prev: Rect,
    /// 「下一个匹配」按钮。
    pub next: Rect,
    /// 「只显示匹配的行」按钮。
    pub filter: Rect,
    /// 关闭按钮。
    pub close: Rect,
    /// 替换文字所在的区域（第二行）。
    pub replace_field: Rect,
    /// 「替换」按钮（第二行）。
    pub replace_one: Rect,
    /// 「全部替换」按钮（第二行）。
    pub replace_all: Rect,
}

impl SearchParts {
    /// 根据查找条的矩形 `bar` 计算各部件的位置；`bar` 高度超过一行时才有第二行的部件。
    pub fn new(bar: Rect) -> SearchParts {
        const B: f32 = BUTTON_SMALL;

        let y = bar.y + (BAR_HEIGHT - B) / 2.0;
        let expand = Rect::new(bar.x + 6.0, y, B, B);
        let close = Rect::new(bar.right() - 6.0 - B, y, B, B);
        let filter = Rect::new(close.x - BUTTON_GAP - B, y, B, B);
        let next = Rect::new(filter.x - BUTTON_GAP - B, y, B, B);
        let prev = Rect::new(next.x - BUTTON_GAP - B, y, B, B);
        let divider = Rect::new(prev.x - 6.0, bar.y + 10.0, 1.0, BAR_HEIGHT - 20.0);
        let regex_toggle = Rect::new(divider.x - 5.0 - TOGGLE_W, y, TOGGLE_W, B);
        let word_toggle = Rect::new(regex_toggle.x - BUTTON_GAP - TOGGLE_W, y, TOGGLE_W, B);
        let case_toggle = Rect::new(word_toggle.x - BUTTON_GAP - TOGGLE_W, y, TOGGLE_W, B);
        let field_x = expand.right() + 6.0;
        let field = Rect::new(
            field_x,
            bar.y,
            (case_toggle.x - 8.0 - field_x).max(0.0),
            BAR_HEIGHT,
        );

        // 第二行的两个图标按钮在「只显示匹配的行」「关闭」正下方。
        let (replace_field, replace_one, replace_all) = if bar.h > BAR_HEIGHT + 1.0 {
            let y = bar.y + BAR_HEIGHT + (BAR_HEIGHT - B) / 2.0;
            let all = Rect::new(close.x, y, B, B);
            let one = Rect::new(filter.x, y, B, B);
            let y = bar.y + BAR_HEIGHT;
            let field = Rect::new(field_x, y, (one.x - 8.0 - field_x).max(0.0), BAR_HEIGHT);
            (field, one, all)
        } else {
            Default::default()
        };

        SearchParts {
            expand,
            field,
            case_toggle,
            word_toggle,
            regex_toggle,
            divider,
            prev,
            next,
            filter,
            close,
            replace_field,
            replace_one,
            replace_all,
        }
    }

    /// 返回 `button` 的位置；收起替换时第二行按钮的尺寸为 0。
    pub fn rect(&self, button: SearchButton) -> Rect {
        match button {
            SearchButton::Expand => self.expand,
            SearchButton::Case => self.case_toggle,
            SearchButton::Word => self.word_toggle,
            SearchButton::Regex => self.regex_toggle,
            SearchButton::Prev => self.prev,
            SearchButton::Next => self.next,
            SearchButton::Filter => self.filter,
            SearchButton::Close => self.close,
            SearchButton::ReplaceOne => self.replace_one,
            SearchButton::ReplaceAll => self.replace_all,
        }
    }

    /// 返回 `(x, y)` 处的按钮；没有按钮时返回 `None`。
    pub fn button_at(&self, x: f32, y: f32) -> Option<SearchButton> {
        [
            (self.expand, SearchButton::Expand),
            (self.case_toggle, SearchButton::Case),
            (self.word_toggle, SearchButton::Word),
            (self.regex_toggle, SearchButton::Regex),
            (self.prev, SearchButton::Prev),
            (self.next, SearchButton::Next),
            (self.filter, SearchButton::Filter),
            (self.close, SearchButton::Close),
            (self.replace_one, SearchButton::ReplaceOne),
            (self.replace_all, SearchButton::ReplaceAll),
        ]
        .into_iter()
        .find(|(rect, _)| rect.contains(x, y))
        .map(|(_, button)| button)
    }
}

/// 返回「跳转到行」输入条（⌃G）的位置：位于编辑区顶部居中，绘制和点击判断共用。
///
/// 宽度最多 320 像素，编辑区较窄时随它收窄；顶边距编辑区 8 像素。
pub fn goto_bar(editor: Rect) -> Rect {
    let width = 320.0_f32.min(editor.w - 40.0).max(0.0);
    let x = (editor.x + (editor.w - width) / 2.0).round();
    Rect::new(x, editor.y + 8.0, width, BAR_HEIGHT)
}
