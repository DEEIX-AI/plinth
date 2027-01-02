//! 动画共用的时钟。
//!
//! 侧栏开关、目录展开收起、代码折叠展开、`⌘P` 面板高度变化和标签滑动都用 [`Clock`] 计算进度；
//! 设置浮层、`⌘P` 面板和跳转条等输入条的出现、消失使用同一条曲线（[`dialog_curve`]、
//! [`CardFx`]）。动画结束后由 [`App::settle_animations`] 统一清除。
//! 文件树工具栏的收起动画目标随宽度连续变化，不使用时钟，见 `tool_fold.rs`；
//! 开关 Git、终端模块时随之出现、消失的界面元素见 `presence.rs`。

use web_time::{Duration, Instant};

use super::*;

// ── 动效基础时长阶梯（Motion Scale）────────────────────────────────────────
/// 极短淡出（内容先在原宽度淡出，避免裁切残影）。
pub(crate) const MOTION_INSTANT: Duration = Duration::from_millis(70);
/// 轻量反馈（高亮条滑动、即时切换）。
pub(crate) const MOTION_FAST: Duration = Duration::from_millis(100);
/// 轻快过渡（小浮窗淡出、详情淡入）。
pub(crate) const MOTION_SNAPPY: Duration = Duration::from_millis(120);
/// 标准微交互（标签让位、开关滑动、小浮窗出现、对话框退场）。
pub(crate) const MOTION_BASE: Duration = Duration::from_millis(150);
/// 柔和展开（目录折叠、代码折叠、工具栏收起、`⌘P` 高度变化、预览重排）。
pub(crate) const MOTION_SMOOTH: Duration = Duration::from_millis(160);
/// 面板级展开（侧栏开关）。
pub(crate) const MOTION_SLOW: Duration = Duration::from_millis(200);
/// 大面积浮层进场与远距离平滑跳转（设置对话框进场、大纲跳转、通知重入）。
pub(crate) const MOTION_DELIBERATE: Duration = Duration::from_millis(220);

/// 侧栏展开、收起的动画时长。
pub(super) const SIDEBAR_ANIMATION: Duration = MOTION_SLOW;
/// 目录展开、收起的动画时长。
pub(super) const TREE_ANIMATION: Duration = MOTION_SMOOTH;
/// 文件树工具栏按钮滑进 / 滑出「⋯」的动画时长。
pub(crate) const TOOL_FOLD: Duration = MOTION_SMOOTH;
/// 编辑区跳转式滚动（翻页、跳到行、查找跳转）的平滑滚动时长。
///
/// 取自调参：该时长足以看清滚动方向，连续翻页时也不会明显滞后于按键。
pub(super) const SCROLL_GLIDE: Duration = Duration::from_millis(125);
/// 大纲及文档内标题跳转的平滑滚动时长，略长于 [`SCROLL_GLIDE`]，使远距离跳转的过渡更柔和。
pub(super) const OUTLINE_GLIDE: Duration = MOTION_DELIBERATE;
/// 差异跳转到一处改动时该段改动的高亮时长。
///
/// 长于 [`SCROLL_GLIDE`]：滚动结束后高亮仍持续约 475 ms，跳转距离很近时同样能看清落点。
pub(super) const DIFF_PULSE: Duration = Duration::from_millis(600);
/// 外部通过 `plinth://file/...` 或 CLI 跳转到指定行时目标行的高亮脉冲时长。
pub(crate) const JUMP_PULSE: Duration = Duration::from_millis(1400);
/// 代码折叠、展开的动画时长，取 [`TREE_ANIMATION`]，使两种展开收起的节奏统一。
pub(super) const FOLD_ANIMATION: Duration = TREE_ANIMATION;
/// `⌘P` 面板高度变化的动画时长，取 [`TREE_ANIMATION`]。
pub(super) const PICKER_ANIMATION: Duration = TREE_ANIMATION;
/// 标签滑动的动画时长：用于为拖动中的标签让位，以及松开后标签移到目标位置。
pub(super) const TAB_SLIDE: Duration = MOTION_BASE;
/// 元素消失时内容淡出的时长。
///
/// 取自调参：内容先在原宽度内淡出，之后宽度收起，收起途中不显示被部分裁去的文字或图标。
pub(super) const EXIT_FADE: Duration = MOTION_INSTANT;
/// 元素出现时内容开始淡入的显示比例（0 到 1）。
///
/// 取自调参：宽度按缓出曲线展开，达到该比例时约经过三分之一的时长，此后被裁去的内容很少。
const REVEAL_FROM: f32 = 0.7;
/// 日志详情切换到另一个提交时内容淡入的时长。
///
/// 取自调参：该淡入仅用于缓和内容的突然替换，因此短于视图切换的动画。
pub(super) const DETAILS_FADE: Duration = MOTION_SNAPPY;
/// Markdown 预览的标题列表展开与收起的时长，取 [`TREE_ANIMATION`]。
pub(super) const TOC_FADE: Duration = TREE_ANIMATION;
/// 鼠标移入、移出标题指示条时各条明暗过渡的时长，取 [`DETAILS_FADE`]。
pub(super) const TOC_GLOW: Duration = DETAILS_FADE;
/// Markdown 预览的标题列表钉住、取消钉住的过渡时长，取 [`TREE_ANIMATION`]。
pub(super) const TOC_PIN: Duration = TREE_ANIMATION;
/// 在 Markdown 预览中点击锚点后，正文中该目标底色淡出的时长。
///
/// 取自调参：取 1.2 秒时，滚动结束后仍能看清被标出的目标，底色也不会长时间停留。
pub(super) const TOC_FLASH: Duration = Duration::from_millis(1200);
/// 侧栏视图切换时，选中段原位淡入淡出的时长。
pub(super) const VIEW_SLIDE: Duration = TAB_SLIDE;
/// 设置中开关切换时圆钮滑动、底色渐变的时长，取 [`TAB_SLIDE`]。
///
/// macOS 系统开关的动画约为 0.2 秒；此处的开关更小，滑动距离更短，因此时长略短。
pub(super) const SWITCH_SLIDE: Duration = TAB_SLIDE;
/// 位置浮窗（定义、用法、书签）出现的动画时长：浮窗从名字一侧滑出并淡入。
pub(super) const POPUP_IN: Duration = MOTION_BASE;
/// 提示条连续触发时先淡出再重新出现的动画时长。
pub(in crate::app) const NOTICE_REENTER: Duration = MOTION_DELIBERATE;
/// 位置浮窗消失的动画时长：短于 [`POPUP_IN`]，浮窗在原位置淡出。
pub(super) const POPUP_OUT: Duration = Duration::from_millis(110);
/// 可编辑的预览重排后各块滑到新位置、新显示的标记淡入的时长，取 [`TREE_ANIMATION`]。
pub(crate) const MARKDOWN_MOTION: Duration = TREE_ANIMATION;
/// PDF 预览与图片预览缩放、PDF 缩略图栏滑入滑出的时长，取 [`TREE_ANIMATION`]。
pub(crate) const PDF_MOTION: Duration = TREE_ANIMATION;
/// 设置浮层出现的时长：卡片面积远大于小浮窗，时长相应加长。
pub(super) const DIALOG_IN: Duration = MOTION_DELIBERATE;
/// 设置浮层消失的时长，短于 [`DIALOG_IN`]。
pub(super) const DIALOG_OUT: Duration = MOTION_BASE;
/// 菜单及快速打开面板高亮选中条滑动的过渡时长（附带首帧 25% 前导跃迁）。
pub(super) const MENU_PILL_GLIDE: Duration = MOTION_FAST;

