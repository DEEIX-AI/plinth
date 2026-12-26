//! 渲染层：`harfrust` 字形整形、`skrifa` + `zeno` 字形解析与光栅化，以及 CPU 合成呈现。
//!
//! [`Renderer`] 负责字体加载、字形缓存和整帧的呈现；绘制通过 [`Frame`] 完成，所有坐标都是
//! 逻辑像素，呈现时按 [`Renderer::scale_factor`] 换算成物理像素。颜色是未预乘的 sRGB 分量，
//! 打包时使用 `0xAARRGGBB` 布局。macOS 用 `IOSurface` 呈现（`present/macos.rs`），
//! 其他平台用软件缓冲（`present/soft.rs`）。

mod cache;
mod draw;
mod font_system;
mod parallel;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
mod present;
mod region;
mod text;

use std::cell::RefCell;
use std::rc::Rc;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
use std::sync::Arc;

#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
use winit::window::Window;

pub use draw::canvas::{Covered, Stroke, rounded_outline};
pub use draw::frame::{CellPainter, Frame, JoinedTab, ShadowLayer};
pub use draw::gradient::{ColorStop, GradientShape};
pub use draw::snap::snap_stroke_width;
pub use draw::vector::{Corners, FillRule, LineCap, LineJoin, Path, StrokeStyle};
pub use font_system::{FontMeasurer, FontSystem};
pub use text::antialias::{DesktopAntialias, DesktopTextSettings, SubpixelOrder, TextAntialias};
pub use text::complex::{has_complex_line_breaks, line_breaks, needs_bidi, needs_shaping};
pub use text::face::{WebFamilyFlags, WebFontRole, register_web_family, register_web_font};
pub use text::font::{FontKind, set_cjk_language};
pub use text::font_list::{
    FontError, FontFamily, FontSpec, find_installed_family, installed_fonts,
    installed_fonts_cached, refresh_installed_fonts,
};
#[cfg(not(target_arch = "wasm32"))]
pub use text::font_list::{read_application_font, read_application_fonts, set_application_fonts};
pub use text::glyphs::{ShapedRunGlyph, ShapedSpan, ShapedText};
pub use text::outline::{OutlineFonts, OutlineGlyph, OutlineMetrics};
pub use text::preview_cache::{PreparedPreviewFace, load_preview_face};

use cache::Generations;
use draw::canvas::{Canvas, IRect};
use draw::frame::Pending;
use draw::stroke_cache::StrokeCache;
use draw::vector::VectorScratch;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
use present::Presenter;
use region::{Change, HISTORY, Move, Region};
use text::font::Fonts;
use text::glyphs::*;

/// 渲染器使用的非预乘 sRGB 颜色。
pub use plinth_theme::Rgba as Color;

trait CanvasColor {
    fn argb(self) -> u32;
}

impl CanvasColor for Color {
    /// 返回 `0xAARRGGBB` 打包值；各分量先夹取到 0–1，再四舍五入到 0–255。
    fn argb(self) -> u32 {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        (c(self.a) << 24) | (c(self.r) << 16) | (c(self.g) << 8) | c(self.b)
    }
}

/// 逻辑像素下的矩形，原点在左上角，`y` 轴向下。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// 左上角横坐标（逻辑像素）。
    pub x: f32,
    /// 左上角纵坐标（逻辑像素）。
    pub y: f32,
    /// 宽度（逻辑像素）。
    pub w: f32,
    /// 高度（逻辑像素）。
    pub h: f32,
}

impl Rect {
    /// 用左上角坐标和尺寸创建矩形。
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// 右边界的横坐标。
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    /// 下边界的纵坐标。
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    /// 是否包含点 `(x, y)`：左闭右开，右边界和下边界不计入。
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// 返回两个矩形重叠的部分；不重叠时宽或高为 0。
    pub fn intersect(&self, other: Rect) -> Rect {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    /// 返回左右各向内收缩 `dx`、上下各向内收缩 `dy` 的矩形；传入负数则向外扩展。
    ///
    /// 结果的宽高不会小于 0。
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(
            self.x + dx,
            self.y + dy,
            (self.w - 2.0 * dx).max(0.0),
            (self.h - 2.0 * dy).max(0.0),
        )
    }

    /// 换算为物理像素矩形：四条边分别四舍五入到整数像素，因此相邻的矩形之间不留缝。
    fn to_pixels(self, scale: f32) -> IRect {
        let x0 = (self.x * scale).round() as i32;
        let y0 = (self.y * scale).round() as i32;
        let x1 = (self.right() * scale).round() as i32;
        let y1 = (self.bottom() * scale).round() as i32;
        IRect { x0, y0, x1, y1 }
    }

    /// 换算为物理像素矩形，向外取整：左、上边向下取整，右、下边向上取整。
    ///
    /// 用于裁剪框，避免边缘的一行像素被裁掉；加入极小容差避免浮点舍入在相邻接缝处多扩 1 像素。
    fn to_pixels_outer(self, scale: f32) -> IRect {
        let x0 = (self.x * scale + 1e-4).floor() as i32;
        let y0 = (self.y * scale + 1e-4).floor() as i32;
        let x1 = (self.right() * scale - 1e-4).ceil() as i32;
        let y1 = (self.bottom() * scale - 1e-4).ceil() as i32;
        IRect {
            x0,
            y0,
            x1: x1.max(x0),
            y1: y1.max(y0),
        }
    }
}

/// 画面上一块区域的像素副本（物理像素），见 [`Frame::snapshot`]。
///
/// 整个窗口的副本在 2× 屏上超过 10 MB，因此不实现 `Clone`，避免被无意复制。
pub struct Snapshot {
    area: draw::canvas::IRect,
    px: Vec<u32>,
    /// 保存时的缩放系数：切换显示器后快照不再适用。
    scale: f32,
}

impl Default for Snapshot {
    /// 创建空的快照，用作 [`Frame::snapshot_into`] 的缓冲。
    fn default() -> Self {
        Snapshot {
            area: draw::canvas::IRect::new(0, 0, 0, 0),
            px: Vec::new(),
            scale: 0.0,
        }
    }
}

impl Snapshot {
    /// 是否保存的范围恰为 `rect`（逻辑像素）在缩放系数 `scale` 下的位置。
    pub fn covers(&self, rect: Rect, scale: f32) -> bool {
        self.scale == scale && self.area == rect.to_pixels(scale)
    }
}

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snapshot")
            .field("area", &self.area)
            .field("scale", &self.scale)
            .finish_non_exhaustive()
    }
}

