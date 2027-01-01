//! 应用层对独立 [`plinth_cpui`] 声明式界面层的薄适配与主题注入入口。

#[allow(
    unused_imports,
    reason = "re-exports declarative UI primitives to view submodules"
)]
pub(crate) use plinth_cpui::headless;
#[allow(
    unused_imports,
    reason = "re-exports declarative UI primitives to view submodules"
)]
pub(crate) use plinth_cpui::{
    ButtonVariant, ButtonVariants, CardFrame, Disableable, Elevation, FluentBuilder, FrameInput,
    HitMap, InputModality, LaidOut, Node, PaintRefinement, PointPlacement, PopoverOptions,
    ScrollMetrics, ScrollViewport, ScrollbarSpec, Selectable, Sizable, Size, SubmenuPlacement,
    SurfaceCache, TextAlign, TextBasis, UiCtx, VisibleWindow, Widget, box_, clamp_rect, custom,
    custom_measured, custom_tinted, divider, fit_text, hstack, hstack_rev, layout, place_at_point,
    place_below_or_above, place_submenu, render, render_dirty, render_dirty_with_input,
    render_with_input, spacer, text, truncate_end, truncate_middle, vdivider, virtual_list, vstack,
};

pub(crate) mod sidebar;

/// 由界面字号与字体度量构造 [`TextBasis`]。
pub(crate) fn text_basis(ui_size: f32, metrics: plinth_render::Metrics) -> TextBasis {
    TextBasis {
        ui_size,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    }
}

/// 注入主题后的 `plinth-cpui` 通用组件重导出入口。
pub(crate) mod widgets {
    #[allow(
        unused_imports,
        reason = "re-exports declarative UI primitives to view submodules"
    )]
    pub(crate) use plinth_cpui::widgets::{
        Badge, BadgeTone, Button, ButtonKind, ButtonSpec, Card, Checkbox, CountBadge, Dialog,
        EmptyState, Feedback, FieldChrome, FilterPill, IconButton, Keycap, ListItem, ListRow,
        Popover, SearchBox, SearchChromeState, SegmentFade, SegmentLabels, SegmentStyle, Segmented,
        Select, SelectState, Slider, SliderParts, Stepper, StepperParts, StepperState, Switch,
        SwitchState, TabBar, TabItem, chevron, chip, dialog_footer, dialog_header, field_slot,
        paint_badge, paint_button, paint_card_surface, paint_keycap, paint_search_chrome,
        paint_segment_track, paint_segmented, paint_select, paint_stepper_chrome, paint_switch,
    };
}
