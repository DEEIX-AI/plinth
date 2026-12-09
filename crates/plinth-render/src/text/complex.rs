//! 用源字符区间保存整形结果。字形顺序只用于绘制，源码、选择与搜索保持逻辑顺序。

use std::ops::Range;
use std::rc::Rc;

use swash::shape::Direction;
use swash::text::{Category, Codepoint, LineBreak, Script, analyze, cluster::Boundary};
use unicode_bidi::{BidiClass, BidiInfo, bidi_class};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use crate::text::glyphs::{VISUAL_CLUSTER_MAX_TEXT, VisualClusterStyle};
use crate::{Faux, FontKind, GlyphCache, Resolved};

#[cfg(target_os = "macos")]
mod macos;

/// 区别常规逐字渲染与需要 Unicode 字形整形的文字。
pub fn needs_shaping(c: char) -> bool {
    !c.is_ascii()
        && (is_invisible(c)
            || c.script().is_complex()
            || c.script().is_joined()
            || matches!(c as u32, 0x1100..=0x11FF | 0xA960..=0xA97F | 0xD7B0..=0xD7FF)
            || (is_mark(c) && !plinth_emoji::ignorable(c)))
}

/// 是否包含使段落需要 Unicode 双向解析的字符。
pub fn needs_bidi(c: char) -> bool {
    !c.is_ascii()
        && (is_bidi_control(c)
            || matches!(
                bidi_class(c),
                BidiClass::R
                    | BidiClass::AL
                    | BidiClass::AN
                    | BidiClass::RLE
                    | BidiClass::RLO
                    | BidiClass::RLI
                    | BidiClass::LRE
                    | BidiClass::LRO
                    | BidiClass::LRI
                    | BidiClass::FSI
                    | BidiClass::PDI
                    | BidiClass::PDF
            ))
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn is_invisible(c: char) -> bool {
    is_bidi_control(c) || matches!(c, '\u{200b}' | '\u{200c}' | '\u{2060}')
}

fn is_mark(c: char) -> bool {
    matches!(
        c.category(),
        Category::NonspacingMark | Category::SpacingMark | Category::EnclosingMark
    )
}

/// Unicode 允许的换行机会，与输入字符位置一一对应。
pub fn line_breaks(text: &str) -> impl Iterator<Item = bool> + '_ {
    let breaks = analyze(text.chars())
        .map(|(_, boundary)| matches!(boundary, Boundary::Line | Boundary::Mandatory));
    #[cfg(target_os = "macos")]
    let breaks = {
        let native = text
            .chars()
            .any(has_complex_line_breaks)
            .then(|| macos::line_breaks(text))
            .flatten();
        breaks.enumerate().map(move |(index, standard)| {
            standard
                || native
                    .as_ref()
                    .is_some_and(|offsets| offsets.binary_search(&index).is_ok())
        })
    };
    breaks
}

/// 泰文、高棉文等无空格文字，用 Unicode 的复杂上下文类别识别。
pub fn has_complex_line_breaks(c: char) -> bool {
    c.line_break() == LineBreak::SA
}

pub(crate) struct Cluster {
    pub(crate) chars: Range<usize>,
    pub(crate) glyphs: Vec<PositionedGlyph>,
    pub(crate) width: f32,
}

pub(crate) struct PositionedGlyph {
    pub(crate) character: char,
    pub(crate) resolved: Resolved,
    pub(crate) x: f32,
    pub(crate) y: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FaceRun {
    script: Script,
    slot: u8,
    bold: bool,
}

impl GlyphCache {
    /// 生成形状和宽度均对应同一源字符区间的一组字形。
    pub(crate) fn directional_clusters(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
        rtl: bool,
    ) -> Vec<Cluster> {
        let mut result = Vec::new();
        let mut pending: Option<(FaceRun, usize, usize)> = None;
        let mut start = 0;
        for (byte, unit) in text.grapheme_indices(true) {
            let end = start + unit.chars().count();
            let c = unit
                .chars()
                .find(|&c| !is_mark(c))
                .or_else(|| unit.chars().next());
            let Some(c) = c else { continue };
            // Hangul and canonical combinations can share a single glyph while
            // retaining the original grapheme's indices for edits and selections.
            if unit.len() > c.len_utf8()
                && matches!(
                    c.script(),
                    Script::Hangul
                        | Script::Latin
                        | Script::Greek
                        | Script::Cyrillic
                        | Script::Hiragana
                        | Script::Katakana
                )
            {
                let mut nfc = unit.nfc();
                if let Some(composed) = nfc.next()
                    && nfc.next().is_none()
                {
                    if let Some((old, offset, first)) = pending.take() {
                        self.shape_face_run(
                            old,
                            size,
                            &text[offset..byte],
                            first,
                            rtl,
                            &mut result,
                        );
                    }
                    let mut utf8 = [0; 4];
                    result.push(self.simple_cluster(
                        kind,
                        faux,
                        size,
                        composed.encode_utf8(&mut utf8),
                        start..end,
                        rtl,
                    ));
                    start = end;
                    continue;
                }
            }
            let emoji = end - start > 1
                && plinth_emoji::sequence_len(unit.chars()) == end - start
                && plinth_emoji::presents_as_emoji(unit);
            let shape =
                unit.chars().any(needs_shaping) && !unit.chars().all(is_invisible) && !emoji;
            let resolved = self.lookup_faux(kind, faux, size, c);
            let face = shape.then_some(FaceRun {
                script: c.script(),
                slot: resolved.slot,
                bold: resolved.faux_bold,
            });
            match (pending, face) {
                (Some((previous, ..)), Some(next)) if previous == next => {}
                (previous, next) => {
                    if let Some((old, offset, first)) = previous {
                        self.shape_face_run(
                            old,
                            size,
                            &text[offset..byte],
                            first,
                            rtl,
                            &mut result,
                        );
                    }
                    pending = next.map(|face| (face, byte, start));
                    if next.is_none() {
                        result.push(self.simple_cluster(kind, faux, size, unit, start..end, rtl));
                    }
                }
            }
            start = end;
        }
        if let Some((face, byte, first)) = pending {
            self.shape_face_run(face, size, &text[byte..], first, rtl, &mut result);
        }
        result
    }