/// 字体度量，逻辑像素。
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    /// 基线以上的高度（逻辑像素，正数）。
    pub ascent: f32,
    /// 基线以下的高度（逻辑像素，正数）。
    pub descent: f32,
    /// 等宽字体一格的宽度（逻辑像素），取字符 `0` 的前进宽度。
    pub cell: f32,
    /// 小写字母 `x` 的高度（逻辑像素）。
    pub x_height: f32,
    /// 大写字母的高度（逻辑像素）。
    pub cap_height: f32,
}

impl Metrics {
    /// 把等宽字符格宽 [`Self::cell`] 对齐到 `scale` 缩放下的整数物理像素，避免分数倍缩放时
    /// 相邻列宽抖动或框线接缝错位。
    #[must_use]
    pub fn on_pixel_grid(self, scale: f32) -> Metrics {
        if !scale.is_finite() || scale <= 0.0 || self.cell <= 0.0 {
            return self;
        }
        Metrics {
            cell: (self.cell * scale).round().max(1.0) / scale,
            ..self
        }
    }
}

/// 字形缓存一代的软上限（字节，2 MiB）。
///
/// 缓存分新旧两代（见 `Generations`），通常合计最多约 4 MiB；超过上限时在下一帧开始时换代，
/// 旧一代中再次用到的字形移回新一代，无需重新光栅化。一帧所需的字形多于一代时（中文密集的
/// 一屏，每个字最多 4 种亚像素位置），该帧用到的字形仍全部保留，最多达到上限的 4 倍。
const GLYPH_CACHE_BYTES: usize = 2 << 20;
/// 前进宽度缓存的最大项数（项，65536）。
///
/// 每种字号的每个字符各占一项，浏览大量中文或反复切换字号时会持续增长，因此达到上限时整体清空；
/// 重新测量单个字符只需查一次字体度量表。
const ADVANCE_CACHE_ENTRIES: usize = 1 << 16;

/// 恒等覆盖率映射表：描边蒙版按计算出的覆盖率混合，不按背景调整浓淡。
const LINEAR_COVERAGE: [u8; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        table[i] = i as u8;
        i += 1;
    }
    table
};

/// 字体没有可用的斜体时，把正体斜切的角度（度）。
///
/// 常见等宽字体的斜体约倾斜 9° 至 12°。
const OBLIQUE_DEGREES: f32 = 10.0;

/// 默认的字重：各字体使用自身的字重。字重可以取 100 至 900。
pub const FONT_WEIGHT_NORMAL: u16 = 400;

/// 模拟粗体时笔画加宽的量与字号之比。
///
/// 取 `FreeType` 粗体模拟所用的比例（1/24）。笔画两侧各加宽一半，前进宽度也加上同样的量，
/// 避免相邻字之间过于拥挤。
const BOLD_RATIO: f32 = 1.0 / 24.0;

/// 字体本身不提供、在绘制时模拟的字形变化：粗体加宽笔画，斜体把正体斜切。
///
/// Markdown 预览中的加粗、强调使用该模拟，因此无需另外加载粗体、斜体字体文件，后备字体（例如
/// 中文字体）同样可以加粗、倾斜。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Faux {
    /// 加粗。
    pub bold: bool,
    /// 倾斜。
    pub italic: bool,
    /// 显式字重，使用可变字体轴或字体模拟。
    pub weight: Option<u16>,
}

/// 逻辑像素下的硬件光标浮层描述（仅 macOS 窗口呈现器消费）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretOverlay {
    /// 光标矩形（逻辑像素）。
    pub rect: Rect,
    /// 光标颜色。
    pub color: Color,
    /// 圆角半径（逻辑像素）。
    pub radius: f32,
}

/// 渲染字体槽位的候选列表。
#[derive(Default)]
pub struct FontSet<'a> {
    /// 编辑器等宽字体。
    pub mono: &'a [FontSpec],
    /// 界面字体。
    pub ui: &'a [FontSpec],
    /// Markdown 正文字体。
    pub body: &'a [FontSpec],
    /// 终端字体。
    pub terminal: &'a [FontSpec],
    /// Markdown 标题字体。
    pub heading: &'a [FontSpec],
    /// Markdown 强调字体。
    pub emphasis: &'a [FontSpec],
    /// 正文中日韩文字优先字体。
    pub body_cjk: &'a [FontSpec],
    /// 标题中日韩文字优先字体。
    pub heading_cjk: &'a [FontSpec],
    /// 等宽中日韩文字优先字体。
    pub mono_cjk: &'a [FontSpec],
    /// 数学公式字体（未配置或不可用时回退到系统数学字体）。
    pub math: &'a [FontSpec],
    /// 仅用于界面的西文字体，不改变正文、代码原来使用的回退字体。
    pub ui_latin: &'a [FontSpec],
    /// 仅用于界面的中日韩优先字体。
    pub ui_cjk: &'a [FontSpec],
}

/// 渲染器：持有字体、字形缓存和呈现目标，负责整帧的绘制与呈现。
pub struct Renderer {
    /// 呈现目标：窗口或内存图像。
    target: Target,
    /// 字体、字形缓存和前进宽度缓存；同一进程中的多个窗口可以共用同一缓存（[`SharedGlyphs`]）。
    pub(crate) glyphs: Rc<RefCell<GlyphCache>>,
    /// 图标描边的覆盖率蒙版缓存。
    strokes: StrokeCache,
    /// 覆盖率映射表：深色背景上的浅色文字略微加粗，避免显得单薄；随背景色调整。
    gamma: [u8; 256],
    /// `gamma` 是否为深色背景的映射表（见 [`is_dark`]）。
    dark: bool,
    /// 显示器的基础缩放系数（不含用户界面缩放）。
    base_scale: f32,
    /// 逻辑像素到物理像素的倍数：[`Self::base_scale`] 乘以 [`Self::zoom`]；调用 [`Self::resize`] 和
    /// [`Self::set_zoom`] 时更新。
    scale: f32,
    /// 界面缩放倍数，1 为不缩放（见 [`Self::set_zoom`]）。
    zoom: f32,
    /// 并行线程数上限；0 表示自动选择（见 [`parallel::threads`]），1 表示禁用并行。
    threads: usize,
    /// 当前背景色，打包成 `0xAARRGGBB`。
    background: u32,
    /// 下一帧必然被不透明内容完全覆盖的区域（逻辑像素），填充背景色时跳过，见
    /// [`Self::cover_next_frame`]。
    cover: Option<Rect>,
    /// 下一帧的底色矩形（物理像素），见 [`Self::base_next_frame`]。
    base: Vec<(IRect, u32)>,
    /// 复用的延迟字形队列。
    pending: Pending,
    /// 复用的矢量与渐变光栅化工作区。
    vector: VectorScratch,
    /// `Canvas::fill_layered` 复用的行缓冲。
    row: Vec<u32>,
    /// 下一帧需要重绘的脏区（物理像素）；`None` 表示整帧重绘。
    damage: Option<Region>,
    /// 下一帧需要整体搬运像素的区域与偏移，见 [`Self::scroll_next_frame`]。
    moved: Option<Move>,
    /// 最近几帧对画布的变更历史（`[0]` 为最新一帧）；`None` 表示整帧重绘。
    history: [Option<Change>; HISTORY],
    /// 下一帧必须整帧重绘（状态变化、缓存重建或上一帧被呈现器跳过时置真）。
    stale: bool,
    /// `parallel::move_rows` 复用的接缝行缓冲。
    seam: Vec<u32>,
    /// 上一次成功呈现的帧是否使用了硬件光标层。
    has_hardware_carets: bool,
    /// 最近一次成功呈现的帧是否执行了局部像素搬运。
    last_frame_moved: bool,
    /// 当前硬件光标层是否应当显示。
    caret_visible: bool,
    /// 文字抗锯齿模式（默认为跟随系统）。
    antialias: TextAntialias,
}