/// 返回浮层卡片（设置、`⌘P` 面板、输入条）出现、消失途中的（不透明度，缩放）。
///
/// 出现时整体淡入并从 95% 放大到原大，消失时整体淡出并略微缩小。
pub fn dialog_curve(opening: bool, clock: Clock) -> (f32, f32) {
    let t = clock.progress();
    if opening {
        (t, 0.95 + 0.05 * t)
    } else {
        (1.0 - t, 1.0 - 0.02 * t)
    }
}

/// `⌘P` 面板、输入条（跳转到行、新建分支等）出现和消失的动画，使用 [`dialog_curve`]。
///
/// 关闭的途径较多（`Esc`、回车、点击外部、焦点移走），因此不在各处记录，而由
/// [`App::track_card`] 每帧绘制时与上一帧比较：打开时淡入，关闭时用最后一帧保存的卡片淡出。
#[derive(Debug, Default)]
pub struct CardFx {
    /// 上一帧绘制时是否处于打开状态。
    shown: bool,
    /// 出现（`true`）或消失的动画；不在动画中时为 `None`。
    pub motion: Option<(bool, Clock)>,
    /// 快照不含阴影，保留卡片类型以便淡出时沿用相同的圆角和阴影。
    pub shot: Option<CardSnapshot>,
    /// 淡入途中存放卡片下方内容（连同阴影）的缓冲，每帧复用；淡入结束后释放。
    pub base: Option<plinth_render::Snapshot>,
}

#[derive(Debug)]
pub struct CardSnapshot {
    pub rect: plinth_render::Rect,
    pub pixels: plinth_render::Snapshot,
    pub card: Card,
}

impl CardFx {
    /// 卡片已关闭且正在淡出时，返回动画时钟、卡片位置和最后一帧的卡片画面。
    pub fn closing(&self) -> Option<(Clock, &CardSnapshot)> {
        match (self.motion, &self.shot) {
            (Some((false, clock)), Some(shot)) if !self.shown => Some((clock, shot)),
            _ => None,
        }
    }

    fn settle(&mut self) {
        if self.motion.is_some_and(|(_, clock)| clock.done()) {
            self.motion = None;
        }
        if self.motion.is_none() {
            self.base = None;
        }
        if !self.shown && self.motion.is_none() {
            self.shot = None;
        }
    }
}

/// 浮层卡片的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    /// `⌘P` 面板（文件、命令、符号）。
    ///
    /// 不含位置浮窗，位置浮窗使用单独的动画。
    Picker,
    /// 居中的快速打开浮层，与其他选择器共用动画状态。
    QuickOpen,
    /// 编辑区顶部的输入条（跳转到行、新建分支、储藏等）。
    Bar,
    /// 窗口正中的功能对话框（新建工作树）。
    Dialog,
    /// 窗口内绘制的提示框（平台没有系统提示框时使用）。
    Alert,
}

