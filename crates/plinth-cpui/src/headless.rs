//! 无渲染行为状态机与交互协议内核（借鉴 Base UI / Ariakit 无头原语设计）。
//!
//! 本模块不依赖窗口系统与像素渲染器，保持零新增外部依赖，供补全列表、快速打开面板、弹出菜单、
//! 对话框焦点环与表单校验共用：
//! - [`ChangeReason`]、[`ChangeEvent::cancel`] 取消契约与正交 [`ControlFlags`] 位标记；
//! - [`step_index`]、[`find_typeahead_match`] 与 [`ListNavState`] 列表键盘/键入跳转；
//! - [`DismissStack`] 分层 `Esc`/外点拦截，以及级联子菜单 [`SafePolygon`] 走廊保护；
//! - [`TransitionPhase`] / [`TransitionState`] 四阶段开关动画与 [`PopupPlacement`] 自适应翻转；
//! - [`Validity`] 与带异步校验防乱序令牌的 [`FieldState`]。
//!
//! # 示例
//!
//! ```
//! use plinth_cpui::headless::{ChangeReason, ListNavState, TransitionPhase, TransitionState};
//!
//! let mut nav = ListNavState::new();
//! let labels = ["Alpha", "Beta (disabled)", "Gamma"];
//! let hit = nav.move_by(1, labels.len(), true, |i| i == 1);
//! assert_eq!(hit, Some(0));
//! let hit = nav.move_by(1, labels.len(), true, |i| i == 1);
//! assert_eq!(hit, Some(2));
//!
//! let mut anim = TransitionState::new(150.0, 100.0);
//! anim.open();
//! assert_eq!(anim.phase(), TransitionPhase::Starting);
//! assert_eq!(anim.tick(150.0), TransitionPhase::Open);
//! ```

mod dismiss;
mod event;
mod field;
mod list_nav;
mod transition;

pub use dismiss::{DismissLayer, DismissPolicy, DismissStack, SafePolygon};
pub use event::{ChangeEvent, ChangeReason, ControlFlags};
pub use field::{FieldState, Validity};
pub use list_nav::{ListNavState, find_typeahead_match, step_index};
pub use transition::{
    Alignment, PlacedPopup, PopupPlacement, Side, TransitionPhase, TransitionState, place_popup,
};