/// 脏区面积达到窗口总像素的 6/10 时直接整帧重绘。
const PARTIAL_LIMIT: i64 = 6;

/// 启用多线程辅助绘制/搬运的最小像素面积阈值。
const PARALLEL_PIXELS: usize = 1 << 21;

/// 决定处理 `pixels` 像素所用的线程数：`threads == 0` 时仅在面积不小于阈值时启用线程池。
fn thread_count(threads: usize, pixels: usize) -> usize {
    match threads {
        0 if pixels >= PARALLEL_PIXELS => parallel::threads(),
        0 => 1,
        n => n,
    }
}

/// 供多窗口或离屏渲染器共用的字体与字形缓存句柄（[`FontSystem`] 的兼容别名）。
pub type SharedGlyphs = FontSystem;

/// 绘制目标：窗口，或内存中的一组离屏图像（用于测试截图与多缓冲模拟，无需创建窗口）。
enum Target {
    #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
    Window(Arc<Window>, Presenter),
    Image(Images),
}

/// 轮转使用的离屏帧缓冲集合。
struct Images {
    images: Vec<Image>,
    last: usize,
    /// 每块图像最后一次绘制时的帧序号；0 表示尚未绘制。
    drawn: Vec<u64>,
    serial: u64,
}

/// 离屏渲染的一帧，每个像素是 `0xAARRGGBB`。
pub struct Image {
    /// 像素数据，按行优先排列。
    pub pixels: Vec<u32>,
    /// 宽度（物理像素）。
    pub width: u32,
    /// 高度（物理像素）。
    pub height: u32,
}

impl Image {
    /// 将当前帧的 `0xAARRGGBB` 像素按行写入 RGBA8 字节缓冲（Alpha 固定为 255），供 HTML5 Canvas `ImageData` 使用。
    pub fn write_rgba(&self, out: &mut Vec<u8>) {
        out.clear();
        out.reserve(self.pixels.len() * 4);
        for &px in &self.pixels {
            out.extend_from_slice(&[
                ((px >> 16) & 0xff) as u8,
                ((px >> 8) & 0xff) as u8,
                (px & 0xff) as u8,
                255,
            ]);
        }
    }
}

/// 背景是否为深色：按 Rec. 709 的系数加权计算的亮度低于 0.5。
///
/// 深色与浅色背景各用一张覆盖率映射表（[`gamma_for`]）。
fn is_dark(background: Color) -> bool {
    0.2126 * background.r + 0.7152 * background.g + 0.0722 * background.b < 0.5
}

