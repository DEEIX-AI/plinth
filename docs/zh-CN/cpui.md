# `plinth-cpui`

Plinth 基于 CPU 渲染的无状态声明式桌面界面层（CPUI 2.0）。

- **纯 CPU 渲染**：不依赖 GPU、WebView 或系统原生控件，可在桌面端、浏览器 `wasm32` 与离屏测试环境完整布局、绘制并做像素级回归验证。
- **三阶段零 `hovered` 管线**：每帧执行 `layout（Taffy Flexbox） -> prepaint / 逆序遮挡裁决 -> paint`，由框架统一解析 `.hover()`、`.group()` / `.group_hover()` / `.visible_on_hover()`、`.active()`、`.focus_visible()`（`:focus-visible` 输入模态区分）与 `.occlude()` 浮层遮挡。
- **跨帧布局复用与局部重绘**：支持非破坏性复用已布局树（`LaidOut::repaint_*`）、视口裁剪剔除、局部脏区重绘（`paint_dirty_with_input` / `repaint_dirty_with_input`）、像素快照复用（`SurfaceCache`）与 $O(\text{visible})$ 虚拟列表（`VisibleWindow` / `virtual_list`）。
- **无头状态机**：提供平台无关的 `headless` 交互原语（`ChangeEvent::cancel()` / `ControlFlags` / `ListNavState` / `DismissStack` / `SafePolygon` / `TransitionState` / `FieldState`）。

## 架构层次

```text
应用层（plinth-app / plinth-web）
  ├── 无头状态层（headless）：ChangeEvent::cancel() / ControlFlags / ListNavState / DismissStack / SafePolygon / TransitionState / FieldState
  ├── 组件层（widgets）：UiCtx + 语义 Theme + 能力 Trait + 13 组声明式 Builder / 复合组件 + paint_* 底层原语
  ├── 交互层（HitMap / FrameInput / SurfaceCache / popover / scroll）：命中表、输入快照、快照复用、浮层避让与虚拟列表
  ├── 布局层（layout / LaidOut::{paint_*, repaint_*} / render* / wrap_text）：Taffy Flexbox 测量、prepaint 遮挡裁决、折行与局部脏区重绘
  └── 描述层（Node / PaintRefinement）：vstack / hstack / hstack_rev / box_ / spacer / divider / vdivider / text / custom / custom_measured
        ├── CPU 光栅化引擎（plinth-render）
        └── 语义颜色与状态推导（plinth-theme）
```

## 组件状态配色

宿主在主题或强调色变化时用 `Theme::from_palette` 生成控件配色。绘制时用 `theme.controls.primary.resolve(enabled, hovered, pressed)` 获取背景和前景，或者在声明式组件上使用 `.hover(|s| s.colors(states.hover))`。容器的交互前景会传给文本和 `custom_tinted` 图标，嵌套的可点击子节点独立决定自己的状态。

[主题规范](https://github.com/DEEIX-AI/plinth-extensions/blob/main/docs/zh-CN/themes.md#按钮和标签的交互色)列出了色阶、字色校正和可选覆盖字段。

## 快速上手

运行独立离屏示例（无需窗口系统）：

```bash
cargo run -p plinth-cpui --example offscreen_demo
```

运行全部单元测试、契约集成测试与文档示例测试：

```bash
cargo test -p plinth-cpui
```

## 核心能力速查

| 层次 | 入口 |
|---|---|
| 布局原语 | `vstack`、`hstack`、`hstack_rev`、`box_`、`spacer`、`divider`、`vdivider`、`text`、`custom`、`custom_measured` |
| 交互与样式精化 | `Node::{hover, group, group_hover, visible_on_hover, active, focus_visible, occlude}`、`PaintRefinement` |
| 布局与跨帧复用 | `layout`、`render`、`render_with_input`、`render_dirty`、`render_dirty_with_input`、`LaidOut::{root_size, paint_*, repaint_*}`、`wrap_text` |
| 命中与缓存 | `HitMap`、`FrameInput`、`InputModality`、`SurfaceCache` |
| 浮层与虚拟滚动 | `place_below_or_above`、`place_at_point`、`place_submenu`、`clamp_rect`、`ScrollViewport`、`ScrollMetrics`、`ScrollbarSpec`、`VisibleWindow`、`virtual_list` |
| 能力 Trait 与上下文 | `UiCtx`、`Theme`、`Size`、`Elevation`、`ButtonVariant`、`Widget`、`Disableable`、`Sizable`、`Selectable`、`ButtonVariants` |
| 声明式 Builder 组件 | `Button`、`IconButton`、`Badge`、`Card`、`Checkbox`、`Switch`、`Select`、`Segmented`、`Stepper`、`SearchBox`、`ListItem`、`TabItem`、`TabBar`、`Dialog`、`Popover` |
| 无头交互原语 | `headless::{ChangeReason, ChangeEvent, ControlFlags, ListNavState, step_index, find_typeahead_match, DismissStack, SafePolygon, TransitionState, place_popup, FieldState}` |

## 接入纵向滚动

给 `ScrollViewport` 传入固定的裁剪区域、内容高度和逻辑位置。在每帧开始时叠加一次手势产生的临时位移，绘制和命中都使用这份快照。

```rust
let view = ScrollViewport::new(clip, count as f32 * row_height, position)
    .with_overscroll(translation);
for index in view.visible_rows(row_height, count) {
    let row = view.row(index, row_height);
    draw_row(index, row, view.clip());
}
let hovered = view.row_at(pointer_y, row_height, count);
```

- 行底色、图标和文字共用 `row`。选中动画只对内容坐标做插值。
- 变高内容用 `screen_y` 和 `content_y` 在内容与窗口坐标间换算。按屏幕上已显示的帧处理点击。
- 滑块绘制、抓取和拖动使用同一份 `ScrollbarSpec` 与 `view.thumb`、`view.drag_to`。保存阅读位置时只取 `view.metrics().offset`。
- 应用层管理手势生命周期。CPUI 只计算几何，平台事件、窗口句柄与文档状态留在应用层。

## 依赖边界与跨平台复用

- **唯一外部运行时依赖**：仅依赖 `taffy`、`plinth-render` 与 `unicode-segmentation`，彻底不依赖窗口系统、`plinth-app` 或文件系统。
- **跨端一致**：Desktop（macOS / Linux / Windows）与浏览器端（`plinth-web` `wasm32-unknown-unknown`）共享完全一致的排版、无头状态机与离屏像素契约。