impl Card {
    /// 返回卡片的圆角半径，遵循当前主题的 `bar_radius` / `popup_radius` 令牌。
    pub fn radius(self, p: &crate::theme::Palette) -> f32 {
        match self {
            Card::Picker | Card::Bar => p.bar_radius,
            Card::QuickOpen | Card::Dialog | Card::Alert => p.popup_radius,
        }
    }
}

/// 一段动画的时钟：从开始起经过 `duration` 结束，进度按三次缓出（先快后慢）计算。
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    start: Instant,
    duration: Duration,
    /// 测试中固定的已用时间，使截图每次都相同。
    #[cfg(test)]
    frozen: Option<Duration>,
}

impl Clock {
    /// 创建从当前时刻开始、时长为 `duration` 的时钟。
    pub(crate) fn new(duration: Duration) -> Clock {
        Clock {
            start: Instant::now(),
            duration,
            #[cfg(test)]
            frozen: None,
        }
    }

    /// 返回已用时间固定为 `at` 的时钟，测试中的进度不随实际时间变化。
    #[cfg(test)]
    pub(crate) fn stopped(duration: Duration, at: Duration) -> Clock {
        Clock {
            frozen: Some(at),
            ..Clock::new(duration)
        }
    }

    fn elapsed(&self) -> Duration {
        #[cfg(test)]
        if let Some(at) = self.frozen {
            return at;
        }
        self.start.elapsed()
    }

    /// 返回应用缓出曲线之后的进度：0 表示刚开始，1 表示已结束。
    pub fn progress(&self) -> f32 {
        1.0 - (1.0 - self.linear()).powi(3)
    }

    /// 返回未加缓动的进度（经过的时间占时长的比例）：0 表示刚开始，1 表示已结束。
    ///
    /// 需要其他曲线时（例如消失时先慢后快）由调用方在此基础上计算。
    pub fn linear(&self) -> f32 {
        (self.elapsed().as_secs_f32() / self.duration.as_secs_f32()).min(1.0)
    }

    /// 返回从 `from` 过渡到 `to` 的动画在当前进度下的值。
    pub fn between(&self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.progress()
    }

    /// 返回滚动位置（显示行）从 `from` 过渡到 `to` 在当前进度下的值。
    pub fn between_rows(&self, from: f64, to: f64) -> f64 {
        from + (to - from) * f64::from(self.progress())
    }

    /// 返回淡出途中的不透明度：按未加缓动的进度从 1 平滑降到 0。
    pub fn fade_out(&self) -> f32 {
        1.0 - stage(self.linear(), 0.0, 1.0)
    }

    /// 创建与 `self` 同时开始、时长为 `duration` 的时钟。
    pub fn lasting(self, duration: Duration) -> Clock {
        Clock { duration, ..self }
    }

    /// 创建在 `self` 结束时开始、时长为 `duration` 的时钟；开始之前进度为 0。
    pub fn then(self, duration: Duration) -> Clock {
        Clock {
            start: self.start + self.duration,
            duration,
            #[cfg(test)]
            frozen: self.frozen.map(|at| at.saturating_sub(self.duration)),
        }
    }

    /// 返回往回走的时钟：时长不变，从此刻接着当前的位置反向过渡，新时钟的进度等于 1 减去
    /// 当前的进度，动画不会跳一下。
    pub fn reversed(&self) -> Clock {
        let back = 1.0 - self.progress();
        // 缓出曲线的反函数：进度为 `back` 时经过的时间比例。
        let linear = 1.0 - (1.0 - back).cbrt();
        let elapsed = self.duration.mul_f32(linear);
        Clock {
            start: Instant::now()
                .checked_sub(elapsed)
                .unwrap_or_else(Instant::now),
            duration: self.duration,
            #[cfg(test)]
            frozen: self.frozen.map(|_| elapsed),
        }
    }

    /// 返回时长。
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// 是否已经过 `duration`，即动画已结束。
    pub fn done(&self) -> bool {
        self.elapsed() >= self.duration
    }
}

