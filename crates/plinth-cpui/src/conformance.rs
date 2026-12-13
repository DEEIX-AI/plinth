//! 组件行为契约自动化校验工具（参考 Base UI `describeConformance` 与 Zed `component_preview`）。
//!
//! 用于在无窗口、无平台副作用的离屏渲染器上对交互组件批量验证 5 项标准契约：
//! 1. **受控 / 非受控模式一致**：同一逻辑状态下直接传值渲染与无头状态机输出渲染零像素差异；
//! 2. **`ChangeEvent::cancel()` 生效**：取消事件拦截状态变更，未取消事件正常更新状态；
//! 3. **`disabled` 禁用态契约**：禁用后不注册命中目标，指针移入既不命中也不产生视觉悬停变化；
//! 4. **`:focus-visible` 输入模态契约**：鼠标模态聚焦不显示焦点环，键盘模态聚焦才渲染焦点环；
//! 5. **`.occlude()` 遮挡拦截契约**：上方声明 `.occlude()` 的浮层彻底阻断底层组件的悬停外观与点击命中。

use std::fmt::Debug;

use plinth_render::{Color, FontKind, Rect, Renderer};

use crate::hit::{FrameInput, HitMap, InputModality};
use crate::layout::{TextBasis, render_with_input};
use crate::node::{Node, box_, vstack};
use crate::widgets::{Theme, UiCtx};

/// 离屏组件契约测试运行器（独立持有 [`TextBasis`] 与离屏 [`Renderer`]，与外部 `&Theme` 分离借用）。
pub struct ConformanceHarness {
    basis: TextBasis,
    renderer: Renderer,
    viewport: Rect,
}

impl ConformanceHarness {
    /// 创建给定逻辑尺寸的组件契约离屏测试环境（自动预留 16px 四周边距）。
    ///
    /// # Panics
    ///
    /// 离屏渲染器初始化失败时触发 panic。
    pub fn new(theme: &Theme, size: (f32, f32)) -> Self {
        let pad = 16.0;
        let (w, h) = size;
        let canvas_w = (w + pad * 2.0).max(64.0);
        let canvas_h = (h + pad * 2.0).max(64.0);
        let viewport = Rect::new(pad, pad, w, h);
        let renderer = Renderer::offscreen(canvas_w, canvas_h, 1.0, theme.surface, None, None)
            .expect("offscreen renderer initializes for conformance check");
        let metrics = renderer.metrics(FontKind::Ui, 13.0);
        let basis = TextBasis {
            ui_size: 13.0,
            x_height: metrics.x_height,
            cap_height: metrics.cap_height,
        };
        Self {
            basis,
            renderer,
            viewport,
        }
    }

