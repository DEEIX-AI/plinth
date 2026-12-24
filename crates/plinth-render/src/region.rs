//! 物理像素脏区集合（最多 6 个互不相交矩形，零堆分配）与多缓冲追帧规划。
//!
//! 相交或相邻矩形会合并以保证每个像素至多绘制一次；超过上限 [`MAX`] 时合并面积增量
//! 最小的一对并递归归一。不漏掉任何脏区，但必要时可能略大于精确并集。

use crate::draw::canvas::IRect;

/// 单个脏区集合最多保留的不相交矩形数。
pub(crate) const MAX: usize = 6;

/// 多缓冲历史记录条数（不少于呈现缓冲的最大轮转数）。
pub(crate) const HISTORY: usize = 4;

/// 某块矩形区域内像素按物理像素偏移 `(dx, dy)` 搬运的记录。
pub(crate) type Move = (IRect, (i32, i32));

/// 返回完全覆盖脏区的最上层不透明底色。没有这样的底色时仍须先画窗口背景。
pub(crate) fn covering_base(rect: IRect, layers: &[(IRect, u32)]) -> Option<usize> {
    layers
        .iter()
        .rposition(|(area, color)| color >> 24 == 0xff && area.intersect(rect) == rect)
}

/// 一帧对画布造成的变更：先搬运的矩形，随后重绘的脏区。
#[derive(Clone, Copy)]
pub(crate) struct Change {
    pub(crate) damage: Region,
    pub(crate) moved: Option<Move>,
}

/// 物理像素坐标系下的互不相交脏区矩形集合。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    rects: [IRect; MAX],
    count: usize,
}

impl Region {
    /// 空脏区集合。
    pub(crate) const EMPTY: Region = Region {
        rects: [IRect {
            x0: 0,
            y0: 0,
            x1: 0,
            y1: 0,
        }; MAX],
        count: 0,
    };

    /// 加入矩形 `rect`，合并相交项并维持各矩形互不相交。
    pub(crate) fn add(&mut self, rect: IRect) {
        if rect.is_empty() {
            return;
        }
        let mut merged = rect;
        let touches = |a: IRect, b: IRect| {
            !a.intersect(b).is_empty()
                || (a.x0 == b.x0 && a.x1 == b.x1 && (a.y1 == b.y0 || b.y1 == a.y0))
                || (a.y0 == b.y0 && a.y1 == b.y1 && (a.x1 == b.x0 || b.x1 == a.x0))
        };
        while let Some(i) = (0..self.count).find(|&i| touches(self.rects[i], merged)) {
            merged = self.rects[i].union(merged);
            self.remove(i);
        }
        if self.count < MAX {
            self.rects[self.count] = merged;
            self.count += 1;
            return;
        }
        let grow = |r: IRect| area(r.union(merged)) - area(r);
        let best = (0..self.count)
            .min_by_key(|&i| grow(self.rects[i]))
            .unwrap_or(0);
        let combined = self.rects[best].union(merged);
        self.remove(best);
        self.add(combined);
    }

    /// 并入另一个脏区集合 `other`。
    pub(crate) fn merge(&mut self, other: &Region) {
        for &r in other.iter() {
            self.add(r);
        }
    }

    /// 迭代集合内所有互不相交的非空矩形。
    pub(crate) fn iter(&self) -> impl Iterator<Item = &IRect> {
        self.rects[..self.count].iter()
    }

    /// 返回集合内所有矩形的物理像素总面积。
    pub(crate) fn area(&self) -> i64 {
        self.iter().map(|&r| area(r)).sum()
    }

    /// 是否不包含任何像素。
    #[cfg_attr(not(test), allow(dead_code, reason = "called only in test builds"))]
    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn remove(&mut self, i: usize) {
        self.rects.copy_within(i + 1..self.count, i);
        self.count -= 1;
    }
}

fn area(r: IRect) -> i64 {
    r.pixels() as i64
}