/// 返回 `t` 在 `start` 到 `end` 区间内的平滑过渡值，0 到 1。
///
/// `t` 不大于 `start` 时为 0，不小于 `end` 时为 1，区间两端的变化率为 0。
pub fn stage(t: f32, start: f32, end: f32) -> f32 {
    let x = ((t - start) / (end - start)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 返回显示比例为 `share` 的元素中内容的不透明度，0 到 1。
///
/// 比例小于 [`REVEAL_FROM`] 时内容不显示，此后平滑淡入，展开途中内容不与相邻元素重叠。
pub fn reveal(share: f32) -> f32 {
    stage(share, REVEAL_FROM, 1.0)
}

impl App {
    /// 在绘制 `card` 之前与上一帧的状态比较：刚打开（`open`）时开始淡入，刚关闭时开始淡出。
    pub(crate) fn track_card(&mut self, card: Card, open: bool) {
        let shown = self.card_fx(card).shown;
        if shown != open {
            let duration = if open { DIALOG_IN } else { DIALOG_OUT };
            let motion = self.clock(duration).map(|clock| (open, clock));
            let fx = self.card_fx(card);
            fx.shown = open;
            fx.motion = motion;
            if open {
                fx.shot = None;
            }
        }
    }

    /// 返回 `card` 的动画状态。
    pub(crate) fn card_fx(&mut self, card: Card) -> &mut CardFx {
        match card {
            Card::Picker | Card::QuickOpen => &mut self.overlays.picker.card,
            Card::Bar => &mut self.motion.bar_card,
            Card::Dialog => &mut self.motion.dialog_card,
            Card::Alert => &mut self.motion.alert_card,
        }
    }

    /// Returns a shared reference to the animation state for `card`.
    pub(crate) fn card_fx_ref(&self, card: Card) -> &CardFx {
        match card {
            Card::Picker | Card::QuickOpen => &self.overlays.picker.card,
            Card::Bar => &self.motion.bar_card,
            Card::Dialog => &self.motion.dialog_card,
            Card::Alert => &self.motion.alert_card,
        }
    }

    /// 创建一段时长为 `duration` 的动画时钟，并按窗口所在显示器更新帧间隔 `frame_interval`。
    ///
    /// 没有窗口，或动态效果已关闭（见 [`App::animations_on`]）时返回 `None`，调用方应直接跳到
    /// 动画终点。
    pub(crate) fn clock(&mut self, duration: Duration) -> Option<Clock> {
        #[cfg(target_arch = "wasm32")]
        {
            if !self.animations_on() {
                return None;
            }
            self.frame.frame_interval = Duration::from_millis(16);
            return Some(Clock::new(duration));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.animation_clock_allowed() {
                return None;
            }
            let window = self.window.handle.as_ref()?;

            self.frame.frame_interval = frame_interval(window);
            Some(Clock::new(duration))
        }
    }

    /// 当前窗口是否允许创建新的过渡动画时钟：窗口隐藏期间与冷启动一致，界面状态直接到位。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn animation_clock_allowed(&self) -> bool {
        !self.window.hidden && self.animations_on()
    }

    /// 是否播放过渡动画：以设置（`ui.animations`）为准，没有设置时跟随系统的「减弱动态效果」。
    ///
    /// 系统的设置只在 macOS 上读取，测试中视为未开启，使结果不随运行测试的机器变化。
    pub(crate) fn animations_on(&self) -> bool {
        self.config
            .ui_animations
            .unwrap_or_else(|| cfg!(test) || !system_reduces_motion())
    }

    /// 子项只保存个人偏好，实际播放还要满足总开关与系统偏好。
    pub(crate) fn motion_on(&self, effect: plinth_config::Motion) -> bool {
        self.config.ui_motion.enabled(effect) && self.animations_on()
    }

    pub(in crate::app) fn motion_clock(
        &mut self,
        effect: plinth_config::Motion,
        duration: Duration,
    ) -> Option<Clock> {
        if self.config.ui_motion.enabled(effect) {
            self.clock(duration)
        } else {
            None
        }
    }

    /// 返回稀疏行号悬停显影进度（0.0 = 稀疏静默，1.0 = 逐行显影）。
    pub(crate) fn gutter_reveal(&self) -> f32 {
        if let Some((entering, clock)) = self.motion.gutter_hover_fade {
            let t = clock.progress();
            if entering { t } else { 1.0 - t }
        } else if self.pointer.hover == Hover::Editor(EditorHover::Gutter) {
            1.0
        } else {
            0.0
        }
    }

    /// 清除已经结束的动画。
    ///
    /// 每帧绘制之前调用，使动画的最后一帧按终点状态绘制。
    pub(super) fn settle_animations(&mut self) {
        fn settle<T>(slot: &mut Option<T>, clock: impl Fn(&T) -> Clock) {
            if slot.as_ref().is_some_and(|m| clock(m).done()) {
                *slot = None;
            }
        }

        self.sample_scroll_driver();
        settle(&mut self.motion.setup_intro, |clock| *clock);
        settle(&mut self.panels.sidebar.motion, |m| m.clock);
        settle(&mut self.panels.right_sidebar.motion, |m| m.clock);
        settle(&mut self.panels.tree.motion, |m| m.clock);
        self.panels.tree.labels.settle();
        self.panels.global.names.settle();
        self.preview.markdown.settle_animations();
        settle(&mut self.panels.global.field_motion, |m| m.2);
        settle(&mut self.panels.global.motion, |m| m.clock);
        settle(&mut self.motion.fold_motion, |m| m.clock);
        settle(&mut self.motion.gutter_hover_fade, |m| m.1);
        self.finish_diff_fold(false);
        settle(&mut self.scroll.glide, |g| g.clock);
        self.scroll.pane_glides.retain(|g| !g.clock.done());
        settle(&mut self.overlays.picker.motion, |m| m.clock);
        settle(&mut self.preview.pdf.zoom_motion, |m| m.clock);
        settle(&mut self.preview.picture_view.zoom_motion, |m| m.clock);
        settle(&mut self.preview.pdf.strip_motion, |m| m.1);
        settle(&mut self.preview.pdf.tools.motion, |m| m.1);
        if self.overlays.picker.places_in.is_some_and(|c| c.done()) {
            self.overlays.picker.places_in = None;
        }
        settle(&mut self.overlays.picker.places_out, |g| g.clock);
        if self.notice.entering.is_some_and(|c| c.done()) {
            self.notice.entering = None;
            self.notice.reentering = false;
        }
        settle(&mut self.notice.leaving, |g| g.clock);
        if self.diff.pulse.is_some_and(|c| c.done()) {
            self.diff.pulse = None;
        }
        if self.motion.jump_pulse.is_some_and(|(_, _, c)| c.done()) {
            self.motion.jump_pulse = None;
        }
        settle(&mut self.motion.caret_glide, |g| g.clock);
        if self.motion.caret_glide.is_some() && !self.motion_on(plinth_config::Motion::CaretGlide) {
            self.motion.caret_glide = None;
        }
        settle(&mut self.panels.right_sidebar.tab_fade, |s| s.1);
        settle(&mut self.panels.sidebar.view_slide, |s| s.1);
        settle(&mut self.panels.sidebar.file_mode_slide, |s| s.1);
        let settings_closing = matches!(self.settings.motion, Some((false, _)));
        settle(&mut self.settings.motion, |m| m.1);
        self.overlays.picker.card.settle();
        self.motion.bar_card.settle();
        self.motion.dialog_card.settle();
        self.motion.alert_card.settle();
        if self.settings.motion.is_none() {
            self.settings.snapshots.invalidate_motion();
            if settings_closing && let Some(renderer) = &mut self.frame.renderer {
                renderer.clear_preview_fonts();
            }
        }
        settle(&mut self.motion.segment_fade, |s| s.2);
        settle(&mut self.settings.preview_hover.fade, |c| *c);
        if let Some(preview) = &mut self.settings.preview
            && let Some((entering, clock)) = preview.transition
            && clock.done()
        {
            if entering {
                preview.transition = None;
            } else {
                self.settings.preview = None;
            }
        }
        settle(&mut self.overlays.tooltip.leaving, |l| l.3);
        if let Some(bar) = &mut self.disk.loads.bar {
            bar.settle();
        }
        settle(&mut self.settings.switch_slide, |s| s.1);
        settle(&mut self.settings.about_mascot_hop, |c| *c);
        settle(&mut self.settings.key_slide, |s| s.1);
        {
            let mut pill = self.motion.picker_pill.get();
            pill.settle();
            if !self.overlays.picker.open {
                pill.reset();
            }
            self.motion.picker_pill.set(pill);
        }
        {
            let mut pill = self.motion.popup_pill.get();
            pill.settle();
            if self.popup().is_none() {
                pill.reset();
            }
            self.motion.popup_pill.set(pill);
        }
        self.show_update_notice();
        self.tabs.slides.retain(|s| !s.done());
        self.tabs.closing.retain(|g| !g.clock.done());
        self.tabs.opening.retain(|(_, c)| !c.done());
        self.terminal.strip.settle();
        settle(&mut self.terminal.motion, |m| m.clock);
        settle(&mut self.terminal.grow, |c| *c);
        self.status.motion.settle();
        self.preview.markdown.blocks.fx.settle();
        self.preview.markdown.table_drag_fx.settle();
    }

    /// 一帧绘制完成后，如果仍有动画在进行，则安排下一帧。
    ///
    /// 存在显示链接时，由显示链接在下一次屏幕刷新时唤醒界面；否则按计时器，
    /// 在本帧开始时刻 `started` 之后经过一个 `frame_interval` 唤醒。
    pub(super) fn schedule_frame(&mut self, started: Instant) {
        let animating = self.animating();
        #[cfg(any(target_os = "macos", windows))]
        if let Some(link) = &mut self.frame.display_link {
            link.set_running(animating);
            self.frame.next_frame = None;
            return;
        }
        self.frame.next_frame = animating.then(|| started + self.frame.frame_interval);
    }

    /// 只在绘制失败后等待分配退避。滚轮节流仍可使用刚释放的缓冲。
    #[cfg(target_os = "macos")]
    pub(super) fn retry_failed_draw(
        &mut self,
        started: Instant,
        allocation_retry_at: Option<Instant>,
    ) {
        if let Some(at) = allocation_retry_at.filter(|&at| at > started) {
            if let Some(link) = &mut self.frame.display_link {
                link.set_running(false);
            }
            self.frame.next_frame = Some(at);
        } else {
            self.retry_frame(started);
        }
    }

    /// 在下一次屏幕刷新时安排重绘，供滚轮节流和呈现缓冲被占用时重试。
    ///
    /// 不立即重试，避免界面线程空转等待。存在显示链接时由显示链接在下一次刷新时请求重绘；
    /// 显示链接没有回调时（窗口被遮挡），由计时器在两个 `frame_interval` 后重试，
    /// 绘制成功后 [`Self::schedule_frame`] 会取消该计时器。
    pub(super) fn retry_frame(&mut self, started: Instant) {
        #[cfg(any(target_os = "macos", windows))]
        if let Some(link) = &mut self.frame.display_link {
            link.set_running(true);
            self.frame.next_frame = Some(started + self.frame.frame_interval * 2);
            return;
        }
        self.frame.next_frame = Some(started + self.frame.frame_interval);
    }

    /// 是否有动画正在进行，包括滚动条的淡入、淡出与变色。
    pub(crate) fn animating(&self) -> bool {
        self.motion.caret_glide.is_some() || self.non_caret_animating()
    }

    // 仅光标移动时，仍可使用 macOS 独立光标层。
    pub(super) fn non_caret_animating(&self) -> bool {
        self.panels.sidebar.motion.is_some()
            || self.panels.right_sidebar.motion.is_some()
            || self.panels.tree.motion.is_some()
            || self.panels.tree.labels.moving()
            || self.panels.global.names.moving()
            || self.preview.markdown.animating()
            || self.panels.global.field_motion.is_some()
            || self.panels.global.motion.is_some()
            || self.drag_autoscrolling()
            || self.panels.global.rows_moving()
            || self.motion.setup_intro.is_some()
            || self.motion.fold_motion.is_some()
            || self.motion.gutter_hover_fade.is_some()
            || self.motion.diff_fold.is_some()
            || self.scroll.glide.is_some()
            || self.scroll.wheel.needs_scroll_frame()
            || self.scroll.wheel.glide.is_some()
            || !self.scroll.pane_glides.is_empty()
            || self.scroll.fling.is_some()
            || self.scroll_input_live()
            || self.overlays.picker.motion.is_some()
            || self.motion.picker_pill.get().animating()
            || self.motion.popup_pill.get().animating()
            || self.motion.sidebar_pill.get().animating()
            || self.preview.pdf.zoom_motion.is_some()
            || self.preview.picture_view.zoom_motion.is_some()
            || self.preview.pdf.strip_motion.is_some()
            || self.preview.pdf.tools.motion.is_some()
            || self.overlays.picker.places_in.is_some()
            || self.overlays.picker.places_out.is_some()
            || self.notice.entering.is_some()
            || self.notice.leaving.is_some()
            || (self.notice.action.as_ref()).is_some_and(|action| action.in_progress())
            || self.diff.pulse.is_some()
            || self.motion.jump_pulse.is_some()
            || self.panels.right_sidebar.tab_fade.is_some()
            || self.panels.sidebar.view_slide.is_some()
            || self.panels.sidebar.file_mode_slide.is_some()
            || self.settings.motion.is_some()
            || self.settings.preview_hover.fade.is_some()
            || self
                .settings
                .preview
                .as_ref()
                .is_some_and(|p| p.transition.is_some())
            || self.overlays.picker.card.motion.is_some()
            || self.motion.bar_card.motion.is_some()
            || self.motion.dialog_card.motion.is_some()
            || self.motion.alert_card.motion.is_some()
            || self.motion.segment_fade.is_some()
            || self.settings.switch_slide.is_some()
            || self.settings.about_mascot_hop.is_some()
            || self.settings.key_slide.is_some()
            || !self.tabs.slides.is_empty()
            || !self.tabs.closing.is_empty()
            || !self.tabs.opening.is_empty()
            || self.terminal.strip.animating()
            || self.terminal.motion.is_some()
            || self.terminal.grow.is_some()
            || self.motion.module_fx.moving()
            || self.motion.tool_fold.moving()
            || self.scrollbars_animating()
            || self.preview.markdown.motion.is_some()
            || self.preview.markdown.blocks.fx.animating()
            || self.preview.markdown.table_drag_fx.animating()
            || self.status.motion.moving()
            || self.overlays.tooltip.leaving.is_some()
            || self.tooltip_fading_in()
            || (self.disk.loads.bar).is_some_and(|b| b.clock.is_some())
    }
}

pub(crate) mod caret;
mod presence;
pub use presence::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TooltipGroup {
    SidebarModes,
    SidebarHeader,
    SidebarFooter,
    Document,
    PanelHeader,
    Status,
    Find,
    PanelTools,
    Terminal,
    Selection,
    LinkActions,
    Diagram,
}

/// 工具栏按钮悬停提示的计时状态。
#[derive(Default)]
pub struct Tooltip {
    /// 鼠标开始悬停在工具栏按钮上的时刻；悬停足够久后才显示提示。
    pub(crate) since: Option<Instant>,
    /// 提示是否已绘制出来；已绘制时无需再为提示唤醒事件循环。
    pub(crate) shown: bool,
    /// 最近一次画出的提示：对着的按钮、文字、是否放在按钮旁边（见 `view::draw_tip`）。
    pub(crate) last: std::cell::RefCell<Option<(Rect, String, bool)>>,
    /// 只有 Markdown 链接提示能接住鼠标；普通按钮提示不截获悬停。
    pub(crate) link: std::cell::RefCell<Option<LinkTooltip>>,
    /// 鼠标离开后正在淡出的提示和淡出的时钟。
    pub(crate) leaving: Option<(Rect, String, bool, Clock)>,
    /// 仅在同组按钮间穿过留白时延续提示。
    pub(crate) warm: Option<(TooltipGroup, Instant)>,
}

/// A visible link tooltip and the gap the pointer crosses to reach it.
pub(crate) struct LinkTooltip {
    pub(crate) card: Rect,
    pub(crate) anchor: Rect,
    pub(crate) source: (DocumentId, u64),
    pub(crate) pane: plinth_editor::panes::PaneId,
    pub(crate) target: plinth_preview::note_links::LinkTarget,
}

impl LinkTooltip {
    pub(crate) fn contains(&self, x: f32, y: f32) -> bool {
        let anchor = self.anchor;
        let card = self.card;
        let (top, bottom) = if card.y >= anchor.bottom() {
            (anchor.bottom(), card.y)
        } else {
            (card.bottom(), anchor.y)
        };
        // Cover the short gap even when clamping at the window edge shifts the card sideways.
        let left = card.x.min(anchor.x);
        let right = card.right().max(anchor.right());
        card.contains(x, y) || Rect::new(left, top, right - left, bottom - top).contains(x, y)
    }
}

/// 悬停提示淡入、淡出的时长，取 [`DETAILS_FADE`]：只为缓和出现和消失，比卡片的动画短。
pub(crate) const TOOLTIP_FADE: Duration = DETAILS_FADE;

impl App {
    /// Return the card bounds when the pointer is on the live link tooltip or crossing its gap.
    pub(in crate::app) fn link_tooltip_at(&self, x: f32, y: f32) -> Option<Rect> {
        self.overlays
            .tooltip
            .link
            .borrow()
            .as_ref()
            .filter(|tip| tip.contains(x, y) && !self.dragging() && !self.overlay_covers(x, y))
            .map(|tip| tip.card)
    }

    /// 悬停提示此刻的不透明度：停留满 `TOOLTIP_DELAY` 之后在 [`TOOLTIP_FADE`] 内淡入；关闭了
    /// 动画效果时直接显示。
    pub(crate) fn tooltip_opacity(&self) -> f32 {
        let Some(since) = self.overlays.tooltip.since.filter(|_| self.animations_on()) else {
            return 1.0;
        };
        let shown = since.elapsed().saturating_sub(crate::theme::TOOLTIP_DELAY);
        (shown.as_secs_f32() / TOOLTIP_FADE.as_secs_f32()).min(1.0)
    }

    /// 悬停提示是否正在淡入。
    fn tooltip_fading_in(&self) -> bool {
        self.overlays.tooltip.shown && self.tooltip_opacity() < 1.0
    }

    /// 悬停的目标变了：正显示着的提示开始淡出。
    pub(super) fn leave_tooltip(&mut self) {
        self.overlays.tooltip.link.take();
        let last = self.overlays.tooltip.last.take();
        if let (true, Some((rect, label, beside))) = (self.overlays.tooltip.shown, last) {
            let clock = self.clock(TOOLTIP_FADE);
            self.overlays.tooltip.leaving = clock.map(|c| (rect, label, beside, c));
        }
    }

    /// 立即收起当前提示并清除热切换状态（用于鼠标点击后立刻退场）。
    pub(crate) fn dismiss_tooltip(&mut self) {
        self.overlays.tooltip.link.take();
        self.overlays.tooltip.last.take();
        self.overlays.tooltip.leaving = None;
        self.overlays.tooltip.since = None;
        self.overlays.tooltip.shown = false;
        self.overlays.tooltip.warm = None;
    }
}

/// 光标闪烁的状态：当前是否显示，以及闪烁周期的起点。
pub struct Blink {
    /// 是否绘制光标：处于闪烁周期的显示阶段时为真；窗口没有焦点时为假。
    pub(crate) visible: bool,
    /// 光标闪烁周期的起点；按键、点击等操作会重置该起点，使光标立即显示。
    pub(in crate::app) epoch: Instant,
}

impl Default for Blink {
    fn default() -> Self {
        Self {
            visible: true,
            epoch: Instant::now(),
        }
    }
}

/// 系统是否开启了「减弱动态效果」；没有读取该设置的平台上为否。
fn system_reduces_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::macos::reduce_motion()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// 窗口只记录最近一次分段选择。文档内的控件按文档区分，换文件不继承动画。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SegmentGroup {
    Control(Setting),
    Studio,
    Polarity,
    Catalog,
    Details,
    SearchScope,
    LinksFilter,
    Base(plinth_editor::DocumentId),
    Preview(plinth_editor::DocumentId),
}

