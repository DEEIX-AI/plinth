//! Markdown 预览左侧标题指示条与可展开目录卡片的状态机、滚动窗口与跳转操作。

use web_time::Instant;

use plinth_editor::DocumentId;
use plinth_render::Rect;

use super::*;
use crate::app::animation::Clock;

/// 预览左侧标题指示条与展开目录中可以指向的位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TocTarget {
    /// 指示条本身（或展开卡片的内边距）：鼠标停在上面时展开/保持展开标题列表。
    Bars,
    /// 标题列表里的一项，值为目录标题列表的序号：点击后滚动到该标题。
    Heading(usize),
    /// 标题列表右上角的图钉：钉住后列表一直展开，再点一次取消。
    Pin,
}

/// 标题列表中列出的范围：标题超过可显示的行数时只列出连续的一段，可按行滚动。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TocList {
    /// 上一帧卡片的矩形；列表收起时为空。
    card: Rect,
    /// 上一帧各行所占的矩形，即滚动条的轨道。
    track: Rect,
    /// 列出的第一行、行数和标题的总数。
    first: usize,
    rows: usize,
    total: usize,
    /// 一行的高度（逻辑像素）。
    row: f32,
    /// 列出的第一行相对默认位置的偏移（行）；默认位置使当前所在的一节居中。
    shift: isize,
    /// 设置 `shift` 时当前所在的一节；该值变化时 `shift` 归零。
    at: Option<usize>,
    /// 滚轮位移中不足一行的部分（逻辑像素）。
    wheel: f32,
}

impl TocList {
    /// 返回本帧列出的第一行：默认位置 `natural` 加上偏移，并使 `rows` 行不超出 `total`。
    fn start(
        &mut self,
        natural: usize,
        current: Option<usize>,
        (rows, total): (usize, usize),
    ) -> usize {
        if self.at != current {
            (self.at, self.shift, self.wheel) = (current, 0, 0.0);
        }
        let start = natural.saturating_add_signed(self.shift).min(total - rows);
        self.shift = start as isize - natural as isize;
        (self.first, self.rows, self.total) = (start, rows, total);
        start
    }

    /// 返回滚动条的（滚动位置，内容高度），逻辑像素；全部标题都已列出时为 `None`。
    fn scrollbar(&self) -> Option<(f32, f32)> {
        (self.rows < self.total)
            .then_some((self.first as f32 * self.row, self.total as f32 * self.row))
    }

    /// 记录本帧展开卡片的矩形、行高与滚动条轨道，返回滚动条参数。
    fn place_geometry(
        &mut self,
        card: Rect,
        pad: f32,
        row_h: f32,
        rows: usize,
    ) -> (Rect, Option<(f32, f32)>) {
        let track = Rect::new(card.x, card.y + pad, card.w, rows as f32 * row_h);
        self.card = card;
        self.row = row_h;
        self.track = track;
        (track, self.scrollbar())
    }

    /// 拖动标题列表滚动条，返回是否更新了滚动偏移。
    fn drag_scrollbar(&mut self, y: f32, grab: f32) -> bool {
        let Some((_, content)) = self.scrollbar() else {
            return false;
        };
        let track = self.track;
        let Some(thumb) = crate::layout::scrollbar_thumb(track, 0.0, content) else {
            return false;
        };
        let max = content - track.h;
        let to = crate::layout::scroll_for_thumb(track.y, track.h, thumb.h, y, grab, max);
        let first = (to / self.row).round() as isize;
        self.shift += first - self.first as isize;
        true
    }

    /// 按滚轮位移 `dy` 滚动标题列表，返回是否已处理。
    fn scroll_wheel(&mut self, (x, y): (f32, f32), dy: f32) -> bool {
        if self.rows >= self.total || self.row <= 0.0 || !self.card.contains(x, y) {
            return false;
        }
        self.wheel -= dy;
        let steps = (self.wheel / self.row).trunc();
        self.wheel -= steps * self.row;
        self.shift += steps as isize;
        true
    }

    /// 检测窗口坐标 `(x, y)` 是否落在滚动条命中区域内，命中时返回抓取偏移。
    fn scrollbar_hit(&self, x: f32, y: f32, hit_width: f32) -> Option<f32> {
        if !self.track.contains(x, y) || x < self.track.right() - hit_width {
            return None;
        }
        let (scroll, content) = self.scrollbar()?;
        let thumb = crate::layout::scrollbar_thumb(self.track, scroll, content)?;
        Some(if (thumb.y..=thumb.bottom()).contains(&y) {
            y - thumb.y
        } else {
            thumb.h / 2.0
        })
    }
}

