//! 声明式界面的通用命中表与帧内指针/焦点输入快照。
//!
//! 条目按绘制顺序记录：同一点同时落在父节点与子节点、或底层与带 `.occlude()` 的浮层上时，
//! [`HitMap::at`] 逆序查找并在遇到遮挡层时停止向下穿透。

use plinth_render::Rect;

/// 最近一次用户交互的输入模态，用于决定 `:focus-visible` 焦点环显隐与键盘导航时抑制残留悬停。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InputModality {
    /// 指针设备交互（允许悬停高亮，不展示键盘专用焦点环）。
    #[default]
    Mouse,
    /// 键盘交互（隐藏悬停高亮，允许渲染 `:focus-visible` 焦点环）。
    Keyboard,
    /// 触摸交互（无指针悬停高亮）。
    Touch,
}

/// 宿主在每帧绘制时传入的只读指针、按下与焦点快照，替代散落在组件接口中的 `hovered: bool`。
#[derive(Debug, PartialEq)]
pub struct FrameInput<'a, A> {
    /// 窗口内当前指针逻辑像素坐标；指针在窗口外或被忽略时为 `None`。
    pub pointer: Option<(f32, f32)>,
    /// 当前按下的交互动作（若按下未释放且希望呈现 `active` 样式）。
    pub pressed: Option<&'a A>,
    /// 当前持有焦点的交互动作（在 [`InputModality::Keyboard`] 下会触发 `.focus_visible(...)`）。
    pub focused: Option<&'a A>,
    /// 最近一次输入模态。
    pub modality: InputModality,
}

impl<A> Clone for FrameInput<'_, A> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<A> Copy for FrameInput<'_, A> {}

impl<A> Default for FrameInput<'_, A> {
    fn default() -> Self {
        Self {
            pointer: None,
            pressed: None,
            focused: None,
            modality: InputModality::Mouse,
        }
    }
}

impl<'a, A> FrameInput<'a, A> {
    /// 基于指针位置构造默认输入快照。
    pub fn pointer(pointer: Option<(f32, f32)>) -> Self {
        Self {
            pointer,
            ..Self::default()
        }
    }

    /// 设置当前按下的动作标识。
    pub fn with_pressed(mut self, pressed: Option<&'a A>) -> Self {
        self.pressed = pressed;
        self
    }

    /// 设置当前持有焦点的动作标识。
    pub fn with_focused(mut self, focused: Option<&'a A>) -> Self {
        self.focused = focused;
        self
    }

