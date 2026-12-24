//! 设置中「快捷键」页的几何。

use std::sync::Arc;

use super::*;

/// 「快捷键」页顶部固定的部分：标题行右侧的搜索框、录制按钮及可选「恢复全部默认」按钮。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct KeysHeader {
    /// 标题行右侧的搜索框。
    pub search: Rect,
    /// 搜索框内的清除（`×`）按钮（有输入时才显示）。
    pub clear: Option<Rect>,
    /// 搜索框右端的「录制按键」按钮。
    pub record: Rect,
    /// 搜索框左侧的「恢复全部默认」按钮（有自定义修改时显示）。
    pub reset_all: Option<Rect>,
}

/// 「快捷键」页中展开了冲突/警告条的行：`open` 是正在确认替换的一行、`closing` 是同时收起的
/// 一行，`t` 是展开、收起的进度（0 到 1）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct KeyRows {
    /// 正在确认替换或警告的命令。
    pub open: Option<keymap::Action>,
    /// 正在收起的一行的命令。
    pub closing: Option<keymap::Action>,
    /// 过渡的进度，1 表示已结束。
    pub t: f32,
}

impl KeyRows {
    /// 返回命令 `action` 一行的高度：仅在冲突/警告展开时由 [`KEYS_ROW`] 过渡到 [`KEYS_EDIT_H`]。
    pub fn height(self, action: keymap::Action) -> f32 {
        let extra = KEYS_EDIT_H - KEYS_ROW;
        if self.open == Some(action) {
            KEYS_ROW + extra * self.t
        } else if self.closing == Some(action) {
            KEYS_ROW + extra * (1.0 - self.t)
        } else {
            KEYS_ROW
        }
    }
}

/// 「快捷键」页的几何：标题行中的搜索框（右端是「录制按键」），下方按分组列出命令与等宽键帽，
/// 可以滚动。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KeysLayout {
    /// 顶部固定的部分。
    pub header: KeysHeader,
    /// 标题下方可以滚动的区域。
    pub list: Rect,
    /// 各组的标题：标题所在行的位置和标题文字。
    pub headings: Vec<(Rect, &'static str)>,
    /// 各组的底色区域。
    pub groups: Vec<Rect>,
    /// 组内行与行之间的细线。
    pub separators: Vec<Rect>,
    /// 各命令行的位置，以及对应的键位行在 `source` 中的序号（组，组内的行）。
    pub rows: Vec<(Rect, (usize, usize))>,
    /// 筛选前的全部键位行。
    pub source: Arc<[(keymap::Group, Vec<keymap::Row>)]>,
    /// 内容的总高度（像素），用于计算最大滚动量。
    pub content_h: f32,
}

/// Options controlling [`KeysLayout::header`].
#[derive(Debug, Clone, Copy)]
pub struct KeysHeaderOptions {
    /// Whether settings are rendered in a standalone window (without a close button).
    pub standalone: bool,
    /// Whether the shortcut search query is currently non-empty.
    pub has_query: bool,
    /// Width of the "reset all" button text, if visible.
    pub reset_all_text_w: Option<f32>,
}

impl KeysLayout {
    /// 计算「快捷键」页的几何。
    ///
    /// `body` 是设置标题下方的区域，`header` 是标题行中的固定控件，`source` 是全部键位行，
    /// 其中 `keep` 为真的行列出；各行的高度见 `edit`；`scroll` 是列表的滚动量（像素）。
    pub fn compute(
        body: Rect,
        header: KeysHeader,
        source: Arc<[(keymap::Group, Vec<keymap::Row>)]>,
        keep: impl Fn(&keymap::Row) -> bool,
        edit: KeyRows,
        scroll: f32,
    ) -> Self {
        let x = body.x + SETTINGS_PAD;
        let w = (body.w - SETTINGS_PAD * 2.0).max(0.0);
        let top = body.y + 4.0;
        let list = Rect::new(body.x, top, body.w, (body.bottom() - top).max(0.0));

        let mut layout = KeysLayout {
            header,
            list,
            source: Arc::clone(&source),
            ..KeysLayout::default()
        };
        let mut y = list.y - scroll;
        let mut shown = 0;
        for (g, (group, rows)) in source.iter().enumerate() {
            let kept: Vec<usize> = (0..rows.len()).filter(|&r| keep(&rows[r])).collect();
            if kept.is_empty() {
                continue;
            }
            if shown > 0 {
                y += SETTINGS_GROUP_GAP;
            }
            shown += 1;
            let title = Rect::new(x + SETTINGS_INSET, y, w, SETTINGS_TITLE);
            layout.headings.push((title, group.title()));
            y += SETTINGS_TITLE;
            let block = y;
            for (n, r) in kept.into_iter().enumerate() {
                if n > 0 {
                    let inner = (w - SETTINGS_INSET * 2.0).max(0.0);
                    layout
                        .separators
                        .push(Rect::new(x + SETTINGS_INSET, y, inner, 1.0));
                }
                let h = edit.height(rows[r].action);
                layout.rows.push((Rect::new(x, y, w, h), (g, r)));
                y += h;
            }
            layout.groups.push(Rect::new(x, block, w, y - block));
        }
        layout.content_h = y + scroll - list.y + SETTINGS_BOTTOM;
        layout
    }

    /// 返回 `body` 上方标题行中固定控件的位置。
    pub fn header(body: Rect, options: KeysHeaderOptions) -> KeysHeader {
        let KeysHeaderOptions {
            standalone,
            has_query,
            reset_all_text_w,
        } = options;
        // 独立窗口没有关闭按钮，搜索框右缘与正文卡片右缘对齐；浮层模式下放在关闭按钮左侧。
        let right_edge = if standalone {
            body.right() - SETTINGS_PAD
        } else {
            body.right() - 12.0 - BUTTON - 8.0
        };
        let search_w = KEYS_SEARCH_W.min((body.w / 2.0).max(0.0));
        let search_y = body.y - SETTINGS_HEADER + (SETTINGS_HEADER - SETTINGS_CONTROL_H) / 2.0;
        let search = Rect::new(
            right_edge - search_w,
            search_y,
            search_w,
            SETTINGS_CONTROL_H,
        );
        let record = Rect::new(
            search.right() - 4.0 - KEYS_RECORD,
            search.y + (search.h - KEYS_RECORD) / 2.0,
            KEYS_RECORD,
            KEYS_RECORD,
        );
        let clear = has_query.then(|| search_clear_button(search, record.x));
        let reset_all = reset_all_text_w.and_then(|text_w| {
            let w = (text_w + 18.0).round();
            let x = search.x - 10.0 - w;
            let min_x = body.x + SETTINGS_PAD + 112.0;
            (x >= min_x).then(|| Rect::new(x, search_y, w, SETTINGS_CONTROL_H))
        });
        KeysHeader {
            search,
            clear,
            record,
            reset_all,
        }
    }

    /// 返回各命令行的位置和对应的键位行。
    pub fn rows(&self) -> impl Iterator<Item = (Rect, &keymap::Row)> {
        (self.rows.iter()).map(|&(rect, (g, r))| (rect, &self.source[g].1[r]))
    }

    /// 返回列表的最大滚动量（像素）。
    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.list.h).max(0.0)
    }
}