/// 规划如何把落后 `age` 帧的呈现缓冲追平到本帧（先按 `moved` 搬运，再重绘 `damage`）。
///
/// 当期间所有发生过搬运的帧都移动同一个矩形且未整区溢出时，把位移合成一次搬运，并将早期帧在该矩形
/// 内的脏区按后续总位移植入本帧重绘列表；否则退化为合并所有相关搬运区并全区重绘。
/// 返回 `None` 表示缓冲太旧或缺少历史（例如曾整帧重绘），需全量重绘。
pub(crate) fn plan(
    damage: Region,
    moved: Option<Move>,
    age: Option<u32>,
    all: IRect,
    history: &[Option<Change>; HISTORY],
) -> Option<(Region, Option<Move>)> {
    let missed = history.get(..age?.checked_sub(1)? as usize)?;
    if missed.iter().any(Option::is_none) {
        return None;
    }
    let changes = || missed.iter().flatten();
    let mut region = damage;
    let mut moves = moved
        .iter()
        .chain(changes().filter_map(|c| c.moved.as_ref()));
    let shared = match moves.next() {
        Some(&(first, _)) if moves.all(|&(rect, _)| rect == first) => Some(first.intersect(all)),
        Some(_) => {
            let all_moves = moved
                .iter()
                .chain(changes().filter_map(|c| c.moved.as_ref()));
            all_moves.for_each(|&(rect, _)| region.add(rect));
            None
        }
        None => None,
    };
    let Some(rect) = shared.filter(|rect| !rect.is_empty()) else {
        changes().for_each(|c| region.merge(&c.damage));
        return Some((region, None));
    };
    let mut by = moved.map_or((0, 0), |(_, by)| by);
    for change in changes() {
        for &d in change.damage.iter() {
            let inside = d.intersect(rect);
            if inside != d {
                region.add(d);
            }
            region.add(offset(inside, by).intersect(rect));
        }
        if let Some((_, (dx, dy))) = change.moved {
            by = (by.0 + dx, by.1 + dy);
        }
    }
    if by.0.unsigned_abs() >= rect.width() as u32 || by.1.unsigned_abs() >= rect.height() as u32 {
        region.add(rect);
        return Some((region, None));
    }
    Some((region, (by != (0, 0)).then_some((rect, by))))
}

/// 将物理矩形平移 `(dx, dy)`。
pub(crate) fn offset(rect: IRect, (dx, dy): (i32, i32)) -> IRect {
    IRect {
        x0: rect.x0 + dx,
        y0: rect.y0 + dy,
        x1: rect.x1 + dx,
        y1: rect.y1 + dy,
    }
}

