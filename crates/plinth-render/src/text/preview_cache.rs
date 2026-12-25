//! 字体设置目录和预览行使用的按代淘汰字体缓存。
//!
//! 与主排版槽位（[`super::font::Fonts`]）隔离：只按需打开可见行的常规体，
//! 通过两代 [`Generations`] 控制打开的字面与光栅化位图占用，滚动离开视口后自动淘汰。

use std::collections::HashMap;
use std::path::Path;
#[cfg(test)]
use std::sync::Arc;

use super::antialias::Raster;
use super::face::Face;
use super::font_list::{FontSpec, find_family};
#[cfg(test)]
use super::glyphs::GlyphFormat;
use super::glyphs::{Glyph, GlyphKey, Scalers, rasterize_with_gamma};
use crate::cache::Generations;

/// 一代中最多保留的打开字面数。
const FACE_GEN_CAP: usize = 12;
/// 一代中最多保留的前进宽度缓存项数。
const ADVANCE_GEN_CAP: usize = 4096;
/// 一代中光栅化位图缓存上限（字节）。
const GLYPH_GEN_BYTES: usize = 512 * 1024;
/// 名字到临时编号映射表的上限，防止异常输入下无界增长。
const MAX_NAME_IDS: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct AdvanceKey {
    id: u32,
    glyph: u16,
    size: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PreviewGlyphKey {
    id: u32,
    glyph: u16,
    size: u32,
    subpixel: u8,
    dark: bool,
    raster: Raster,
    hinted: bool,
}

/// 按需打开系统或自定义字体并为预览文字缓存前进宽度和字形位图。
pub(crate) struct PreviewFontCache {
    names: HashMap<String, u32>,
    next_id: u32,
    faces: Generations<u32, Option<Face>>,
    advances: Generations<AdvanceKey, f32>,
    scalers: Scalers,
    glyphs: Generations<PreviewGlyphKey, Glyph>,
}

impl Default for PreviewFontCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewFontCache {
    pub(crate) fn new() -> Self {
        Self {
            names: HashMap::new(),
            next_id: 1,
            faces: Generations::per_frame(FACE_GEN_CAP),
            advances: Generations::per_frame(ADVANCE_GEN_CAP),
            scalers: Scalers::with_capacity(FACE_GEN_CAP),
            glyphs: Generations::per_frame(GLYPH_GEN_BYTES),
        }
    }

    pub(crate) fn new_frame(&mut self) {
        self.faces.new_frame();
        self.advances.new_frame();
        self.glyphs.new_frame();
    }

    pub(crate) fn clear(&mut self) {
        self.glyphs.clear();
        self.scalers.clear();
    }

    /// 释放预览字体缓存持有的全部字面、名字映射、前进宽度与位图（关闭设置或离开字体页时调用）。
    pub(crate) fn clear_all(&mut self) {
        self.names = HashMap::new();
        self.next_id = 1;
        self.faces.clear();
        self.advances.clear();
        self.scalers.clear();
        self.glyphs.clear();
    }

    fn resolve_id(&mut self, spec: &str) -> Option<u32> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(&id) = self.names.get(trimmed) {
            return Some(id);
        }
        if self.names.len() >= MAX_NAME_IDS {
            self.names.clear();
            self.faces.clear();
            self.advances.clear();
            self.scalers.clear();
            self.glyphs.clear();
            self.next_id = 1;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.names.insert(trimmed.to_owned(), id);
        Some(id)
    }

    fn open_face(spec: &str) -> Option<Face> {
        let trimmed = spec.trim();
        if let Some(family) = find_family(trimmed) {
            return Face::open(&family.file);
        }
        let parsed = if trimmed.starts_with('~')
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || Path::new(trimmed)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| {
                    ["ttf", "otf", "ttc", "otc"]
                        .iter()
                        .any(|known| e.eq_ignore_ascii_case(known))
                }) {
            FontSpec::Path(trimmed.into())
        } else {
            FontSpec::Name(trimmed.into())
        };
        parsed
            .resolve()
            .into_iter()
            .find_map(|file| Face::open(&file))
    }

    /// 查找预览字族中字符 `c` 的字体槽位编号、字形 id 和前进宽度（逻辑像素）。
    ///
    /// 字体无法打开或不含该字符的字形时返回 `None`，调用方应回退到界面字体链。
    pub(crate) fn lookup(&mut self, spec: &str, size: f32, c: char) -> Option<(u32, u16, f32)> {
        let id = self.resolve_id(spec)?;
        let face = self
            .faces
            .get_or_insert_with(id, |_| 1, || Self::open_face(spec))
            .as_ref()?;
        let glyph = face.glyph(c);
        if glyph == 0 {
            return None;
        }
        let adv_key = AdvanceKey {
            id,
            glyph,
            size: (size * 4.0) as u32,
        };
        let advance =
            *self
                .advances
                .get_or_insert_with(adv_key, |_| 1, || face.advance(glyph, size));
        Some((id, glyph, advance))
    }

    /// 获取或光栅化预览字形位图；`spec` 已在同一次绘制的 [`Self::lookup`] 中打开。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub(crate) fn rasterize(
        &mut self,
        hinting: bool,
        raster: Raster,
        id: u32,
        spec: &str,
        glyph: u16,
        size_px: f32,
        subpixel: u8,
        dark: bool,
        gamma: &[u8; 256],
    ) -> Option<&Glyph> {
        let (faces, scalers, glyphs) = (&mut self.faces, &mut self.scalers, &mut self.glyphs);
        let face = faces
            .get_or_insert_with(id, |_| 1, || Self::open_face(spec))
            .as_ref();
        let key = PreviewGlyphKey {
            id,
            glyph,
            size: (size_px * 4.0) as u32,
            subpixel,
            dark,
            raster,
            hinted: hinting,
        };
        let cost = |g: &Glyph| g.data.len() + std::mem::size_of::<(PreviewGlyphKey, Glyph)>();
        let glyph_key = GlyphKey {
            slot: 0,
            glyph,
            size: key.size,
            optical: 0,
            subpixel,
            oblique: false,
            bold: false,
            dark,
            squeeze: 0,
            raster,
            hinted: hinting,
        };
        let entry = glyphs.get_or_insert_with(key, cost, || {
            rasterize_with_gamma(face, scalers, id, glyph_key, size_px, gamma)
        });
        (entry.width > 0 && entry.height > 0).then_some(&*entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_all_releases_faces_advances_names_and_glyphs() {
        let mut cache = PreviewFontCache::new();
        cache.names.insert("Test".to_owned(), 1);
        cache.next_id = 2;
        cache.faces.get_or_insert_with(1, |_| 1, || None);
        cache.advances.get_or_insert_with(
            AdvanceKey {
                id: 1,
                glyph: 1,
                size: 48,
            },
            |_| 1,
            || 8.0,
        );
        cache.glyphs.get_or_insert_with(
            PreviewGlyphKey {
                id: 1,
                glyph: 1,
                size: 48,
                subpixel: 0,
                dark: false,
                raster: Raster::Grayscale,
                hinted: false,
            },
            |g| g.data.len() + 1,
            || Glyph {
                width: 1,
                height: 1,
                left: 0,
                top: 0,
                format: GlyphFormat::Coverage,
                data: Arc::from([255u8]),
            },
        );

        cache.clear_all();

        assert!(cache.names.is_empty());
        assert_eq!(cache.next_id, 1);
        assert_eq!(cache.faces.len(), 0);
        assert_eq!(cache.advances.len(), 0);
        assert_eq!(cache.glyphs.len(), 0);
    }
}