impl App {
    pub(in crate::app) fn fade_segment(&mut self, group: SegmentGroup, from: usize, to: usize) {
        if from == to {
            return;
        }
        let clock = match group {
            SegmentGroup::SearchScope | SegmentGroup::LinksFilter => {
                self.motion_clock(plinth_config::Motion::Sidebar, MOTION_BASE)
            }
            _ => self.motion_clock(plinth_config::Motion::Highlight, MOTION_BASE),
        };
        self.motion.segment_fade = clock.map(|clock| (group, from, clock));
    }
}

impl Motions {
    pub(crate) fn fade(&self, group: SegmentGroup) -> Option<crate::ui::widgets::SegmentFade> {
        let (source, from, clock) = self.segment_fade?;
        (source == group).then(|| crate::ui::widgets::SegmentFade {
            from,
            progress: clock.progress(),
        })
    }
}

/// 界面各处出现、消失与折叠的过渡动画。
pub(crate) struct Motions {
    pub(in crate::app) segment_fade: Option<(SegmentGroup, usize, Clock)>,
    pub(crate) setup_intro: Option<Clock>,
    /// 工具栏按钮收入「⋯」或从「⋯」中移出的动画。
    pub(crate) tool_fold: ToolFold,
    /// 编辑区顶部输入条出现、消失的动画。
    pub(in crate::app) bar_card: animation::CardFx,
    /// 对话框出现、消失的动画。
    pub(crate) dialog_card: animation::CardFx,
    /// 窗口内绘制的提示框出现、消失的动画。
    pub(crate) alert_card: animation::CardFx,
    /// 开关 Git、终端模块时，视图切换器中的「提交」一段、状态栏的终端开关和分支名
    /// 出现、消失的动画。
    pub(crate) module_fx: animation::ModuleFx,
    /// 代码折叠、展开的动画。
    pub fold_motion: Option<FoldMotion>,
    /// 差异标签中未改动内容折叠、展开的过渡。
    pub(crate) diff_fold: Option<diff::DiffFoldMotion>,
    /// 外部唤起跳转定位时目标行的脉冲高亮（`(文档 ID, 0-based 行号, 时钟)`）。
    pub(crate) jump_pulse: Option<(DocumentId, usize, Clock)>,
    pub(in crate::app) caret_glide: Option<caret::CaretGlide>,
    /// 快速打开（`⌘P`）选中高亮条的平滑滑动状态。
    pub(crate) picker_pill: std::cell::Cell<MenuPillGlide>,
    /// 窗口内菜单选中/悬停高亮条的平滑滑动状态。
    pub(crate) popup_pill: std::cell::Cell<MenuPillGlide>,
    /// 侧栏文件树/文档列表当前选中高亮条的平滑滑动状态。
    pub(crate) sidebar_pill: std::cell::Cell<MenuPillGlide>,
    /// 稀疏行号悬停显影/隐去过渡时钟（`(entering, clock)`）。
    pub(crate) gutter_hover_fade: Option<(bool, Clock)>,
    /// 鼠标当前悬停在行号栏中的逻辑行号。
    pub(crate) gutter_hover_line: Option<usize>,
    /// 源码模式鼠标当前悬停的围栏代码块起始行号。
    pub(crate) source_hover_fence: Option<usize>,
    /// 源码模式刚复制的代码块 `(起始行号, 复制时间)`，用于短暂切换勾选图标。
    pub(crate) source_copied_fence: Option<(usize, Instant)>,
    /// 源码模式鼠标悬停处的 `(行号, 列号)`，仅在包含链接/图片标记的行上记录。
    pub(crate) source_hover_pos: Option<(usize, usize)>,
    /// 专注模式下鼠标悬停的文档行号（用于临时恢复所在段落亮度）。
    pub(crate) focus_hover_line: Option<usize>,
}