/// 计算本帧标题列表显示状态所需的输入。
#[derive(Debug, Clone, Copy)]
pub(crate) struct TocDisplayInput {
    /// 用户是否开启了钉住。
    pub(crate) pinned: bool,
    /// 指针是否在目录或滚动条上（含拖动目录滚动条中）。
    pub(crate) on_toc_or_bar: bool,
    /// 预览区域左边横坐标。
    pub(crate) area_x: f32,
    /// 正文左侧为行号、块手柄等保留的宽度。
    pub(crate) right_reserved: f32,
    /// 钉住目录允许的最小宽度。
    pub(crate) min_width: f32,
}

/// 本帧标题列表的显示与过渡状态，供视图绘制使用。
#[derive(Debug, Clone, Copy)]
pub(crate) struct TocDisplay {
    /// 列表当前是否钉住常驻。
    pub(crate) stays: bool,
    /// 列表是否处于展开或收起过渡中。
    pub(crate) open: bool,
    /// 列表是否响应鼠标点击与滚动。
    pub(crate) live: bool,
    /// 钉住的程度（`0.0` 为悬停卡片，`1.0` 为钉住常驻）。
    pub(crate) pinning: f32,
    /// 展开或收起过渡的进度（`0.0` 到 `1.0`）。
    pub(crate) progress: f32,
}

/// 计算展开态标题列表几何所需的本帧参数。
#[derive(Debug, Clone, Copy)]
pub(crate) struct TocListLayout {
    /// 预览区域（窗口坐标，逻辑像素）。
    pub(crate) area: Rect,
    /// 卡片左边横坐标。
    pub(crate) x: f32,
    /// 卡片宽度。
    pub(crate) w: f32,
    /// 本帧显示的行数与标题总数。
    pub(crate) rows: usize,
    pub(crate) total: usize,
    /// 默认起始行号和当前所在标题序号。
    pub(crate) natural: usize,
    pub(crate) current: Option<usize>,
    /// 钉住时的顶边位置。
    pub(crate) docked_y: f32,
    /// 卡片内边距与单行高度。
    pub(crate) pad: f32,
    pub(crate) row_h: f32,
    /// 钉住程度与是否常驻。
    pub(crate) pinning: f32,
    pub(crate) stays: bool,
    /// 指示条中可见标题数（用于锚点定位）。
    pub(crate) shown: usize,
}

/// 展开态标题列表的本帧布局结果。
#[derive(Debug, Clone, Copy)]
pub(crate) struct TocListFrame {
    /// 本帧列出的第一行标题序号。
    pub(crate) start: usize,
    /// 卡片矩形。
    pub(crate) card: Rect,
    /// 列表内容轨道矩形（也是滚动条轨道）。
    pub(crate) track: Rect,
    /// 滚动条状态（滚动位置，内容高度）；全部列出时为 `None`。
    pub(crate) scrollbar: Option<(f32, f32)>,
}

/// 展开列表的自然宽度不随滚动位置变化。不要缓存会随排版变化的坐标。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TocMeasureKey {
    pub(crate) doc: Option<DocumentId>,
    pub(crate) serial: usize,
    pub(crate) count: usize,
    pub(crate) fonts: u64,
    pub(crate) size: f32,
    pub(crate) scale: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct TocMeasure {
    pub(crate) key: TocMeasureKey,
    pub(crate) top_level: u8,
    pub(crate) widest: f32,
}

/// 一帧绘制完毕后回写到 [`TocPanel`] 的视图状态快照。
pub(crate) struct TocPaintState {
    pub(crate) current: Option<usize>,
    pub(crate) keep_picked: bool,
    pub(crate) open_list: Option<(Option<f32>, TocList)>,
    pub(crate) painted_right: Option<f32>,
    pub(crate) targets: Vec<(usize, f32)>,
    pub(crate) measure: Option<TocMeasure>,
    pub(crate) truncated: Vec<(usize, String)>,
}

