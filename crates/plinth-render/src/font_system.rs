//! 可在窗口创建前加载、并在多个渲染器之间共享的字体系统句柄。
//!
//! [`FontSystem`] 封装字体回退链、字形缓存、度量查询与离屏文本宽度测量，并在字体配置或系统文字
//! 渲染偏好发生变更时通过 [`FontSystem::revision`] 递增版本号，方便调用方判断缓存的布局是否需要
//! 重新折行。兼容别名 [`SharedGlyphs`](crate::SharedGlyphs) 指向同一类型。

use std::cell::{RefCell, RefMut};
use std::ops::Range;
use std::rc::Rc;

use unicode_segmentation::UnicodeSegmentation;

use crate::text::antialias::DesktopTextSettings;
use crate::text::font::Fonts;
use crate::text::glyphs::GlyphCache;
use crate::{FONT_WEIGHT_NORMAL, Faux, FontKind, FontSet, Metrics, ShapedText};

enum GlyphRef<'a> {
    Borrowed(&'a mut GlyphCache),
    RefMut(RefMut<'a, GlyphCache>),
}

impl GlyphRef<'_> {
    fn as_ref(&self) -> &GlyphCache {
        match self {
            GlyphRef::Borrowed(glyphs) => glyphs,
            GlyphRef::RefMut(glyphs) => glyphs,
        }
    }

    fn as_mut(&mut self) -> &mut GlyphCache {
        match self {
            GlyphRef::Borrowed(glyphs) => glyphs,
            GlyphRef::RefMut(glyphs) => glyphs,
        }
    }
}

/// 面向排版与度量阶段的轻量字体测量借用视图，可在没有绘制帧（[`Frame`](crate::Frame)）时直接使用。
///
/// 通过 [`FontSystem::measurer`] 或 [`Frame::measurer`](crate::Frame::measurer) 获取；
/// 整个排版轮次内只借用一次内部字形缓存。
pub struct FontMeasurer<'a> {
    glyphs: GlyphRef<'a>,
}

impl<'a> FontMeasurer<'a> {
    pub(crate) fn from_glyphs(glyphs: &'a mut GlyphCache) -> Self {
        Self {
            glyphs: GlyphRef::Borrowed(glyphs),
        }
    }

    /// 在量字前按需加载标题或强调字体。
    pub fn prepare_font(&mut self, kind: FontKind) {
        self.glyphs.as_mut().fonts.prepare(kind);
    }

    /// 返回当前字形缓存的递增版本号。
    #[inline]
    pub fn font_revision(&self) -> u64 {
        self.glyphs.as_ref().revision()
    }

    /// 返回字体 `kind` 在逻辑字号 `size` 下的字体度量。
    pub fn metrics(&self, kind: FontKind, size: f32) -> Metrics {
        self.glyphs.as_ref().metrics(kind, size)
    }

    /// 返回一段文字的宽度（逻辑像素）。
    pub fn measure(&mut self, kind: FontKind, size: f32, text: &str) -> f32 {
        self.glyphs
            .as_mut()
            .measure(kind, Faux::default(), size, text)
    }

    /// 返回一段文字按 `faux` 绘制时的宽度（逻辑像素）。
    pub fn measure_faux(&mut self, kind: FontKind, faux: Faux, size: f32, text: &str) -> f32 {
        self.glyphs.as_mut().measure(kind, faux, size, text)
    }

    /// 按完整 `text` 的上下文测量子切片 `text[range]` 的前进宽度（逻辑像素）。
    pub fn measure_in(
        &mut self,
        kind: FontKind,
        size: f32,
        text: &str,
        range: Range<usize>,
    ) -> f32 {
        self.glyphs
            .as_mut()
            .measure_in(kind, Faux::default(), size, text, range)
    }

    /// 返回字符 `c` 按 `faux` 绘制时的前进宽度（逻辑像素）。
    pub fn advance_faux(&mut self, kind: FontKind, faux: Faux, size: f32, c: char) -> f32 {
        self.glyphs
            .as_mut()
            .lookup_faux(kind, faux, size, c)
            .advance
    }

    /// 返回 `chars` 中各字符按 `faux` 绘制时的前进宽度（逻辑像素），每个字符一项。
    pub fn advances_faux(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        chars: &[char],
    ) -> Vec<f32> {
        let mut out = Vec::with_capacity(chars.len());
        self.glyphs
            .as_mut()
            .advances(kind, faux, size, chars, &mut out);
        out
    }

