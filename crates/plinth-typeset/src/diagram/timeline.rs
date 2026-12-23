//! 时间轴（`timeline`）：横向时间主轴、可选分组色带与下方事件卡片列。

use plinth_markdown::mermaid::Timeline;
use plinth_render::{Rect, Stroke};

use super::super::{Cx, Item};
use super::{Label, Look, bounds, mix};

impl Cx<'_, '_> {
    /// 排时间轴，返回宽高。
    pub(crate) fn timeline(
        &mut self,
        tl: &Timeline,
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        let col_w = s * 9.5;
        let col_gap = s * 1.1;
        let pad_x = s * 0.7;
        let pad_y = s * 0.45;

        let total_periods: usize = tl.sections.iter().map(|sec| sec.periods.len()).sum();
        if total_periods == 0 {
            return (0.0, 0.0);
        }

        let content_w =
            total_periods as f32 * col_w + total_periods.saturating_sub(1) as f32 * col_gap;
        let mut y = 0.0;

        if let Some(title) = &tl.title {
            let t = self.styled_label(title, s * 1.08, look.text, content_w.max(s * 18.0), true);
            self.put_label(&t, content_w / 2.0, t.h / 2.0, out);
            y = t.h + s * 1.1;
        }

        let has_sections = tl.sections.iter().any(|sec| sec.title.is_some());
        let sec_labels: Vec<Option<Label>> = tl
            .sections
            .iter()
            .map(|sec| {
                sec.title
                    .as_deref()
                    .map(|t| self.styled_label(t, s * 0.9, look.text, s * 18.0, true))
            })
            .collect();
        let sec_h = sec_labels
            .iter()
            .flatten()
            .map(|l| l.h)
            .fold(0.0f32, f32::max)
            + if has_sections { s * 0.7 } else { 0.0 };

        // 预先排版所有节点与事件卡片，以便对齐主轴位置。
        struct LaidPeriod {
            sec_idx: usize,
            period: Label,
            events: Vec<Label>,
        }
        let mut laid = Vec::with_capacity(total_periods);
        for (sec_idx, sec) in tl.sections.iter().enumerate() {
            for p in &sec.periods {
                let period =
                    self.styled_label(&p.label, s * 0.9, look.text, col_w - pad_x * 2.0, true);
                let events = p
                    .events
                    .iter()
                    .map(|ev| self.label(ev, s * 0.82, look.text, col_w - pad_x * 2.0))
                    .collect();
                laid.push(LaidPeriod {
                    sec_idx,
                    period,
                    events,
                });
            }
        }

        let period_h = laid.iter().map(|p| p.period.h).fold(s * 1.2, f32::max) + pad_y * 2.0;

        let sec_y = y;
        let period_y = if has_sections {
            sec_y + sec_h + s * 0.7
        } else {
            sec_y
        };
        let spine_y = period_y + period_h / 2.0;

        // 绘出分组条带。
        if has_sections {
            let mut col_cursor = 0usize;
            for (sec_idx, sec) in tl.sections.iter().enumerate() {
                let count = sec.periods.len();
                let sx = col_cursor as f32 * (col_w + col_gap);
                let sw = count as f32 * col_w + count.saturating_sub(1) as f32 * col_gap;
                if let Some(lbl) = &sec_labels[sec_idx] {
                    let color = look.palette(sec_idx);
                    out.push(Item::Fill {
                        rect: Rect::new(sx, sec_y, sw, sec_h),
                        color: mix(look.label_bg, color, if look.dark { 0.22 } else { 0.14 }),
                        radius: 6.0,
                    });
                    out.push(Item::Fill {
                        rect: Rect::new(sx, sec_y, sw, 2.5),
                        color,
                        radius: 1.5,
                    });
                    self.put_label(lbl, sx + sw / 2.0, sec_y + sec_h / 2.0, out);
                }
                col_cursor += count;
            }
        }

        // 横向主时间轴线。
        if total_periods >= 2 {
            let first_cx = col_w / 2.0;
            let last_cx = (total_periods - 1) as f32 * (col_w + col_gap) + col_w / 2.0;
            out.push(Item::path(
                vec![Stroke::Line(first_cx, spine_y, last_cx, spine_y)],
                2.0,
                look.border,
            ));
        }

        let mut max_bottom = period_y + period_h;
        let card_gap = s * 0.55;
        let stem_gap = s * 0.85;

        for (i, item) in laid.iter().enumerate() {
            let x = i as f32 * (col_w + col_gap);
            let cx = x + col_w / 2.0;
            let accent = look.palette(item.sec_idx);

            let head_rect = Rect::new(x, period_y, col_w, period_h);
            out.push(Item::Fill {
                rect: head_rect,
                color: mix(look.label_bg, accent, if look.dark { 0.25 } else { 0.16 }),
                radius: 6.0,
            });
            out.push(Item::path(
                super::rounded_outline(head_rect.x, head_rect.y, head_rect.w, head_rect.h, 6.0)
                    .to_vec(),
                1.25,
                mix(look.border, accent, 0.45),
            ));
            self.put_label(&item.period, cx, spine_y, out);

            if item.events.is_empty() {
                continue;
            }

            let mut cy = period_y + period_h + stem_gap;
            let mut last_card_bottom = period_y + period_h;
            let mut stems = Vec::new();
            let mut cards = Vec::new();
            for ev in &item.events {
                let ch = ev.h + pad_y * 2.0;
                let rect = Rect::new(x, cy, col_w, ch);
                stems.push(Stroke::Line(cx, last_card_bottom, cx, cy));
                cards.push((rect, ev));
                last_card_bottom = rect.bottom();
                cy += ch + card_gap;
            }
            out.push(Item::path(stems, 1.25, look.border));
            for (rect, ev) in cards {
                out.push(Item::Fill {
                    rect,
                    color: look.fill,
                    radius: 5.0,
                });
                out.push(Item::path(
                    super::rounded_outline(rect.x, rect.y, rect.w, rect.h, 5.0).to_vec(),
                    1.0,
                    look.border,
                ));
                self.put_label(ev, cx, rect.y + rect.h / 2.0, out);
            }
            max_bottom = max_bottom.max(last_card_bottom);
        }

        bounds(out, content_w, max_bottom)
    }
}
