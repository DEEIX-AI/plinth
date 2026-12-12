//! 可在窗口创建前加载、并在多个渲染器之间共享的字体系统句柄。
//!
//! [`FontSystem`] 封装字体回退链、字形缓存、度量查询与离屏文本宽度测量，并在字体配置或系统文字
//! 渲染偏好发生变更时通过 [`FontSystem::revision`] 递增版本号，方便调用方判断缓存的布局是否需要
//! 重新折行。兼容别名 [`SharedGlyphs`](crate::SharedGlyphs) 指向同一类型。

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use crate::text::antialias::DesktopTextSettings;
use crate::text::font::Fonts;
use crate::text::glyphs::GlyphCache;
use crate::{FONT_WEIGHT_NORMAL, Faux, FontKind, FontSet, Metrics};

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
}