/// Markdown 预览左侧的标题指示条与可展开目录状态机。
#[derive(Debug, Clone, Default)]
pub(crate) struct TocPanel {
    /// 标题列表展开时淡入的时钟；不在淡入中时为 `None`。
    fade: Option<Clock>,
    /// 标题列表收起过渡的时钟；不在收起中时为 `None`。
    close: Option<Clock>,
    /// 鼠标进入（`true`）或离开（`false`）指示条时各条明暗过渡的时钟。
    glow: Option<(bool, Clock)>,
    /// 鼠标进入标题指示条的时刻，满 `TOC_HOVER_DELAY` 后列表展开；不在区域内时为 `None`。
    rest: Option<Instant>,
    /// 本次停留是否已展开标题列表。
    shown: bool,
    /// 正文左边缘在钉住过渡结束后的位置（窗口坐标，逻辑像素）。
    left: f32,
    /// 钉住过渡开始时正文左边缘的位置；不在过渡中时为 `None`。
    slide: Option<f32>,
    /// 悬停展开的标题列表上边缘相对预览区域上边缘的位置；收起后为 `None`。
    top: Option<f32>,
    /// 标题列表钉住（`true`）或取消钉住（`false`）的过渡时钟；不在过渡中时为 `None`。
    pin: Option<(bool, Clock)>,
    /// 在标题列表中点击过的标题序号和点击后的滚动位置。
    picked: Option<(usize, f32)>,
    /// 上一帧标题指示条标出的当前所在一节序号；没有时为 `None`。
    current: Option<usize>,
    /// 点击过的标题在正文中的高亮底色：标题序号与淡出时钟。
    flash: Option<(usize, Clock)>,
    /// 点击被折叠隐藏的标题后，待展开重排完成后跳转的目标（文档、目录序号、块序号）。
    pending_unfold_jump: Option<(DocumentId, usize, usize)>,
    /// 上一帧实际绘制的目录指示条或卡片右边界（窗口逻辑像素）；未绘制时为 `None`。
    painted_right: Option<f32>,
    /// 展开的标题列表滚动窗口。
    list: TocList,
    /// 从 list.first 开始，仅保存上一帧可点击行的块号和纵坐标。
    targets: Vec<(usize, f32)>,
    pub(crate) measure: Option<TocMeasure>,
    /// 上一帧展开目录卡片中被省略的标题 `(目录序号, 完整标题文本)`。
    truncated: Vec<(usize, String)>,
}

impl TocPanel {
    /// 清除已经播放完成的目录相关过渡时钟。
    pub(super) fn settle(&mut self) {
        if self.fade.is_some_and(|clock| clock.done()) {
            self.fade = None;
        }
        if self.close.is_some_and(|clock| clock.done()) {
            self.close = None;
        }
        if self.glow.is_some_and(|(_, clock)| clock.done()) {
            self.glow = None;
        }
        if self.pin.is_some_and(|(_, clock)| clock.done()) {
            self.pin = None;
        }
        if self.flash.is_some_and(|(_, clock)| clock.done()) {
            self.flash = None;
        }
    }

    /// 是否有目录过渡动画正在进行。
    pub(super) fn animating(&self) -> bool {
        self.fade.is_some()
            || self.close.is_some()
            || self.glow.is_some()
            || self.pin.is_some()
            || self.flash.is_some()
    }

    /// 悬停浮出的目录卡片是否处于展开或收起途中（用于隐藏底层硬件光标）。
    pub(crate) fn floating_open(&self) -> bool {
        self.shown || self.close.is_some()
    }

    /// 鼠标进出标题指示条/列表区域时更新悬停计时、明暗过渡与收起过渡。
    pub(crate) fn on_hover_change(
        &mut self,
        on_toc: bool,
        close_clock: impl FnOnce() -> Option<Clock>,
        glow_clock: impl FnOnce() -> Option<Clock>,
    ) {
        if self.shown {
            self.close = close_clock();
        }
        self.rest = on_toc.then(Instant::now);
        self.shown = false;
        self.glow = glow_clock().map(|clock| (on_toc, clock));
    }

    /// 在定时唤醒时检查悬停是否满 `TOC_HOVER_DELAY`，返回 `(是否刚展开, 下次唤醒时刻)`。
    pub(crate) fn poll_reveal(
        &mut self,
        now: Instant,
        fade_clock: impl FnOnce() -> Option<Clock>,
    ) -> (bool, Option<Instant>) {
        let Some(since) = self.rest.filter(|_| !self.shown) else {
            return (false, None);
        };
        let at = since + crate::theme::TOC_HOVER_DELAY;
        if now >= at {
            self.shown = true;
            self.close = None;
            self.fade = fade_clock();
            (true, None)
        } else {
            (false, Some(at))
        }
    }