/// 菜单与快速打开列表选中高亮条的平滑纵向滑动状态（含首帧 25% 前导跃迁）。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MenuPillGlide {
    active: bool,
    key: u64,
    from_y: f32,
    to_y: f32,
    from_h: f32,
    to_h: f32,
    clock: Option<Clock>,
}

impl MenuPillGlide {
    /// 选中高亮条是否仍在滑动。
    pub(crate) fn animating(&self) -> bool {
        self.clock.is_some_and(|c| !c.done())
    }

    /// 清除滑动状态，下次出现时直接对齐到首行目标。
    pub(crate) fn reset(&mut self) {
        self.active = false;
        self.clock = None;
    }

    /// 结束已完成的滑动时钟。
    pub(crate) fn settle(&mut self) {
        if self.clock.is_some_and(|c| c.done()) {
            self.from_y = self.to_y;
            self.from_h = self.to_h;
            self.clock = None;
        }
    }

    /// 只对列表内的选中行变化做插值。滚动、回弹和拖拽已在 row 的屏幕坐标中，
    /// 不能再让高亮条追着这一帧的文件名滑动。
    pub(crate) fn step_row(&mut self, key: u64, content_y: f32, row: Rect, animate: bool) -> Rect {
        let (y, h) = self.step(key, content_y, row.h, animate);
        Rect::new(row.x, row.y + (y - content_y), row.w, h)
    }

