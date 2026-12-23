//! 桑基图（`sankey-beta`）：按有向无环图分层、重心排序减少交叉，并用三次贝塞尔梯形条带绘制流向。

use plinth_markdown::mermaid::Sankey;
use plinth_render::{Color, Rect, Stroke};

use super::super::{Cx, Item};
use super::{Label, Look, bounds, mix};

/// 桑基图每一条流向曲线切成多少段凸四边形（梯形）。
const RIBBON_STEPS: usize = 20;

impl Cx<'_, '_> {
    /// 排桑基图，返回宽高。
    pub(crate) fn sankey(
        &mut self,
        sk: &Sankey,
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        let n = sk.nodes.len();
        if n == 0 || sk.links.is_empty() {
            return (0.0, 0.0);
        }

        let layers = assign_layers(n, &sk.links);
        let max_layer = layers.iter().copied().max().unwrap_or(0);
        let num_cols = max_layer + 1;

        let mut cols: Vec<Vec<usize>> = vec![Vec::new(); num_cols];
        for (idx, &layer) in layers.iter().enumerate() {
            cols[layer].push(idx);
        }

        let mut in_sum = vec![0.0f64; n];
        let mut out_sum = vec![0.0f64; n];
        for link in &sk.links {
            out_sum[link.source] += link.value;
            in_sum[link.target] += link.value;
        }
        let node_val: Vec<f64> = (0..n)
            .map(|i| in_sum[i].max(out_sum[i]).max(1e-6))
            .collect();

        // 计算每列节点总流量，据此统一高度比例尺。
        let max_col_val = cols
            .iter()
            .map(|c| c.iter().map(|&i| node_val[i]).sum::<f64>())
            .fold(0.0f64, f64::max)
            .max(1e-6);
        let max_col_len = cols.iter().map(Vec::len).max().unwrap_or(1);
        let gap = s * 0.9;
        let target_flow_h = (s * 20.0).max(max_col_len as f32 * s * 1.4);
        let px_per_val = (target_flow_h / max_col_val as f32).max(0.001);
        let min_node_h = s * 0.7;

        let node_h: Vec<f32> = node_val
            .iter()
            .map(|&v| (v as f32 * px_per_val).max(min_node_h))
            .collect();

        // 两轮重心排序减少交叉。
        barycenter_sort(&mut cols, &sk.links, &layers);

        let col_heights: Vec<f32> = cols
            .iter()
            .map(|c| {
                let sum_h: f32 = c.iter().map(|&i| node_h[i]).sum();
                sum_h + c.len().saturating_sub(1) as f32 * gap
            })
            .collect();
        let total_h = col_heights.iter().copied().fold(0.0f32, f32::max);

        let bar_w = s * 0.85;
        let col_step = if num_cols <= 1 {
            s * 8.0
        } else {
            (s * 11.5).max(s * 34.0 / num_cols as f32)
        };

        let mut node_rect = vec![Rect::default(); n];
        for (col_idx, col) in cols.iter().enumerate() {
            let x = col_idx as f32 * col_step;
            let mut y = (total_h - col_heights[col_idx]) / 2.0;
            for &node_id in col {
                let h = node_h[node_id];
                node_rect[node_id] = Rect::new(x, y, bar_w, h);
                y += h + gap;
            }
        }

        // 为每个节点按对端 y 排序出入流向，依次切出不交叉的端口偏移。
        let (src_slots, dst_slots) = assign_link_ports(sk, &node_rect);

        // 先画流向带，再画节点方块和标签。
        for (idx, link) in sk.links.iter().enumerate() {
            let (y0_top, y0_bot) = src_slots[idx];
            let (y1_top, y1_bot) = dst_slots[idx];
            let x0 = node_rect[link.source].right();
            let x1 = node_rect[link.target].x;
            let base = look.palette(link.source);
            let ribbon = mix(look.label_bg, base, if look.dark { 0.42 } else { 0.34 });
            draw_sankey_ribbon(x0, (y0_top, y0_bot), x1, (y1_top, y1_bot), ribbon, out);
        }

        let labels: Vec<Label> = sk
            .nodes
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let text = format!("{name} ({})", fmt_num(node_val[i]));
                self.label(&text, s * 0.8, look.text, s * 10.5)
            })
            .collect();

        for (i, rect) in node_rect.iter().enumerate() {
            let color = look.palette(i);
            out.push(Item::Fill {
                rect: *rect,
                color,
                radius: 2.0,
            });
            let lbl = &labels[i];
            let cy = rect.y + rect.h / 2.0;
            let pad = s * 0.45;
            let (cx, pill_x) = if layers[i] == 0 && num_cols > 1 {
                let px = rect.x - pad - lbl.w;
                (px + lbl.w / 2.0, px)
            } else {
                let px = rect.right() + pad;
                (px + lbl.w / 2.0, px)
            };
            // 中间列标签加一层半透明背景底色，穿过流向带时依然清晰可读。
            if layers[i] > 0 && layers[i] < max_layer {
                out.push(Item::Fill {
                    rect: Rect::new(
                        pill_x - s * 0.25,
                        cy - lbl.h / 2.0 - s * 0.1,
                        lbl.w + s * 0.5,
                        lbl.h + s * 0.2,
                    ),
                    color: look.label_bg.alpha(0.84),
                    radius: 3.0,
                });
            }
            self.put_label(lbl, cx, cy, out);
        }

        // 防止所有节点都在边缘外时边界过窄。
        let _ = Stroke::Line(0.0, 0.0, 0.0, 0.0);
        bounds(out, bar_w, total_h)
    }
}