/// 按背景亮度生成覆盖率映射表（光栅化期一次性烘入字形位图，逐像素 SIMD 合成零额外开销）。
///
/// 深色背景（[`is_dark`]）采用感知逆伽马曲线 `c^(1 / 1.65)`（中灰 0.50 → 0.657），在 1×/2×
/// 屏上补足深底浅字在 sRGB 混合下显得偏细发虚的笔画重量；浅色背景保持恒等映射，使浅底深字锐利清晰。
fn gamma_for(background: Color) -> [u8; 256] {
    if !is_dark(background) {
        return std::array::from_fn(|i| i as u8);
    }
    const INV_GAMMA: f32 = 1.0 / 1.65;
    std::array::from_fn(|i| {
        if i == 0 || i == 255 {
            return i as u8;
        }
        let coverage = i as f32 / 255.0;
        (coverage.powf(INV_GAMMA) * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    })
}

impl Renderer {
    /// 创建渲染器，呈现到 `window`。
    ///
    /// `mono` 和 `ui` 是用户配置的字体列表，为空时使用平台默认字体；`terminal` 是终端字体列表，
    /// 为空时终端使用 `mono`。列表中的第一个字体缺字时依次用后面的字体。`weight` 是全部文字的
    /// 字重。
    ///
    /// # Errors
    ///
    /// 字体文件不存在、无法读取或格式不支持时返回错误描述；
    /// 创建平台呈现缓冲失败时同样返回错误描述。
    #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
    pub fn new(
        window: Arc<Window>,
        background: Color,
        set: FontSet<'_>,
        weight: u16,
    ) -> Result<Renderer, String> {
        let fonts = Fonts::load_set(set, weight)?;
        Self::with_font_system(window, background, FontSystem(new_glyphs(fonts)))
    }

    /// 与 [`Renderer::new`] 相同，但直接使用已加载的 [`FontSystem`]，不再重复加载字体。
    ///
    /// # Errors
    ///
    /// 创建平台呈现缓冲失败时返回错误描述。
    #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
    pub fn with_font_system(
        window: Arc<Window>,
        background: Color,
        fonts: FontSystem,
    ) -> Result<Renderer, String> {
        let presenter = Presenter::new(&window)?;
        let scale = window.scale_factor() as f32;

        Ok(Renderer {
            target: Target::Window(window, presenter),
            glyphs: fonts.0,
            strokes: StrokeCache::new(),
            gamma: gamma_for(background),
            dark: is_dark(background),
            base_scale: scale,
            scale,
            zoom: 1.0,
            threads: 0,
            background: background.argb(),
            cover: None,
            base: Vec::new(),
            pending: Pending::default(),
            vector: VectorScratch::default(),
            row: Vec::new(),
            damage: None,
            moved: None,
            history: [None; HISTORY],
            stale: true,
            seam: Vec::new(),
            has_hardware_carets: false,
            last_frame_moved: false,
            caret_visible: true,
            antialias: TextAntialias::System,
        })
    }

    /// 与 [`Renderer::new`] 相同，但使用 `glyphs`（另一个窗口渲染器的字体和字形缓存，见
    /// [`Renderer::shared_glyphs`]），不再重复加载字体。
    ///
    /// # Errors
    ///
    /// 创建平台呈现缓冲失败时返回错误描述。
    #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
    pub fn with_glyphs(
        window: Arc<Window>,
        background: Color,
        glyphs: SharedGlyphs,
    ) -> Result<Renderer, String> {
        Self::with_font_system(window, background, glyphs)
    }

    /// 创建离屏渲染器：绘制到内存而非窗口，逻辑尺寸 `width`×`height`，按 `scale` 倍缩放。
    ///
    /// 终端使用 `mono`；需要单独的终端字体时随后调用 [`Self::set_fonts`]。
    ///
    /// # Errors
    ///
    /// 字体加载失败时返回错误描述。
    pub fn offscreen(
        width: f32,
        height: f32,
        scale: f32,
        background: Color,
        mono: Option<&FontSpec>,
        ui: Option<&FontSpec>,
    ) -> Result<Renderer, String> {
        let fonts = Fonts::load(
            mono.cloned().as_slice(),
            ui.cloned().as_slice(),
            &[],
            &[],
            FONT_WEIGHT_NORMAL,
        )?;
        Ok(Self::offscreen_with_font_system(
            width,
            height,
            scale,
            background,
            FontSystem(new_glyphs(fonts)),
        ))
    }

    /// 创建离屏渲染器，直接使用已加载的 [`FontSystem`]，不再重复加载字体。
    pub fn offscreen_with_font_system(
        width: f32,
        height: f32,
        scale: f32,
        background: Color,
        fonts: FontSystem,
    ) -> Renderer {
        let (w, h) = ((width * scale) as u32, (height * scale) as u32);

        Renderer {
            target: Target::Image(Images {
                images: vec![Image {
                    pixels: vec![0; (w * h) as usize],
                    width: w,
                    height: h,
                }],
                last: 0,
                drawn: vec![0],
                serial: 0,
            }),
            glyphs: fonts.0,
            strokes: StrokeCache::new(),
            gamma: gamma_for(background),
            dark: is_dark(background),
            base_scale: scale,
            scale,
            zoom: 1.0,
            threads: 0,
            background: background.argb(),
            cover: None,
            base: Vec::new(),
            pending: Pending::default(),
            vector: VectorScratch::default(),
            row: Vec::new(),
            damage: None,
            moved: None,
            history: [None; HISTORY],
            stale: true,
            seam: Vec::new(),
            has_hardware_carets: false,
            last_frame_moved: false,
            caret_visible: true,
            antialias: TextAntialias::System,
        }
    }

    /// 创建离屏渲染器，共用 `glyphs` 中的字体和字形缓存，不再重复加载字体。
    pub fn offscreen_with_glyphs(
        width: f32,
        height: f32,
        scale: f32,
        background: Color,
        glyphs: SharedGlyphs,
    ) -> Renderer {
        Self::offscreen_with_font_system(width, height, scale, background, glyphs)
    }

    /// 让离屏渲染器轮转使用 `buffers` 块缓冲，用于在单测中模拟窗口双/三缓冲的 `age` 追帧。
    #[doc(hidden)]
    #[must_use]
    pub fn with_buffers(mut self, buffers: usize) -> Renderer {
        match &mut self.target {
            Target::Image(images) => {
                let first = &images.images[0];
                let blank = Image {
                    pixels: vec![0; first.pixels.len()],
                    width: first.width,
                    height: first.height,
                };
                images.images.resize_with(buffers.max(1), || Image {
                    pixels: blank.pixels.clone(),
                    ..blank
                });
                images.drawn = vec![0; images.images.len()];
            }
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            Target::Window(..) => {}
        }
        self
    }

    /// 释放字体目录与预览行缓存中打开的临时字面与位图，在离开字体页或关闭设置窗口时调用。
    pub fn clear_preview_fonts(&mut self) {
        self.glyphs.borrow_mut().clear_preview();
    }

    /// 开启或关闭预览字体的非阻塞模式；窗口渲染器启用后绘制线程不会同步读盘打开字面。
    pub fn set_async_preview_fonts(&mut self, enabled: bool) {
        self.glyphs.borrow_mut().set_async_preview_fonts(enabled);
    }

    /// 取出本帧渲染期间新请求的预览字体名及其所属缓存代际。
    pub fn take_pending_preview_fonts(&mut self) -> (u64, Vec<String>) {
        self.glyphs.borrow_mut().take_pending_preview_fonts()
    }

    /// 将后台预打开的预览字面安装回缓存；若缓存代际已过期则丢弃并返回 `false`。
    pub fn install_preview_faces(
        &mut self,
        generation: u64,
        faces: Vec<PreparedPreviewFace>,
    ) -> bool {
        self.glyphs
            .borrow_mut()
            .install_preview_faces(generation, faces)
    }

    /// 返回本渲染器持有的 [`FontSystem`] 句柄，供其他渲染器共享字体与字形缓存。
    pub fn font_system(&self) -> FontSystem {
        FontSystem(Rc::clone(&self.glyphs))
    }

    /// 切换本渲染器使用的 [`FontSystem`]（例如共享同一进程的字体缓存），并标记下一帧整帧重绘。
    pub fn set_font_system(&mut self, fonts: FontSystem) {
        self.glyphs = fonts.0;
        self.stale = true;
    }

    /// 返回当前字体系统的单调递增版本号（[`FontSystem::revision`]）。
    pub fn font_revision(&self) -> u64 {
        self.glyphs.borrow().revision()
    }

    /// 返回本渲染器的字体和字形缓存，启用 `window` 时可通过 `Renderer::with_glyphs` 与新窗口共用。
    pub fn shared_glyphs(&self) -> SharedGlyphs {
        self.font_system()
    }

    /// 改用 `glyphs` 中的字体和字形缓存（用于在离屏渲染的测量中模拟同一进程的第二个窗口）。
    pub fn use_glyphs(&mut self, glyphs: SharedGlyphs) {
        self.set_font_system(glyphs);
    }

    /// 离屏渲染时返回最近绘制完成的一帧；呈现到窗口时返回 `None`。
    pub fn image(&self) -> Option<&Image> {
        match &self.target {
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            Target::Window(..) => None,
            Target::Image(images) => Some(&images.images[images.last]),
        }
    }

    /// 设置文字抗锯齿方式（见 [`TextAntialias`]）；模式改变时标记下一帧整帧重绘。
    pub fn set_text_antialias(&mut self, antialias: TextAntialias) {
        if self.antialias != antialias {
            self.antialias = antialias;
            self.stale = true;
        }
    }

    /// 返回当前生效的文字抗锯齿策略。
    pub fn text_antialias(&self) -> TextAntialias {
        self.antialias
    }

    /// 更新桌面环境上报的文字渲染偏好（仅在 [`TextAntialias::System`] 下生效）；
    /// 若设置变化则返回 `true` 并触发整帧重绘。
    pub fn set_desktop_text_settings(&mut self, settings: DesktopTextSettings) -> bool {
        let changed = self.glyphs.borrow_mut().set_desktop_settings(settings);
        if changed {
            self.stale = true;
        }
        changed
    }

    /// 设置背景色并重新计算覆盖率映射表，例如切换深浅主题时。
    pub fn set_background(&mut self, background: Color) {
        let argb = background.argb();
        if self.background != argb {
            self.background = argb;
            self.gamma = gamma_for(background);
            self.dark = is_dark(background);
            self.stale = true;
        }
    }

    /// 更换字体和字重；用户在设置界面修改后调用，失败时保留原字体。
    ///
    /// 重新加载字体会重新测量度量，因此整个字形缓存清空：缓存中的字形都带有旧字体的槽位和字形
    /// id，不清空会绘制出错误的字符。共用该缓存的其他窗口同时更换字体，随后收到相同的配置。
    ///
    /// # Errors
    ///
    /// 字体文件不存在、无法读取或格式不支持时返回错误描述，此时渲染器保持原字体不变。
    pub fn set_fonts(&mut self, set: FontSet<'_>, weight: u16) -> Result<(), String> {
        let fonts = Fonts::load_set(set, weight)?;
        if let Some(cache) = Rc::get_mut(&mut self.glyphs) {
            cache.get_mut().set_fonts(fonts);
        } else {
            self.glyphs = new_glyphs(fonts);
        }
        self.stale = true;
        Ok(())
    }
    /// 返回逻辑像素到物理像素的倍数：系统的缩放系数乘以界面缩放倍数。
    pub fn scale_factor(&self) -> f32 {
        self.scale
    }

    /// 设置界面缩放倍数 `zoom`（1 为不缩放）。
    ///
    /// 窗口的物理尺寸不变，逻辑尺寸随之变小或变大，界面、编辑区和终端同时按该倍数放大或
    /// 缩小；字形按新的物理像素字号光栅化，缩放后仍然清晰。
    pub fn set_zoom(&mut self, zoom: f32) {
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom
        } else {
            1.0
        };
        if zoom != self.zoom {
            self.zoom = zoom;
            self.scale = self.base_scale * self.zoom;
            self.stale = true;
        }
    }

    /// 强制下一帧全量重绘，忽略已声明的局部脏区。
    pub fn invalidate(&mut self) {
        self.stale = true;
    }

    /// 下一帧是否会忽略局部脏区并强制整帧重绘（例如首帧或尺寸/缩放/背景变更后）。
    pub fn is_invalidated(&self) -> bool {
        self.stale
    }

    /// 声明下一帧只有 `rect`（逻辑像素）发生内容变化；多次调用会累加合并。
    pub fn damage_next_frame(&mut self, rect: Rect) {
        let area = rect.to_pixels_outer(self.scale);
        self.damage.get_or_insert(Region::EMPTY).add(area);
    }

    /// 声明下一帧把区域 `area`（逻辑像素）内的已有像素搬运 `(dx, dy)` 替代重新绘制。
    ///
    /// 仅当位移对应整数物理像素且区域足够容纳位移时执行像素搬运，并自动把新露出的边缘条带和
    /// 非整数对齐外框加入脏区；否则退化为将该区域整块标脏。
    pub fn scroll_next_frame(&mut self, area: Rect, dx: f32, dy: f32) {
        if (dx, dy) == (0.0, 0.0) || area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let scale = self.scale;
        let whole = |v: f32| (v * scale - (v * scale).round()).abs() < 1e-3;
        let edge = |v: f32, inward: fn(f32) -> f32| match whole(v) {
            true => (v * scale).round() as i32,
            false => inward(v * scale) as i32,
        };
        let inner = IRect {
            x0: edge(area.x, f32::ceil),
            y0: edge(area.y, f32::ceil),
            x1: edge(area.right(), f32::floor),
            y1: edge(area.bottom(), f32::floor),
        };
        let by = ((dx * scale).round() as i32, (dy * scale).round() as i32);
        let copied = self.moved.is_none()
            && whole(dx)
            && whole(dy)
            && by.0.unsigned_abs() < inner.width() as u32
            && by.1.unsigned_abs() < inner.height() as u32;
        if !copied {
            self.damage_next_frame(area);
            return;
        }
        self.moved = Some((inner, by));
        let outer = area.to_pixels_outer(scale);
        let damage = self.damage.get_or_insert(Region::EMPTY);
        let part = [
            IRect {
                y1: inner.y0,
                ..outer
            },
            IRect {
                y0: inner.y1,
                ..outer
            },
            IRect {
                x1: inner.x0,
                ..outer
            },
            IRect {
                x0: inner.x1,
                ..outer
            },
        ];
        region::left_behind(inner, by)
            .into_iter()
            .chain(part)
            .filter(|strip| !strip.is_empty())
            .for_each(|strip| damage.add(strip));
    }

    /// 设置绘制与字形批混合的线程数：1 禁用并行，0（默认）按 CPU 核心数自动选择。
    #[must_use]
    pub fn with_threads(mut self, threads: usize) -> Renderer {
        self.threads = threads;
        self
    }

    /// 窗口尺寸或系统的缩放系数变化时调用。
    ///
    /// 缩放变化时不清空字形缓存和描边缓存：两者的键都按物理像素计算（字号、描边坐标），
    /// 不同缩放的结果互不冲突；字形缓存由各窗口共用，按旧缩放光栅化的条目不再使用后按代淘汰。
    /// 离屏渲染时不做处理。
    pub fn resize(&mut self) {
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Target::Window(window, presenter) = &mut self.target {
            let size = window.inner_size();
            let scale = window.scale_factor();

            let before = (presenter.size(), self.scale);
            self.base_scale = scale as f32;
            self.scale = self.base_scale * self.zoom;
            // 呈现缓冲的像素密度取决于屏幕，与界面缩放无关。
            presenter.resize(size.width, size.height, scale);
            self.stale |= (presenter.size(), self.scale) != before;
            self.has_hardware_carets = false;
        }
    }

    /// 调整离屏画布尺寸与缩放系数（供网页 Canvas 尺寸变化时原地复用渲染器与字形缓存）。
    pub fn resize_offscreen(&mut self, width: f32, height: f32, scale: f32) {
        let base_scale = scale.max(1.0);
        self.base_scale = base_scale;
        self.scale = base_scale * self.zoom;
        let w = (width * base_scale).round().max(1.0) as u32;
        let h = (height * base_scale).round().max(1.0) as u32;
        match &mut self.target {
            Target::Image(images) => {
                for image in &mut images.images {
                    image.width = w;
                    image.height = h;
                    image.pixels.resize((w * h) as usize, self.background);
                }
                images.drawn.fill(0);
                self.stale = true;
            }
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            Target::Window(..) => {}
        }
    }

    /// macOS 窗口申请新的呈现缓冲失败时，返回下次尝试的时刻。
    #[cfg(all(feature = "window", target_os = "macos"))]
    pub fn allocation_retry_at(&self) -> Option<web_time::Instant> {
        match &self.target {
            Target::Window(_, presenter) => presenter.allocation_retry_at(),
            Target::Image(_) => None,
        }
    }

    /// 返回应处理空闲呈现缓冲的时刻：macOS 上标记为可清除，其他平台上释放（Wayland 除外）；
    /// 均已处理或离屏渲染时为 `None`。
    ///
    /// 停止绘制后可能不再绘制新的一帧，因此调用方按该时刻安排唤醒，到时调用
    /// [`Self::make_idle_purgeable`]。
    pub fn purgeable_at(&self) -> Option<web_time::Instant> {
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Target::Window(_, presenter) = &self.target {
            return presenter.purgeable_at();
        }
        None
    }

    /// 最近一次成功呈现的帧是否使用了硬件光标层。
    pub fn has_hardware_carets(&self) -> bool {
        self.has_hardware_carets
    }

    /// 最近一次成功呈现的帧是否执行了局部像素搬运（`scroll_next_frame` 未退化为全量重绘）。
    pub fn last_frame_moved(&self) -> bool {
        self.last_frame_moved
    }

    /// 当前窗口呈现路径是否支持逐像素透明通道（例如 Linux Wayland 下的 `Argb8888`）。
    pub fn supports_window_alpha(&self) -> bool {
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Target::Window(_, presenter) = &self.target {
            return presenter.supports_window_alpha();
        }
        false
    }

    /// 设置窗口呈现层是否不透明（macOS 启用侧栏毛玻璃时需设为 `false` 以透出窗口后方的模糊背景）。
    pub fn set_window_opaque(&mut self, opaque: bool) {
        #[cfg(all(feature = "window", target_os = "macos"))]
        if let Target::Window(_, presenter) = &mut self.target {
            self.stale |= presenter.set_opaque(opaque);
        }
        #[cfg(not(all(feature = "window", target_os = "macos")))]
        let _ = opaque;
    }

    /// 切换硬件光标层的显隐（macOS 窗口呈现器下直接切换 `CALayer.hidden`，无需重画画面）。
    pub fn set_hardware_caret_visible(&mut self, visible: bool) {
        self.caret_visible = visible;
        #[cfg(all(feature = "window", target_os = "macos"))]
        if let Target::Window(_, presenter) = &mut self.target {
            presenter.set_caret_visible(visible);
        }
    }

    /// 记录下一帧提交时硬件光标层应处于的显隐状态，但不立即修改当前显示中的 `CALayer`。
    ///
    /// 在整帧绘制前调用，使显隐状态与新一帧收集到的光标几何在同一个 `CATransaction` 中原子提交，
    /// 避免跳帧时把旧位置上的光标层提前显示出来。
    pub fn prepare_hardware_caret_visible(&mut self, visible: bool) {
        self.caret_visible = visible;
    }

    /// 处理空闲的呈现缓冲：macOS 上把当前显示的缓冲以外的缓冲标记为可清除（不计入进程内存，系统
    /// 可以回收），其他平台上释放窗口缓冲，下一帧重建；距上次绘制未到规定时长时不做处理。
    pub fn make_idle_purgeable(&mut self) {
        self.seam = Vec::new();
        self.row = Vec::new();
        self.vector.trim();
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Target::Window(_, presenter) = &mut self.target {
            presenter.make_idle_purgeable();
        }
    }

    /// 返回上次调用之后取用时内容已被系统收回的呈现缓冲的块数，并清零；仅 macOS 不为 0。
    pub fn take_reclaimed(&mut self) -> u32 {
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Target::Window(_, presenter) = &mut self.target {
            return presenter.take_reclaimed();
        }
        0
    }

    /// 设置窗口是否在前台（有焦点且没有被完全遮挡）。
    ///
    /// 转入后台时立即把当前显示的缓冲以外的呈现缓冲标记为可清除。
    pub fn set_foreground(&mut self, foreground: bool) {
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Target::Window(_, presenter) = &mut self.target {
            presenter.set_foreground(foreground);
        }
        #[cfg(any(not(feature = "window"), target_arch = "wasm32"))]
        let _ = foreground;
    }

    /// 设置窗口是否完全不可见（被遮挡、最小化、位于其他桌面）：不可见时当前显示的呈现缓冲也
    /// 标记为可清除，重新可见时恢复为不可清除。
    ///
    /// 调用方在不可见期间不绘制，重新可见后立即重绘一帧（内容可能已被系统回收）。
    /// 离屏渲染时不做处理。
    pub fn set_occluded(&mut self, occluded: bool) {
        if occluded {
            self.seam = Vec::new();
            self.row = Vec::new();
            self.vector.trim();
        }
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Target::Window(_, presenter) = &mut self.target {
            self.stale |= presenter.set_occluded(occluded);
        }
        #[cfg(any(not(feature = "window"), target_arch = "wasm32"))]
        let _ = occluded;
    }

    /// 返回窗口（离屏渲染时为图像）的尺寸（逻辑像素）。
    pub fn logical_size(&self) -> (f32, f32) {
        let (w, h) = match &self.target {
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            Target::Window(_, presenter) => presenter.size(),
            Target::Image(images) => (images.images[0].width, images.images[0].height),
        };
        (w as f32 / self.scale, h as f32 / self.scale)
    }

    /// 返回一段文字按字体 `kind`、字号 `size` 排版后的宽度（逻辑像素），与绘制时
    /// [`Frame::measure`] 的结果相同；布局在绘制之前据此折行。
    pub fn measure(&self, kind: FontKind, size: f32, text: &str) -> f32 {
        self.measure_faux(kind, Faux::default(), size, text)
    }

    /// 在绘制前按指定字重和字形量宽，与 [`Frame::measure_faux`] 一致。
    pub fn measure_faux(&self, kind: FontKind, faux: Faux, size: f32, text: &str) -> f32 {
        self.glyphs.borrow_mut().measure(kind, faux, size, text)
    }

    /// 返回字体 `kind` 在字号 `size`（逻辑像素）下的度量。
    ///
    /// 等宽字体一格的宽度取字符 `0` 的前进宽度。
    ///
    /// # Panics
    ///
    /// 主字体在创建渲染器时必定加载成功，正常调用不会 panic。
    pub fn metrics(&self, kind: FontKind, size: f32) -> Metrics {
        self.glyphs.borrow().metrics(kind, size)
    }

    /// 声明下一帧（下一次 `Self::draw`）的 `paint` 必然以不透明的颜色完全覆盖 `rect`。
    ///
    /// 填充背景色时跳过该区域（四边各留一个像素用于抗锯齿），
    /// 避免每帧先填充编辑区等大块区域再将其覆盖。
    pub fn cover_next_frame(&mut self, rect: Rect) {
        self.cover = Some(rect);
    }

    /// 声明下一帧将由 [`Frame::base`] 绘制的底色矩形 `rects`，使其与背景色在同一趟中绘制
    /// （见 `Canvas::fill_layered`）。
    ///
    /// 存在非不透明的颜色时不声明，由 [`Frame::base`] 逐个混合。声明后该帧忽略
    /// [`Self::cover_next_frame`]。
    pub fn base_next_frame(&mut self, rects: &[(Rect, Color)]) {
        self.base.clear();
        if rects.iter().all(|(_, color)| color.a >= 1.0) {
            let scale = self.scale;
            (self.base).extend(rects.iter().map(|&(r, c)| (r.to_pixels(scale), c.argb())));
        }
    }

    /// 绘制一帧：先填充背景色（[`Self::cover_next_frame`] 声明的区域除外）和
    /// [`Self::base_next_frame`] 声明的底色矩形，再调用 `paint`，最后呈现（离屏渲染时只写入内存
    /// 图像）。
    ///
    /// 无法取得呈现缓冲时不调用 `paint`，返回 `false`，由调用方安排重试。
    /// 绘制完成时返回 `true`。
    pub fn draw(&mut self, paint: impl FnMut(&mut Frame<'_>)) -> bool {
        self.draw_inner(false, paint).is_some()
    }

    /// 与 [`Self::draw`] 相同，但同时测量并返回呈现阶段（获取、锁/解锁与提交呈现缓冲，不含
    /// `paint` 本身）的耗时；跳过本帧时返回 `None`，离屏渲染时返回零时长。
    pub fn draw_timed(&mut self, paint: impl FnMut(&mut Frame<'_>)) -> Option<std::time::Duration> {
        self.draw_inner(true, paint)
    }

    /// [`Self::draw`] 与 [`Self::draw_timed`] 的共同实现；`timed` 为假时不触发时钟读取。
    fn draw_inner(
        &mut self,
        #[cfg_attr(
            any(not(feature = "window"), target_arch = "wasm32"),
            allow(
                unused_variables,
                reason = "parameter unused when the window feature is disabled on this target"
            )
        )]
        timed: bool,
        mut paint: impl FnMut(&mut Frame<'_>),
    ) -> Option<std::time::Duration> {
        // 画面内容未变化且呈现系统保留了上一帧时直接跳过重绘与提交。
        let retained = match &self.target {
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            Target::Window(_, presenter) => presenter.retains(),
            Target::Image(_) => true,
        };
        let unchanged = self.damage.as_ref().is_some_and(|r| r.area() == 0);
        if retained && unchanged && !self.stale {
            (self.damage, self.cover, self.moved) = (None, None, None);
            self.base.clear();
            return Some(std::time::Duration::ZERO);
        }

        let (w, h) = self.logical_size();
        let bounds = Rect::new(0.0, 0.0, w, h);
        let mut glyphs = self.glyphs.borrow_mut();
        glyphs.new_frame();
        let glyphs = &mut *glyphs;
        let (strokes, gamma, dark) = (&mut self.strokes, &self.gamma, self.dark);
        let (scale, background, antialias) = (self.scale, self.background, self.antialias);
        let cover = self.cover.take().map(|rect| {
            let mut area = rect.to_pixels(scale);
            (area.x0, area.y0, area.x1, area.y1) =
                (area.x0 + 1, area.y0 + 1, area.x1 - 1, area.y1 - 1);
            Covered::new(area, 0.0)
        });
        let declared = self.damage.take();
        let moved = self.moved.take().filter(|_| !self.stale);
        let requested = declared.filter(|_| !self.stale);
        let history = &self.history;
        self.pending.clear();
        let threads = self.threads;
        let threads_for = |pixels: usize| thread_count(threads, pixels);
        let (based, row, pending, vector, seam) = (
            &self.base,
            &mut self.row,
            &mut self.pending,
            &mut self.vector,
            &mut self.seam,
        );
        let mut moved_this_frame = false;
        let mut paint_frame = |mut canvas: Canvas<'_>,
                               age: Option<u32>,
                               mut hardware_carets: Option<&mut Vec<CaretOverlay>>|
         -> Option<Region> {
            let all = IRect::new(0, 0, canvas.width as i32, canvas.height as i32);
            let total = i64::from(all.x1) * i64::from(all.y1);
            let plan = requested
                .and_then(|damage| region::plan(damage, moved, age, all, history))
                .filter(|(r, _)| r.area() * 10 < total * PARTIAL_LIMIT);
            if let Some((region, moved)) = plan {
                let mut painted = Region::EMPTY;
                moved_this_frame = moved.is_some();
                if let Some((rect, by)) = moved {
                    canvas = canvas.with_threads(threads_for(rect.pixels()));
                    canvas.move_rect(rect, by, seam);
                    painted.add(rect);
                }
                for &rect in region.iter() {
                    let rect = rect.intersect(all);
                    if rect.is_empty() {
                        continue;
                    }
                    painted.add(rect);
                    let sub_threads = threads_for(rect.pixels());
                    let mut canvas = canvas.limited(rect).with_threads(sub_threads);
                    let start = region::covering_base(rect, based);
                    if start.is_none() {
                        canvas.rect(rect, background | 0xff00_0000, rect, cover);
                    }
                    for &(area, color) in &based[start.unwrap_or(0)..] {
                        canvas.rect(area, color, rect, None);
                    }
                    let mut frame = Frame {
                        canvas,
                        glyphs: &mut *glyphs,
                        strokes: &mut *strokes,
                        gamma,
                        dark,
                        scale,
                        bounds,
                        limit: bounds,
                        opacity: 1.0,
                        toward: None,
                        background,
                        antialias,
                        opaque: true,
                        based,
                        pending: (sub_threads > 1).then_some(&mut *pending),
                        vector: &mut *vector,
                        hardware_carets: hardware_carets.take(),
                    };
                    paint(&mut frame);
                    frame.flush();
                }
                return Some(painted);
            }

            let full_threads = threads_for(all.pixels());
            moved_this_frame = false;
            canvas = canvas.with_threads(full_threads);
            if based.is_empty() {
                canvas.fill_except(background, cover);
            } else {
                canvas.fill_layered(background, based, row);
            }
            let mut frame = Frame {
                canvas,
                glyphs,
                strokes,
                gamma,
                dark,
                scale,
                bounds,
                limit: bounds,
                opacity: 1.0,
                toward: None,
                background,
                antialias,
                opaque: true,
                based,
                pending: (full_threads > 1).then_some(pending),
                vector,
                hardware_carets,
            };
            paint(&mut frame);
            frame.flush();
            None
        };

        let mut collected_carets: Vec<CaretOverlay> = Vec::new();
        let zoom = self.zoom;
        let caret_visible = self.caret_visible;
        let present = match &mut self.target {
            #[cfg(all(feature = "window", target_os = "macos"))]
            Target::Window(window, presenter) => presenter.frame(
                timed,
                &mut collected_carets,
                zoom,
                caret_visible,
                |canvas, age, carets| {
                    let painted = paint_frame(canvas, age, Some(carets));
                    window.pre_present_notify();
                    painted
                },
            ),
            #[cfg(all(
                feature = "window",
                not(target_os = "macos"),
                not(target_arch = "wasm32")
            ))]
            Target::Window(window, presenter) => presenter.frame(timed, |canvas, age| {
                let painted = paint_frame(canvas, age, None);
                window.pre_present_notify();
                painted
            }),
            Target::Image(images) => {
                let k = (images.last + 1) % images.images.len();
                let drawn = images.drawn[k];
                let age = (drawn != 0).then(|| (images.serial + 1 - drawn) as u32);
                let image = &mut images.images[k];
                let (iw, ih) = (image.width as usize, image.height as usize);
                let _ = paint_frame(Canvas::new(&mut image.pixels, iw, ih, iw), age, None);
                images.serial += 1;
                (images.drawn[k], images.last) = (images.serial, k);
                Some(std::time::Duration::ZERO)
            }
        };
        if present.is_some() {
            self.history.rotate_right(1);
            self.history[0] = requested.map(|damage| Change { damage, moved });
            self.stale = false;
            self.last_frame_moved = moved_this_frame;
            #[cfg(all(feature = "window", target_os = "macos"))]
            {
                self.has_hardware_carets = !collected_carets.is_empty();
            }
            #[cfg(not(all(feature = "window", target_os = "macos")))]
            {
                let _ = &mut collected_carets;
                let _ = (zoom, caret_visible);
                self.has_hardware_carets = false;
            }
        } else {
            // 跳帧后历史与各槽位状态失步，下一帧强制全量重绘以规避局部脏区漏画（cpui#402）。
            self.stale = true;
            self.last_frame_moved = false;
        }
        self.base.clear();
        present
    }

    /// 在透明底上离屏绘制一张 `width`×`height`（逻辑像素）的小图，按当前缩放系数绘制，
    /// 用于生成系统菜单图标。
    ///
    /// 为兼容依赖不透明底色的绘制操作，`paint` 会执行两次（一次黑底、一次白底），再逐像素还原透明度。
    /// 返回的像素已预乘透明度。
    pub fn draw_transparent(
        &mut self,
        width: f32,
        height: f32,
        paint: impl Fn(&mut Frame<'_>),
    ) -> Image {
        let (w, h) = (
            (width * self.scale).round() as usize,
            (height * self.scale).round() as usize,
        );
        let mut glyphs = self.glyphs.borrow_mut();
        let mut pass = |background: u32| {
            let mut px = vec![0; w * h];
            let mut canvas = Canvas::new(&mut px, w, h, w);
            canvas.fill(background);
            paint(&mut Frame {
                canvas,
                glyphs: &mut glyphs,
                strokes: &mut self.strokes,
                gamma: &self.gamma,
                dark: self.dark,
                scale: self.scale,
                bounds: Rect::new(0.0, 0.0, width, height),
                limit: Rect::new(0.0, 0.0, width, height),
                opacity: 1.0,
                toward: None,
                background,
                antialias: self.antialias,
                opaque: false,
                based: &[],
                pending: None,
                vector: &mut self.vector,
                hardware_carets: None,
            });
            px
        };
        let (black, white) = (pass(0xff00_0000), pass(0xffff_ffff));

        Image {
            pixels: black
                .iter()
                .zip(&white)
                .map(|(&b, &w)| draw::canvas::unblend(b, w))
                .collect(),
            width: w as u32,
            height: h as u32,
        }
    }
}

