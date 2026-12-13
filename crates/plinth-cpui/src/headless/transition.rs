//! 四阶段开关过渡动画状态机（[`TransitionState`]）与自适应方向弹出定位（[`place_popup`]）。

use plinth_render::Rect;

use super::event::{ChangeEvent, ChangeReason};
use crate::popover::clamp_rect;

/// 弹出层 / 面板过渡生命周期阶段（对齐 Base UI `useTransitionStatus`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TransitionPhase {
    /// 未挂载或已完全退出。
    #[default]
    Unmounted,
    /// 正在执行进入动画。
    Starting,
    /// 已完全展开稳定态。
    Open,
    /// 正在执行退出动画（动画结束后进入 `Unmounted`）。
    Ending,
}

/// 纯数据驱动的四阶段进退场过渡状态机（不持有系统时钟，由宿主按 `dt_ms` 推进）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionState {
    phase: TransitionPhase,
    elapsed_ms: f32,
    enter_ms: f32,
    exit_ms: f32,
}

impl Default for TransitionState {
    fn default() -> Self {
        Self::new(0.0, 0.0)
    }
}

impl TransitionState {
    /// 创建指定进入和退出时长（毫秒）的过渡状态机。
    pub fn new(enter_ms: f32, exit_ms: f32) -> Self {
        Self {
            phase: TransitionPhase::Unmounted,
            elapsed_ms: 0.0,
            enter_ms: enter_ms.max(0.0),
            exit_ms: exit_ms.max(0.0),
        }
    }

    /// 返回当前所处的过渡阶段。
    pub const fn phase(&self) -> TransitionPhase {
        self.phase
    }

    /// 浮层当前是否仍处于需要挂载/绘制的状态（含进入和退出过程）。
    pub const fn is_mounted(&self) -> bool {
        !matches!(self.phase, TransitionPhase::Unmounted)
    }

    /// 浮层逻辑上是否处于打开意图（进入中或已完全展开）。
    pub const fn is_open(&self) -> bool {
        matches!(
            self.phase,
            TransitionPhase::Starting | TransitionPhase::Open
        )
    }

    /// 返回当前过渡视觉进度（`0.0` 全透明/收起，`1.0` 完全展开）。
    pub fn progress(&self) -> f32 {
        match self.phase {
            TransitionPhase::Unmounted => 0.0,
            TransitionPhase::Open => 1.0,
            TransitionPhase::Starting => {
                if self.enter_ms <= 0.0 {
                    1.0
                } else {
                    (self.elapsed_ms / self.enter_ms).clamp(0.0, 1.0)
                }
            }
            TransitionPhase::Ending => {
                if self.exit_ms <= 0.0 {
                    0.0
                } else {
                    (1.0 - self.elapsed_ms / self.exit_ms).clamp(0.0, 1.0)
                }
            }
        }
    }

    /// 立即启动进入动画（或零时长下直接进入 `Open`）。
    pub fn open(&mut self) {
        if self.phase == TransitionPhase::Open {
            return;
        }
        let current = self.progress();
        if self.enter_ms <= 0.0 {
            self.phase = TransitionPhase::Open;
            self.elapsed_ms = 0.0;
        } else {
            self.phase = TransitionPhase::Starting;
            self.elapsed_ms = current * self.enter_ms;
        }
    }

    /// 立即启动退出动画（或零时长下直接进入 `Unmounted`）。
    pub fn close(&mut self) {
        if self.phase == TransitionPhase::Unmounted {
            return;
        }
        let current = self.progress();
        if self.exit_ms <= 0.0 {
            self.phase = TransitionPhase::Unmounted;
            self.elapsed_ms = 0.0;
        } else {
            self.phase = TransitionPhase::Ending;
            self.elapsed_ms = (1.0 - current) * self.exit_ms;
        }
    }

    /// 通过可取消的 `on_change` 协议请求开关状态切换；若被否决则保持原态并返回 `false`。
    pub fn request_open_change(
        &mut self,
        next_open: bool,
        reason: ChangeReason,
        mut on_change: impl FnMut(bool, &mut ChangeEvent),
    ) -> bool {
        let mut event = ChangeEvent::new(reason);
        on_change(next_open, &mut event);
        if event.is_canceled() {
            return false;
        }
        if next_open {
            self.open();
        } else {
            self.close();
        }
        true
    }

