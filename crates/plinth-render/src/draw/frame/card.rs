//! 浮起卡片的后置圆角修整与外侧阴影绘制。

use super::*;

/// 一层外侧投影参数（逻辑像素）；`blur <= 0` 时绘制清晰硬边偏移阴影。
#[derive(Debug, Clone, Copy)]
pub struct ShadowLayer {
    /// 阴影扩散半径（逻辑像素）；为 `0` 时绘制硬边阴影。
    pub blur: f32,
    /// 阴影水平偏移量（逻辑像素）。
    pub offset_x: f32,
    /// 阴影向下偏移量（逻辑像素）。
    pub offset_y: f32,
    /// 阴影颜色与峰值不透明度。
    pub color: Color,
}

/// 与浮起卡片上沿无缝连通的当前活页标签几何（逻辑像素）。
#[derive(Debug, Clone, Copy)]
pub struct JoinedTab {
    /// 标签本体矩形（底边贴齐卡片上沿）。
    pub rect: Rect,
    /// 标签顶部左右两角圆角半径（逻辑像素）。
    pub top_radius: f32,
    /// 标签底边向两侧外翻接入卡片的反圆角半径（逻辑像素）。
    pub flare_radius: f32,
}

impl Frame<'_> {
    /// 在浮起卡片内容绘制完毕后一次性修整四角圆角（外侧填 `outer_bg`）并叠加外侧阴影。
    ///
    /// 提供 `joined` 时会把阴影连续绕过当前连通活页标签及其外翻反圆角；卡片内部除四个
    /// 圆角像素外不会被改写。
    pub fn finish_card(
        &mut self,
        card: Rect,
        radius: f32,
        outer_bg: Color,
        joined: Option<JoinedTab>,
        shadows: &[ShadowLayer],
    ) {
        if card.w <= 0.0 || card.h <= 0.0 || (shadows.is_empty() && radius <= 0.5) {
            return;
        }
        let s = self.scale;
        let card_px = card.to_pixels(s);
        let clip = self.limit.to_pixels_outer(s);
        let outer_argb = self.faded(outer_bg).argb();
        let mut raw = [canvas::RawShadow {
            blur: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
            color: 0,
            alpha: 0.0,
        }; 4];
        let mut count = 0usize;
        for layer in shadows.iter().take(raw.len()) {
            let color = self.faded(layer.color);
            if color.a <= 0.0 {
                continue;
            }
            let argb = color.argb();
            raw[count] = canvas::RawShadow {
                blur: (layer.blur * s).max(0.0),
                offset_x: layer.offset_x * s,
                offset_y: layer.offset_y * s,
                color: argb,
                alpha: ((argb >> 24) & 0xff) as f32,
            };
            count += 1;
        }
        let joined_px = joined.and_then(|tab| {
            if tab.rect.w <= 1.0 || tab.rect.h <= 1.0 {
                return None;
            }
            let tp = tab.rect.to_pixels(s);
            let tw = (tp.x1 - tp.x0).max(0) as f32;
            let th = (tp.y1 - tp.y0).max(0) as f32;
            let limit = (tw * 0.5).min(th * 0.5);
            Some(canvas::RawJoinedTab {
                x0: tp.x0,
                y0: tp.y0,
                x1: tp.x1,
                top_r: (tab.top_radius * s).clamp(0.0, limit),
                flare_r: (tab.flare_radius * s).clamp(0.0, limit),
            })
        });
        let raw = &raw[..count];
        let left = raw
            .iter()
            .map(|l| (l.blur - l.offset_x).max(0.0).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let right = raw
            .iter()
            .map(|l| (l.blur + l.offset_x).max(0.0).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let top = raw
            .iter()
            .map(|l| (l.blur - l.offset_y).max(0.0).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let bottom = raw
            .iter()
            .map(|l| (l.blur + l.offset_y).max(0.0).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 1;
        let settle_area = IRect {
            x0: joined_px.map_or(card_px.x0, |t| t.x0.min(card_px.x0)) - left,
            y0: joined_px.map_or(card_px.y0, |t| t.y0.min(card_px.y0)) - top,
            x1: joined_px.map_or(card_px.x1, |t| t.x1.max(card_px.x1)) + right,
            y1: card_px.y1 + bottom,
        };
        self.settle(settle_area.intersect(clip));
        self.canvas
            .finish_card(card_px, radius * s, outer_argb, joined_px, raw, clip);
    }
}
