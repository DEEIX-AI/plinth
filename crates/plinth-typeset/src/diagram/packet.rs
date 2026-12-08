//! 数据包结构图（`packet-beta`）：固定 32 位宽度报文行、跨行自动切分与位偏移标尺。

use plinth_markdown::mermaid::Packet;
use plinth_render::{Rect, Stroke};

use super::super::{Cx, Item};
use super::{Look, bounds, mix, palette};

/// 报文每行固定 32 bit。
const ROW_BITS: u32 = 32;

impl Cx<'_, '_> {
    /// 排数据包结构图，返回宽高。
    pub(crate) fn packet(
        &mut self,
        pkt: &Packet,
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        if pkt.fields.is_empty() {
            return (0.0, 0.0);
        }

        let bit_w = s * 1.1;
        let row_w = ROW_BITS as f32 * bit_w;
        let row_h = s * 2.6;
        let mut y = 0.0;

        if let Some(title) = &pkt.title {
            let t = self.styled_label(title, s * 1.08, look.text, row_w, true);
            self.put_label(&t, row_w / 2.0, t.h / 2.0, out);
            y = t.h + s * 0.9;
        }

        // 顶部 0..31 位标尺（每 4 位与第 31 位标一次）。
        let ruler_h = s * 1.1;
        for b in (0..ROW_BITS).step_by(4).chain(std::iter::once(31)) {
            let lbl = self.label(&b.to_string(), s * 0.72, look.soft_text, bit_w * 2.0);
            let cx = (b as f32 + 0.5) * bit_w;
            self.put_label(&lbl, cx, y + ruler_h / 2.0, out);
        }
        y += ruler_h + s * 0.25;

        /// 布局允许渲染的最大位编号（与解析层一致，防止外部构造超大图导致溢出或 OOM）。
        const MAX_BIT: u32 = 4095;

        let mut max_row = 0u32;
        for (idx, field) in pkt.fields.iter().enumerate() {
            if field.start > MAX_BIT {
                continue;
            }
            let field_end = field.end.min(MAX_BIT);
            let color = palette(idx);
            let bg = mix(look.fill, color, if look.dark { 0.14 } else { 0.08 });
            let border = mix(look.border, color, 0.35);

            let mut cur = field.start;
            while cur <= field_end {
                let row = cur / ROW_BITS;
                max_row = max_row.max(row);
                let col_start = cur % ROW_BITS;
                let row_end = row
                    .saturating_add(1)
                    .saturating_mul(ROW_BITS)
                    .saturating_sub(1);
                let seg_end = field_end.min(row_end);
                let bits = seg_end - cur + 1;

                let rx = col_start as f32 * bit_w;
                let ry = y + row as f32 * row_h;
                let rw = bits as f32 * bit_w;
                let rect = Rect::new(rx, ry, rw, row_h);

                out.push(Item::Fill {
                    rect,
                    color: bg,
                    radius: 0.0,
                });
                out.push(Item::path(
                    vec![
                        Stroke::Line(rect.x, rect.y, rect.right(), rect.y),
                        Stroke::Line(rect.right(), rect.y, rect.right(), rect.bottom()),
                        Stroke::Line(rect.right(), rect.bottom(), rect.x, rect.bottom()),
                        Stroke::Line(rect.x, rect.bottom(), rect.x, rect.y),
                    ],
                    1.0,
                    border,
                ));

                let lbl = self.label(&field.label, s * 0.82, look.text, (rw - s * 0.4).max(bit_w));
                self.put_label(&lbl, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, out);

                if rw >= s * 2.6 {
                    let tag = if cur == seg_end {
                        format!("{cur}")
                    } else {
                        format!("{cur}-{seg_end}")
                    };
                    let tag_lbl = self.label(&tag, s * 0.65, look.soft_text, rw);
                    self.put_label(
                        &tag_lbl,
                        rect.x + s * 0.3 + tag_lbl.w / 2.0,
                        rect.y + s * 0.15 + tag_lbl.h / 2.0,
                        out,
                    );
                }

                cur = seg_end.saturating_add(1);
                if seg_end == u32::MAX {
                    break;
                }
            }
        }

        let total_h = y + (max_row + 1) as f32 * row_h;
        bounds(out, row_w, total_h)
    }
}
