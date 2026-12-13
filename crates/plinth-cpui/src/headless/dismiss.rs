//! 分层浮层关闭栈（`Esc` 与外点拦截）以及级联子菜单走廊保护（[`SafePolygon`]）。

use plinth_render::Rect;

use super::event::{ChangeEvent, ChangeReason};

/// 单个浮层节点的关闭与穿透策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DismissPolicy {
    /// 按 `Escape` 时是否关闭本层。
    pub escape: bool,
    /// 点击落在边界之外时是否关闭本层。
    pub outside_press: bool,
    /// 为模态层时，无论是否允许关闭均阻止事件继续穿透至更底层。
    pub modal: bool,
}

impl Default for DismissPolicy {
    fn default() -> Self {
        Self {
            escape: true,
            outside_press: true,
            modal: false,
        }
    }
}

impl DismissPolicy {
    /// 构造拦截一切底层交互的标准模态策略。
    pub const fn modal() -> Self {
        Self {
            escape: true,
            outside_press: true,
            modal: true,
        }
    }
}

/// 注册在 [`DismissStack`] 中的单个浮层记录。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DismissLayer<Id> {
    /// 浮层的唯一标识。
    pub id: Id,
    /// 浮层的可见矩形边界（用于外点点击命中判断）。
    pub bounds: Rect,
    /// 该浮层的关闭与交互穿透策略。
    pub policy: DismissPolicy,
}

/// 维护已打开浮动层从底到顶次序的分层关闭管理器。
///
/// 处理规则与 Base UI `FloatingTree` / `useDismiss` 对齐：`Escape` 只关闭最顶层并可被
/// [`ChangeEvent::cancel`] 否决；外点点击由顶向下依次关闭直到命中包含点击坐标的层或模态屏障。
#[derive(Debug, Clone)]
pub struct DismissStack<Id> {
    layers: Vec<DismissLayer<Id>>,
}

impl<Id> Default for DismissStack<Id> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Id> DismissStack<Id> {
    /// 创建空的关闭管理栈。
    pub fn new() -> Self {
        Self { layers: Vec::new() }
    }

    /// 返回当前最顶层浮层。
    pub fn top(&self) -> Option<&DismissLayer<Id>> {
        self.layers.last()
    }

    /// 返回当前注册的浮层数量。
    pub fn len(&self) -> usize {
        self.layers.len()
    }

    /// 栈中是否没有任何浮层。
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// 清空全部浮层记录。
    pub fn clear(&mut self) {
        self.layers.clear();
    }
}

impl<Id: PartialEq> DismissStack<Id> {
    /// 注册或更新一个浮层，将其置于栈顶。
    pub fn push(&mut self, id: Id, bounds: Rect, policy: DismissPolicy) {
        self.layers.retain(|layer| layer.id != id);
        self.layers.push(DismissLayer { id, bounds, policy });
    }

    /// 按标识显式移除指定浮层，返回是否原本存在于栈中。
    pub fn remove(&mut self, id: &Id) -> bool {
        let before = self.layers.len();
        self.layers.retain(|layer| &layer.id != id);
        self.layers.len() != before
    }

    /// 处理一次 `Escape` 按键：由顶向下寻找首个响应 `escape` 的层并征询回调是否允许关闭。
    pub fn on_escape(
        &mut self,
        mut on_before_dismiss: impl FnMut(&Id, &mut ChangeEvent),
    ) -> Option<Id> {
        let mut idx = self.layers.len();
        while idx > 0 {
            idx -= 1;
            let (escape, modal) = {
                let layer = &self.layers[idx];
                (layer.policy.escape, layer.policy.modal)
            };
            if escape {
                let mut event = ChangeEvent::new(ChangeReason::EscapeKey);
                on_before_dismiss(&self.layers[idx].id, &mut event);
                if event.is_canceled() {
                    return None;
                }
                return Some(self.layers.remove(idx).id);
            }
            if modal {
                return None;
            }
        }
        None
    }

    /// 处理一次外部指针按下：由顶向下关闭未包含 `point` 且允许 `outside_press` 的层，
    /// 直到遇到命中层、模态屏障或被 [`ChangeEvent::cancel`] 阻止的层为止。
    pub fn on_outside_press(
        &mut self,
        point: (f32, f32),
        mut on_before_dismiss: impl FnMut(&Id, &mut ChangeEvent),
    ) -> Vec<Id> {
        let mut dismissed = Vec::new();
        while let Some(top) = self.layers.last() {
            if top.bounds.contains(point.0, point.1) {
                break;
            }
            if !top.policy.outside_press {
                break;
            }
            let mut event = ChangeEvent::new(ChangeReason::OutsidePress);
            on_before_dismiss(&top.id, &mut event);
            if event.is_canceled() {
                break;
            }
            if let Some(layer) = self.layers.pop() {
                dismissed.push(layer.id);
                if layer.policy.modal {
                    break;
                }
            }
        }
        dismissed
    }
}

/// 级联子菜单斜向移动保护走廊（三角安全区，对应 Ariakit / Base UI `SafePolygon`）。
///
/// 记录触发点 `origin` 向展开的子菜单卡片 `target` 张开的三角形保护区：鼠标从触发行向子菜单
/// 斜向移动经过父菜单其它行时不会意外收起子菜单；而一旦垂直向下/向上移出该走廊则立即退出保护。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SafePolygon {
    /// 鼠标在父级触发行上的离开锚点坐标。
    pub origin: (f32, f32),
    /// 展开的目标子菜单矩形。
    pub target: Rect,
    /// 在目标子菜单边缘额外放宽的像素容差。
    pub buffer: f32,
}

impl SafePolygon {
    /// 创建一个从 `origin` 指向 `target` 的安全三角走廊。
    pub const fn new(origin: (f32, f32), target: Rect, buffer: f32) -> Self {
        Self {
            origin,
            target,
            buffer,
        }
    }

    /// 判断当前指针坐标 `point` 是否仍处于向 `target` 移动的安全走廊或目标卡片自身范围内。
    pub fn contains(&self, point: (f32, f32)) -> bool {
        if self.target.w <= 0.0
            || self.target.h <= 0.0
            || !point.0.is_finite()
            || !point.1.is_finite()
        {
            return false;
        }
        let buf = self.buffer.max(0.0);
        if self.target.inset(-buf, -buf).contains(point.0, point.1) {
            return true;
        }

        let (ox, oy) = self.origin;
        let t = self.target;
        let (b, c) = if ox < t.x {
            if point.0 <= ox {
                return false;
            }
            ((t.x, t.y - buf), (t.x, t.bottom() + buf))
        } else if ox > t.right() {
            if point.0 >= ox {
                return false;
            }
            ((t.right(), t.y - buf), (t.right(), t.bottom() + buf))
        } else if oy < t.y {
            if point.1 <= oy {
                return false;
            }
            ((t.x - buf, t.y), (t.right() + buf, t.y))
        } else if oy > t.bottom() {
            if point.1 >= oy {
                return false;
            }
            ((t.x - buf, t.bottom()), (t.right() + buf, t.bottom()))
        } else {
            return false;
        };

        point_in_triangle(point, (ox, oy), b, c)
    }
}

fn point_in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let cross = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| -> f32 {
        (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
    };
    let d1 = cross(p, a, b);
    let d2 = cross(p, b, c);
    let d3 = cross(p, c, a);
    let eps = 1e-3;
    let has_neg = d1 < -eps || d2 < -eps || d3 < -eps;
    let has_pos = d1 > eps || d2 > eps || d3 > eps;
    !(has_neg && has_pos)
}
