//! 右侧边栏：停靠显隐、宽度记忆和窄窗浮层。
use super::*;
use crate::app::animation::{Clock, SIDEBAR_ANIMATION};

mod host;
pub(crate) mod order;
mod panel;
pub(crate) mod tools;

pub(crate) use host::RightPanel;

pub struct RightSidebar {
    // 窗口独立选择内容，扩展刷新只更新插件自己的列表。
    active: Option<RightPanel>,
    pub(crate) tab_fade: Option<(tools::Tool, Clock)>,
    pub(crate) tools: tools::Tools,
    pub(crate) add_anchor: Option<Rect>,
    previous_focus: Option<Focus>,
    pub(crate) plugin: panel::PluginPanelState,
    /// 完全展开时的宽度（逻辑像素）。
    pub(in crate::app) width: f32,
    /// 是否应显示停靠右侧边栏；动画进行中取终点状态。
    pub(in crate::app) visible: bool,
    /// 窄窗模式下由右上角按钮触发的浮动圆角 Sheet（不挤压正文宽度）。
    pub(crate) peek: bool,
    /// 是否因窗口缩窄而自动收起，加宽到阈值以上时自动恢复。
    pub(in crate::app) auto_hidden: bool,
    /// 是否因进入专注模式而自动收起，退出专注模式时自动恢复。
    pub(in crate::app) focus_hidden: bool,
    /// 展开/收起过渡动画。
    pub(in crate::app) motion: Option<SidebarMotion>,
}

impl Default for RightSidebar {
    fn default() -> Self {
        Self {
            active: None,
            tab_fade: None,
            tools: Default::default(),
            add_anchor: None,
            previous_focus: None,
            plugin: Default::default(),
            width: DEFAULT_RIGHT_PANEL_WIDTH,
            visible: false,
            peek: false,
            auto_hidden: false,
            focus_hidden: false,
            motion: None,
        }
    }
}

impl App {
    /// 拖动起点和拖动期间都要为左栏与编辑区保留相同的宽度。
    pub(in crate::app) fn max_right_sidebar_width(&self) -> f32 {
        let left = if self.panels.sidebar.visible {
            self.layout.sidebar.right().max(0.0)
        } else {
            0.0
        };
        crate::layout::right_sidebar_room(self.layout.window.w, left).clamp(
            crate::theme::MIN_RIGHT_PANEL_WIDTH,
            crate::theme::MAX_RIGHT_PANEL_WIDTH,
        )
    }

    /// 返回右侧边栏露出的比例：0 为隐藏，1 为完全展开，动画中介于两者之间。
    pub(in crate::app) fn right_sidebar_shown(&self) -> f32 {
        let target = if self.panels.right_sidebar.visible {
            1.0
        } else {
            0.0
        };
        let Some(motion) = self.panels.right_sidebar.motion else {
            return target;
        };
        motion.clock.between(motion.from, target)
    }

    /// 右侧边栏是否处于展开状态（动画目标状态）。
    pub(crate) fn right_sidebar_open(&self) -> bool {
        self.panels.right_sidebar.visible
    }

    /// 顶栏右上角的右侧边栏开关按钮是否显示（起始主页与独立设置窗口隐藏）。
    pub(crate) fn right_sidebar_button_shown(&self) -> bool {
        !self.is_start_home() && !self.settings.standalone
    }

    /// 窗口是否处于窄窗浮动 Sheet 区间：写作工作区窗口宽度低于 [`RIGHT_SIDEBAR_AUTO_HIDE_WIDTH`] 时，
    /// 打开右侧边栏以浮动圆角 Sheet 展示，避免与左侧栏共同挤压正文。
    pub(crate) fn right_sidebar_uses_sheet(&self) -> bool {
        self.writing_workspace()
            && !self.is_start_home()
            && self.layout.window.w > 0.0
            && self.layout.window.w < RIGHT_SIDEBAR_AUTO_HIDE_WIDTH
    }

