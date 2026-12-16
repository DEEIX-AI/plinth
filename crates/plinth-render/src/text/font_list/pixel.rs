//! 在未做 hinting 和取整的轮廓上检查像素网格。只在字库扫描时采样，绝不查询后备字体。
use super::{Font, GlyphId, glyph};
use skrifa::{DrawMemory, PathSink, ScalerFont};

// 普通字体通常在 O 的第一条曲线就能排除。需要多个不同字形，避免符号占位框。
const PROBE: &str = "O0S8agW";
const MIN_GLYPHS: usize = 5;
const MAX_EDGES: usize = 1024;

pub(super) fn has_pixel_grid(font: &Font) -> bool {
    let em = f32::from(font.units_per_em().max(1));
    let scaler = ScalerFont::unhinted(font.clone(), Some(em));
    let mut sample = Grid::default();
    let mut seen = Vec::new();
    for ch in PROBE.chars() {
        let id = glyph(font, ch);
        if id == 0 || seen.contains(&id) {
            continue;
        }
        let Some(outline) = scaler.outline(GlyphId::new(id.into())) else {
            return false;
        };
        let before = sample.edges.len();
        sample.origin = None;
        if outline.draw(DrawMemory::Scratch, &mut sample).is_err() || sample.rejected {
            return false;
        }
        if sample.edges.len() > before {
            seen.push(id);
        }
    }
    seen.len() >= MIN_GLYPHS && sample.fits(em)
}

#[derive(Default)]
struct Grid {
    origin: Option<(f32, f32)>,
    start: (f32, f32),
    current: (f32, f32),
    edges: Vec<f32>,
    offsets: Vec<f32>,
    rejected: bool,
}

impl Grid {
    fn fits(&self, em: f32) -> bool {
        // 由最短边估算一格。要求多次出现一格的台阶，并且孔洞和分离笔画也对齐。
        if self.rejected || self.edges.len() < 64 {
            return false;
        }
        let unit = self.edges.iter().copied().fold(f32::INFINITY, f32::min);
        (5.0..=64.0).contains(&(em / unit))
            && self.edges.iter().filter(|&&v| v < 1.1 * unit).count() >= 16
            && self.edges.iter().chain(&self.offsets).all(|v| {
                let steps = v / unit;
                (steps - steps.round()).abs() <= 0.025
            })
    }
}

impl PathSink for Grid {
    fn move_to(&mut self, x: f32, y: f32) {
        let (ox, oy) = *self.origin.get_or_insert((x, y));
        if self.offsets.len() >= MAX_EDGES {
            self.rejected = true;
        } else if !self.rejected {
            self.offsets.extend([x - ox, y - oy]);
        }
        self.current = (x, y);
        self.start = (x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if self.rejected {
            return;
        }
        let (dx, dy) = ((x - self.current.0).abs(), (y - self.current.1).abs());
        self.current = (x, y);
        if (dx != 0.0 && dy != 0.0) || self.edges.len() >= MAX_EDGES {
            self.rejected = true;
        } else if dx + dy > 0.0 {
            self.edges.push(dx + dy);
        }
    }

    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.rejected = true;
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.rejected = true;
    }
    fn close(&mut self) {
        self.line_to(self.start.0, self.start.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stairs() -> Grid {
        let mut grid = Grid::default();
        grid.move_to(0.0, 0.0);
        for i in 0..32 {
            let x = i as f32 * 50.0;
            grid.line_to(x + 50.0, x);
            grid.line_to(x + 50.0, x + 50.0);
        }
        grid
    }

    #[test]
    fn pixel_requires_a_shared_grid_not_just_straight_lines() {
        let mut grid = stairs();
        assert!(grid.fits(1000.0));
        grid.move_to(25.0, 0.0);
        assert!(!grid.fits(1000.0));
    }

    #[test]
    fn pixel_rejects_diagonals_curves_and_simple_boxes() {
        let mut grid = stairs();
        grid.close();
        assert!(!grid.fits(1000.0));
        let mut grid = stairs();
        grid.quad_to(1., 2., 3., 4.);
        assert!(!grid.fits(1000.0));
        assert!(!Grid::default().fits(1000.0));
    }
}
