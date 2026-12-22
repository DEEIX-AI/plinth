//! 页边的尺寸标签、按住修饰键时的详情，以及窄窗格的一行读数。
use super::{BLUE, BlockDrawCtx};
use plinth_i18n::t;
use plinth_render::{Color, FontKind, Frame, Rect};

pub(super) struct Info {
    name: &'static str,
    bounds: Rect,
    accent: Color,
    body: f32,
    pub(super) detail: bool,
    rows: Vec<(Color, &'static str, String)>,
}

// 与标尺的 0.1 px 精度一致，整数不显示小数点。
pub(super) fn px(value: f32) -> String {
    format!("{value:.1}").trim_end_matches(".0").to_owned()
}

fn ratio(height: f32, body: f32) -> String {
    let n = format!("{:.2}", height / body);
    format!("{}×", n.trim_end_matches('0').trim_end_matches('.'))
}

impl Info {
    pub(super) fn new(
        name: &'static str,
        bounds: Rect,
        accent: Color,
        body: f32,
        detail: bool,
    ) -> Self {
        Self {
            name,
            bounds,
            accent,
            body,
            detail,
            rows: Vec::new(),
        }
    }
    pub(super) fn metric(&mut self, color: Color, key: &'static str, value: f32) {
        self.rows.push((color, key, px(value)));
    }
    pub(super) fn pair(&mut self, color: Color, key: &'static str, a: f32, b: f32) {
        self.rows
            .push((color, key, format!("{} / {}", px(a), px(b))));
    }
    pub(super) fn line(&mut self, frame: &mut Frame<'_>, line: Rect, above: f32, clip: Rect) {
        frame.rect_clipped(line, BLUE.alpha(0.105), 0.0, clip);
        self.rows.insert(
            0,
            (
                BLUE,
                t!("markdown-guide-line"),
                format!("{}   {}", px(line.h), ratio(line.h, self.body)),
            ),
        );
        if self.detail {
            frame.rect_clipped(
                Rect::new(line.x, line.y + above, line.w, 1.0),
                BLUE.alpha(0.7),
                0.0,
                clip,
            );
            self.metric(BLUE, t!("markdown-guide-baseline"), above);
        }
    }

    // 简洁模式只在页边显示一枚尺寸标签。同一窗宽下切换块不改变标签的锚点。
    fn badge(
        &self,
        frame: &mut Frame<'_>,
        ctx: &BlockDrawCtx<'_>,
        title: &str,
        hint: &str,
    ) -> bool {
        let area = ctx.area;
        let edge = ctx.left + ctx.key_width;
        let x = edge + 32.0;
        let room = area.right() - x - 9.0;
        if room < 106.0 || area.h < 88.0 {
            return false;
        }
        let p = ctx.palette;
        let short = format!("{}   {} px", self.name, px(self.bounds.h));
        let title = if frame.measure(FontKind::Ui, 12.0, title) + 16.0 <= room {
            title
        } else {
            &short
        };
        let w = frame.measure(FontKind::Ui, 12.0, title) + 16.0;
        // 先完成测量再绘制，避免英文或较长数字退回横条时残留第二枚标签。
        let line = self
            .rows
            .first()
            .map(|(_, key, value)| format!("{key}   {value}"));
        if w > room
            || line
                .as_ref()
                .is_some_and(|s| frame.measure(FontKind::Ui, 11.5, s) > room)
        {
            return false;
        }
        let at = self.bounds.intersect(area);
        let top = (at.y + (at.h.min(22.0) - 22.0) * 0.5).clamp(area.y + 6.0, area.bottom() - 66.0);
        let label = Rect::new(x, top, w, 22.0);
        let white = Color::hex(0xffffff);
        frame.rect_clipped(label, self.accent.readable(white, 4.5), 5.0, area);
        frame.text(FontKind::Ui, 12.0, x + 8.0, top + 15.0, title, white, area);
        let mut y = top + 39.0;
        if let Some(line) = line {
            frame.text(FontKind::Ui, 11.5, x + 1.0, y, &line, p.text, area);
            y += 17.0;
        }
        frame.text(FontKind::Ui, 11.0, x + 1.0, y, hint, p.text_muted, area);
        true
    }