    /// 按完整 `full_text` 的上下文整形比例文本切片 `full_text[range]`。
    pub fn shape_proportional_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        full_text: &str,
        range: Range<usize>,
        ligatures: bool,
    ) -> ShapedText {
        self.glyphs
            .as_mut()
            .shape_proportional_in(kind, faux, size, full_text, range, ligatures)
    }

    /// 按完整段落整形，仅返回折行所需的逐字宽度和连字边界。结果的 `glyphs` 为空。
    pub fn measure_proportional(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
        ligatures: bool,
    ) -> ShapedText {
        self.glyphs
            .as_mut()
            .shape_run::<false>(kind, faux, size, text, 0..text.len(), ligatures)
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 下的 1 em 水平墨迹边界 `(ink_left_em, ink_right_em)`。
    pub fn glyph_ink_x_em(&mut self, kind: FontKind, faux: Faux, c: char) -> Option<(f32, f32)> {
        self.glyphs.as_mut().glyph_ink_x_em(kind, faux, c)
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 下的 1 em 纵向墨迹边界 `(top_em, bottom_em)`
    /// （相对基线：`top_em` 向上为正，`bottom_em` 向下为正）。
    pub fn glyph_ink_y_em(&mut self, kind: FontKind, faux: Faux, c: char) -> Option<(f32, f32)> {
        self.glyphs.as_mut().glyph_ink_y_em(kind, faux, c)
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 及逻辑字号 `size` 下的纵向墨迹边界 `(top, bottom)`
    /// （逻辑像素，相对基线：`top` 向上为正，`bottom` 向下为正）。
    pub fn glyph_ink_y(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        c: char,
    ) -> Option<(f32, f32)> {
        self.glyphs.as_mut().glyph_ink_y(kind, faux, size, c)
    }

    /// 返回复杂脚本或双向文本 `text` 在整形后的逐字符宽度（逻辑像素）。
    pub fn shaped_advances(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
        rtl: bool,
    ) -> Vec<f32> {
        let mut starts = Vec::new();
        let mut count = 0;
        for grapheme in text.graphemes(true) {
            starts.push(count);
            count += grapheme.chars().count();
        }
        let mut widths = vec![0.0; count];
        for cluster in self
            .glyphs
            .as_mut()
            .directional_clusters(kind, faux, size, text, rtl)
        {
            let a = starts.partition_point(|i| *i < cluster.chars.start);
            let b = starts.partition_point(|i| *i < cluster.chars.end);
            if a == b {
                // 部分字体分开返回组合符的字形，宽度归给前面的字素。
                if let Some(i) = a.checked_sub(1).and_then(|i| starts.get(i)) {
                    widths[*i] += cluster.width;
                }
            } else {
                let advance = cluster.width / (b - a) as f32;
                for &i in &starts[a..b] {
                    widths[i] += advance;
                }
            }
        }
        widths
    }
}

/// 跨窗口复用的字体与字形缓存系统，可在创建窗口 [`Renderer`](crate::Renderer) 之前完成初始化。
///
/// 仅在界面线程上使用；通过内部引用计数实现零开销克隆。
#[derive(Clone)]
pub struct FontSystem(pub(crate) Rc<RefCell<GlyphCache>>);

impl FontSystem {
    /// 按字体配置 `set` 与基础字重 `weight` 加载字体系统（可直接在创建窗口之前调用）。
    ///
    /// # Errors
    ///
    /// 字体文件不存在、无法读取或格式不支持时返回错误描述。
    pub fn new(set: FontSet<'_>, weight: u16) -> Result<FontSystem, String> {
        let weight = if weight == 0 {
            FONT_WEIGHT_NORMAL
        } else {
            weight
        };
        let fonts = Fonts::load_set(set, weight)?;
        Ok(FontSystem(Rc::new(RefCell::new(GlyphCache::new(fonts)))))
    }

    /// 返回绑定本字体系统的轻量测量借用视图（[`FontMeasurer`]），在整轮排版内只借用一次字形缓存。
    pub fn measurer(&self) -> FontMeasurer<'_> {
        FontMeasurer {
            glyphs: GlyphRef::RefMut(self.0.borrow_mut()),
        }
    }

    /// 返回当前字体系统的单调递增版本号；每次新建实例、更换字体或桌面抗锯齿偏好变化时都会递增。
    pub fn revision(&self) -> u64 {
        self.0.borrow().revision()
    }

    /// 返回字体 `kind` 在逻辑字号 `size` 下的字体度量。
    pub fn metrics(&self, kind: FontKind, size: f32) -> Metrics {
        self.0.borrow().metrics(kind, size)
    }

    /// 按字体 `kind` 与逻辑字号 `size` 测量文本 `text` 的前进宽度（逻辑像素）。
    pub fn measure(&self, kind: FontKind, size: f32, text: &str) -> f32 {
        self.0
            .borrow_mut()
            .measure(kind, Faux::default(), size, text)
    }

    /// 按完整 `text` 的上下文测量子切片 `text[range]` 的前进宽度（逻辑像素），
    /// 与 [`Frame::measure_in`](crate::Frame::measure_in) 对模糊标点边界的处理一致。
    pub fn measure_in(&self, kind: FontKind, size: f32, text: &str, range: Range<usize>) -> f32 {
        self.0
            .borrow_mut()
            .measure_in(kind, Faux::default(), size, text, range)
    }

    /// 在不替换句柄引用的情况下原地更换字体并清空缓存，同时递增 [`Self::revision`]。
    ///
    /// # Errors
    ///
    /// 字体加载失败时保留原有字体并返回错误描述。
    pub fn set_fonts(&self, set: FontSet<'_>, weight: u16) -> Result<(), String> {
        let weight = if weight == 0 {
            FONT_WEIGHT_NORMAL
        } else {
            weight
        };
        let fonts = Fonts::load_set(set, weight)?;
        self.0.borrow_mut().set_fonts(fonts);
        Ok(())
    }

    /// 判断当前生效的正文字体是否原生支持偏细字重（`<= 350`）。
    pub fn body_supports_light(&self) -> bool {
        self.0.borrow_mut().fonts.body_supports_light()
    }

    /// 更新桌面环境文字渲染偏好；若配置实际改变则清空相关字形缓存、递增 [`Self::revision`] 并返回
    /// `true`。
    pub fn set_desktop_text_settings(&self, settings: DesktopTextSettings) -> bool {
        self.0.borrow_mut().set_desktop_settings(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, DesktopAntialias, Renderer, SharedGlyphs, SubpixelOrder};

    #[test]
    fn pre_window_font_system_measures_and_tracks_revision() {
        let fonts_a = FontSystem::new(FontSet::default(), 0).expect("load default fonts");
        let fonts_b = FontSystem::new(FontSet::default(), 0).expect("load second fonts");
        let rev_a0 = fonts_a.revision();
        assert_ne!(rev_a0, fonts_b.revision());

        let metrics = fonts_a.metrics(FontKind::Ui, 14.0);
        assert!(metrics.ascent > 0.0);

        let full_text = "Hello “世界”";
        let quote_start = "Hello ".len();
        let measured = fonts_a.measure(FontKind::Ui, 14.0, "Hello");
        let sliced = fonts_a.measure_in(FontKind::Ui, 14.0, full_text, 0..quote_start);
        assert!(measured > 0.0);
        assert!((sliced - fonts_a.measure(FontKind::Ui, 14.0, "Hello ")).abs() < 1e-4);

        // `set_fonts` 原地更换字体并递增 revision，且可通过 `SharedGlyphs` 别名传入离屏渲染器。
        fonts_a
            .set_fonts(FontSet::default(), 400)
            .expect("reload fonts");
        let rev_a1 = fonts_a.revision();
        assert!(rev_a1 > rev_a0);

        let shared: SharedGlyphs = fonts_a.clone();
        let mut renderer =
            Renderer::offscreen_with_font_system(80.0, 40.0, 1.0, Color::hex(0x000000), shared);
        assert_eq!(renderer.font_revision(), rev_a1);

        let metrics_via_renderer = renderer.metrics(FontKind::Ui, 14.0);
        assert!(
            (metrics_via_renderer.ascent - fonts_a.metrics(FontKind::Ui, 14.0).ascent).abs() < 1e-4
        );

        let settings = DesktopTextSettings {
            antialias: Some(DesktopAntialias::Subpixel(SubpixelOrder::Rgb)),
            hinting: Some(true),
        };
        let changed = fonts_a.set_desktop_text_settings(settings);
        assert!(changed);
        let rev_a2 = fonts_a.revision();
        assert!(rev_a2 > rev_a1);
        assert_eq!(renderer.font_revision(), rev_a2);

        // 传入相同的桌面文字设置不会重复递增版本，也不会触发多余重绘。
        assert!(!renderer.set_desktop_text_settings(settings));
        assert_eq!(renderer.font_revision(), rev_a2);
    }

    #[test]
    fn measured_runs_match_drawing_widths_and_ligature_boundaries() {
        let fonts = FontSystem::new(FontSet::default(), 0).expect("load default fonts");
        let mut m = fonts.measurer();
        for text in [
            "",
            "正文与office混排，AV 123",
            "中文“引号” 👩‍💻 e\u{301}",
            "a  b！",
        ] {
            for ligatures in [true, false] {
                let faux = Faux {
                    bold: !ligatures,
                    ..Faux::default()
                };
                let measured = m.measure_proportional(FontKind::Body, faux, 17.5, text, ligatures);
                let drawn = m.shape_proportional_in(
                    FontKind::Body,
                    faux,
                    17.5,
                    text,
                    0..text.len(),
                    ligatures,
                );
                assert!(measured.glyphs.is_empty());
                assert_eq!(measured.advances, drawn.advances);
                assert_eq!(
                    measured.ligature_continuations,
                    drawn.ligature_continuations
                );
            }
        }
    }

    #[test]
    fn font_measurer_matches_frame_measurer_and_vertical_ink_is_scale_invariant() {
        let fonts = FontSystem::new(FontSet::default(), 0).expect("load default fonts");
        let (direct_rev, direct_metrics, direct_w, direct_adv, direct_shaped) = {
            let mut m = fonts.measurer();
            let rev = m.font_revision();
            let metrics = m.metrics(FontKind::Body, 16.0);
            let w = m.measure(FontKind::Body, 16.0, "Hello 世界");
            let chars: Vec<char> = "abc".chars().collect();
            let adv = m.advances_faux(FontKind::Body, Faux::default(), 16.0, &chars);
            let shaped =
                m.shape_proportional_in(FontKind::Body, Faux::default(), 16.0, "Hello", 0..5, true);
            (rev, metrics, w, adv, shaped)
        };

        let mut renderer_1x_light = Renderer::offscreen_with_font_system(
            64.0,
            64.0,
            1.0,
            Color::hex(0xffffff),
            fonts.clone(),
        );
        renderer_1x_light.draw(|frame| {
            let mut m = frame.measurer();
            assert_eq!(m.font_revision(), direct_rev);
            let metrics = m.metrics(FontKind::Body, 16.0);
            assert!((metrics.ascent - direct_metrics.ascent).abs() < 1e-4);
            assert!((metrics.descent - direct_metrics.descent).abs() < 1e-4);
            assert!((m.measure(FontKind::Body, 16.0, "Hello 世界") - direct_w).abs() < 1e-4);
            let chars: Vec<char> = "abc".chars().collect();
            assert_eq!(
                m.advances_faux(FontKind::Body, Faux::default(), 16.0, &chars),
                direct_adv
            );
            let shaped =
                m.shape_proportional_in(FontKind::Body, Faux::default(), 16.0, "Hello", 0..5, true);
            assert_eq!(shaped.advances, direct_shaped.advances);
        });

        let (ink_space, ink_h, ink_x, ink_int, ink_g, ink_p, ink_minus) = {
            let mut m = fonts.measurer();
            let f = Faux::default();
            (
                m.glyph_ink_y(FontKind::Math, f, 16.0, ' '),
                m.glyph_ink_y(FontKind::Math, f, 16.0, 'H'),
                m.glyph_ink_y(FontKind::Math, f, 16.0, 'x'),
                m.glyph_ink_y(FontKind::Math, f, 16.0, '∫'),
                m.glyph_ink_y(FontKind::Math, f, 16.0, 'g'),
                m.glyph_ink_y(FontKind::Math, f, 16.0, 'p'),
                m.glyph_ink_y(FontKind::Math, f, 16.0, '-'),
            )
        };
        assert_eq!(ink_space, None);
        assert!(ink_h.expect("H ink").0 > 0.0);
        assert!(ink_x.expect("x ink").0 > 0.0);
        assert!(ink_int.expect("integral ink").0 > 0.0);
        assert!(ink_g.expect("g ink").1 > 0.0);
        assert!(ink_p.expect("p ink").1 > 0.0);
        assert!(ink_minus.expect("- ink").1 <= 0.0);

        let mut renderer_2x_dark =
            Renderer::offscreen_with_font_system(64.0, 64.0, 2.0, Color::hex(0x111111), fonts);
        renderer_2x_dark.draw(|frame| {
            let mut m = frame.measurer();
            let f = Faux::default();
            assert_eq!(m.glyph_ink_y(FontKind::Math, f, 16.0, 'H'), ink_h);
            assert_eq!(m.glyph_ink_y(FontKind::Math, f, 16.0, '∫'), ink_int);
            assert_eq!(m.glyph_ink_y(FontKind::Math, f, 16.0, 'g'), ink_g);
        });
    }
}
