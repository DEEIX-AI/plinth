//! Immutable hit geometry for the last displayed viewport. A keyboard
//! measurement may replace the working layout before the next paint.
use super::{Laid, blanks::VisibleBlanks, query};
use plinth_render::Rect;
use plinth_typeset::LaidBlock;
use std::ops::Range;
use std::sync::Arc;

/// No document, shaping cache or offscreen text is cloned. Blocks are shared.
pub struct VisibleHits {
    left: f32,
    origin: f32,
    blocks: Vec<(u64, Arc<LaidBlock>)>,
    tops: Vec<f32>,
    starts: Vec<usize>,
    ranges: Vec<Range<usize>>,
    blanks: VisibleBlanks,
    scrolls: Vec<Vec<(f32, Rect)>>,
}

impl Laid {
    /// Snapshot only when another measurement is about to replace this layout.
    pub fn visible_hits(&self, area: Rect, scroll: f32) -> VisibleHits {
        let origin = self.origin_y(area.y, scroll);
        let band = area.y - origin..area.bottom() - origin;
        // Include neighboring rows for proximity queries at the viewport edges.
        let mut blocks = self.blocks_in(band.start, band.end);
        blocks.start = blocks.start.saturating_sub(1);
        blocks.end = (blocks.end + 1).min(self.blocks.len());
        let scrolls = blocks
            .clone()
            .map(|i| {
                self.blocks[i]
                    .1
                    .scrollers()
                    .iter()
                    .enumerate()
                    .map(|(s, strip)| (self.hscroll_of(i, s), self.scroller_strip(strip)))
                    .collect()
            })
            .collect();
        VisibleHits {
            left: self.left,
            origin,
            blocks: self.blocks[blocks.clone()].to_vec(),
            tops: self.tops[blocks.clone()].to_vec(),
            starts: self.starts[blocks.clone()].to_vec(),
            ranges: self.ranges[blocks].to_vec(),
            blanks: self.blanks.visible_hits(band),
            scrolls,
        }
    }
}

impl VisibleHits {
    fn hit(&self, x: f32, y: f32) -> Option<query::Hit> {
        query::hit_content(
            &self.blocks,
            &self.tops,
            &self.starts,
            &self.ranges,
            &self.blanks,
            x - self.left,
            y - self.origin,
            &|block, item| {
                let Some(s) = self.blocks[block].1.scroller_of(item) else {
                    return (0.0, None);
                };
                let (x, strip) = self.scrolls[block][s];
                (x, Some(strip))
            },
        )
    }

    /// Byte offset in the original frame, before applying any edit map.
    pub fn source_at(&self, x: f32, y: f32) -> Option<usize> {
        self.hit(x, y)?.source
    }

    /// Offset in the visible text of the original frame.
    pub fn offset_at(&self, x: f32, y: f32) -> Option<crate::VisualOffset> {
        self.hit(x, y)?.offset.map(crate::VisualOffset)
    }
}
