//! Core Text handles the Apple layout tables in several system fallback fonts.

#![allow(unsafe_code, reason = "calls native macOS FFI")]

use std::{collections::BTreeMap, ptr::NonNull};

use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFRange, CFString, CFStringTokenizer, CFType, CGPoint,
    CGSize, kCFStringTokenizerUnitLineBreak,
};
use objc2_core_text::{CTFont, CTLine, CTRun, CTRunStatus, kCTFontAttributeName};

use super::{Cluster, FaceRun, PositionedGlyph, Resolved, UnicodeSegmentation};
use crate::text::face::{Face, postscript_name};

pub(super) fn line_breaks(text: &str) -> Option<Vec<usize>> {
    let string = CFString::from_str(text);
    let mut offsets = vec![0];
    let mut offset = 0;
    for c in text.chars() {
        offset += c.len_utf16() as isize;
        offsets.push(offset);
    }
    // SAFETY: The range is exactly the retained string's UTF-16 length.
    // A null locale requests automatic language detection.
    let tokenizer = unsafe {
        CFStringTokenizer::new(
            None,
            Some(&string),
            CFRange {
                location: 0,
                length: offset,
            },
            kCFStringTokenizerUnitLineBreak,
            None,
        )
    }?;
    let mut boundaries = Vec::new();
    while !tokenizer.advance_to_next_token().is_empty() {
        let token = tokenizer.current_token_range();
        if let Ok(index) = offsets.binary_search(&(token.location + token.length)) {
            boundaries.push(index);
        }
    }
    Some(boundaries)
}

pub(super) fn shape(
    face: &Face,
    run: FaceRun,
    size: f32,
    text: &str,
    first: usize,
    rtl: bool,
) -> Option<Vec<Cluster>> {
    let name = CFString::from_str(&postscript_name(face.font())?);
    let string = CFString::from_str(text);
    // SAFETY: The font name and string are retained for the call. The font
    // attribute takes a CTFont and the default allocator accepts null.
    let (runs, key) = unsafe {
        let font = CTFont::with_name(&name, size.into(), std::ptr::null());
        let key = kCTFontAttributeName;
        let attrs = CFDictionary::<CFString, CFType>::from_slices(&[key], &[font.as_ref()]);
        let attributed = CFAttributedString::new(None, Some(&string), Some(attrs.as_opaque()))?;
        let line = CTLine::with_attributed_string(&attributed);
        (line.glyph_runs(), key)
    };

    // Map UTF-16 indices reported by Core Text to logical grapheme starts.
    let mut graphemes = Vec::new();
    let mut utf16 = 0;
    let mut count = 0;
    for segment in text.graphemes(true) {
        graphemes.push((utf16, count, segment.chars().next()?));
        utf16 += segment.encode_utf16().count();
        count += segment.chars().count();
    }
    let mut groups: BTreeMap<usize, Cluster> = BTreeMap::new();
    // SAFETY: CTLineGetGlyphRuns returns an array whose elements are CTRun.
    let runs = unsafe { runs.cast_unchecked::<CTRun>() };
    for i in 0..runs.len() {
        let native = runs.get(i)?;
        // SAFETY: Core Text returns a dictionary of CF objects. This attribute
        // is the font used for the run. Only rasterize IDs from the requested face.
        let glyph_count = unsafe {
            let attributes = native.attributes();
            let attributes = attributes.cast_unchecked::<CFString, CFType>();
            let actual = attributes.get(key)?.downcast::<CTFont>().ok()?;
            if actual.post_script_name() != name
                || native.status().contains(CTRunStatus::RightToLeft) != rtl
            {
                return None;
            }
            usize::try_from(native.glyph_count()).ok()?
        };
        if glyph_count == 0 {
            continue;
        }
        let mut ids = vec![0; glyph_count];
        let mut positions = vec![CGPoint::ZERO; glyph_count];
        let mut advances = vec![CGSize::ZERO; glyph_count];
        let mut indices = vec![0; glyph_count];
        // SAFETY: The empty range requests the full run. Each buffer has one
        // initialized entry per glyph and remains live for all four calls.
        unsafe {
            let all = CFRange {
                location: 0,
                length: 0,
            };
            native.glyphs(all, NonNull::new(ids.as_mut_ptr())?);
            native.positions(all, NonNull::new(positions.as_mut_ptr())?);
            native.advances(all, NonNull::new(advances.as_mut_ptr())?);
            native.string_indices(all, NonNull::new(indices.as_mut_ptr())?);
        }
        for (((id, position), advance), index) in
            ids.into_iter().zip(positions).zip(advances).zip(indices)
        {
            let index = usize::try_from(index).ok()?;
            let at = graphemes
                .partition_point(|&(offset, ..)| offset <= index)
                .checked_sub(1)?;
            let (_, from, character) = graphemes[at];
            let cluster = groups.entry(from).or_insert_with(|| Cluster {
                chars: first + from..first + from,
                glyphs: Vec::new(),
                width: 0.0,
            });
            let advance = advance.width as f32;
            cluster.width += advance;
            cluster.glyphs.push(PositionedGlyph {
                character,
                resolved: Resolved {
                    slot: run.slot,
                    glyph: id,
                    advance,
                    faux_bold: run.bold,
                },
                x: position.x as f32,
                y: position.y as f32,
            });
        }
    }
    let mut clusters: Vec<_> = groups.into_values().collect();
    let mut end = first + count;
    for cluster in clusters.iter_mut().rev() {
        cluster.chars.end = end;
        end = cluster.chars.start;
    }
    let mut pen = 0.0;
    let mut place = |cluster: &mut Cluster| {
        for glyph in &mut cluster.glyphs {
            glyph.x -= pen;
        }
        pen += cluster.width;
    };
    if rtl {
        clusters.iter_mut().rev().for_each(&mut place);
    } else {
        clusters.iter_mut().for_each(&mut place);
    }
    Some(clusters)
}