    /// 返回绑定到给定 [`Theme`] 与当前度量基准的只读 [`UiCtx`]。
    pub fn ctx<'t>(&self, theme: &'t Theme) -> UiCtx<'t> {
        UiCtx::new(theme, self.basis, 13.0, 11.5)
    }

    /// 对单个组件执行全部 5 项标准行为契约断言。
    ///
    /// # Panics
    ///
    /// 当任一组件行为契约（受控一致性、取消拦截、禁用态、`:focus-visible` 或 `.occlude()`）不满足时触发 panic。
    pub fn verify<'a, A, FE, FC, FD, FH>(
        &mut self,
        name: &str,
        action: A,
        mut build_enabled: FE,
        mut build_controlled: FC,
        mut build_disabled: FD,
        mut check_cancel: FH,
    ) where
        A: Copy + PartialEq + Debug,
        FE: FnMut() -> Node<'a, A>,
        FC: FnMut() -> Node<'a, A>,
        FD: FnMut() -> Node<'a, A>,
        FH: FnMut() -> (bool, bool),
    {
        let area = self.viewport;
        let (w, h) = (area.w, area.h);

        // 1. 受控 / 非受控一致性。
        let (idle_px, idle_hits) = render_node(
            &mut self.renderer,
            self.basis,
            area,
            box_().w(w).h(h).child(build_enabled()),
            FrameInput::pointer(None),
        );
        let (ctrl_px, _) = render_node(
            &mut self.renderer,
            self.basis,
            area,
            box_().w(w).h(h).child(build_controlled()),
            FrameInput::pointer(None),
        );
        assert_eq!(
            count_diff_pixels(&idle_px, &ctrl_px),
            0,
            "[{name}] controlled vs uncontrolled render diverged",
        );

        let target_rect = idle_hits.rect_of(&action).unwrap_or_else(|| {
            panic!("[{name}] enabled widget did not register hit for {action:?}")
        });
        let pointer = (
            target_rect.x + target_rect.w * 0.5,
            target_rect.y + target_rect.h * 0.5,
        );

        // 2. ChangeEvent::cancel() 拦截语义。
        let (canceled_unchanged, accepted_applied) = check_cancel();
        assert!(
            canceled_unchanged,
            "[{name}] ChangeEvent::cancel() failed to block state transition",
        );
        assert!(
            accepted_applied,
            "[{name}] uncanceled ChangeEvent failed to apply state transition",
        );

        // 3. disabled 禁用态：不注册命中、悬停既不命中也不改像素。
        let (dis_idle_px, dis_idle_hits) = render_node(
            &mut self.renderer,
            self.basis,
            area,
            box_().w(w).h(h).child(build_disabled()),
            FrameInput::pointer(None),
        );
        assert!(
            dis_idle_hits.rect_of(&action).is_none(),
            "[{name}] disabled widget must not register hit rect",
        );
        let (dis_hover_px, dis_hover_hits) = render_node(
            &mut self.renderer,
            self.basis,
            area,
            box_().w(w).h(h).child(build_disabled()),
            FrameInput::pointer(Some(pointer)),
        );
        assert_eq!(
            dis_hover_hits.at(pointer.0, pointer.1),
            None,
            "[{name}] disabled widget must not respond to hit test",
        );
        assert_eq!(
            count_diff_pixels(&dis_idle_px, &dis_hover_px),
            0,
            "[{name}] disabled widget must not change pixels on pointer hover",
        );

        // 4. :focus-visible 仅在键盘模态渲染焦点环。
        let (mouse_focus_px, _) = render_node(
            &mut self.renderer,
            self.basis,
            area,
            box_().w(w).h(h).child(build_enabled()),
            FrameInput::pointer(None)
                .with_focused(Some(&action))
                .with_modality(InputModality::Mouse),
        );
        assert_eq!(
            count_diff_pixels(&idle_px, &mouse_focus_px),
            0,
            "[{name}] Mouse modality must not draw :focus-visible ring",
        );
        let (kbd_focus_px, _) = render_node(
            &mut self.renderer,
            self.basis,
            area,
            box_().w(w).h(h).child(build_enabled()),
            FrameInput::pointer(None)
                .with_focused(Some(&action))
                .with_modality(InputModality::Keyboard),
        );
        assert!(
            count_diff_pixels(&mouse_focus_px, &kbd_focus_px) > 0,
            "[{name}] Keyboard modality must render visible :focus-visible ring",
        );

        // 5. .occlude() 彻底阻断底层悬停外观与命中（同时先验证非遮挡悬停本身非空）。
        let (hover_px, hover_hits) = render_node(
            &mut self.renderer,
            self.basis,
            area,
            box_().w(w).h(h).child(build_enabled()),
            FrameInput::pointer(Some(pointer)),
        );
        assert_eq!(
            hover_hits.at(pointer.0, pointer.1),
            Some(&action),
            "[{name}] unoccluded hover did not hit target action",
        );
        assert!(
            count_diff_pixels(&idle_px, &hover_px) > 0,
            "[{name}] unoccluded hover produced no observable pixel change",
        );

        let occluded_tree = vstack()
            .w(w)
            .h(h)
            .child(box_().w(w).h(h).flex_shrink(0.0).child(build_enabled()))
            .child(
                box_()
                    .mt(-h)
                    .w(w)
                    .h(h)
                    .flex_shrink(0.0)
                    .bg(Color::hex(0x000000).alpha(0.0))
                    .occlude(),
            );
        let (occluded_px, occluded_hits) = render_node(
            &mut self.renderer,
            self.basis,
            area,
            occluded_tree,
            FrameInput::pointer(Some(pointer)),
        );
        assert_ne!(
            occluded_hits.at(pointer.0, pointer.1),
            Some(&action),
            "[{name}] .occlude() failed to block underlying action hit",
        );
        assert_eq!(
            count_diff_pixels(&idle_px, &occluded_px),
            0,
            "[{name}] .occlude() failed to block underlying hover appearance",
        );
    }
}

fn count_diff_pixels(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0.iter())
        .filter(|(pa, pb)| pa != pb)
        .count()
}

fn render_node<'a, A: Clone + PartialEq>(
    renderer: &mut Renderer,
    basis: TextBasis,
    viewport: Rect,
    node: Node<'a, A>,
    input: FrameInput<'_, A>,
) -> (Vec<u8>, HitMap<A>) {
    let mut hits = HitMap::new();
    let mut pending = Some((node, input));
    renderer.invalidate();
    renderer.draw(|frame| {
        if let Some((node, input)) = pending.take() {
            hits = render_with_input(frame, basis, viewport, node, input);
        }
    });
    let mut rgba = Vec::new();
    renderer
        .image()
        .expect("offscreen renderer produces image")
        .write_rgba(&mut rgba);
    (rgba, hits)
}

/// 批量声明并校验组件行为契约的宏（灵感源自 Base UI `describeConformance`）。
#[macro_export]
macro_rules! assert_widget_conformance {
    (
        name: $name:expr,
        action: $action:expr,
        size: $size:expr,
        enabled: $enabled:expr,
        controlled: $controlled:expr,
        disabled: $disabled:expr,
        cancel: $cancel:expr $(,)?
    ) => {{
        let theme = $crate::Theme::default_light();
        let mut harness = $crate::conformance::ConformanceHarness::new(&theme, $size);
        let ctx = harness.ctx(&theme);
        let mut enabled_fn = $enabled;
        let mut controlled_fn = $controlled;
        let mut disabled_fn = $disabled;
        harness.verify(
            $name,
            $action,
            || enabled_fn(ctx),
            || controlled_fn(ctx),
            || disabled_fn(ctx),
            $cancel,
        );
    }};
}
