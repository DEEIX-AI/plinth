//! C4 上下文图复用分层布局和连线端口，角色文字在黑白主题下仍能区分。
use super::flow::BoxStyle;
use super::{Cx, Item, Look, bounds, outline};
use plinth_markdown::mermaid::{Context, Role};

impl Cx<'_, '_> {
    pub(super) fn context(
        &mut self,
        c: &Context,
        s: f32,
        wrap: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        let max = s * 12. * wrap;
        let mut sizes = Vec::new();
        let mut rows = Vec::new();
        for (node, &(role, external)) in c.flow.nodes.iter().zip(&c.roles) {
            let kind = match role {
                Role::Person => "Person",
                Role::System => "System",
                Role::Database => "SystemDb",
                Role::Queue => "SystemQueue",
            };
            let suffix = if external { "_Ext" } else { "" };
            let (name, desc) = node.label.split_once('\n').unwrap_or((&node.label, ""));
            let mut labels = vec![
                self.label(&format!("«{kind}{suffix}»"), s * 0.8, look.soft_text, max),
                self.styled_label(name, s, look.text, max, true),
            ];
            if !desc.is_empty() {
                labels.push(self.label(desc, s * 0.88, look.soft_text, max));
            }
            let w = labels.iter().map(|l| l.w).fold(s * 6., f32::max);
            let h = labels.iter().map(|l| l.h + s * 0.22).sum::<f32>();
            sizes.push((w + s * 1.8, h + s));
            rows.push(labels);
        }
        let style = BoxStyle {
            size: s,
            wrap,
            look,
        };
        let (rects, w, h) = self.boxed(&c.flow, &sizes, style, out, |cx, k, points, out| {
            cx.edge(&c.flow.edges[k], points, s, look, out);
        });
        for ((rect, labels), &(role, external)) in rects.into_iter().zip(rows).zip(&c.roles) {
            let person = role == Role::Person;
            let radius = if person { s * 1.5 } else { s * 0.28 };
            let color = if external {
                look.group_fill
            } else if person {
                look.note_fill
            } else {
                look.head
            };
            let border = if external {
                look.group_border
            } else if person {
                look.note_border
            } else {
                look.border
            };
            out.push(Item::Fill {
                rect,
                color,
                radius,
            });
            out.push(Item::path(outline(rect, radius), 1., border));
            let mut y = rect.y + s * 0.61;
            for label in labels {
                self.put_label(&label, rect.x + rect.w / 2., y + label.h / 2., out);
                y += label.h + s * 0.22;
            }
        }
        let (w, h) = bounds(out, w, h);
        if let Some(title) = &c.title {
            let label = self.styled_label(title, s * 1.1, look.title, w, true);
            let dy = label.h + s;
            for item in out.iter_mut() {
                *item = item.moved(0., dy, 0);
            }
            self.put_label(&label, w / 2., label.h / 2., out);
            (w, h + dy)
        } else {
            (w, h)
        }
    }
}