fn assign_layers(n: usize, links: &[plinth_markdown::mermaid::SankeyLink]) -> Vec<usize> {
    let mut layer = vec![0usize; n];
    let mut has_out = vec![false; n];
    let mut has_in = vec![false; n];
    for l in links {
        has_out[l.source] = true;
        has_in[l.target] = true;
    }
    for _ in 0..n {
        let mut changed = false;
        for l in links {
            let next = (layer[l.source] + 1).min(n - 1);
            if next > layer[l.target] {
                layer[l.target] = next;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let max_l = layer.iter().copied().max().unwrap_or(0);
    if max_l > 0 {
        for i in 0..n {
            if has_in[i] && !has_out[i] {
                layer[i] = max_l;
            }
        }
    }
    layer
}

fn barycenter_sort(
    cols: &mut [Vec<usize>],
    links: &[plinth_markdown::mermaid::SankeyLink],
    layers: &[usize],
) {
    let n = layers.len();
    for _ in 0..3 {
        let mut pos = vec![0.0f32; n];
        for col in cols.iter() {
            for (rank, &node) in col.iter().enumerate() {
                pos[node] = rank as f32;
            }
        }
        for col in cols.iter_mut().skip(1) {
            col.sort_by(|&a, &b| {
                let avg = |node: usize| -> f32 {
                    let (mut sum, mut cnt) = (0.0f32, 0usize);
                    for l in links {
                        if l.target == node {
                            sum += pos[l.source];
                            cnt += 1;
                        }
                    }
                    if cnt > 0 { sum / cnt as f32 } else { pos[node] }
                };
                avg(a).total_cmp(&avg(b))
            });
        }
    }
}

type SlotList = Vec<(f32, f32)>;

fn assign_link_ports(sk: &Sankey, node_rect: &[Rect]) -> (SlotList, SlotList) {
    let n = sk.nodes.len();
    let m = sk.links.len();
    let mut out_links: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut in_links: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (idx, l) in sk.links.iter().enumerate() {
        out_links[l.source].push(idx);
        in_links[l.target].push(idx);
    }

    let mut src_slots = vec![(0.0f32, 0.0f32); m];
    let mut dst_slots = vec![(0.0f32, 0.0f32); m];

    for (u, list) in out_links.iter_mut().enumerate() {
        list.sort_by(|&a, &b| {
            let ya = node_rect[sk.links[a].target].y;
            let yb = node_rect[sk.links[b].target].y;
            ya.total_cmp(&yb)
        });
        let total: f64 = list.iter().map(|&i| sk.links[i].value).sum();
        let rect = node_rect[u];
        let mut cur_y = rect.y;
        for &idx in list.iter() {
            let h = if total > 0.0 {
                rect.h * (sk.links[idx].value / total) as f32
            } else {
                0.0
            };
            src_slots[idx] = (cur_y, cur_y + h);
            cur_y += h;
        }
    }

    for (v, list) in in_links.iter_mut().enumerate() {
        list.sort_by(|&a, &b| {
            let ya = node_rect[sk.links[a].source].y;
            let yb = node_rect[sk.links[b].source].y;
            ya.total_cmp(&yb)
        });
        let total: f64 = list.iter().map(|&i| sk.links[i].value).sum();
        let rect = node_rect[v];
        let mut cur_y = rect.y;
        for &idx in list.iter() {
            let h = if total > 0.0 {
                rect.h * (sk.links[idx].value / total) as f32
            } else {
                0.0
            };
            dst_slots[idx] = (cur_y, cur_y + h);
            cur_y += h;
        }
    }

    (src_slots, dst_slots)
}

fn draw_sankey_ribbon(
    x0: f32,
    (y0_top, y0_bot): (f32, f32),
    x1: f32,
    (y1_top, y1_bot): (f32, f32),
    color: Color,
    out: &mut Vec<Item>,
) {
    let cubic = |t: f32, a: f32, b: f32| -> f32 {
        let u = 1.0 - t;
        u * u * u * a + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * b
    };
    let dx = (x1 - x0) / RIBBON_STEPS as f32;
    let overlap = if dx >= 0.0 { 0.35 } else { -0.35 };
    for step in 0..RIBBON_STEPS {
        let t0 = step as f32 / RIBBON_STEPS as f32;
        let t1 = (step + 1) as f32 / RIBBON_STEPS as f32;
        let xa = x0 + (x1 - x0) * t0;
        let xb = x0
            + (x1 - x0) * t1
            + if step + 1 < RIBBON_STEPS {
                overlap
            } else {
                0.0
            };
        let top_a = cubic(t0, y0_top, y1_top);
        let bot_a = cubic(t0, y0_bot, y1_bot);
        let top_b = cubic(t1, y0_top, y1_top);
        let bot_b = cubic(t1, y0_bot, y1_bot);
        out.push(Item::polygon(
            vec![(xa, top_a), (xb, top_b), (xb, bot_b), (xa, bot_a)],
            color,
        ));
    }
}

fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e12 {
        format!("{}", v as i64)
    } else {
        format!("{v:.1}")
    }
}