    pub(super) fn draw(mut self, frame: &mut Frame<'_>, ctx: &BlockDrawCtx<'_>, y: f32) {
        let area = ctx.area;
        let p = ctx.palette;
        let size = 11.5;
        let height = px(self.bounds.h);
        let ratio = ratio(self.bounds.h, self.body);
        let title = format!("{}    {height} px    {ratio}", self.name);
        let key = if cfg!(target_os = "macos") {
            "⌥"
        } else {
            "Alt"
        };
        let hint = format!("{}  {}", key, t!("markdown-guide-detail"));
        if !self.detail && self.badge(frame, ctx, &title, &hint) {
            return;
        }
        if self.detail {
            self.metric(BLUE, t!("markdown-guide-body"), self.body);
        }
        let mut width = frame.measure(FontKind::Ui, 12.0, &title) + 22.0;
        for (_, label, value) in &self.rows {
            width = width.max(
                frame.measure(FontKind::Ui, size, label)
                    + frame.measure(FontKind::Ui, size, value)
                    + 36.0,
            );
        }
        let w = width.ceil().max(156.0);
        let h = 39.0 + 19.0 * self.rows.len() as f32;
        let edge = ctx.left + ctx.key_width;
        // 宽页边放在测量对象旁，窄窗格只浮出一行。展开详情时让开鼠标或插入点。
        let side = area.right() - edge >= w + 41.0 && area.h >= h + 16.0;
        let above = y - area.y;
        let below = area.bottom() - y;
        if !self.detail || (!side && (area.w < w + 24.0 || above.max(below) < h + 36.0)) {
            let mut line = title;
            for chunk in self
                .rows
                .first()
                .map(|(_, k, v)| format!("{k}  {v}"))
                .into_iter()
                .chain(std::iter::once(hint))
            {
                let next = format!("{line}      {chunk}");
                if frame.measure(FontKind::Ui, 12.0, &next) + 46.0 <= area.w {
                    line = next;
                }
            }
            let width = frame.measure(FontKind::Ui, 12.0, &line) + 22.0;
            if area.h < 88.0 || area.w < width + 16.0 {
                return;
            }
            let top = if below > 62.0 || above < 44.0 {
                area.bottom() - 38.0
            } else {
                area.y + 12.0
            };
            let rect = Rect::new(area.x + (area.w - width) * 0.5, top, width, 26.0);
            frame.rect_clipped(rect, p.text, 6.0, area);
            frame.text(
                FontKind::Ui,
                12.0,
                rect.x + 11.0,
                top + 17.0,
                &line,
                p.editor_bg,
                rect,
            );
            return;
        }
        let r = if side {
            let at = self.bounds.intersect(area);
            let top =
                (at.y + (at.h.min(28.0) - 28.0) * 0.5).clamp(area.y + 8.0, area.bottom() - h - 8.0);
            Rect::new(edge + 32.0, top, w, h)
        } else {
            let top = if below >= h + 36.0 {
                area.bottom() - h - 12.0
            } else {
                area.y + 12.0
            };
            Rect::new(area.right() - w - 14.0, top, w, h)
        };
        frame.rect_clipped(r, p.popup_border, 8.0, area);
        frame.rect_clipped(r.inset(1.0, 1.0), p.popup_bg, 7.0, area);
        let accent = self.accent.readable(p.popup_bg, 4.5);
        frame.text(
            FontKind::Ui,
            12.0,
            r.x + 11.0,
            r.y + 19.0,
            &title,
            accent,
            r,
        );
        frame.rect_clipped(
            Rect::new(r.x + 10.0, r.y + 28.0, w - 20.0, 1.0),
            p.popup_border,
            0.0,
            r,
        );
        for (i, (color, k, v)) in self.rows.iter().enumerate() {
            let baseline = r.y + 45.0 + i as f32 * 19.0;
            frame.rect_clipped(Rect::new(r.x, baseline - 9.0, 2.0, 11.0), *color, 0.0, r);
            frame.text(FontKind::Ui, size, r.x + 11.0, baseline, k, p.text_muted, r);
            let value_width = frame.measure(FontKind::Ui, size, v);
            frame.text(
                FontKind::Ui,
                size,
                r.right() - 11.0 - value_width,
                baseline,
                v,
                p.text,
                r,
            );
        }
    }
}