    /// 返回鼠标进出指示条时非当前各条横线的不透明度（在 `rest_opacity` 与 `1.0` 之间插值）。
    pub(crate) fn lit_opacity(&self, rest_opacity: f32) -> f32 {
        let lit = match self.glow {
            Some((true, clock)) => clock.progress(),
            Some((false, clock)) => 1.0 - clock.progress(),
            None => f32::from(u8::from(self.rest.is_some())),
        };
        rest_opacity + (1.0 - rest_opacity) * lit
    }

    /// 切换钉住状态，启动钉住与正文左边缘滑移过渡。
    fn toggle_pin(&mut self, pinned: bool, clock: Option<Clock>, body_left: Option<f32>) {
        self.pin = clock.map(|clock| (pinned, clock));
        self.slide = body_left.filter(|_| clock.is_some());
    }

    /// 记录在标题列表中点击的标题，并启动正文目标标题的淡出高亮。
    fn pick_heading(&mut self, index: usize, scroll: f32, clock: Option<Clock>) {
        self.picked = Some((index, scroll));
        self.flash = clock.map(|clock| (index, clock));
    }

    /// 清除标题高亮底色（跳转到其他锚点时调用）。
    pub(super) fn clear_flash(&mut self) {
        self.flash = None;
    }

    /// 记录正文目标左边缘并返回钉住过渡中的当前左边缘。
    pub(crate) fn body_left(&mut self, target_left: f32) -> f32 {
        self.left = target_left;
        match (self.pin, self.slide) {
            (Some((_, clock)), Some(from)) => clock.between(from, target_left),
            _ => {
                self.slide = None;
                target_left
            }
        }
    }

    /// 当前文档不显示页内目录时重置滑移状态并记录目标左边缘。
    pub(crate) fn reset_body_left(&mut self, target_left: f32) -> f32 {
        self.left = target_left;
        self.slide = None;
        target_left
    }

    /// 没有可显示的标题指示条时重置本帧当前节记录。
    pub(crate) fn reset_inactive(&mut self) {
        self.current = None;
        self.top = None;
        self.painted_right = None;
        self.list = TocList::default();
        self.targets.clear();
        self.measure = None;
        self.truncated.clear();
    }

    /// 应用本帧绘制产生的目录状态快照。
    pub(crate) fn apply_paint_state(&mut self, state: TocPaintState) {
        self.current = state.current;
        if !state.keep_picked {
            self.picked = None;
        }
        match state.open_list {
            Some((top, list)) => {
                self.top = top;
                self.list = list;
            }
            None => self.close_list(),
        }
        self.painted_right = state.painted_right;
        self.targets = state.targets;
        self.measure = state.measure;
        self.truncated = state.truncated;
    }

