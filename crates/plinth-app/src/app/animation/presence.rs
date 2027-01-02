//! 随 Git、终端模块开关或切换标签而出现、消失的界面元素及其动画。
//!
//! 涉及侧栏视图切换中的「提交」一段、状态栏右端的终端开关和设置分类栏中的「终端」一项、状态栏
//! 左侧的分支名，以及标签栏右端「源代码 / 分栏 / 预览」三个按钮（仅可预览的文件显示）。触发
//! 变化的来源很多（开关模块、切换目录、仓库状态读取完成、切换标签），因此
//! [`App::track_modules`] 在每帧绘制前与上一帧比较：新出现的元素淡入并展开，消失的元素淡出并
//! 收起，相邻元素随之滑动。

use super::*;

/// 模块里的东西出现、消失的时长（经验值）：和侧栏开关差不多，比标签滑动慢一点，挪开的距离
/// 也比标签大。
pub(in crate::app) const MODULE_FADE: Duration = Duration::from_millis(180);

/// 界面元素的显示状态及其出现、消失动画。
///
/// 出现时宽度先展开，内容随后淡入（[`reveal`]）；消失时内容先在原宽度内淡出（[`EXIT_FADE`]），
/// 宽度随后收起。
#[derive(Debug, Default)]
pub struct Presence {
    /// 上一帧是否显示。
    shown: bool,
    /// 动画开始时的显示比例与宽度的时钟；不在动画中时为 `None`。
    ///
    /// 中途反向时从当时的比例继续。
    motion: Option<(f32, Clock)>,
    /// 消失时内容淡出的时钟；出现途中与不在动画中时为 `None`。
    fade: Option<Clock>,
}

impl Presence {
    /// 返回宽度的显示比例：0 表示不显示，1 表示完全显示。
    ///
    /// 不在动画中时取 `present`，即本帧是否应显示；启动后第一帧、测试中尚未与上一帧比较时
    /// 同样得到正确的比例。
    pub fn share(&self, present: bool) -> f32 {
        match self.motion {
            Some((from, clock)) => clock.between(from, if self.shown { 1.0 } else { 0.0 }),
            None => f32::from(u8::from(present)),
        }
    }

    /// 返回内容的不透明度，0 到 1；`present` 的含义同 [`Presence::share`]。
    pub fn opacity(&self, present: bool) -> f32 {
        reveal(self.share(present)) * self.fade.map_or(1.0, |c| c.fade_out())
    }

    /// 本帧的显示状态 `present` 是否与上一帧不同。
    pub(in crate::app) fn changed(&self, present: bool) -> bool {
        self.shown != present
    }

    /// 是否正在出现或消失。
    pub fn moving(&self) -> bool {
        self.motion.is_some()
    }

    /// 与上一帧比较显示状态，变化时从当前的显示比例开始向另一端过渡。
    ///
    /// `clock` 为 `None`（没有窗口、动态效果关闭、启动后第一帧）时直接到终态。
    pub(in crate::app) fn track(&mut self, present: bool, clock: Option<Clock>) {
        if self.motion.is_some_and(|(_, c)| c.done()) {
            self.motion = None;
            self.fade = None;
        }
        if self.shown == present {
            return;
        }
        let from = self.share(self.shown);
        self.shown = present;
        self.fade = clock.filter(|_| !present).map(|c| c.lasting(EXIT_FADE));
        self.motion = clock.map(|c| match self.fade {
            Some(fade) => (from, fade.then(c.duration())),
            None => (from, c),
        });
    }
}

/// 终端模块、预览切换等随状态出现、消失的动画。
#[derive(Debug, Default)]
pub struct ModuleFx {
    /// 第一帧只记下有哪些，不做动画：启动时这些元素已经存在。
    primed: bool,
    /// 离屏测试在指定时间绘制模块动画的中间帧。
    #[cfg(test)]
    pub(in crate::app) test_elapsed: Option<Duration>,
    /// 状态栏右端的终端开关和设置分类栏中的「终端」一项：二者都随终端模块出现、消失。
    pub terminal: Presence,
    /// 标签栏右端「源代码 / 分栏 / 预览」三个按钮的显示状态。
    pub preview: Presence,
    /// 最近一帧绘制时三个按钮中选中的模式，供切换到不可预览的文件后按钮收起的动画使用。
    pub preview_mode: Option<plinth_editor::PreviewMode>,
    /// 标签栏右端「在浏览器中打开」按钮的显示状态。
    pub browser: Presence,
    /// 单文档收起侧栏时顶部 `[ ◧ ] [ ← ] [ → ]` 三个导航按钮的悬停显隐状态。
    pub closed_header_tools: Presence,
    /// 写作工作区顶栏右端终端按钮的悬停显隐状态。
    pub terminal_hover: Presence,
    /// 左侧边栏底部「定位」按钮的悬停显隐状态。
    pub sidebar_locate_hover: Presence,
}