/// 返回将 `rect` 内像素平移 `(dx, dy)` 后新露出的水平和垂直条带。
pub(crate) fn left_behind(rect: IRect, (dx, dy): (i32, i32)) -> [IRect; 2] {
    let rows = if dy > 0 {
        IRect {
            y1: rect.y0 + dy,
            ..rect
        }
    } else {
        IRect {
            y0: rect.y1 + dy,
            ..rect
        }
    };
    let columns = if dx > 0 {
        IRect {
            x1: rect.x0 + dx,
            ..rect
        }
    } else {
        IRect {
            x0: rect.x1 + dx,
            ..rect
        }
    };
    [rows, columns]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_strip_starts_at_the_last_opaque_cover() {
        let strip = IRect::new(4, 30, 12, 2);
        let partial = IRect::new(5, 30, 12, 2);
        let layers = [
            (IRect::new(0, 0, 20, 40), 0xff001122),
            (strip, 0xff334455),
            (partial, 0xff667788),
            (strip, 0x8099aabb),
        ];
        assert_eq!(covering_base(strip, &layers), Some(1));
        assert_eq!(covering_base(strip, &layers[2..]), None);
        assert_eq!(covering_base(partial, &layers), Some(2));
        assert_eq!(covering_base(strip, &[]), None);
    }

    #[test]
    fn region_ignores_empty_and_merges_overlapping_disjointly() {
        let mut r = Region::EMPTY;
        assert!(r.is_empty());
        r.add(IRect::new(0, 0, 0, 10));
        r.add(IRect::new(10, 10, -5, 5));
        assert!(r.is_empty());

        r.add(IRect::new(0, 0, 10, 10));
        r.add(IRect::new(5, 5, 10, 10));
        assert_eq!(r.iter().count(), 1);
        assert_eq!(r.iter().next().copied(), Some(IRect::new(0, 0, 15, 15)));
    }

    #[test]
    fn region_fourth_rect_merges_least_growth_pair_and_keeps_disjoint() {
        let mut r = Region::EMPTY;
        r.add(IRect::new(0, 0, 10, 10));
        r.add(IRect::new(12, 0, 10, 10));
        r.add(IRect::new(24, 0, 10, 10));
        r.add(IRect::new(36, 0, 10, 10));
        r.add(IRect::new(48, 0, 10, 10));
        r.add(IRect::new(200, 200, 50, 50));
        assert_eq!(r.iter().count(), 6);

        r.add(IRect::new(1, 1, 8, 8));
        r.add(IRect::new(60, 0, 10, 10));
        assert!(r.iter().count() <= MAX);
        let items: Vec<_> = r.iter().copied().collect();
        for i in 0..items.len() {
            for j in (i + 1)..items.len() {
                assert!(items[i].intersect(items[j]).is_empty());
            }
        }
        assert!(items.contains(&IRect::new(200, 200, 50, 50)));
    }

    #[test]
    fn plan_handles_missing_age_and_missing_history() {
        let all = IRect::new(0, 0, 400, 400);
        let history = [None; HISTORY];
        let mut damage = Region::EMPTY;
        damage.add(IRect::new(10, 10, 20, 20));

        assert!(plan(damage, None, None, all, &history).is_none());
        assert!(plan(damage, None, Some(0), all, &history).is_none());
        assert!(plan(damage, None, Some(1), all, &history).is_some());
        assert!(plan(damage, None, Some(2), all, &history).is_none());
    }

    #[test]
    fn plan_shifts_intermediate_damage_for_same_scroll_rect_and_rejects_mismatched_or_oversized() {
        let all = IRect::new(0, 0, 400, 400);
        let scroll = IRect::new(20, 20, 200, 200);

        let mut d_prev = Region::EMPTY;
        d_prev.add(IRect::new(20, 210, 200, 10));
        d_prev.add(IRect::new(300, 10, 20, 20));
        let mut history = [None; HISTORY];
        history[0] = Some(Change {
            damage: d_prev,
            moved: Some((scroll, (0, -10))),
        });

        let mut d_cur = Region::EMPTY;
        d_cur.add(IRect::new(20, 210, 200, 10));
        let (planned, moved) =
            plan(d_cur, Some((scroll, (0, -10))), Some(2), all, &history).unwrap();
        assert_eq!(moved, Some((scroll, (0, -20))));
        let rects: Vec<_> = planned.iter().copied().collect();
        assert!(rects.contains(&IRect::new(300, 10, 20, 20)));
        assert!(rects.contains(&IRect::new(20, 200, 200, 20)));

        // Mismatched scroll rects fall back to redrawing both moved rects without moving.
        let other = IRect::new(30, 30, 100, 100);
        let (planned_mismatch, moved_mismatch) =
            plan(d_cur, Some((other, (0, -10))), Some(2), all, &history).unwrap();
        assert!(moved_mismatch.is_none());
        assert!(planned_mismatch.area() >= scroll.pixels() as i64);

        // Oversized shift >= rect height falls back to full rect damage without move.
        let (planned_huge, moved_huge) =
            plan(d_cur, Some((scroll, (0, -195))), Some(2), all, &history).unwrap();
        assert!(moved_huge.is_none());
        assert!(planned_huge.iter().any(|r| r.intersect(scroll) == scroll));
    }

    #[test]
    fn region_merges_collinear_touching_rects_and_keeps_scroll_plus_floating_bar_under_budget() {
        let mut r = Region::EMPTY;
        r.add(IRect::new(0, 1544, 1284, 120));
        r.add(IRect::new(0, 1664, 1284, 96));
        assert_eq!(r.iter().count(), 1);
        assert_eq!(
            r.iter().next().copied(),
            Some(IRect::new(0, 1544, 1284, 216))
        );

        let mut horiz = Region::EMPTY;
        horiz.add(IRect::new(0, 10, 50, 20));
        horiz.add(IRect::new(50, 10, 30, 20));
        assert_eq!(horiz.iter().count(), 1);
        assert_eq!(
            horiz.iter().next().copied(),
            Some(IRect::new(0, 10, 80, 20))
        );

        let all = IRect::new(0, 0, 1320, 1760);
        let total = i64::from(all.x1) * i64::from(all.y1);
        let scroll = IRect::new(0, 76, 1284, 1588);
        let mut d_step = Region::EMPTY;
        d_step.add(IRect::new(0, 1544, 1284, 120));
        d_step.add(IRect::new(1284, 76, 36, 1684));
        d_step.add(IRect::new(0, 1664, 1284, 96));

        let mut history = [None; HISTORY];
        history[0] = Some(Change {
            damage: d_step,
            moved: Some((scroll, (0, -120))),
        });
        history[1] = Some(Change {
            damage: d_step,
            moved: Some((scroll, (0, -120))),
        });

        let (planned, moved) =
            plan(d_step, Some((scroll, (0, -120))), Some(3), all, &history).unwrap();
        assert_eq!(moved, Some((scroll, (0, -360))));
        assert_eq!(planned.iter().count(), 2);
        assert!(planned.area() * 10 < total * 6);
    }
}