#[cfg(test)]
impl Renderer {
    /// 设置光栅化时是否按像素网格微调字形轮廓；须在绘制任何文字之前调用，已缓存的位图不重画。
    fn set_hinting(&mut self, hinting: bool) {
        self.glyphs.borrow_mut().set_hinting(hinting);
    }
}

/// 创建字体和字形缓存。
fn new_glyphs(fonts: Fonts) -> Rc<RefCell<GlyphCache>> {
    Rc::new(RefCell::new(GlyphCache::new(fonts)))
}

#[cfg(test)]
mod tests;

/// 将主题字族列表转换为按声明顺序排列的字体候选。
pub fn theme_font_specs(
    fonts: &plinth_theme::ThemeFonts,
    names: &[String],
    emphasis: bool,
) -> Vec<FontSpec> {
    let mut specs = Vec::new();
    for name in names {
        let mut assets: Vec<_> = fonts
            .assets
            .iter()
            .filter(|asset| &asset.family == name)
            .collect();
        assets.sort_by_key(|asset| (asset.italic != emphasis, asset.weight.abs_diff(400)));
        specs.extend(
            assets
                .into_iter()
                .map(|asset| FontSpec::Path(asset.path.clone())),
        );
        specs.push(FontSpec::Name(name.clone()));
    }
    specs
}