    /// 右侧边栏在布局上是否可见（停靠展开、动画中或浮动 Sheet 打开）。
    pub(crate) fn right_sidebar_present(&self) -> bool {
        self.panels.right_sidebar.visible
            || self.panels.right_sidebar.peek
            || self.panels.right_sidebar.motion.is_some()
    }

    /// 切换右侧边栏（窄窗写作模式下切换浮动 Sheet）。
    pub(in crate::app) fn toggle_right_sidebar(&mut self) {
        if self.settings.standalone || self.is_start_home() {
            return;
        }
        if self.right_sidebar_uses_sheet() {
            if self.panels.right_sidebar.peek {
                self.close_right_sidebar_sheet();
            } else {
                self.open_right_sidebar_sheet();
                self.focus_right_panel();
            }
            return;
        }
        self.set_right_sidebar(!self.panels.right_sidebar.visible);
        if self.right_sidebar_open() {
            self.focus_right_panel();
        }
    }

    /// 带动画地显示或隐藏停靠右侧边栏。
    pub(in crate::app) fn set_right_sidebar(&mut self, visible: bool) {
        self.panels.right_sidebar.auto_hidden = false;
        self.panels.right_sidebar.focus_hidden = false;
        self.close_right_sidebar_sheet();
        if visible == self.panels.right_sidebar.visible {
            return;
        }
        let from = self.right_sidebar_shown();
        self.panels.right_sidebar.visible = visible;
        self.panels.right_sidebar.motion = self
            .motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
            .map(|clock: Clock| SidebarMotion { from, clock });
        self.relayout();
        self.request_redraw();
    }

    /// 在窄窗阈值下打开浮动右侧边栏 Sheet。
    pub(in crate::app) fn open_right_sidebar_sheet(&mut self) {
        if self.is_start_home() || self.settings.standalone {
            return;
        }
        self.close_sidebar_sheet();
        self.panels.right_sidebar.motion = None;
        self.panels.right_sidebar.peek = true;
        self.relayout();
        self.request_redraw();
    }

    /// 收起浮动右侧边栏 Sheet。
    pub(in crate::app) fn close_right_sidebar_sheet(&mut self) {
        if !self.panels.right_sidebar.peek {
            return;
        }
        self.panels.right_sidebar.peek = false;
        self.relayout();
        self.request_redraw();
    }

    /// 缩窄窗口或在窄窗恢复工作区时优先收起右侧栏，加宽后恢复。
    pub(in crate::app) fn sync_right_sidebar_for_width(&mut self, prev_w: f32, width: f32) {
        let narrow = width > 0.0 && width < RIGHT_SIDEBAR_AUTO_HIDE_WIDTH;
        if narrow
            && self.panels.right_sidebar.visible
            && (self.writing_workspace() || prev_w >= RIGHT_SIDEBAR_AUTO_HIDE_WIDTH)
        {
            let from = self.right_sidebar_shown();
            self.panels.right_sidebar.visible = false;
            self.panels.right_sidebar.auto_hidden = true;
            self.panels.right_sidebar.peek = false;
            self.panels.right_sidebar.motion = if prev_w >= RIGHT_SIDEBAR_AUTO_HIDE_WIDTH {
                self.motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
                    .map(|clock| SidebarMotion { from, clock })
            } else {
                None
            };
            self.request_redraw();
        } else if width >= RIGHT_SIDEBAR_AUTO_HIDE_WIDTH
            && (self.panels.right_sidebar.peek || self.panels.right_sidebar.auto_hidden)
        {
            self.panels.right_sidebar.peek = false;
            self.panels.right_sidebar.auto_hidden = false;
            if !self.panels.right_sidebar.visible {
                let from = self.right_sidebar_shown();
                self.panels.right_sidebar.visible = true;
                self.panels.right_sidebar.motion = self
                    .motion_clock(plinth_config::Motion::Sidebar, SIDEBAR_ANIMATION)
                    .map(|clock| SidebarMotion { from, clock });
                self.request_redraw();
            }
        }
    }