    /// 同一个文件在列表内被重新排布时，沿用当前进度并跟随这一行移动。
    pub(crate) fn rebase_row(&mut self, content_y: f32) {
        self.from_y += content_y - self.to_y;
        self.to_y = content_y;
    }

    /// 返回当前帧高亮条的 `(y, h)`（带 25% 首帧前导系数），若尚未初始化或切菜单则直接吸附。
    pub(crate) fn step(
        &mut self,
        key: u64,
        target_y: f32,
        target_h: f32,
        animate: bool,
    ) -> (f32, f32) {
        if !animate || !self.active || self.key != key {
            self.active = true;
            self.key = key;
            self.from_y = target_y;
            self.to_y = target_y;
            self.from_h = target_h;
            self.to_h = target_h;
            self.clock = None;
            return (target_y, target_h);
        }

        let (cur_y, cur_h) = self.current();
        if (target_y - self.to_y).abs() > 0.5 || (target_h - self.to_h).abs() > 0.5 {
            if (target_y - self.to_y).abs() > 400.0 {
                self.from_y = target_y;
                self.to_y = target_y;
                self.from_h = target_h;
                self.to_h = target_h;
                self.clock = None;
                return (target_y, target_h);
            }
            self.from_y = cur_y;
            self.from_h = cur_h;
            self.to_y = target_y;
            self.to_h = target_h;
            self.clock = Some(Clock::new(MENU_PILL_GLIDE));
        }
        self.current()
    }

    fn current(&self) -> (f32, f32) {
        match self.clock {
            Some(clock) if !clock.done() => {
                let t = 0.25 + 0.75 * clock.progress();
                (
                    self.from_y + (self.to_y - self.from_y) * t,
                    self.from_h + (self.to_h - self.from_h) * t,
                )
            }
            _ => (self.to_y, self.to_h),
        }
    }
}

pub(crate) mod drag_spring;

pub(crate) use drag_spring::DragSpring;

#[cfg(test)]
mod tests;
