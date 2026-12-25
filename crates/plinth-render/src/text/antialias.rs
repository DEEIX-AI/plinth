//! 文字抗锯齿模式：灰度、LCD 亚像素条带过滤与单色二值化。

use zeno::Placement;

/// 文字抗锯齿策略。
///
/// 亚像素抗锯齿分别采样像素内的红、绿、蓝三条子像素，在普通 DPI 屏幕上可显著提升锐度；
/// 绘制到透明背景（例如 [`Renderer::draw_transparent`](crate::Renderer::draw_transparent)）时，
/// 由于尚无确定底色，渲染层会自动退回灰度抗锯齿。非 [`TextAntialias::System`] 模式会忽略系统设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextAntialias {
    /// 跟随系统设置：Linux 按 fontconfig 对不同字体与字号的规则在亚像素、灰度和无抗锯齿间选择，
    /// 其他平台读取桌面文本设置（无设置时使用灰度抗锯齿）。
    #[default]
    System,
    /// 灰度抗锯齿。
    Grayscale,
    /// 按给定屏幕子像素排列顺序执行 LCD 亚像素抗锯齿。
    Subpixel(SubpixelOrder),
}

/// 显示器像素内红、绿、蓝子像素的排列顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubpixelOrder {
    /// 从左到右依次为红、绿、蓝。
    Rgb,
    /// 从左到右依次为蓝、绿、红。
    Bgr,
    /// 从上到下依次为红、绿、蓝。
    VerticalRgb,
    /// 从上到下依次为蓝、绿、红。
    VerticalBgr,
}

/// 桌面环境上报给应用的文字渲染偏好；某项未知时为 `None`。
///
/// 仅在 [`TextAntialias::System`] 下生效：Linux 上作为默认值传入 fontconfig 匹配模式，
/// 仍可被字体配置规则覆盖；其他平台上直接应用于所有字体。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DesktopTextSettings {
    /// 文字抗锯齿偏好。
    pub antialias: Option<DesktopAntialias>,
    /// 是否对轮廓做像素网格微调（hinting）。
    pub hinting: Option<bool>,
}

impl DesktopTextSettings {
    /// Builds desktop text settings from Windows `SystemParametersInfoW` font-smoothing queries:
    /// `smoothing` (`SPI_GETFONTSMOOTHING`), `smoothing_type` (`SPI_GETFONTSMOOTHINGTYPE`,
    /// where `2` is `FE_FONTSMOOTHINGCLEARTYPE`), and `orientation`
    /// (`SPI_GETFONTSMOOTHINGORIENTATION`, where `0` is BGR and `1` is RGB).
    pub const fn from_windows_font_smoothing(
        smoothing: bool,
        smoothing_type: u32,
        orientation: u32,
    ) -> Self {
        const FE_FONTSMOOTHINGCLEARTYPE: u32 = 2;
        const FE_FONTSMOOTHINGORIENTATIONBGR: u32 = 0;
        let antialias = if !smoothing {
            DesktopAntialias::None
        } else if smoothing_type == FE_FONTSMOOTHINGCLEARTYPE {
            let order = if orientation == FE_FONTSMOOTHINGORIENTATIONBGR {
                SubpixelOrder::Bgr
            } else {
                SubpixelOrder::Rgb
            };
            DesktopAntialias::Subpixel(order)
        } else {
            DesktopAntialias::Grayscale
        };
        Self {
            antialias: Some(antialias),
            hinting: Some(true),
        }
    }
}

/// 桌面环境设置的抗锯齿方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopAntialias {
    /// 关闭抗锯齿（二值轮廓）。
    None,
    /// 灰度抗锯齿。
    Grayscale,
    /// LCD 亚像素抗锯齿。
    Subpixel(SubpixelOrder),
}

impl SubpixelOrder {
    pub(crate) fn vertical(self) -> bool {
        matches!(
            self,
            SubpixelOrder::VerticalRgb | SubpixelOrder::VerticalBgr
        )
    }

    /// 返回从左到右（或从上到下）第 `stripe` 个子像素条带对应的颜色通道下标（0=红，1=绿，2=蓝）。
    fn channel(self, stripe: usize) -> usize {
        match self {
            SubpixelOrder::Rgb | SubpixelOrder::VerticalRgb => stripe,
            SubpixelOrder::Bgr | SubpixelOrder::VerticalBgr => 2 - stripe,
        }
    }
}

/// LCD 亚像素五抽头滤波器强度，用于抑制彩色边缘彩边。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "called only on Linux")
)]
pub(crate) enum LcdFilter {
    Default,
    Light,
    None,
}

impl LcdFilter {
    /// 以目标子像素为中心的五个采样权重（总和为 256）。
    fn weights(self) -> [u32; 5] {
        match self {
            LcdFilter::Default => [8, 77, 86, 77, 8],
            LcdFilter::Light => [0, 85, 86, 85, 0],
            LcdFilter::None => [0, 0, 256, 0, 0],
        }
    }
}