impl ModuleFx {
    /// 是否有东西正在出现或消失。
    pub fn moving(&self) -> bool {
        self.terminal.moving()
            || self.preview.moving()
            || self.browser.moving()
            || self.closed_header_tools.moving()
            || self.terminal_hover.moving()
            || self.sidebar_locate_hover.moving()
    }
}

impl App {
    /// 写作工作区收起侧栏时，左上角的侧栏按钮（单文档模式下连同后退/前进按钮）默认隐藏，
    /// 仅当鼠标移到顶栏左上角热区时平滑浮现。
    pub(crate) fn closed_header_tools_auto_hide(&self) -> bool {
        self.layout.title_menu.height == 0.0
            && self.writing_workspace()
            && !self.sidebar_open()
            && !self.panels.sidebar.peek
            && !self.is_start_home()
    }

    /// 自动隐藏模式下当前是否应显现左上角侧栏工具按钮（仅响应左上角热区与按钮自身悬停）。
    pub(crate) fn closed_header_tools_present(&self) -> bool {
        if !self.closed_header_tools_auto_hide() {
            return true;
        }
        if !self.pointer.cursor_inside {
            return false;
        }
        let (mx, my) = self.pointer.mouse;
        let sb_x = self.layout.sidebar_button.x;
        let tools = &self.motion.module_fx.closed_header_tools;
        let tabbed = self.tab_strip_shown();
        // 收起时仅在侧栏开关的中心线以左触发，避免把短标题旁的 + 推走。
        let trigger_right = sb_x + SIDEBAR_TRIGGER_W * 0.5;
        let hot_right = if !tools.shown {
            trigger_right
        } else if tabbed {
            // 保持区要包含让位距离和整个关闭按钮。跟到 × 的另一侧也不能收回。
            trigger_right + SIDEBAR_TRIGGER_W + SIDEBAR_TRIGGER_GAP + BUTTON
        } else {
            sb_x + SIDEBAR_TRIGGER_W + SIDEBAR_TRIGGER_GAP + 62.0 + 18.0
        };
        let in_top_left = self.layout.top_bar.h > 0.0
            && my >= 0.0
            && my <= self.layout.top_bar.bottom() + 6.0
            && mx >= 0.0
            && mx <= hot_right.min(self.layout.window.right());
        // 重新布局时侧栏开关暂有完整宽度，完全收起后不能用这个临时矩形命中。
        let over_tool = (tools.shown || tools.moving())
            && (self.layout.sidebar_button.contains(mx, my)
                || (!tabbed && self.hits.top_bar.at(mx, my).is_some()));
        in_top_left || over_tool
    }

    /// 返回收起侧栏模式下左上角三按钮的宽度展开比例（`0.0..=1.0`）。
    pub(crate) fn closed_header_tools_share(&self) -> f32 {
        if !self.closed_header_tools_auto_hide() {
            1.0
        } else {
            self.motion
                .module_fx
                .closed_header_tools
                .share(self.closed_header_tools_present())
        }
    }

    /// 返回收起侧栏模式下左上角三按钮的不透明度（`0.0..=1.0`）。
    pub(crate) fn closed_header_tools_opacity(&self) -> f32 {
        if !self.closed_header_tools_auto_hide() {
            1.0
        } else {
            self.motion
                .module_fx
                .closed_header_tools
                .opacity(self.closed_header_tools_present())
        }
    }

    /// 写作工作区中采用卡片内顶栏（胶囊标签或单文档模式，非分屏）时，
    /// 顶栏右端的终端按钮默认收起，仅在悬停右上角或终端打开/有未读提示时显示；
    /// 连体标签模式保持常显。
    pub(crate) fn terminal_button_auto_hide(&self) -> bool {
        self.writing_workspace()
            && !self.editor.panes.is_split()
            && (!self.tab_strip_shown()
                || self.effective_tab_style() == plinth_config::TabStyle::Pill)
    }