    /// 返回上一帧被省略标题的完整文本（供悬停提示使用）。
    pub(crate) fn truncated_title(&self, index: usize) -> Option<&str> {
        self.truncated
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, s)| s.as_str())
    }

    fn target(&self, i: usize) -> Option<(usize, f32)> {
        self.targets.get(i.checked_sub(self.list.first)?).copied()
    }

    /// 返回上一帧实际绘制的目录右边界（窗口逻辑像素）。
    pub(crate) fn painted_right(&self) -> Option<f32> {
        self.painted_right
    }

    /// 是否有待折叠展开重排完成后执行的目录跳转。
    pub(crate) fn has_pending_jump(&self) -> bool {
        self.pending_unfold_jump.is_some()
    }

    /// 根据当前滚动位置和各标题纵坐标计算 `(当前节序号, 是否保留已点选记录)`。
    pub(crate) fn compute_current(
        &self,
        scroll: f32,
        max: f32,
        visible_bottom: f32,
        headings: &[usize],
        laid: &plinth_richtext::Laid,
    ) -> (Option<usize>, bool) {
        let visible = |i: usize| !laid.is_block_hidden(headings[i]);
        let picked = self
            .picked
            .filter(|&(i, at)| i < headings.len() && visible(i) && (at - scroll).abs() < 0.5)
            .map(|(i, _)| i);
        let keep_picked = picked.is_some();
        let current = picked.or_else(|| {
            // 块顶按文档顺序排列。折叠的标题可以同高，但不可成为当前节。
            let end = if max > 0.0 && scroll >= max - 0.5 {
                headings.partition_point(|&block| laid.top(block) < visible_bottom)
            } else {
                headings.partition_point(|&block| laid.top(block) <= scroll + 1.0)
            };
            (0..end).rev().find(|&i| visible(i))
        });
        (current, keep_picked)
    }

    /// 返回当前正在淡出的跳转标题高亮 `(标题序号, 透明度系数)`。
    pub(crate) fn flash_highlight(&self) -> Option<(usize, f32)> {
        let (index, clock) = self.flash?;
        Some((index, 0.14 * (1.0 - clock.linear())))
    }

    /// 计算本帧标题列表的悬停、钉住与展开进度。
    pub(crate) fn display_state(&self, input: TocDisplayInput) -> TocDisplay {
        let rested = self
            .rest
            .is_some_and(|since| since.elapsed() >= crate::theme::TOC_HOVER_DELAY);
        let hovered = rested && input.on_toc_or_bar;
        let closing = self.close.map(|clock| 1.0 - clock.progress());
        let fits_at =
            |left: f32| left - input.right_reserved - 8.0 - (input.area_x + 4.0) >= input.min_width;
        let fits = fits_at(self.left);
        let fitted = self.slide.is_some_and(fits_at);
        let stays = input.pinned && fits;
        let pinning = match self.pin {
            Some((to, clock)) if fits || (!to && fitted) => {
                let t = clock.progress();
                if to { t } else { 1.0 - t }
            }
            _ => f32::from(u8::from(stays)),
        };
        let open = hovered || stays || closing.is_some();
        let live = hovered || stays;
        let progress = match (stays, hovered, closing) {
            (true, ..) => 1.0,
            (false, false, Some(left)) => left,
            _ => self.fade.map_or(1.0, |c| c.progress()),
        };
        TocDisplay {
            stays,
            open,
            live,
            pinning,
            progress,
        }
    }

    /// 收起标题列表时重置悬停锚点与滚动窗口。
    pub(crate) fn close_list(&mut self) {
        self.top = None;
        self.list = TocList::default();
    }

    /// 计算本帧展开态标题列表的起始行、卡片矩形、轨道与滚动条状态，不修改自身。
    pub(crate) fn compute_list_layout(
        &self,
        input: TocListLayout,
        bar_y: impl Fn(usize) -> f32,
    ) -> (TocListFrame, Option<f32>, TocList) {
        let mut list = self.list;
        let mut top = self.top;
        let start = list.start(input.natural, input.current, (input.rows, input.total));
        let h = input.rows as f32 * input.row_h + input.pad * 2.0;
        let anchor = input
            .current
            .filter(|&c| c < input.shown && (start..start + input.rows).contains(&c))
            .unwrap_or(start);
        let bar_mid = bar_y(anchor.min(input.shown.saturating_sub(1)));
        let row_mid = input.pad + (anchor - start) as f32 * input.row_h + input.row_h / 2.0;
        let fit_in = |y: f32| y.min(input.area.bottom() - 8.0 - h).max(input.area.y + 8.0);
        let floating = top.map_or(bar_mid - row_mid, |t| input.area.y + t);
        if !input.stays {
            top = Some(fit_in(floating) - input.area.y);
        }
        let y = fit_in(floating + (input.docked_y - floating) * input.pinning);
        let card = Rect::new(input.x, y, input.w.max(0.0), h);
        let (track, scrollbar) = list.place_geometry(card, input.pad, input.row_h, input.rows);
        (
            TocListFrame {
                start,
                card,
                track,
                scrollbar,
            },
            top,
            list,
        )
    }

    /// 拖动标题列表滚动条，返回是否更新了滚动偏移。
    fn drag_scrollbar(&mut self, y: f32, grab: f32) -> bool {
        self.list.drag_scrollbar(y, grab)
    }

    /// 按滚轮位移 `dy` 滚动标题列表，返回是否已处理。
    fn scroll_wheel(&mut self, at: (f32, f32), dy: f32) -> bool {
        self.list.scroll_wheel(at, dy)
    }

    /// 检测窗口坐标 `(x, y)` 是否落在标题列表的滚动条命中区域内，命中时返回抓取偏移。
    pub(crate) fn scrollbar_hit(&self, x: f32, y: f32, hit_width: f32) -> Option<f32> {
        self.list.scrollbar_hit(x, y, hit_width)
    }

    /// 返回当前列表相对于默认居中位置的滚动偏移（行）。
    pub(crate) fn shift_rows(&self) -> isize {
        self.list.shift
    }

    /// 设置列表滚动偏移（行），用于 `Esc` 取消滚动条拖动时恢复原位。
    pub(crate) fn set_shift_rows(&mut self, shift: isize) {
        self.list.shift = shift;
        self.list.wheel = 0.0;
    }

    #[cfg(test)]
    pub(crate) fn current_heading(&self) -> Option<usize> {
        self.current
    }

    #[cfg(test)]
    pub(crate) fn track_rect(&self) -> Rect {
        self.list.track
    }

    #[cfg(test)]
    pub(crate) fn set_rest_for_test(&mut self, at: Instant) {
        self.rest = Some(at);
    }

    #[cfg(test)]
    pub(crate) fn set_fade_for_test(&mut self, clock: Option<Clock>) {
        self.fade = clock;
    }
}