    /// 设置最近输入模态。
    pub fn with_modality(mut self, modality: InputModality) -> Self {
        self.modality = modality;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
enum HitEntry<A> {
    Action(Rect, A),
    Occlude(Rect),
}

/// 一帧绘制产出的交互命中表。
///
/// 条目按绘制顺序追加：同一点同时落在父节点与子节点、或底层与带遮挡（`occlude`）的浮层上时，
/// [`HitMap::at`] 逆序查找，因此后绘制的顶层区域优先命中，并在遮挡边界截断穿透。
#[must_use = "命中表应交由输入判定消费，不要丢弃"]
#[derive(Debug, Clone, PartialEq)]
pub struct HitMap<A> {
    entries: Vec<HitEntry<A>>,
}

impl<A> Default for HitMap<A> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<A> HitMap<A> {
    /// 创建空命中表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 清空全部命中条目，保留已分配的容量。
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// 记录一块可交互区域；宽或高不大于 0 时忽略。
    pub fn push(&mut self, rect: Rect, action: A) {
        if rect.w > 0.0 && rect.h > 0.0 {
            self.entries.push(HitEntry::Action(rect, action));
        }
    }

    /// 记录一块阻断穿透的遮挡区域（如模态卡片或下拉面板底框）；宽或高不大于 0 时忽略。
    pub fn push_occlude(&mut self, rect: Rect) {
        if rect.w > 0.0 && rect.h > 0.0 {
            self.entries.push(HitEntry::Occlude(rect));
        }
    }

    /// 返回落在 `(x, y)` 处的最顶层未遮挡动作；被遮挡或未命中任何区域时返回 `None`。
    pub fn at(&self, x: f32, y: f32) -> Option<&A> {
        for entry in self.entries.iter().rev() {
            match entry {
                HitEntry::Action(rect, action) if rect.contains(x, y) => return Some(action),
                HitEntry::Occlude(rect) if rect.contains(x, y) => return None,
                _ => {}
            }
        }
        None
    }

    /// 返回落在 `(x, y)` 处的最顶层未遮挡动作对应的矩形，可用于局部脏区并集计算。
    pub fn hit_rect_at(&self, x: f32, y: f32) -> Option<Rect> {
        for entry in self.entries.iter().rev() {
            match entry {
                HitEntry::Action(rect, _) if rect.contains(x, y) => return Some(*rect),
                HitEntry::Occlude(rect) if rect.contains(x, y) => return None,
                _ => {}
            }
        }
        None
    }

    /// 比较前后两个指针坐标命中的动作是否发生变化，用于在鼠标移动时按需触发重绘。
    pub fn hover_changed(&self, prev: Option<(f32, f32)>, next: Option<(f32, f32)>) -> bool
    where
        A: PartialEq,
    {
        let prev_action = prev.and_then(|(x, y)| self.at(x, y));
        let next_action = next.and_then(|(x, y)| self.at(x, y));
        prev_action != next_action
    }

    /// 计算指针从 `prev` 移至 `next` 后需要局部重绘的矩形并集；若悬停动作未变化则返回 `None`。
    pub fn hover_dirty_rect(
        &self,
        prev: Option<(f32, f32)>,
        next: Option<(f32, f32)>,
    ) -> Option<Rect>
    where
        A: PartialEq,
    {
        if !self.hover_changed(prev, next) {
            return None;
        }
        let prev_rect = prev.and_then(|(x, y)| self.hit_rect_at(x, y));
        let next_rect = next.and_then(|(x, y)| self.hit_rect_at(x, y));
        match (prev_rect, next_rect) {
            (Some(a), Some(b)) => Some(union_rect(a, b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    /// 返回动作 `target` 对应的矩形（若重复出现则取最顶层一条），用于测试或弹出菜单锚定。
    pub fn rect_of(&self, target: &A) -> Option<Rect>
    where
        A: PartialEq,
    {
        self.entries.iter().rev().find_map(|entry| match entry {
            HitEntry::Action(rect, action) if action == target => Some(*rect),
            _ => None,
        })
    }

    /// 消费命中表并取出全部 `(矩形, 动作)` 记录，便于与现有命中列表对接。
    pub fn into_entries(self) -> Vec<(Rect, A)> {
        self.entries
            .into_iter()
            .filter_map(|entry| match entry {
                HitEntry::Action(rect, action) => Some((rect, action)),
                HitEntry::Occlude(_) => None,
            })
            .collect()
    }

    /// 返回全部交互动作条目对应的 `(矩形, &动作)` 迭代器，按插入顺序排列（不含遮挡层）。
    pub fn entries(&self) -> impl Iterator<Item = (Rect, &A)> + '_ {
        self.entries.iter().filter_map(|entry| match entry {
            HitEntry::Action(rect, action) => Some((*rect, action)),
            HitEntry::Occlude(_) => None,
        })
    }

    /// 按插入顺序合并另一张命中表的全部条目（含动作与遮挡层）。
    pub fn merge(&mut self, other: Self) {
        self.entries.extend(other.entries);
    }

    /// 保留满足 `keep` 的交互动作条目；遮挡层原样保留。
    pub fn retain(&mut self, mut keep: impl FnMut(&A) -> bool) {
        self.entries.retain(|entry| match entry {
            HitEntry::Action(_, action) => keep(action),
            HitEntry::Occlude(_) => true,
        });
    }

    /// 返回全部交互动作条目对应的矩形迭代器（不含遮挡层）。
    pub fn rects(&self) -> impl Iterator<Item = Rect> + '_ {
        self.entries.iter().filter_map(|entry| match entry {
            HitEntry::Action(rect, _) => Some(*rect),
            HitEntry::Occlude(_) => None,
        })
    }

    /// 命中表是否不包含任何交互动作条目。
    pub fn is_empty(&self) -> bool {
        !self
            .entries
            .iter()
            .any(|entry| matches!(entry, HitEntry::Action(..)))
    }

    /// 已记录的交互动作条目数。
    pub fn len(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| matches!(entry, HitEntry::Action(..)))
            .count()
    }
}

fn union_rect(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let right = a.right().max(b.right());
    let bottom = a.bottom().max(b.bottom());
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_skips_occlude_and_preserves_insertion_order() {
        let mut map = HitMap::new();
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let occ = Rect::new(2.0, 2.0, 6.0, 6.0);
        let b = Rect::new(4.0, 4.0, 4.0, 4.0);
        map.push(a, "a");
        map.push_occlude(occ);
        map.push(b, "b");
        let list: Vec<_> = map.entries().collect();
        assert_eq!(list, vec![(a, &"a"), (b, &"b")]);
        assert_eq!(map.at(3.0, 3.0), None);
        assert_eq!(map.at(5.0, 5.0), Some(&"b"));
    }

    #[test]
    fn merge_appends_actions_and_occlude_layers() {
        let mut base = HitMap::new();
        base.push(Rect::new(0.0, 0.0, 20.0, 20.0), 1);

        let mut overlay = HitMap::new();
        overlay.push_occlude(Rect::new(5.0, 5.0, 10.0, 10.0));
        overlay.push(Rect::new(8.0, 8.0, 4.0, 4.0), 2);

        base.merge(overlay);
        assert_eq!(base.at(1.0, 1.0), Some(&1));
        assert_eq!(base.at(6.0, 6.0), None);
        assert_eq!(base.at(9.0, 9.0), Some(&2));
        assert_eq!(base.len(), 2);
    }

    #[test]
    fn retain_filters_actions_and_keeps_occlude() {
        let mut map = HitMap::new();
        map.push(Rect::new(0.0, 0.0, 20.0, 20.0), "keep");
        map.push_occlude(Rect::new(5.0, 5.0, 10.0, 10.0));
        map.push(Rect::new(6.0, 6.0, 4.0, 4.0), "drop");

        map.retain(|a| *a == "keep");
        assert_eq!(map.at(1.0, 1.0), Some(&"keep"));
        assert_eq!(map.at(7.0, 7.0), None);
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn partial_eq_compares_entries() {
        let mut a = HitMap::new();
        a.push(Rect::new(0.0, 0.0, 10.0, 10.0), 1);
        a.push_occlude(Rect::new(2.0, 2.0, 4.0, 4.0));

        let mut b = HitMap::new();
        b.push(Rect::new(0.0, 0.0, 10.0, 10.0), 1);
        assert_ne!(a, b);

        b.push_occlude(Rect::new(2.0, 2.0, 4.0, 4.0));
        assert_eq!(a, b);
    }
}