/// 单个字形的光栅化格式；作为字形缓存键的一部分。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Raster {
    Grayscale,
    /// 仅 0 或 255 的硬边覆盖率。
    Monochrome,
    Subpixel(SubpixelOrder, LcdFilter),
}

/// 系统为某个字体及字号给出的绘制参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rendering {
    pub(crate) antialias: bool,
    pub(crate) hinting: bool,
    pub(crate) subpixel: Option<SubpixelOrder>,
    pub(crate) filter: LcdFilter,
}

impl Rendering {
    /// 无 fontconfig / 桌面设置时的默认值，沿用 `default_hinting`（平台默认）。
    pub(crate) const fn platform_default(default_hinting: bool) -> Rendering {
        Rendering {
            antialias: true,
            hinting: default_hinting,
            subpixel: None,
            filter: LcdFilter::Default,
        }
    }

    /// 按桌面偏好生成绘制参数，未指定的项沿用 `default_hinting`。
    pub(crate) fn desktop(settings: DesktopTextSettings, default_hinting: bool) -> Rendering {
        Rendering {
            antialias: settings.antialias != Some(DesktopAntialias::None),
            hinting: settings.hinting.unwrap_or(default_hinting),
            subpixel: match settings.antialias {
                Some(DesktopAntialias::Subpixel(order)) => Some(order),
                _ => None,
            },
            filter: LcdFilter::Default,
        }
    }
}

impl TextAntialias {
    /// 根据系统设置 `system` 与目标画布是否不透明 `opaque`，决定最终光栅化模式。
    pub(crate) fn raster(self, system: Rendering, opaque: bool) -> Raster {
        let raster = match self {
            TextAntialias::System if !system.antialias => Raster::Monochrome,
            TextAntialias::System => system.subpixel.map_or(Raster::Grayscale, |order| {
                Raster::Subpixel(order, system.filter)
            }),
            TextAntialias::Grayscale => Raster::Grayscale,
            TextAntialias::Subpixel(order) => Raster::Subpixel(order, LcdFilter::Default),
        };
        match raster {
            // 透明底缺少可供各通道分别混合的背景像素，退回灰度覆盖率。
            Raster::Subpixel(..) if !opaque => Raster::Grayscale,
            raster => raster,
        }
    }
}

/// 将沿子像素轴放大 3 倍的 8 位覆盖率位图按 `order` 与 `filter` 过滤成每像素 RGB 三字节，
/// 返回位图及其物理像素位置；位图为空时返回 `None`。
pub(crate) fn subpixel_mask(
    data: &[u8],
    at: Placement,
    order: SubpixelOrder,
    filter: LcdFilter,
) -> Option<(Vec<u8>, Placement)> {
    let (width, height) = (at.width as usize, at.height as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let weights = filter.weights();
    let (first_stripe, stripes) = match order.vertical() {
        false => (at.left, width),
        true => (-at.top, height),
    };
    let first = (first_stripe - 2).div_euclid(3);
    let end = (first_stripe + stripes as i32 + 4).div_euclid(3);
    let pixels = (end - first) as usize;
    let (out_width, out_height) = match order.vertical() {
        false => (pixels, height),
        true => (width, pixels),
    };
    let mut out = vec![0; out_width * out_height * 3];
    let filter_line = |line: &dyn Fn(usize) -> u8, put: &mut dyn FnMut(usize, usize, u8)| {
        let sample = |stripe: i32| {
            let i = stripe - first_stripe;
            match usize::try_from(i) {
                Ok(i) if i < stripes => u32::from(line(i)),
                _ => 0,
            }
        };
        for p in 0..pixels {
            for stripe in 0..3 {
                let center = (first + p as i32) * 3 + stripe as i32;
                let sum: u32 = (0..5)
                    .map(|k| weights[k] * sample(center + k as i32 - 2))
                    .sum();
                put(p, order.channel(stripe), ((sum + 128) >> 8).min(255) as u8);
            }
        }
    };
    match order.vertical() {
        false => {
            for y in 0..height {
                let row = &data[y * width..(y + 1) * width];
                let out_row = &mut out[y * out_width * 3..(y + 1) * out_width * 3];
                filter_line(&|i| row[i], &mut |p, c, v| out_row[p * 3 + c] = v);
            }
        }
        true => {
            for x in 0..width {
                filter_line(&|i| data[i * width + x], &mut |p, c, v| {
                    out[(p * out_width + x) * 3 + c] = v;
                });
            }
        }
    }
    let placement = match order.vertical() {
        false => Placement {
            left: first,
            width: out_width as u32,
            ..at
        },
        true => Placement {
            top: -first,
            height: out_height as u32,
            ..at
        },
    };
    Some((out, placement))
}

/// 将 8 位覆盖率按 128 阈值二值化为 0 或 255（关闭抗锯齿时的硬边输出）。
pub(crate) fn threshold(data: &mut [u8]) {
    for coverage in data {
        *coverage = if *coverage >= 128 { 255 } else { 0 };
    }
}