    /// 推进 `dt_ms` 毫秒并返回更新后的阶段。
    pub fn tick(&mut self, dt_ms: f32) -> TransitionPhase {
        let dt = dt_ms.max(0.0);
        match self.phase {
            TransitionPhase::Starting => {
                self.elapsed_ms += dt;
                if self.elapsed_ms >= self.enter_ms {
                    self.phase = TransitionPhase::Open;
                    self.elapsed_ms = 0.0;
                }
            }
            TransitionPhase::Ending => {
                self.elapsed_ms += dt;
                if self.elapsed_ms >= self.exit_ms {
                    self.phase = TransitionPhase::Unmounted;
                    self.elapsed_ms = 0.0;
                }
            }
            TransitionPhase::Unmounted | TransitionPhase::Open => {}
        }
        self.phase
    }
}

/// 弹出层相对锚点期望放置的一侧方向。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Side {
    /// 放置于锚点上方。
    Top,
    /// 放置于锚点下方。
    #[default]
    Bottom,
    /// 放置于锚点左侧。
    Left,
    /// 放置于锚点右侧。
    Right,
}

impl Side {
    /// 返回相反侧方向，供空间不足时翻转使用。
    pub const fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// 弹出层沿着正交对齐轴线的对齐方式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Alignment {
    /// 起始边对齐（左对齐 / 顶对齐）。
    #[default]
    Start,
    /// 居中对齐。
    Center,
    /// 末端对齐（右对齐 / 底对齐）。
    End,
}

/// 声明式四方向弹出定位配置（支持越界翻转与视口平滑夹紧）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopupPlacement {
    /// 首选放置在锚点的哪一侧。
    pub side: Side,
    /// 沿着锚点正交轴线的对齐方式。
    pub align: Alignment,
    /// 与视口四边保持的最小安全留白（逻辑像素）。
    pub margin: f32,
    /// 弹出层边缘与锚点之间的间距（逻辑像素）。
    pub offset: f32,
    /// 当首选一侧越界而对侧更宽敞时是否自动翻转到对侧。
    pub flip: bool,
    /// 是否将正交轴与边界位置夹紧至视口留白范围内。
    pub shift: bool,
}

impl Default for PopupPlacement {
    fn default() -> Self {
        Self {
            side: Side::Bottom,
            align: Alignment::Start,
            margin: 8.0,
            offset: 4.0,
            flip: true,
            shift: true,
        }
    }
}

/// 计算后的弹出层几何矩形与最终落位方向（翻转后可能与请求方向相反）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedPopup {
    /// 最终定位后的弹出层矩形。
    pub rect: Rect,
    /// 实际采用的放置方向（若触发翻转则为原方向对侧）。
    pub side: Side,
}

/// 根据四方向 `placement` 将尺寸为 `size` 的弹出层放置在 `anchor` 旁并适配 `viewport` 边界。
pub fn place_popup(
    anchor: Rect,
    viewport: Rect,
    size: (f32, f32),
    placement: PopupPlacement,
) -> PlacedPopup {
    let margin = placement.margin.max(0.0);
    let bounds = Rect::new(
        viewport.x + margin,
        viewport.y + margin,
        (viewport.w - 2.0 * margin).max(0.0),
        (viewport.h - 2.0 * margin).max(0.0),
    );
    let w = size.0.min(bounds.w).max(0.0);
    let h = size.1.min(bounds.h).max(0.0);

    let fits_side = |side: Side| -> f32 {
        match side {
            Side::Top => (anchor.y - placement.offset) - bounds.y - h,
            Side::Bottom => bounds.bottom() - (anchor.bottom() + placement.offset) - h,
            Side::Left => (anchor.x - placement.offset) - bounds.x - w,
            Side::Right => bounds.right() - (anchor.right() + placement.offset) - w,
        }
    };

    let side = if placement.flip {
        let primary = fits_side(placement.side);
        let opposite = fits_side(placement.side.opposite());
        if primary < 0.0 && opposite > primary {
            placement.side.opposite()
        } else {
            placement.side
        }
    } else {
        placement.side
    };

    let (x, y) = match side {
        Side::Top | Side::Bottom => {
            let x = match placement.align {
                Alignment::Start => anchor.x,
                Alignment::Center => anchor.x + (anchor.w - w) / 2.0,
                Alignment::End => anchor.right() - w,
            };
            let y = if side == Side::Top {
                anchor.y - placement.offset - h
            } else {
                anchor.bottom() + placement.offset
            };
            (x, y)
        }
        Side::Left | Side::Right => {
            let x = if side == Side::Left {
                anchor.x - placement.offset - w
            } else {
                anchor.right() + placement.offset
            };
            let y = match placement.align {
                Alignment::Start => anchor.y,
                Alignment::Center => anchor.y + (anchor.h - h) / 2.0,
                Alignment::End => anchor.bottom() - h,
            };
            (x, y)
        }
    };

    let raw = Rect::new(x, y, w, h);
    let rect = if placement.shift {
        clamp_rect(raw, viewport, margin)
    } else {
        raw
    };
    PlacedPopup { rect, side }
}