    fn simple_cluster(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        unit: &str,
        chars: Range<usize>,
        rtl: bool,
    ) -> Cluster {
        let base = unit.chars().next().unwrap_or(' ');
        let mut width = 0.0;
        if unit.len() > base.len_utf8()
            && let Some(shaped) = self.shaped(unit)
        {
            let glyphs = shaped
                .glyphs
                .iter()
                .map(|&(id, dx, dy, advance)| {
                    let x = width + dx * size;
                    width += advance * size;
                    PositionedGlyph {
                        character: base,
                        resolved: Resolved {
                            slot: shaped.slot,
                            glyph: id,
                            advance: advance * size,
                            faux_bold: false,
                        },
                        x,
                        y: dy * size,
                    }
                })
                .collect();
            return Cluster {
                chars,
                glyphs,
                width: shaped.advance() * size,
            };
        }

        let glyphs = unit
            .chars()
            .filter(|&c| !is_invisible(c) && !plinth_emoji::ignorable(c))
            .map(|c| {
                let character = if rtl { c.mirror().unwrap_or(c) } else { c };
                let resolved = self.lookup_faux(kind, faux, size, character);
                let x = width;
                width += resolved.advance;
                PositionedGlyph {
                    character,
                    resolved,
                    x,
                    y: 0.0,
                }
            })
            .collect();
        Cluster {
            chars,
            glyphs,
            width,
        }
    }

    fn shape_face_run(
        &mut self,
        run: FaceRun,
        size: f32,
        text: &str,
        first: usize,
        rtl: bool,
        out: &mut Vec<Cluster>,
    ) {
        let Some(face) = self.fonts.face(run.slot) else {
            return;
        };
        #[cfg(target_os = "macos")]
        if let Some(clusters) = macos::shape(face, run, size, text, first, rtl) {
            out.extend(clusters);
            return;
        }
        let mut char_at: Vec<usize> = text.char_indices().map(|(byte, _)| byte).collect();
        char_at.push(text.len());
        let direction = if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        };
        let mut shaper = self
            .shaper
            .builder(face.font())
            .script(run.script)
            .size(size)
            .direction(direction)
            .normalized_coords(&face.coords)
            .build();
        // Swash requires mirrored characters for RTL input. Keep UTF-8 byte offsets
        // tied to the original source even when the mirrored character has a different length.
        let mut parser = swash::text::cluster::Parser::new(
            run.script,
            text.char_indices()
                .map(|(offset, ch)| swash::text::cluster::Token {
                    ch: if rtl { ch.mirror().unwrap_or(ch) } else { ch },
                    offset: offset as u32,
                    len: ch.len_utf8() as u8,
                    info: ch.into(),
                    data: 0,
                }),
        );
        let mut cluster = swash::text::cluster::CharCluster::new();
        let map = face.font().charmap();
        while parser.next(&mut cluster) {
            cluster.map(|c| map.map(c));
            shaper.add_cluster(&cluster);
        }
        shaper.shape_with(|cluster| {
            let from = char_at.partition_point(|b| *b < cluster.source.start as usize);
            let to = char_at.partition_point(|b| *b < cluster.source.end as usize);
            let c = text[cluster.source.start as usize..]
                .chars()
                .next()
                .unwrap_or(' ');
            let mut width = 0.0;
            let glyphs = cluster
                .glyphs
                .iter()
                .map(|g| {
                    let x = width + g.x;
                    width += g.advance;
                    PositionedGlyph {
                        character: c,
                        resolved: Resolved {
                            slot: run.slot,
                            glyph: g.id,
                            advance: g.advance,
                            faux_bold: run.bold,
                        },
                        x,
                        y: g.y,
                    }
                })
                .collect();
            out.push(Cluster {
                chars: first + from..first + to,
                glyphs,
                width,
            });
        });
    }

    pub(crate) fn visual_clusters(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
    ) -> Rc<[Cluster]> {
        if text.len() > VISUAL_CLUSTER_MAX_TEXT {
            return Rc::from(self.compute_visual_clusters(kind, faux, size, text));
        }
        let Some(style) = VisualClusterStyle::new(kind, faux, size) else {
            return Rc::from(self.compute_visual_clusters(kind, faux, size, text));
        };
        if let Some(cached) = self.visual_clusters_cache.get(style, text) {
            return cached;
        }
        let clusters: Rc<[Cluster]> =
            Rc::from(self.compute_visual_clusters(kind, faux, size, text));
        self.visual_clusters_cache
            .insert(style, text, Rc::clone(&clusters));
        clusters
    }

    fn compute_visual_clusters(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
    ) -> Vec<Cluster> {
        if !text.chars().any(needs_bidi) {
            return self.directional_clusters(kind, faux, size, text, false);
        }
        let bidi = BidiInfo::new(text, None);
        let mut out = Vec::new();
        for para in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(para, para.range.clone());
            // Source offsets of these clusters are unused by standalone UI text.
            for run in runs {
                let rtl = levels[run.start].is_rtl();
                let mut clusters = self.directional_clusters(kind, faux, size, &text[run], rtl);
                if rtl {
                    clusters.reverse();
                }
                out.extend(clusters);
            }
        }
        out
    }
}