impl App {
    /// 拖动标题列表的滚动条：鼠标的纵坐标为 `y`，按下处距滑块上边 `grab`（逻辑像素）。
    pub(crate) fn drag_toc_scrollbar(&mut self, y: f32, grab: f32) {
        if self.preview.markdown.toc.drag_scrollbar(y, grab) {
            self.request_redraw();
        }
    }

    /// 按滚轮位移 `dy` 滚动标题列表，返回是否已处理。
    ///
    /// 鼠标 (`x`, `y`) 不在列表上，或全部标题都已列出时不处理。
    pub(crate) fn scroll_toc(&mut self, at: (f32, f32), dy: f32) -> bool {
        if self.preview.markdown.toc.scroll_wheel(at, dy) {
            self.request_redraw();
            return true;
        }
        false
    }

    /// 处理标题指示条中图钉或第 `i` 个标题的点击。
    pub(in crate::app) fn press_toc(&mut self, target: TocTarget) {
        if target == TocTarget::Pin {
            self.update_state(|state| state.markdown_toc_pinned = !state.markdown_toc_pinned);
            let pinned = self.state.markdown_toc_pinned;
            let clock = self.clock(crate::app::animation::TOC_PIN);
            let left = self
                .preview
                .markdown
                .session
                .layout
                .as_ref()
                .map(|laid| laid.column_bounds().0);
            self.preview.markdown.toc.toggle_pin(pinned, clock, left);
            self.request_redraw();
            return;
        }
        let TocTarget::Heading(i) = target else {
            return;
        };
        let Some((block, top)) = self.preview.markdown.toc.target(i) else {
            return;
        };
        if self
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .is_some_and(|laid| laid.is_block_hidden(block))
        {
            let byte = self
                .preview
                .markdown
                .session
                .parsed
                .as_ref()
                .and_then(|parsed| parsed.ranges.get(block))
                .map(|range| range.start);
            if let (Some(doc_id), Some(byte)) = (self.editor.active().map(|d| d.id), byte)
                && self.reveal_markdown_source(byte)
            {
                self.preview.markdown.toc.pending_unfold_jump = Some((doc_id, i, block));
                self.request_redraw();
                return;
            }
        }
        let before = self.markdown_point();
        self.track_navigation();
        self.preview.markdown.anchor_flash = None;
        self.glide_pane_to_with(
            ScrollTarget::Markdown,
            top,
            crate::app::animation::OUTLINE_GLIDE,
            1.0,
        );
        if before.is_some() {
            self.finish_document_navigation(before);
        }
        let scroll = self.preview.markdown.scroll();
        let clock = self.clock(crate::app::animation::TOC_FLASH);
        self.preview.markdown.toc.pick_heading(i, scroll, clock);
        self.request_redraw();
    }

    /// 折叠标题展开并完成重排后，执行此前被延迟的目录点击跳转。
    pub(crate) fn scroll_to_pending_toc_jump(&mut self) {
        let Some((id, toc_idx, block)) = self
            .preview
            .markdown
            .toc
            .pending_unfold_jump
            .take_if(|(id, ..)| self.preview.markdown.session.doc_id == Some(*id))
        else {
            return;
        };
        let Some(laid) = self.preview.markdown.session.layout.as_ref() else {
            return;
        };
        if block >= laid.block_count() {
            return;
        }
        if laid.is_block_hidden(block) {
            self.preview.markdown.toc.pending_unfold_jump = Some((id, toc_idx, block));
            return;
        }
        let top = laid.top(block);
        let before = self.markdown_point();
        self.track_navigation();
        self.preview.markdown.anchor_flash = None;
        self.glide_pane_to_with(
            ScrollTarget::Markdown,
            top,
            crate::app::animation::OUTLINE_GLIDE,
            1.0,
        );
        if before.is_some() {
            self.finish_document_navigation(before);
        }
        let scroll = self.preview.markdown.scroll();
        let clock = self.clock(crate::app::animation::TOC_FLASH);
        self.preview
            .markdown
            .toc
            .pick_heading(toc_idx, scroll, clock);
    }
}
