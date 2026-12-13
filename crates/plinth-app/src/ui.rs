//! 应用层对独立 [`plinth_cpui`] 声明式界面层的薄适配与主题注入入口。

#[allow(unused_imports)]
pub(crate) use plinth_cpui::{
    CardFrame, HitMap, LaidOut, Node, PointPlacement, PopoverOptions, ScrollMetrics, ScrollbarSpec,
    SubmenuPlacement, SurfaceCache, TextAlign, TextBasis, VisibleWindow, box_, clamp_rect, custom,
    custom_measured, divider, fit_text, hstack, hstack_rev, layout, place_at_point,
    place_below_or_above, place_submenu, render, render_dirty, spacer, text, truncate_end,
    truncate_middle, vdivider, virtual_list, vstack,
};

/// 由界面字号与字体度量构造 [`TextBasis`]。
pub(crate) fn text_basis(ui_size: f32, metrics: plinth_render::Metrics) -> TextBasis {
    TextBasis {
        ui_size,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    }
}

/// 将应用主题 [`crate::theme::Palette`] 注入到 `plinth-cpui` 通用组件的薄适配封装。
pub(crate) mod widgets {
    use std::borrow::Cow;

    use crate::theme::Palette;
    use plinth_cpui::Node;
    #[allow(unused_imports)]
    pub(crate) use plinth_cpui::widgets::{
        BadgeTone, ButtonKind, ButtonSpec, SearchChromeState, SelectState, StepperParts,
        StepperState, SwitchState, chevron, chip, field_slot, paint_badge, paint_button,
        paint_card_surface, paint_inset_surface, paint_search_chrome, paint_segment_track,
        paint_segmented, paint_select, paint_stepper_chrome, paint_switch,
    };

    /// 构造标准圆角操作按钮。
    pub(crate) fn action_button<'a, A>(
        p: &Palette,
        size: f32,
        title: impl Into<Cow<'a, str>>,
        kind: ButtonKind,
        hovered: bool,
        action: A,
    ) -> Node<'a, A> {
        plinth_cpui::widgets::action_button(&p.cpui_theme(), size, title, kind, hovered, action)
    }

    /// 构造对话框标准标题栏。
    pub(crate) fn dialog_header<'a, A>(
        p: &Palette,
        size: f32,
        title: impl Into<Cow<'a, str>>,
        close_hovered: bool,
        close_action: A,
    ) -> Node<'a, A> {
        plinth_cpui::widgets::dialog_header(
            &p.cpui_theme(),
            size,
            title,
            close_hovered,
            close_action,
        )
    }

    /// 构造对话框标准底部操作栏。
    pub(crate) fn dialog_footer<'a, A>(
        p: &Palette,
        sizes: (f32, f32),
        error: Option<Cow<'a, str>>,
        cancel: ButtonSpec<'a, A>,
        confirm: ButtonSpec<'a, A>,
    ) -> Node<'a, A> {
        plinth_cpui::widgets::dialog_footer(&p.cpui_theme(), sizes, error, cancel, confirm)
    }

    /// 构造带左侧复选框图标与右侧标签的勾选项节点。
    pub(crate) fn checkbox<'a, A>(
        p: &Palette,
        size: f32,
        label: impl Into<Cow<'a, str>>,
        checked: bool,
        action: A,
    ) -> Node<'a, A> {
        plinth_cpui::widgets::checkbox(&p.cpui_theme(), size, label, checked, action)
    }

    /// 构造声明式胶囊状态徽标节点。
    #[allow(dead_code)]
    pub(crate) fn badge<'a, A>(
        p: &Palette,
        size: f32,
        height: f32,
        label: impl Into<Cow<'a, str>>,
        tone: BadgeTone,
    ) -> Node<'a, A> {
        plinth_cpui::widgets::badge(&p.cpui_theme(), size, height, label, tone)
    }

    /// 构造声明式卡片底面容器节点。
    #[allow(dead_code)]
    pub(crate) fn card_surface<'a, A>(p: &Palette, child: Node<'a, A>) -> Node<'a, A> {
        plinth_cpui::widgets::card_surface(&p.cpui_theme(), child)
    }

    /// 构造声明式滑动开关节点。
    #[allow(dead_code)]
    pub(crate) fn switch<'a, A>(
        p: &Palette,
        width: f32,
        height: f32,
        state: SwitchState,
        action: A,
    ) -> Node<'a, A> {
        plinth_cpui::widgets::switch(&p.cpui_theme(), width, height, state, action)
    }

    /// 构造声明式胶囊分段选择器。
    #[allow(dead_code)]
    pub(crate) fn segmented<'a, A>(
        p: &Palette,
        size: f32,
        labels: &[&'a str],
        active: usize,
        hovered: Option<usize>,
        make_action: impl FnMut(usize) -> A,
    ) -> Node<'a, A> {
        plinth_cpui::widgets::segmented(&p.cpui_theme(), size, labels, active, hovered, make_action)
    }

    /// 构造声明式下拉选择器 / 子页面触发器节点。
    #[allow(dead_code)]
    pub(crate) fn select<'a, A>(
        p: &Palette,
        size: f32,
        width: f32,
        state: SelectState<'a>,
        action: A,
    ) -> Node<'a, A> {
        plinth_cpui::widgets::select(&p.cpui_theme(), size, width, state, action)
    }
}