    /// 自动隐藏模式下当前是否应显现顶栏右端的终端按钮。
    pub(crate) fn terminal_button_present(&self) -> bool {
        if !self.terminal_enabled() {
            return false;
        }
        if !self.terminal_button_auto_hide() {
            return true;
        }
        if self.terminal.open || self.terminal.tabs.iter().any(|t| t.unseen.is_some()) {
            return true;
        }
        let bar = self.layout.top_bar;
        if bar.w <= 0.0 || bar.h <= 0.0 {
            return false;
        }
        let right_anchor = if self.layout.title_menu.height == 0.
            && self.layout.controls.w > 0.0
            && self.layout.controls.x < bar.right()
        {
            self.layout.controls.x - TAB_GAP
        } else {
            bar.right() - 8.0
        };
        // 右侧栏开关占用顶栏时，预览与终端入口一起左移。
        let toggle = self.layout.right_sidebar_button;
        let tools_end = if toggle.w > 0.0 {
            right_anchor.min(toggle.x - TAB_GAP)
        } else {
            right_anchor
        };
        let mut hot_left = tools_end - 80.0;
        if self.motion.module_fx.terminal_hover.shown {
            // 让位一个按钮后，还要能跟到同一按钮的最左缘（包括分段间的命中区）。
            hot_left -= 2.0 * (BUTTON + TAB_GAP);
        } else if self.tab_strip_shown() {
            // 标签不会随终端按钮左移。保护 + 左侧的标签，避免将关闭按钮挤出可见区。
            hot_left = hot_left.max(self.tabs.new_tab.x);
        }
        let hot_right = (right_anchor + 16.0).min(self.layout.window.right());
        let (mx, my) = self.pointer.mouse;
        let in_top_right = self.pointer.cursor_inside
            && mx >= hot_left.max(bar.x)
            && mx <= hot_right
            && my >= self.layout.title_menu.height
            && my <= bar.bottom() + 6.0;
        let over_button =
            self.pointer.cursor_inside && self.layout.terminal_button.contains(mx, my);
        in_top_right || over_button
    }

    /// 返回顶栏右端终端按钮因悬停显隐而占用的宽度比例（`0.0..=1.0`）。
    pub(crate) fn terminal_button_hover_share(&self) -> f32 {
        if !self.terminal_button_auto_hide() {
            1.0
        } else {
            self.motion
                .module_fx
                .terminal_hover
                .share(self.terminal_button_present())
        }
    }

    /// 返回顶栏右端终端按钮因悬停显隐产生的不透明度（`0.0..=1.0`）。
    pub(crate) fn terminal_button_hover_opacity(&self) -> f32 {
        if !self.terminal_button_auto_hide() {
            1.0
        } else {
            self.motion
                .module_fx
                .terminal_hover
                .opacity(self.terminal_button_present())
        }
    }

    /// 写作侧栏底部的「定位」按钮默认隐藏，仅在指针移到该按钮位置（或正在按压该按钮）时显现。
    pub(crate) fn sidebar_locate_present(&self) -> bool {
        let locate = self.panels.sidebar.navigation.locate;
        if locate.w <= 0.0
            || !(self.sidebar_open() || self.panels.sidebar.peek)
            || self.layout.sidebar.w <= 0.0
        {
            return false;
        }
        let armed = self.pointer.armed_press
            == Some(crate::app::input::ArmedPress::Notebook(
                crate::app::workspace::notebook::SidebarTarget::Locate,
            ));
        armed || self.shell_hovered(locate, self.layout.sidebar)
    }

    /// 返回左侧栏底部「定位」按钮因悬停显隐产生的不透明度（`0.0..=1.0`）。
    pub(crate) fn sidebar_locate_hover_opacity(&self) -> f32 {
        self.motion
            .module_fx
            .sidebar_locate_hover
            .opacity(self.sidebar_locate_present())
    }

    /// 每帧绘制前调用：与上一帧比较终端开关、预览切换和「在浏览器中打开」是否出现或消失。
    pub(in crate::app) fn track_modules(&mut self) {
        let terminal = self.terminal_enabled();
        let preview = self.preview_switch_available();
        let browser = self.browser_page().is_some();
        let header_tools = self.closed_header_tools_present();
        let terminal_hover = self.terminal_button_present();
        let sidebar_locate = self.sidebar_locate_present();
        let fx = &self.motion.module_fx;
        let changed = fx.terminal.shown != terminal
            || fx.preview.shown != preview
            || fx.browser.shown != browser
            || fx.closed_header_tools.shown != header_tools
            || fx.terminal_hover.shown != terminal_hover
            || fx.sidebar_locate_hover.shown != sidebar_locate;
        let primed = std::mem::replace(&mut self.motion.module_fx.primed, true);
        let clock = if primed && changed {
            self.clock(MODULE_FADE)
        } else {
            None
        };
        #[cfg(test)]
        let clock = clock.or_else(|| {
            self.motion
                .module_fx
                .test_elapsed
                .map(|at| Clock::stopped(MODULE_FADE, at))
        });
        let fx = &mut self.motion.module_fx;
        fx.terminal.track(terminal, clock);
        fx.preview.track(preview, clock);
        fx.browser.track(browser, clock);
        fx.closed_header_tools.track(header_tools, clock);
        fx.terminal_hover.track(terminal_hover, clock);
        fx.sidebar_locate_hover.track(sidebar_locate, clock);
        if !fx.closed_header_tools.moving()
            && !fx.terminal_hover.moving()
            && self.pointer.close_pressed.is_none()
            && !matches!(
                self.pointer.armed_press,
                Some(crate::app::input::ArmedPress::UnpinTab(_))
            )
        {
            self.pointer.header_hit = None;
        }
        if !preview && !fx.preview.moving() {
            fx.preview_mode = None;
        }
    }
}