    pub(super) fn sidebar_session(&self) -> plinth_config::SidebarSession {
        use tools::LinksFilter;
        let left = &self.panels.sidebar;
        let tools = &self.panels.right_sidebar.tools;
        let tool = self.active_right_panel().and_then(|_| {
            let active = self.sidebar_tool();
            self.configured_tools()
                .contains(&active)
                .then(|| self.tool_id(active).to_owned())
        });
        plinth_config::SidebarSession {
            file_mode: match left.file_mode {
                SidebarFileMode::Tree => None,
                SidebarFileMode::FlatList => Some("flat".into()),
                SidebarFileMode::Outline => Some("outline".into()),
            },
            pinned_collapsed: left.pinned_collapsed,
            tool,
            links_filter: match tools.links_filter {
                LinksFilter::All => None,
                LinksFilter::Incoming => Some("incoming".into()),
                LinksFilter::Outgoing => Some("outgoing".into()),
            },
            tag_tree: tools.tree,
            alphabetical: tools.alphabetical,
        }
    }

    /// Restore by stable toolbar ID without opening a hidden tool or moving focus.
    pub(in crate::app) fn restore_sidebar_choices(&mut self) {
        use tools::{LinksFilter, Tool};
        let Some(root) = self.editor.root() else {
            return;
        };
        let saved = self.state.session_for(root).map(|s| &s.sidebar);
        let left = &mut self.panels.sidebar;
        left.file_mode = match saved.and_then(|s| s.file_mode.as_deref()) {
            Some("flat") => SidebarFileMode::FlatList,
            Some("outline") => SidebarFileMode::Outline,
            _ => SidebarFileMode::Tree,
        };
        left.file_mode_slide = None;
        left.pinned_collapsed = saved.is_some_and(|s| s.pinned_collapsed);
        left.left_outline_scroll = 0.;
        left.left_outline_folded.clear();

        let panel = saved.and_then(|s| s.tool.as_deref()).and_then(|id| {
            let tool = self
                .configured_tools()
                .into_iter()
                .find(|&tool| self.tool_id(tool) == id)?;
            Some(match tool {
                Tool::Outline => RightPanel::Outline,
                Tool::Plugin(i) => RightPanel::from(self.plugin_panels().get(i)?),
                _ => RightPanel::Tool(tool),
            })
        });
        let right = &mut self.panels.right_sidebar;
        right.active = panel;
        right.plugin = Default::default();
        right.tools = Default::default();
        right.tools.tree = saved.is_some_and(|s| s.tag_tree);
        right.tools.alphabetical = saved.is_some_and(|s| s.alphabetical);
        right.tools.links_filter = match saved.and_then(|s| s.links_filter.as_deref()) {
            Some("incoming") => LinksFilter::Incoming,
            Some("outgoing") => LinksFilter::Outgoing,
            _ => LinksFilter::All,
        };
        self.hits.panel.clear();
    }

    /// 恢复侧栏宽度。
    pub(crate) fn restore_right_sidebar_state(&mut self) {
        self.panels.right_sidebar.width = self
            .state
            .right_panel_width
            .map_or(DEFAULT_RIGHT_PANEL_WIDTH, |w| {
                w.clamp(MIN_RIGHT_PANEL_WIDTH, MAX_RIGHT_PANEL_WIDTH)
            });
    }

    /// 将当前右侧边栏宽度持久化到 `state.json`。
    pub(in crate::app) fn remember_right_panel_width(&mut self) {
        let width = self
            .panels
            .right_sidebar
            .width
            .clamp(MIN_RIGHT_PANEL_WIDTH, MAX_RIGHT_PANEL_WIDTH)
            .round();
        self.update_state(|state| state.right_panel_width = Some(width));
    }
}
