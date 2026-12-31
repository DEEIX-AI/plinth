//! 字形缓存：按字体、字号和字符缓存光栅化后的字形，以及模拟的粗体和斜体。

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

use harfrust::Script;
use skrifa::raw::types::GlyphId;
use skrifa::{DrawMemory, Font, HintOptions, RasterTarget, ScalerFont};
use zeno::{Fill, Format, Join, Mask, Origin, Placement, Stroke, Style, Transform, Vector};

use super::*;
use crate::text::antialias::{
    DesktopTextSettings, LcdFilter, Raster, Rendering, SubpixelOrder, subpixel_mask, threshold,
};
use crate::text::face::{Face, SystemFill, glyph};
use crate::text::punctuation::{PunctuationContext, contextual};
use crate::text::shaper::{Settings, Shaper};
use crate::text::system_outline::GlyphPath;
use crate::{TextAntialias, cache::FastMap};
use plinth_emoji as sequence;

/// 单元格内字形水平压窄的最大十六分之几（最多缩至 11/16）。
pub(crate) const MAX_SQUEEZE: u8 = 5;

/// 计算把宽 `width` 物理像素的字形压窄进 `room` 物理像素所需的十六分之几（向上取整，1..=[`MAX_SQUEEZE`]）。
pub(crate) fn squeeze_for(room: i32, width: i32) -> u8 {
    let missing = 1.0 - room as f32 / width as f32;
    ((missing * 16.0).ceil() as u8).clamp(1, MAX_SQUEEZE)
}

/// 字形缓存的键：同一字体槽位、字形、字号、亚像素档位与压缩比例对应同一张位图。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    /// 字体槽位（见 `Fonts`）。
    pub(crate) slot: u16,
    /// 字体内的字形 id。
    pub(crate) glyph: u16,
    /// 物理像素字号乘 4 后取整（四分之一像素精度），避免用浮点数做键。
    ///
    /// 用 `u32`：`u16` 在字号超过 16383 物理像素时饱和，不同字号会共用同一个缓存项。
    pub(crate) size: u32,
    /// 可变字体的量化逻辑光学字号（`opsz`）；不含 `opsz` 轴或等宽网格时为 `0`。
    pub(crate) optical: i16,
    /// 横向亚像素偏移，分四档：0、¼、½、¾。
    pub(crate) subpixel: u8,
    /// 是否把正体斜切成斜体（字体没有可用的斜体时）。
    pub(crate) oblique: bool,
    /// 是否模拟粗体（见 [`Faux`]）。
    pub(crate) bold: bool,
    /// 位图的覆盖率是否按深色背景的映射表换算（见 [`GlyphCache::get`]）。
    pub(crate) dark: bool,
    /// 水平压窄比例，取值为 0..=[`MAX_SQUEEZE`]（以十六分之一为单位）。
    pub(crate) squeeze: u8,
    /// 光栅化方式（灰度、二值单色或 LCD 亚像素及其滤波）。
    pub(crate) raster: Raster,
    /// 轮廓是否按像素网格微调。
    pub(crate) hinted: bool,
}

/// 等宽网格单字符热缓存项：一次查找同时拿到字体槽位、字形 id、前进宽度与斜切/emoji 标记。
#[derive(Debug, Clone, Copy)]
pub(crate) struct CellGlyph {
    pub(crate) slot: u16,
    pub(crate) glyph: u16,
    pub(crate) advance: f32,
    pub(crate) oblique: bool,
    pub(crate) faux_bold: bool,
    pub(crate) emoji: bool,
}

#[inline(always)]
fn advance_key(slot: u16, glyph: u16, size_q: u32) -> u64 {
    (u64::from(slot) << 48) | (u64::from(glyph) << 32) | u64::from(size_q)
}

#[inline(always)]
fn cell_key(kind: FontKind, bold: bool, c: char) -> u64 {
    ((kind as u64) << 33) | (u64::from(bold) << 32) | u64::from(c as u32)
}

/// 字形位图的像素格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GlyphFormat {
    /// 每像素 1 字节灰度/单色覆盖率。
    Coverage,
    /// 每像素 3 字节（R、G、B）LCD 子像素覆盖率。
    Subpixel,
    /// 直通 RGBA8 彩色像素（如 emoji）。
    Color,
}

/// 一个已光栅化的字形位图。
pub(crate) struct Glyph {
    /// 位图宽度（物理像素）。
    pub(crate) width: u16,
    /// 位图高度（物理像素）。
    pub(crate) height: u16,
    /// 位图左边缘相对笔位置的横向偏移（物理像素，向右为正）。
    pub(crate) left: i16,
    /// 位图上边缘相对基线的高度（物理像素，向上为正）。
    pub(crate) top: i16,
    /// 位图像素格式。
    pub(crate) format: GlyphFormat,
    /// 单色每像素 1 字节，亚像素每像素 3 字节，彩色为 RGBA8。使用 `Arc` 供延迟字形队列零拷贝共享。
    pub(crate) data: Arc<[u8]>,
}

/// 是否按像素网格微调字形轮廓（见 [`GlyphCache::hinting`]）的平台默认值。
///
/// macOS 的系统文字渲染不做微调，此处保持一致；其余平台的系统文字渲染均做微调。实测 1 至 2 倍
/// 缩放下微调后接近全覆盖的像素占比均高于未微调，1 倍时差别最大，因此不按缩放系数区分。
const HINTING: bool = cfg!(not(target_os = "macos"));

use super::preview_cache::PreviewFontCache;

/// 字体、字形缓存和前进宽度缓存。
pub(crate) struct GlyphCache {
    pub(crate) fonts: Fonts,
    /// 光栅化时是否按像素网格微调字形轮廓。
    ///
    /// 微调只移动竖直方向的坐标：横画、x 字高和大写字高对齐到像素行，笔画不再跨两行像素。
    /// 横向坐标和前进宽度不变，排版与横向亚像素定位不受影响。位图随该值不同，整个缓存只用
    /// 一个值，因此不计入 [`GlyphKey`]。
    pub(crate) hinting: bool,
    /// 轮廓光栅器缓存，复用带 hinting 程序的 [`ScalerFont`] 以免逐字重复初始化。
    pub(crate) scalers: Scalers,
    /// 光栅化后的字形，每一代的上限为 [`GLYPH_CACHE_BYTES`] 字节（以 [`GlyphKey`] 为键）。
    glyphs: Generations<GlyphKey, Glyph>,
    /// 字体目录和预览行使用的按代淘汰字体缓存。
    pub(crate) preview: PreviewFontCache,
    /// 打包后的 `（槽位，字形，字号×4）` → 前进宽度，逻辑像素。
    advances: FastMap<u64, f32>,
    /// 等宽网格单字符热缓存对应的字号（`size * 4` 取整）。
    cell_size: u32,
    /// 等宽正体与斜体（各含常规/粗体）的 ASCII 网格快速表：避免每字符查哈希表。
    cell_ascii: [[Option<CellGlyph>; 128]; 4],
    /// 等宽网格非 ASCII 字符的一次性解析缓存：合并字体解析、前进宽度与斜切判定。
    cell_resolved: FastMap<u64, CellGlyph>,
    /// `harfrust` 字形整形上下文，复用内部缓冲与 `ShapePlan`。
    pub(super) shaper: Shaper,
    /// emoji 序列 → 整形结果，分新旧两代；序列无法由 emoji 字体合成时为 `None`。
    ///
    /// 新一代达到 [`SEQUENCE_ENTRIES`] 项时换代并释放旧一代；
    /// 旧一代中被查到的项移入新一代，无需重新整形。
    sequences: [FastMap<Box<str>, Option<Rc<Shaped>>>; 2],
    /// 复杂脚本 / 双向文本 `visual_clusters` 的两代缓存，按样式和文本切片缓存切片结果。
    pub(super) visual_clusters_cache: VisualClusterCache,
    /// 比例字体 Run 级整形结果的两代缓存（1 em 归一化，跨字号复用）。
    pub(super) run_shape_cache: RunShapeCache,
    /// 等宽代码连写（`calt`/`liga`/`clig`）两代缓存，命中时零分配。
    mono_ligatures: MonoLigatureCache,
    /// 字形水平墨迹边界缓存：`(槽位, 字形 id)` → 1 em 单位 `(ink_left, ink_right)`。
    ink_x_em: FastMap<(u16, u16), Option<(f32, f32)>>,
    /// 字形纵向墨迹边界缓存：`(槽位, 字形 id)` → 1 em 单位 `(top_em, bottom_em)`。
    ink_y_em: FastMap<(u16, u16), Option<(f32, f32)>>,
    /// 桌面文字渲染偏好（参见 [`Self::set_desktop_settings`]）。
    desktop: DesktopTextSettings,
    /// `(slot, 物理字号 × 4)` → 系统文字渲染设置（含 fontconfig 规则结果）。
    renderings: FastMap<(u16, u32), Rendering>,
    last_rendering: Option<((u16, u32), Rendering)>,
    /// 单调递增版本号：每次创建、更换字体或变更桌面文字渲染偏好时递增。
    revision: u64,
}

/// 缓存的系统字体渲染设置条目上限；满时整体清空。
const RENDERING_ENTRIES: usize = 1024;

/// 整形结果缓存一代的最大项数（项）：文档中不同的 emoji 序列通常只有几十种，远少于该值。
const SEQUENCE_ENTRIES: usize = 1024;

/// 复杂脚本 / 双向文本视觉簇缓存一代的最大项数（项）。
pub(crate) const VISUAL_CLUSTER_ENTRIES: usize = 1024;

/// 进入 `visual_clusters` 缓存的文本最大字节长度：过长的文本跳过缓存，避免长段文本常驻堆内存。
pub(crate) const VISUAL_CLUSTER_MAX_TEXT: usize = 2048;

/// Run 级整形缓存一代的最大项数（项）。
const RUN_SHAPE_ENTRIES: usize = 4096;

/// 进入 Run 级整形缓存的单个片段最大字节长度。
const RUN_SHAPE_MAX_TEXT: usize = 128;

/// 字形水平墨迹边界缓存条目上限；满时整体清空。
const INK_X_CACHE_ENTRIES: usize = 2048;

/// `ShapedRunGlyph::scale_q` 对应 `1.0` 倍缩放的定点数编码。
pub(crate) const SCALE_ONE: u8 = 128;

#[inline]
fn encode_scale(scale: f32) -> u8 {
    (scale * 128.0).round().clamp(64.0, 255.0) as u8
}

/// 预整形字形标记位：模拟粗体。
pub(crate) const SHAPED_FAUX_BOLD: u8 = 1 << 0;
/// 预整形字形标记位：横向按整像素定位（中日韩/全角/emoji）。
pub(crate) const SHAPED_SNAP_WHOLE: u8 = 1 << 1;
/// 预整形字形标记位：需要斜切模拟斜体。
pub(crate) const SHAPED_OBLIQUE: u8 = 1 << 2;
/// 预整形字形标记位：空白或控制字符，无需光栅化绘制。
pub(crate) const SHAPED_SKIP_DRAW: u8 = 1 << 3;

/// 排版阶段生成的单个预整形字形（位置相对所在文字段原点，绘制期零整形、零查表）。
#[derive(Debug, Clone, Copy)]
pub struct ShapedRunGlyph {
    /// 相对文字段原点的横向偏移（逻辑像素）。
    pub x: f32,
    /// 相对文字段基线的纵向偏移（逻辑像素，向上为正）。
    pub y: f32,
    /// 该字形对应的段内起始字符下标（用于聚焦弱化与排版微调同步平移）。
    pub char_index: u32,
    /// 字体内的字形 id。
    pub(crate) glyph: u16,
    /// 量化后的逻辑光学字号（`opsz`）。
    pub(crate) optical: i16,
    /// 字体槽位。
    pub(crate) slot: u16,
    /// 渲染标记位（见 `SHAPED_*`）。
    pub(crate) flags: u8,
    /// 混排回退字号缩放系数（`128 == 1.0`，见 `SCALE_ONE`）。
    pub(crate) scale_q: u8,
}

impl ShapedRunGlyph {
    /// 返回是否跳过光栅化绘制（空白/控制字符）。
    #[inline]
    pub fn is_skipped(&self) -> bool {
        self.flags & SHAPED_SKIP_DRAW != 0
    }

    /// 返回横向平移 `dx` 并重设段内字符下标 `char_index` 后的副本。
    #[inline]
    pub fn shifted(self, dx: f32, char_index: u32) -> Self {
        Self {
            x: self.x + dx,
            char_index,
            ..self
        }
    }
}

/// 一整段排好版的预整形字形及其对应的字体缓存版本号。
#[derive(Debug, Clone)]
pub struct ShapedSpan {
    /// 生成此结果时的 [`crate::Frame::font_revision`]。
    pub revision: u64,
    /// 段内按绘制顺序排列的预整形字形。
    pub glyphs: Box<[ShapedRunGlyph]>,
}

/// 单次比例文本 Run 整形的输出：逐字前进宽度、预整形字形以及不可拆分的连写内部字符下标。
#[derive(Debug, Clone, Default)]
pub struct ShapedText {
    /// 逐字符前进宽度（逻辑像素），长度等于输入切片的 `chars().count()`。
    pub advances: Vec<f32>,
    /// 预整形字形列表（`x` 从 `0.0` 起算，`char_index` 相对输入切片起始字符）。
    pub glyphs: Vec<ShapedRunGlyph>,
    /// 多字符整形簇（如 `fi` 连写）内部的续接字符下标（相对输入切片起始字符），折行时不得拆开。
    pub ligature_continuations: Vec<u32>,
}

#[derive(Clone, Copy)]
struct CachedCluster {
    byte_start: u16,
    byte_end: u16,
    glyph_start: u16,
    glyph_end: u16,
}

/// 顺序的单字符簇已知前后边界。连字、组合字符或乱序簇仍按字节查找。
fn cluster_chars(bytes: &[usize], next: usize, start: usize, end: usize) -> (usize, usize) {
    if bytes.get(next) == Some(&start) && bytes.get(next + 1) == Some(&end) {
        (next, next + 1)
    } else {
        (
            bytes.partition_point(|&b| b < start),
            bytes.partition_point(|&b| b < end),
        )
    }
}

struct CachedRun {
    clusters: Box<[CachedCluster]>,
    glyphs: Box<[(u16, f32, f32, f32)]>,
}

type RunShapeGen = FastMap<Settings, FastMap<Box<str>, Rc<CachedRun>>>;

/// 两代式比例 Run 整形缓存：外键为 `Settings`，内键为 `Box<str>`，命中时零分配。
#[derive(Default)]
pub(super) struct RunShapeCache {
    gens: [RunShapeGen; 2],
    gen0_len: usize,
}

impl RunShapeCache {
    fn get(&mut self, settings: Settings, text: &str) -> Option<Rc<CachedRun>> {
        if let Some(found) = self.gens[0]
            .get(&settings)
            .and_then(|bucket| bucket.get(text))
        {
            return Some(Rc::clone(found));
        }
        let kept = self.gens[1]
            .get_mut(&settings)
            .and_then(|bucket| bucket.remove(text))?;
        self.insert(settings, text, Rc::clone(&kept));
        Some(kept)
    }

    fn insert(&mut self, settings: Settings, text: &str, run: Rc<CachedRun>) {
        if self.gen0_len >= RUN_SHAPE_ENTRIES {
            self.gens.swap(0, 1);
            self.gens[0].clear();
            self.gen0_len = 0;
        }
        let existed = self.gens[0]
            .entry(settings)
            .or_default()
            .insert(text.into(), run)
            .is_some();
        if !existed {
            self.gen0_len += 1;
        }
    }

    fn clear(&mut self) {
        self.gens[0].clear();
        self.gens[1].clear();
        self.gen0_len = 0;
    }
}

/// 等宽代码连写缓存一代的最大项数（项）。
const MONO_LIGATURE_ENTRIES: usize = 1024;

/// 缓存的单段等宽代码连写整形结果（1 em 归一化）。
pub(crate) struct CachedMonoRun {
    pub(crate) glyphs: Box<[crate::text::shaper::ShapedGlyph]>,
    pub(crate) total_advance_em: f32,
}

type MonoLigatureKey = (u16, bool, bool);
type MonoLigatureGen = FastMap<MonoLigatureKey, FastMap<Box<str>, Option<Rc<CachedMonoRun>>>>;

/// 两代式等宽代码连写缓存：外键为 `(slot, faux_bold, oblique)`，内键为 `Box<str>`，命中时零分配。
#[derive(Default)]
struct MonoLigatureCache {
    gens: [MonoLigatureGen; 2],
    gen0_len: usize,
}

impl MonoLigatureCache {
    fn get(&mut self, key: MonoLigatureKey, text: &str) -> Option<Option<Rc<CachedMonoRun>>> {
        if let Some(found) = self.gens[0].get(&key).and_then(|bucket| bucket.get(text)) {
            return Some(found.clone());
        }
        let kept = self.gens[1]
            .get_mut(&key)
            .and_then(|bucket| bucket.remove(text))?;
        self.insert(key, text, kept.clone());
        Some(kept)
    }

    fn insert(&mut self, key: MonoLigatureKey, text: &str, run: Option<Rc<CachedMonoRun>>) {
        if self.gen0_len >= MONO_LIGATURE_ENTRIES {
            self.gens.swap(0, 1);
            self.gens[0].clear();
            self.gen0_len = 0;
        }
        let existed = self.gens[0]
            .entry(key)
            .or_default()
            .insert(text.into(), run)
            .is_some();
        if !existed {
            self.gen0_len += 1;
        }
    }

    fn clear(&mut self) {
        self.gens[0].clear();
        self.gens[1].clear();
        self.gen0_len = 0;
    }
}

/// `visual_clusters` 缓存外层键：将字体种类、模拟样式与规范化后的字号（`-0.0` 归并到 `0.0`）打包。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct VisualClusterStyle {
    kind: FontKind,
    faux: Faux,
    size_bits: u32,
}

impl VisualClusterStyle {
    pub(super) fn new(kind: FontKind, faux: Faux, size: f32) -> Option<Self> {
        if !size.is_finite() {
            return None;
        }
        let normalized = if size == 0.0 { 0.0 } else { size };
        Some(Self {
            kind,
            faux,
            size_bits: normalized.to_bits(),
        })
    }
}

type VisualClusterGen =
    FastMap<VisualClusterStyle, FastMap<Box<str>, Rc<[super::complex::Cluster]>>>;

/// 两代式 `visual_clusters` 缓存：先按样式索引再按 `Box<str>` 索引，查询仅需 `&str`（零分配）。
#[derive(Default)]
pub(super) struct VisualClusterCache {
    gens: [VisualClusterGen; 2],
    gen0_len: usize,
}

impl VisualClusterCache {
    pub(super) fn get(
        &mut self,
        style: VisualClusterStyle,
        text: &str,
    ) -> Option<Rc<[super::complex::Cluster]>> {
        if let Some(found) = self.gens[0].get(&style).and_then(|bucket| bucket.get(text)) {
            return Some(Rc::clone(found));
        }
        let kept = self.gens[1]
            .get_mut(&style)
            .and_then(|bucket| bucket.remove(text))?;
        self.insert(style, text, Rc::clone(&kept));
        Some(kept)
    }

    pub(super) fn insert(
        &mut self,
        style: VisualClusterStyle,
        text: &str,
        clusters: Rc<[super::complex::Cluster]>,
    ) {
        if self.gen0_len >= VISUAL_CLUSTER_ENTRIES {
            self.gens.swap(0, 1);
            self.gens[0].clear();
            self.gen0_len = 0;
        }
        let existed = self.gens[0]
            .entry(style)
            .or_default()
            .insert(text.into(), clusters)
            .is_some();
        if !existed {
            self.gen0_len += 1;
        }
    }

    pub(super) fn clear(&mut self) {
        self.gens[0].clear();
        self.gens[1].clear();
        self.gen0_len = 0;
    }
}

/// 一个 emoji 序列由 emoji 字体合成的结果，长度以字号为单位（乘以字号得到逻辑像素）。
#[derive(Debug)]
pub(crate) struct Shaped {
    /// emoji 字体的槽位。
    pub(crate) slot: u16,
    /// 各字形：（字形 id，相对笔位置的横向偏移，纵向偏移，前进宽度）。
    pub(crate) glyphs: Vec<(u16, f32, f32, f32)>,
}

impl Shaped {
    /// 整个序列的前进宽度，以字号为单位：各字形右边缘中最靠右的位置。
    ///
    /// 部分字体把一个图形拆成重叠的几层，后一层的偏移回到前一层的位置，
    /// 各层前进宽度之和大于图形的实际宽度。
    pub(crate) fn advance(&self) -> f32 {
        let mut pen = 0.0;
        let mut right = 0.0f32;
        for &(_, dx, _, advance) in &self.glyphs {
            right = right.max(pen + dx + advance);
            pen += advance;
        }
        right
    }
}

/// 字符解析出的字体槽位、字形 id、前进宽度与是否需要模拟加粗，见 [`GlyphCache::lookup`]。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Resolved {
    /// 字体槽位（见 `Fonts`）。
    pub(crate) slot: u16,
    /// 字体内的字形 id。
    pub(crate) glyph: u16,
    /// 前进宽度（逻辑像素）。
    pub(crate) advance: f32,
    /// 未命中真粗体槽位时为真，由光栅化阶段执行描边模拟加粗。
    pub(crate) faux_bold: bool,
}

impl GlyphCache {
    /// 创建空的字形缓存，字体取自 `fonts`。
    pub(crate) fn new(fonts: Fonts) -> Self {
        Self {
            fonts,
            hinting: HINTING,
            scalers: Scalers::default(),
            glyphs: Generations::per_frame(GLYPH_CACHE_BYTES),
            preview: PreviewFontCache::new(),
            advances: FastMap::default(),
            cell_size: 0,
            cell_ascii: [[None; 128]; 4],
            cell_resolved: FastMap::default(),
            shaper: Shaper::default(),
            sequences: Default::default(),
            visual_clusters_cache: VisualClusterCache::default(),
            run_shape_cache: RunShapeCache::default(),
            mono_ligatures: MonoLigatureCache::default(),
            ink_x_em: FastMap::default(),
            ink_y_em: FastMap::default(),
            desktop: DesktopTextSettings::default(),
            renderings: FastMap::default(),
            last_rendering: None,
            revision: next_revision(),
        }
    }

    /// 返回当前字形与字体缓存的版本号。
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// 更新桌面文字渲染偏好；如有变化则清空相关缓存并返回 `true`。
    pub(crate) fn set_desktop_settings(&mut self, settings: DesktopTextSettings) -> bool {
        if self.desktop == settings {
            return false;
        }
        self.desktop = settings;
        self.renderings.clear();
        self.last_rendering = None;
        self.clear();
        self.revision = next_revision();
        true
    }

    /// 计算字体槽位 `slot` 在物理字号 `size_px`、目标抗锯齿 `antialias` 与画布不透明性 `opaque`
    /// 下的实际光栅化格式与 hinting 开关。
    pub(crate) fn raster_for(
        &mut self,
        slot: u16,
        size_px: f32,
        antialias: TextAntialias,
        opaque: bool,
    ) -> (Raster, bool) {
        match antialias {
            TextAntialias::System => {
                let system = self.system_rendering(slot, size_px);
                (antialias.raster(system, opaque), system.hinting)
            }
            _ => (
                antialias.raster(Rendering::platform_default(self.hinting), opaque),
                self.hinting,
            ),
        }
    }

    fn system_rendering(&mut self, slot: u16, size_px: f32) -> Rendering {
        let quarters = (size_px * 4.0).round().max(1.0) as u32;
        let key = (slot, quarters);
        if let Some((last, rendering)) = self.last_rendering
            && last == key
        {
            return rendering;
        }
        if self.renderings.len() >= RENDERING_ENTRIES {
            self.renderings.clear();
        }
        let (fonts, desktop, default_hinting) = (&self.fonts, self.desktop, self.hinting);
        let rendering = *self.renderings.entry(key).or_insert_with(|| {
            fonts
                .face(slot)
                .and_then(|face| {
                    super::fontconfig::rendering(
                        face.font(),
                        quarters as f32 / 4.0,
                        desktop,
                        default_hinting,
                    )
                })
                .unwrap_or_else(|| Rendering::desktop(desktop, default_hinting))
        });
        self.last_rendering = Some((key, rendering));
        rendering
    }

    /// 更换字体并清空所有字形与前进宽度缓存。
    pub(crate) fn set_fonts(&mut self, fonts: Fonts) {
        self.fonts = fonts;
        self.scalers = Scalers::default();
        self.shaper = Shaper::default();
        self.clear();
        self.preview.clear_all();
        self.advances.clear();
        self.cell_size = 0;
        self.cell_ascii = [[None; 128]; 4];
        self.cell_resolved.clear();
        self.sequences = Default::default();
        self.visual_clusters_cache.clear();
        self.run_shape_cache.clear();
        self.mono_ligatures.clear();
        self.ink_x_em.clear();
        self.ink_y_em.clear();
        self.renderings.clear();
        self.last_rendering = None;
        self.revision = next_revision();
    }

    /// 释放字体目录与预览行持有的临时字体文件、字面和位图缓存。
    pub(crate) fn clear_preview(&mut self) {
        self.preview.clear_all();
    }

    pub(crate) fn set_async_preview_fonts(&mut self, enabled: bool) {
        self.preview.set_async_mode(enabled);
    }

    pub(crate) fn take_pending_preview_fonts(&mut self) -> (u64, Vec<String>) {
        self.preview.take_pending()
    }

    pub(crate) fn install_preview_faces(
        &mut self,
        generation: u64,
        faces: Vec<super::preview_cache::PreparedPreviewFace>,
    ) -> bool {
        self.preview.install_faces(generation, faces)
    }

    /// 返回槽位 `slot` 在比例字体 `kind` 下的保守视觉大小对齐系数。
    #[inline]
    pub(crate) fn slot_scale(&mut self, kind: FontKind, slot: u16) -> f32 {
        self.fonts.slot_scale(kind, slot)
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 下的 1 em 水平墨迹边界 `(ink_left_em, ink_right_em)`。
    pub(crate) fn glyph_ink_x_em(
        &mut self,
        kind: FontKind,
        faux: Faux,
        c: char,
    ) -> Option<(f32, f32)> {
        let (slot, glyph, _) = self.fonts.resolve_styled(kind, faux, c);
        if glyph == 0 {
            return None;
        }
        let key = (slot, glyph);
        if let Some(&cached) = self.ink_x_em.get(&key) {
            return cached;
        }
        let bounds = self
            .fonts
            .face(slot)
            .and_then(|face| face.horizontal_ink_em(glyph));
        if self.ink_x_em.len() >= INK_X_CACHE_ENTRIES {
            self.ink_x_em.clear();
        }
        self.ink_x_em.insert(key, bounds);
        bounds
    }

    fn glyph_ink_y_em_for(&mut self, slot: u16, glyph: u16) -> Option<(f32, f32)> {
        let key = (slot, glyph);
        if let Some(&cached) = self.ink_y_em.get(&key) {
            return cached;
        }
        let bounds = self
            .fonts
            .face(slot)
            .and_then(|face| face.vertical_ink_em(glyph));
        if self.ink_y_em.len() >= INK_X_CACHE_ENTRIES {
            self.ink_y_em.clear();
        }
        self.ink_y_em.insert(key, bounds);
        bounds
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 下的 1 em 纵向墨迹边界 `(top_em, bottom_em)`
    /// （相对基线：`top_em` 向上为正，`bottom_em` 向下为正）。
    pub(crate) fn glyph_ink_y_em(
        &mut self,
        kind: FontKind,
        faux: Faux,
        c: char,
    ) -> Option<(f32, f32)> {
        let (slot, glyph, _) = self.fonts.resolve_styled(kind, faux, c);
        if glyph == 0 {
            return None;
        }
        self.glyph_ink_y_em_for(slot, glyph)
    }

    /// 返回字符 `c` 在字体 `kind`、`faux` 及逻辑字号 `size` 下的纵向墨迹边界 `(top, bottom)`
    /// （逻辑像素，相对基线：`top` 向上为正，`bottom` 向下为正）。
    pub(crate) fn glyph_ink_y(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        c: char,
    ) -> Option<(f32, f32)> {
        let (slot, glyph, faux_bold) = self.fonts.resolve_styled(kind, faux, c);
        if glyph == 0 {
            return None;
        }
        let (top_em, bottom_em) = self.glyph_ink_y_em_for(slot, glyph)?;
        let eff_size = size * self.fonts.slot_scale(kind, slot);
        let face_embolden = self.fonts.face(slot).map_or(0.0, |f| f.embolden);
        let bold = if faux_bold { crate::BOLD_RATIO } else { 0.0 };
        let pad_em = 0.5 * (face_embolden + bold);
        Some((
            (top_em + pad_em) * eff_size,
            (bottom_em + pad_em) * eff_size,
        ))
    }

    /// 返回槽位 `slot` 在逻辑字号 `size` 下量化后的光学字号（`opsz`）。
    #[inline]
    pub(crate) fn optical_for(&self, slot: u16, size: f32) -> i16 {
        self.fonts
            .face(slot)
            .map_or(0, |face| face.optical_quantized(size))
    }

    /// 槽位 `slot` 是否为 emoji 字体。
    pub(crate) fn is_emoji_slot(&self, slot: u16) -> bool {
        self.fonts.is_emoji_slot(slot)
    }

    /// 设置光栅化时是否按像素网格微调字形轮廓，并清空已缓存的位图。
    #[cfg(test)]
    pub(crate) fn set_hinting(&mut self, hinting: bool) {
        self.hinting = hinting;
        self.renderings.clear();
        self.last_rendering = None;
        self.clear();
    }

    /// 系统中是否有可用的彩色 emoji 字体。
    #[cfg(test)]
    pub(crate) fn has_emoji_font(&mut self) -> bool {
        self.fonts.emoji_face().is_some()
    }

    /// 返回 emoji 序列 `unit` 由 emoji 字体合成的结果，带缓存。
    ///
    /// 序列按文字显示（见 [`sequence::presents_as_emoji`]）、系统中没有 emoji 字体或该字体没有
    /// 序列的第一个字符时返回 `None`，调用方逐字符绘制。字体没有该序列的合成字形时结果是几个
    /// 字形，依次排开。
    pub(crate) fn shaped(&mut self, unit: &str) -> Option<Rc<Shaped>> {
        if let Some(found) = self.sequences[0].get(unit) {
            return found.clone();
        }
        if self.sequences[0].len() >= SEQUENCE_ENTRIES {
            self.sequences.swap(0, 1);
            self.sequences[0].clear();
        }
        let shaped = match self.sequences[1].remove(unit) {
            Some(kept) => kept,
            None => sequence::presents_as_emoji(unit)
                .then(|| self.shape(unit))
                .flatten()
                .map(Rc::new),
        };
        self.sequences[0].insert(unit.into(), shaped.clone());
        shaped
    }

    /// 用 emoji 字体为 `unit` 整形；见 [`Self::shaped`]。
    fn shape(&mut self, unit: &str) -> Option<Shaped> {
        let (slot, face) = self.fonts.emoji_face()?;
        if face.glyph(unit.chars().next()?) == 0 {
            return None;
        }
        let font = face.font().clone();
        let settings = Settings {
            slot,
            optical: 0,
            script: Script::COMMON,
            lang: crate::text::shaper::ShapeLang::Default,
            rtl: false,
            ligatures: true,
            kerning: true,
            cjk_spacing: false,
            tabular_nums: false,
        };
        let scale = 1.0 / face.units_per_em();
        let shaper = &mut self.shaper;
        let mut shape = |text: &str| {
            let mut glyphs = Vec::new();
            shaper.shape(&font, settings, text, scale, |_, shaped| {
                glyphs.extend_from_slice(shaped);
            });
            // 变体选择符、连接符在部分字体中留下没有宽度的空字形，不绘制。
            glyphs.retain(|&(id, .., advance)| id != 0 || advance > 0.0);
            glyphs
        };
        // 键帽的合成规则依字体而定：有的不含夹在数字和键帽之间的变体选择符，有的要求含有。
        // 先去掉选择符整形，未合成一个字形时按原序列再整形一次，取字形较少的结果。
        let mut glyphs = if unit.contains(sequence::KEYCAP) && unit.contains(sequence::VS16) {
            let bare = shape(&unit.replace(sequence::VS16, ""));
            let full = if bare.len() > 1 {
                shape(unit)
            } else {
                Vec::new()
            };
            if full.is_empty() || bare.len() <= full.len() {
                bare
            } else {
                full
            }
        } else {
            shape(unit)
        };
        glyphs.shrink_to_fit();
        (!glyphs.is_empty()).then_some(Shaped { slot, glyphs })
    }

    /// 用 `harfrust`（带两代 1-em Run 缓存）按完整 `full_text` 的标点上下文整形比例文本切片
    /// `full_text[range]`，同时输出逐字符宽度与可直接绘制的预整形字形。
    pub(crate) fn shape_proportional_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        full_text: &str,
        range: Range<usize>,
        ligatures: bool,
    ) -> ShapedText {
        self.shape_run::<true>(kind, faux, size, full_text, range, ligatures)
    }

    // 离屏文字和绘制共用字体回退、整形缓存和宽度计算，仅省去输出字形的步骤。
    pub(crate) fn shape_run<const KEEP_GLYPHS: bool>(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        full_text: &str,
        range: Range<usize>,
        ligatures: bool,
    ) -> ShapedText {
        let emit = |out: &mut ShapedText, glyph| {
            if KEEP_GLYPHS {
                out.glyphs.push(glyph);
            }
        };
        let start = range.start;
        let slice = &full_text[range];
        if slice.is_empty() {
            return ShapedText::default();
        }
        let char_count = slice.chars().count();
        let mut out = ShapedText {
            advances: Vec::with_capacity(char_count),
            glyphs: Vec::with_capacity(if KEEP_GLYPHS { char_count } else { 0 }),
            ligature_continuations: Vec::new(),
        };
        let mut context = PunctuationContext::new(full_text);
        let mut pen = 0.0f32;
        let mut char_cursor = 0u32;

        let mut run_slot: u16 = 0;
        let mut run_faux_bold = false;
        let mut run_has_cjk = false;
        let mut run_has_non_space = false;
        let mut run_script = Script::COMMON;
        let mut run_bytes = 0..0;
        let mut run_char_start = 0u32;
        let mut run_active = false;
        let mut run_char_bytes: Vec<usize> = Vec::with_capacity(32);

        let monospaced = matches!(
            kind,
            FontKind::Mono | FontKind::MonoItalic | FontKind::Terminal | FontKind::TerminalItalic
        );

        let flush_run = |cache: &mut GlyphCache,
                         out: &mut ShapedText,
                         pen: &mut f32,
                         (slot, faux_bold, has_cjk, script): (u16, bool, bool, Script),
                         chunk_range: Range<usize>,
                         first_char_idx: u32,
                         char_bytes: &[usize]| {
            if chunk_range.is_empty() {
                return;
            }
            let chunk = &slice[chunk_range];
            let slot_scale = cache.fonts.slot_scale(kind, slot);
            let eff_size = size * slot_scale;
            let scale_q = encode_scale(slot_scale);
            let Some(face) = cache.fonts.face(slot) else {
                for _ in chunk.chars() {
                    out.advances.push(0.0);
                }
                return;
            };
            let optical = face.optical_quantized(eff_size);
            let upem = face.units_per_em();
            let lang = if has_cjk {
                super::font::cjk_shape_lang()
            } else {
                crate::text::shaper::ShapeLang::Default
            };
            let effective_script = if has_cjk && script == Script::COMMON {
                Script::HAN
            } else if script == Script::COMMON {
                Script::LATIN
            } else {
                script
            };
            let settings = Settings {
                slot,
                optical,
                script: effective_script,
                lang,
                rtl: false,
                ligatures,
                kerning: true,
                cjk_spacing: has_cjk,
                tabular_nums: false,
            };
            let cached = if chunk.len() <= RUN_SHAPE_MAX_TEXT {
                cache.run_shape_cache.get(settings, chunk)
            } else {
                None
            };
            let shaped_run = match cached {
                Some(hit) => hit,
                None => {
                    let optical_font;
                    let font = if optical != 0 {
                        optical_font = face.font_at_optical(optical);
                        &optical_font
                    } else {
                        face.font()
                    };
                    let inv_upem = 1.0 / upem;
                    // 多数文字每个字符对应一个簇、一个字形。按这一常见情况预留，
                    // 组合和分解仍按整形器实际返回的数量写入。
                    let count = char_bytes.len().saturating_sub(1);
                    let mut clusters = Vec::with_capacity(count);
                    let mut glyphs = Vec::with_capacity(count);
                    cache
                        .shaper
                        .shape(font, settings, chunk, inv_upem, |source, gs| {
                            let gs_start = glyphs.len();
                            glyphs.extend_from_slice(gs);
                            let gs_end = glyphs.len();
                            if source.start <= u32::from(u16::MAX)
                                && source.end <= u32::from(u16::MAX)
                                && gs_start <= usize::from(u16::MAX)
                                && gs_end <= usize::from(u16::MAX)
                            {
                                clusters.push(CachedCluster {
                                    byte_start: source.start as u16,
                                    byte_end: source.end as u16,
                                    glyph_start: gs_start as u16,
                                    glyph_end: gs_end as u16,
                                });
                            }
                        });
                    let built = Rc::new(CachedRun {
                        clusters: clusters.into_boxed_slice(),
                        glyphs: glyphs.into_boxed_slice(),
                    });
                    if chunk.len() <= RUN_SHAPE_MAX_TEXT {
                        cache
                            .run_shape_cache
                            .insert(settings, chunk, Rc::clone(&built));
                    }
                    built
                }
            };
            let oblique = cache.fonts.needs_oblique(kind, slot, faux.italic);
            let is_emoji = cache.fonts.is_emoji_slot(slot);
            let base_flags = (if faux_bold { SHAPED_FAUX_BOLD } else { 0 })
                | (if oblique { SHAPED_OBLIQUE } else { 0 });

            let mut cluster_chars_emitted = 0usize;
            for cluster in shaped_run.clusters.iter() {
                let b0 = cluster.byte_start as usize;
                let b1 = cluster.byte_end as usize;
                let (from, to) = cluster_chars(char_bytes, cluster_chars_emitted, b0, b1);
                if from > cluster_chars_emitted {
                    out.advances
                        .extend(std::iter::repeat_n(0.0, from - cluster_chars_emitted));
                    cluster_chars_emitted = from;
                }
                let span_chars = to.saturating_sub(from).max(1);
                let cluster_char_idx = first_char_idx + from as u32;
                let first_c = chunk
                    .get(b0..)
                    .and_then(|s| s.chars().next())
                    .unwrap_or(' ');
                let skip = first_c.is_whitespace() || first_c.is_control();
                let snap_whole = is_emoji || crate::draw::frame::is_full_width(first_c);
                let flags = base_flags
                    | (if snap_whole { SHAPED_SNAP_WHOLE } else { 0 })
                    | (if skip { SHAPED_SKIP_DRAW } else { 0 });
                let bold_bump = if faux_bold && !first_c.is_whitespace() {
                    eff_size * BOLD_RATIO
                } else {
                    0.0
                };
                let g_slice =
                    &shaped_run.glyphs[cluster.glyph_start as usize..cluster.glyph_end as usize];
                let mut cluster_w = 0.0f32;
                for (gi, &(gid, dx_em, dy_em, adv_em)) in g_slice.iter().enumerate() {
                    let bump = if gi == 0 { bold_bump } else { 0.0 };
                    let adv = adv_em * eff_size + bump;
                    emit(
                        out,
                        ShapedRunGlyph {
                            x: *pen + cluster_w + dx_em * eff_size,
                            y: dy_em * eff_size,
                            char_index: cluster_char_idx,
                            glyph: gid,
                            optical,
                            slot,
                            flags,
                            scale_q,
                        },
                    );
                    cluster_w += adv;
                }
                let per_char = cluster_w / span_chars as f32;
                for _ in 0..span_chars {
                    out.advances.push(per_char);
                }
                if span_chars > 1 {
                    for k in 1..span_chars {
                        out.ligature_continuations.push(cluster_char_idx + k as u32);
                    }
                }
                cluster_chars_emitted += span_chars;
                *pen += cluster_w;
            }
            let expected_chars = char_bytes.len().saturating_sub(1);
            if cluster_chars_emitted < expected_chars {
                out.advances.extend(std::iter::repeat_n(
                    0.0,
                    expected_chars - cluster_chars_emitted,
                ));
            }
        };

        let mut prev_cjk_ideograph = false;
        for (rel, unit) in indexed_units(slice) {
            match unit {
                sequence::Unit::Char(c) => {
                    let mut ctx_cjk = false;
                    let (slot, _glyph, faux_bold) = if contextual(c) && !monospaced {
                        if let Some((s, g, fb)) =
                            context.glyph(&mut self.fonts, kind, faux, start + rel, c)
                        {
                            ctx_cjk = true;
                            (s, g, fb)
                        } else {
                            self.resolve_slot_faux(kind, faux, c)
                        }
                    } else {
                        self.resolve_slot_faux(kind, faux, c)
                    };
                    let c_script = super::unicode::script(c);
                    let c_is_ideograph = matches!(
                        c_script,
                        Script::HAN | Script::HIRAGANA | Script::KATAKANA | Script::HANGUL
                    ) && !contextual(c);
                    let c_is_cjk = c_is_ideograph || ctx_cjk || super::punctuation::is_cjk(c);
                    let c_end = rel + c.len_utf8();

                    // 长文本在安全边界切块以最大化 Run 缓存命中率，同时保证相邻标点/字母不被拆开。
                    let chunk_len = run_bytes.end - run_bytes.start;
                    let safe_break = run_active
                        && ((run_has_non_space
                            && c != ' '
                            && slice[..run_bytes.end].ends_with(' ')
                            && chunk_len >= 1)
                            || (prev_cjk_ideograph && c_is_ideograph && chunk_len >= 24)
                            || chunk_len >= RUN_SHAPE_MAX_TEXT);
                    if run_active && (slot != run_slot || faux_bold != run_faux_bold || safe_break)
                    {
                        run_char_bytes.push(run_bytes.end - run_bytes.start);
                        flush_run(
                            self,
                            &mut out,
                            &mut pen,
                            (run_slot, run_faux_bold, run_has_cjk, run_script),
                            run_bytes.clone(),
                            run_char_start,
                            &run_char_bytes,
                        );
                        run_char_bytes.clear();
                        run_active = false;
                    }
                    if !run_active {
                        run_slot = slot;
                        run_faux_bold = faux_bold;
                        run_has_cjk = c_is_cjk;
                        run_has_non_space = !c.is_whitespace();
                        run_script = if matches!(c_script, Script::COMMON | Script::INHERITED) {
                            Script::COMMON
                        } else {
                            c_script
                        };
                        run_bytes = rel..c_end;
                        run_char_start = char_cursor;
                        run_active = true;
                        run_char_bytes.push(0);
                    } else {
                        run_char_bytes.push(rel - run_bytes.start);
                        run_bytes.end = c_end;
                        run_has_cjk |= c_is_cjk;
                        run_has_non_space |= !c.is_whitespace();
                        if run_script == Script::COMMON
                            && !matches!(c_script, Script::COMMON | Script::INHERITED)
                        {
                            run_script = c_script;
                        }
                    }
                    prev_cjk_ideograph = c_is_ideograph;
                    char_cursor += 1;
                }
                sequence::Unit::Sequence(unit) => {
                    if run_active {
                        run_char_bytes.push(run_bytes.end - run_bytes.start);
                        flush_run(
                            self,
                            &mut out,
                            &mut pen,
                            (run_slot, run_faux_bold, run_has_cjk, run_script),
                            run_bytes.clone(),
                            run_char_start,
                            &run_char_bytes,
                        );
                        run_char_bytes.clear();
                        run_active = false;
                    }
                    let count = unit.chars().count();
                    if let Some(shaped) = self.shaped(unit) {
                        let mut local_pen = 0.0f32;
                        for &(gid, dx, dy, adv) in &shaped.glyphs {
                            emit(
                                &mut out,
                                ShapedRunGlyph {
                                    x: pen + local_pen + dx * size,
                                    y: dy * size,
                                    char_index: char_cursor,
                                    glyph: gid,
                                    optical: 0,
                                    slot: shaped.slot,
                                    flags: SHAPED_SNAP_WHOLE,
                                    scale_q: SCALE_ONE,
                                },
                            );
                            local_pen += adv * size;
                        }
                        let w = shaped.advance() * size;
                        out.advances.push(w);
                        out.advances
                            .extend(std::iter::repeat_n(0.0, count.saturating_sub(1)));
                        if count > 1 {
                            for k in 1..count {
                                out.ligature_continuations.push(char_cursor + k as u32);
                            }
                        }
                        pen += w;
                        char_cursor += count as u32;
                    } else {
                        for (i, c) in unit.char_indices() {
                            if sequence::ignorable(c) {
                                out.advances.push(0.0);
                            } else {
                                let resolved = self.lookup_in(
                                    kind,
                                    faux,
                                    size,
                                    &mut context,
                                    start + rel + i,
                                    c,
                                );
                                let slot_scale = self.fonts.slot_scale(kind, resolved.slot);
                                let optical = self.optical_for(resolved.slot, size * slot_scale);
                                let oblique =
                                    self.fonts.needs_oblique(kind, resolved.slot, faux.italic);
                                let flags = (if resolved.faux_bold {
                                    SHAPED_FAUX_BOLD
                                } else {
                                    0
                                }) | (if oblique { SHAPED_OBLIQUE } else { 0 })
                                    | (if self.fonts.is_emoji_slot(resolved.slot)
                                        || crate::draw::frame::is_full_width(c)
                                    {
                                        SHAPED_SNAP_WHOLE
                                    } else {
                                        0
                                    })
                                    | (if c.is_whitespace() || c.is_control() {
                                        SHAPED_SKIP_DRAW
                                    } else {
                                        0
                                    });
                                emit(
                                    &mut out,
                                    ShapedRunGlyph {
                                        x: pen,
                                        y: 0.0,
                                        char_index: char_cursor,
                                        glyph: resolved.glyph,
                                        optical,
                                        slot: resolved.slot,
                                        flags,
                                        scale_q: encode_scale(slot_scale),
                                    },
                                );
                                out.advances.push(resolved.advance);
                                pen += resolved.advance;
                            }
                            char_cursor += 1;
                        }
                    }
                    prev_cjk_ideograph = false;
                }
            }
        }
        if run_active {
            run_char_bytes.push(run_bytes.end - run_bytes.start);
            flush_run(
                self,
                &mut out,
                &mut pen,
                (run_slot, run_faux_bold, run_has_cjk, run_script),
                run_bytes,
                run_char_start,
                &run_char_bytes,
            );
        }
        out
    }

    #[inline]
    fn resolve_slot_faux(&mut self, kind: FontKind, faux: Faux, c: char) -> (u16, u16, bool) {
        self.fonts.resolve_styled(kind, faux, c)
    }

    /// 整形一段 ASCII 等宽编程运算符连写（`calt`/`liga`/`clig`）。
    ///
    /// 仅当字体声明了连写特性、所有字符落入同一字体槽位与粗体状态、且整形实际改变了
    /// 字形或位置时返回 `Some((slot, faux_bold, oblique, run))`；未产生连写时缓存 `None`
    /// 以便后续帧零开销退回逐字符绘制。
    pub(crate) fn shape_mono_ligatures(
        &mut self,
        kind: FontKind,
        bold: bool,
        text: &str,
    ) -> Option<(u16, bool, bool, Rc<CachedMonoRun>)> {
        if !(2..=32).contains(&text.len())
            || !text.is_ascii()
            || !matches!(
                kind,
                FontKind::Mono
                    | FontKind::MonoItalic
                    | FontKind::Terminal
                    | FontKind::TerminalItalic
            )
        {
            return None;
        }
        let faux = Faux {
            bold,
            italic: kind.italic(),
            weight: None,
        };
        let mut chars = text.chars();
        let first_char = chars.next()?;
        let (slot, first_gid, faux_bold) = self.fonts.resolve_styled(kind, faux, first_char);
        if !self.fonts.slot_has_ligatures(slot) {
            return None;
        }
        let mut naive_gids = Vec::with_capacity(text.len());
        naive_gids.push(first_gid);
        for c in chars {
            let (s, gid, fb) = self.fonts.resolve_styled(kind, faux, c);
            if s != slot || fb != faux_bold {
                return None;
            }
            naive_gids.push(gid);
        }
        let oblique = self.fonts.needs_oblique(kind, slot, kind.italic());
        let cache_key = (slot, faux_bold, oblique);
        if let Some(cached) = self.mono_ligatures.get(cache_key, text) {
            return cached.map(|run| (slot, faux_bold, oblique, run));
        }
        let face = self.fonts.face(slot)?;
        let inv_upem = 1.0 / face.units_per_em();
        let settings = Settings {
            slot,
            optical: 0,
            script: Script::LATIN,
            lang: crate::text::shaper::ShapeLang::Default,
            rtl: false,
            ligatures: true,
            kerning: false,
            cjk_spacing: false,
            tabular_nums: false,
        };
        let mut glyphs = Vec::with_capacity(naive_gids.len());
        self.shaper
            .shape(face.font(), settings, text, inv_upem, |_, gs| {
                glyphs.extend_from_slice(gs);
            });
        if glyphs.is_empty() {
            self.mono_ligatures.insert(cache_key, text, None);
            return None;
        }
        let changed = glyphs.len() != naive_gids.len()
            || glyphs
                .iter()
                .zip(&naive_gids)
                .any(|(&(gid, dx, dy, _), &naive)| {
                    gid != naive || dx.abs() > 1e-4 || dy.abs() > 1e-4
                });
        if !changed {
            self.mono_ligatures.insert(cache_key, text, None);
            return None;
        }
        let total_advance_em = glyphs.iter().map(|g| g.3).sum();
        let run = Rc::new(CachedMonoRun {
            glyphs: glyphs.into_boxed_slice(),
            total_advance_em,
        });
        self.mono_ligatures
            .insert(cache_key, text, Some(Rc::clone(&run)));
        Some((slot, faux_bold, oblique, run))
    }

    /// 返回一段文字的宽度（逻辑像素）；emoji 序列按合成后的宽度计。
    pub(crate) fn measure(&mut self, kind: FontKind, faux: Faux, size: f32, text: &str) -> f32 {
        self.measure_in(kind, faux, size, text, 0..text.len())
    }

    /// 按完整 `text` 的上下文测量 `text[range]` 的宽度（逻辑像素）。
    pub(crate) fn measure_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
        range: Range<usize>,
    ) -> f32 {
        use super::complex::{needs_bidi, needs_shaping};
        let start = range.start;
        let slice = &text[range];
        if slice.chars().any(|c| needs_shaping(c) || needs_bidi(c)) {
            return self
                .visual_clusters(kind, faux, size, slice)
                .iter()
                .map(|c| c.width)
                .sum();
        }
        let mut context = PunctuationContext::new(text);
        let mut width = 0.0;
        for (rel, unit) in indexed_units(slice) {
            width += match unit {
                sequence::Unit::Char(c) => {
                    self.lookup_in(kind, faux, size, &mut context, start + rel, c)
                        .advance
                }
                sequence::Unit::Sequence(unit) => {
                    self.sequence_advance_in(kind, faux, size, &mut context, start + rel, unit)
                }
            };
        }
        width
    }

    /// 按完整 `text` 的上下文返回 `text[range]` 内每个字符的前进宽度（逻辑像素）。
    pub(crate) fn advances_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        text: &str,
        range: Range<usize>,
    ) -> Vec<f32> {
        let start = range.start;
        let slice = &text[range];
        let char_count = slice.chars().count();
        let mut out = Vec::with_capacity(char_count);
        let mut context = PunctuationContext::new(text);
        for (rel, unit) in indexed_units(slice) {
            match unit {
                sequence::Unit::Char(c) => {
                    out.push(
                        self.lookup_in(kind, faux, size, &mut context, start + rel, c)
                            .advance,
                    );
                }
                sequence::Unit::Sequence(unit) => {
                    out.push(self.sequence_advance_in(
                        kind,
                        faux,
                        size,
                        &mut context,
                        start + rel,
                        unit,
                    ));
                    out.extend(std::iter::repeat_n(
                        0.0,
                        unit.chars().count().saturating_sub(1),
                    ));
                }
            }
        }
        out
    }

    /// 返回 emoji 序列 `unit` 的前进宽度（逻辑像素）：带上下文标点查询。
    pub(crate) fn sequence_advance_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        context: &mut PunctuationContext<'_>,
        at: usize,
        unit: &str,
    ) -> f32 {
        match self.shaped(unit) {
            Some(shaped) => shaped.advance() * size,
            None => unit
                .char_indices()
                .filter(|&(_, c)| !sequence::ignorable(c))
                .map(|(i, c)| self.lookup_in(kind, faux, size, context, at + i, c).advance)
                .sum(),
        }
    }

    /// 把 `chars` 中各字符的前进宽度（逻辑像素）追加到 `out`，每个字符一项。
    ///
    /// emoji 序列的宽度记在第一个字符上，其余字符记 0：按字符排版和选区的调用方得到的总宽度与
    /// [`Self::measure`] 相同。
    pub(crate) fn advances(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        chars: &[char],
        out: &mut Vec<f32>,
    ) {
        let mut at = 0;
        let mut unit = String::new();
        while at < chars.len() {
            let c = chars[at];
            let joined = chars
                .get(at + 1)
                .is_some_and(|&next| sequence::may_join(c, next));
            let len = if joined {
                sequence::sequence_len(chars[at..].iter().copied())
            } else {
                1
            };
            if len == 1 {
                out.push(self.lookup_faux(kind, faux, size, c).advance);
            } else {
                unit.clear();
                unit.extend(&chars[at..at + len]);
                out.push(self.sequence_advance(kind, faux, size, &unit));
                out.extend(std::iter::repeat_n(0.0, len - 1));
            }
            at += len;
        }
    }

    /// 返回 emoji 序列 `unit` 的前进宽度（逻辑像素）：合成后的宽度；无法合成时是其中各个可见
    /// 字符的宽度之和。
    pub(crate) fn sequence_advance(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        unit: &str,
    ) -> f32 {
        match self.shaped(unit) {
            Some(shaped) => shaped.advance() * size,
            None => unit
                .chars()
                .filter(|&c| !sequence::ignorable(c))
                .map(|c| self.lookup_faux(kind, faux, size, c).advance)
                .sum(),
        }
    }

    /// 开始新的一帧：字形缓存在此换代（见 [`Generations::per_frame`]）。
    pub(crate) fn new_frame(&mut self) {
        self.glyphs.new_frame();
        self.preview.new_frame();
    }

    /// 返回字体 `kind` 在字号 `size`（逻辑像素）下的度量，见 [`Renderer::metrics`]。
    ///
    /// 斜体与正体同宽（字宽不同的斜体不会被采用），度量取正体的值。
    pub(crate) fn metrics(&self, kind: FontKind, size: f32) -> Metrics {
        let kind = match kind {
            FontKind::MonoItalic => FontKind::Mono,
            FontKind::TerminalItalic => FontKind::Terminal,
            kind => kind,
        };
        let face = self.fonts.primary_face(kind).expect("主字体总是已加载");
        let font = face.font();
        let scale = size / face.units_per_em();
        let line = font.metrics().h_line().unwrap_or_default();
        let cell = face.advance(face.glyph('0'), size);

        let (x_height, cap_height) = heights(font, size);
        Metrics {
            ascent: line.ascender.to_f32() * scale,
            descent: -line.descender.to_f32() * scale,
            cell,
            x_height,
            cap_height,
        }
    }

    /// 清空字形缓存（不含前进宽度缓存）。
    pub(crate) fn clear(&mut self) {
        self.glyphs.clear();
        self.preview.clear();
        self.renderings.clear();
        self.last_rendering = None;
        self.revision = next_revision();
    }

    /// 解析字符 `c` 在字体 `kind`、字号 `size`（逻辑像素）下的字体槽位、字形 id 和前进宽度。
    ///
    /// 前进宽度带缓存；绘制一个字符只解析一次，测量宽度和绘制字形都使用该结果。
    pub(crate) fn lookup(&mut self, kind: FontKind, size: f32, c: char) -> Resolved {
        self.lookup_faux(kind, Faux::default(), size, c)
    }

    /// 等宽网格字符的合并查询（支持主题语法 `bold` 与 `MonoItalic`）。
    #[inline]
    pub(crate) fn lookup_cell_styled(
        &mut self,
        kind: FontKind,
        bold: bool,
        size: f32,
        c: char,
    ) -> CellGlyph {
        let size_q = (size * 4.0) as u32;
        if self.cell_size != size_q {
            self.cell_size = size_q;
            self.cell_ascii = [[None; 128]; 4];
            self.cell_resolved.clear();
        }
        let ascii_bucket = match (kind, bold) {
            (FontKind::Mono, false) => Some(0usize),
            (FontKind::MonoItalic, false) => Some(1usize),
            (FontKind::Mono, true) => Some(2usize),
            (FontKind::MonoItalic, true) => Some(3usize),
            _ => None,
        };
        if (c as u32) < 128
            && let Some(bucket) = ascii_bucket
            && let Some(hit) = self.cell_ascii[bucket][c as usize]
        {
            return hit;
        }
        let key = cell_key(kind, bold, c);
        if (c as u32) >= 128
            && let Some(&hit) = self.cell_resolved.get(&key)
        {
            return hit;
        }
        let resolved = if bold {
            self.lookup_faux(
                kind,
                Faux {
                    bold: true,
                    italic: kind.italic(),
                    weight: None,
                },
                size,
                c,
            )
        } else {
            self.lookup(kind, size, c)
        };
        let entry = CellGlyph {
            slot: resolved.slot,
            glyph: resolved.glyph,
            advance: resolved.advance,
            oblique: self.fonts.needs_oblique(kind, resolved.slot, false),
            faux_bold: resolved.faux_bold,
            emoji: self.fonts.is_emoji_slot(resolved.slot),
        };
        if (c as u32) < 128
            && let Some(bucket) = ascii_bucket
        {
            self.cell_ascii[bucket][c as usize] = Some(entry);
        } else {
            if self.cell_resolved.len() >= ADVANCE_CACHE_ENTRIES {
                self.cell_resolved.clear();
            }
            self.cell_resolved.insert(key, entry);
        }
        entry
    }

    /// 结合完整文本上下文 `context`（`at` 为字符字节偏移）解析 `c`；
    /// 比例字体下的不确定宽度标点优先沿用前后文所属字族。
    pub(crate) fn lookup_in(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        context: &mut PunctuationContext<'_>,
        at: usize,
        c: char,
    ) -> Resolved {
        let monospaced = matches!(
            kind,
            FontKind::Mono | FontKind::MonoItalic | FontKind::Terminal | FontKind::TerminalItalic
        );
        if contextual(c)
            && !monospaced
            && let Some((slot, glyph, faux_bold)) =
                context.glyph(&mut self.fonts, kind, faux, at, c)
        {
            let eff_size = size * self.fonts.slot_scale(kind, slot);
            return self.resolve_advance(slot, glyph, eff_size, c, faux_bold);
        }
        self.lookup_faux(kind, faux, size, c)
    }

    /// 与 [`Self::lookup`] 相同；请求粗体时优先解析真粗体槽位，仅在无真粗体回退模拟加粗时
    /// 为前进宽度加上笔画加宽的量。
    pub(crate) fn lookup_faux(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        c: char,
    ) -> Resolved {
        let (slot, glyph, faux_bold) = self.fonts.resolve_styled(kind, faux, c);
        let eff_size = size * self.fonts.slot_scale(kind, slot);
        self.resolve_advance(slot, glyph, eff_size, c, faux_bold)
    }

    fn resolve_advance(
        &mut self,
        slot: u16,
        glyph: u16,
        size: f32,
        c: char,
        faux_bold: bool,
    ) -> Resolved {
        let key = advance_key(slot, glyph, (size * 4.0) as u32);

        let advance = if let Some(&cached) = self.advances.get(&key) {
            cached
        } else {
            if self.advances.len() >= ADVANCE_CACHE_ENTRIES {
                self.advances = FastMap::default();
            }
            let computed = self.fonts.face(slot).map_or(0.0, |face| {
                let optical = face.optical_quantized(size);
                face.advance_at(glyph, size, optical)
            });
            self.advances.insert(key, computed);
            computed
        };
        Resolved {
            slot,
            glyph,
            advance: if faux_bold && !c.is_whitespace() {
                advance + size * BOLD_RATIO
            } else {
                advance
            },
            faux_bold,
        }
    }

    /// 返回缓存中的字形，没有时先光栅化；没有可见像素的字形（如空白）返回 `None`。
    ///
    /// `size_px` 是物理像素字号，`subpixel` 是 0 至 3 的横向亚像素档位。
    ///
    /// 单色字形的覆盖率已按 `gamma` 换算，绘制时不再换算；`gamma` 必须与 `key.dark` 对应
    /// （深色、浅色背景各有一张映射表），两种背景下的位图因此分开缓存。
    pub(crate) fn get(&mut self, key: GlyphKey, size_px: f32, gamma: &[u8; 256]) -> Option<&Glyph> {
        let (fonts, scalers) = (&self.fonts, &mut self.scalers);
        // 空字形同样占用表中的一项，按一项的大小计入。
        let cost = |g: &Glyph| g.data.len() + std::mem::size_of::<(GlyphKey, Glyph)>();
        // 光栅化失败的字形（如字体不含可渲染的轮廓或位图）同样记为空字形：同一个键下次仍会
        // 失败，避免每帧重试。
        let make = || {
            rasterize_with_gamma(
                fonts.face(key.slot),
                scalers,
                u32::from(key.slot),
                key,
                size_px,
                gamma,
            )
        };
        let glyph = self.glyphs.get_or_insert_with(key, cost, make);
        (glyph.width > 0 && glyph.height > 0).then_some(&*glyph)
    }
}

/// 遍历 `text` 的字符与 emoji 序列绘制单位，并携带相对 `text` 起始位置的字节偏移。
pub(crate) fn indexed_units(text: &str) -> impl Iterator<Item = (usize, sequence::Unit<'_>)> {
    let mut at = 0;
    sequence::units(text).map(move |unit| {
        let start = at;
        at += match unit {
            sequence::Unit::Char(c) => c.len_utf8(),
            sequence::Unit::Sequence(s) => s.len(),
        };
        (start, unit)
    })
}

/// 渲染字体在字号 `size` 下的 x 字高和大写字高（逻辑像素）。
///
/// 旧版 OS/2 表（版本 0、1）没有这两项，此时取字母 `x`、`H` 轮廓的顶点。
pub(crate) fn heights(font: &Font, size: f32) -> (f32, f32) {
    let metrics = font.metrics();
    let scale = size / f32::from(font.units_per_em().max(1));
    let top = |stated: Option<skrifa::raw::types::F48Dot16>, c: char| {
        if let Some(stated) = stated.map(|h| h.to_f32()).filter(|&h| h > 0.0) {
            return stated * scale;
        }
        let id = GlyphId::new(glyph(font, c).into());
        font.glyph_metrics()
            .extents(id)
            .map_or(0.0, |ink| ink.y_bearing * scale)
    };
    (top(metrics.x_height, 'x'), top(metrics.cap_height, 'H'))
}

/// 轮廓光栅器最近使用缓存（保留少量带 hinting 字节码程序的 [`ScalerFont`]）。
pub(crate) struct Scalers {
    entries: Vec<((u32, u32, i16, bool), ScalerFont)>,
    cap: usize,
}

const SCALERS: usize = 8;

impl Default for Scalers {
    fn default() -> Self {
        Self::with_capacity(SCALERS)
    }
}

impl Scalers {
    pub(crate) fn with_capacity(cap: usize) -> Self {
        Self {
            entries: Vec::new(),
            cap: cap.max(1),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    fn get(
        &mut self,
        font: &Font,
        slot: u32,
        ppem: f32,
        optical: i16,
        hinted: bool,
    ) -> &ScalerFont {
        let key = (slot, ppem.to_bits(), optical, hinted);
        match self.entries.iter().position(|(known, _)| *known == key) {
            Some(at) => {
                let entry = self.entries.remove(at);
                self.entries.push(entry);
            }
            None => {
                let options = HintOptions::auto_fallback()
                    .with_target(RasterTarget::Lcd)
                    .with_preserve_linear_metrics(true);
                let scaler = match hinted {
                    true => ScalerFont::hinted(font.clone(), ppem, options),
                    false => ScalerFont::unhinted(font.clone(), Some(ppem)),
                };
                if self.entries.len() >= self.cap {
                    self.entries.remove(0);
                }
                self.entries.push((key, scaler));
            }
        }
        &self.entries.last().expect("刚刚插入").1
    }
}

/// 读取 `scaler` 中 `glyph` 的轮廓路径；失败或无轮廓时返回 `None`。
fn outline(scaler: &ScalerFont, glyph: u16) -> Option<GlyphPath> {
    let mut path = GlyphPath::default();
    scaler
        .outline(GlyphId::new(glyph.into()))?
        .draw(DrawMemory::Scratch, &mut path)
        .ok()?;
    Some(path)
}

/// 用 `zeno::Mask` 把路径 `path` 光栅化为 8 位覆盖率位图。
pub(crate) fn mask(
    path: &GlyphPath,
    style: Style<'_>,
    transform: Option<Transform>,
    offset: Vector,
) -> (Vec<u8>, Placement) {
    Mask::new(path.data())
        .format(Format::Alpha)
        .origin(Origin::BottomLeft)
        .style(style)
        .transform(transform)
        .offset(offset)
        .render_offset(offset)
        .inspect(|_, _, _| {})
        .render()
}

/// 用指定 `face` 光栅化 `key` 并应用 `gamma` 换算表；失败或无 `face` 时返回空字形。
pub(super) fn rasterize_with_gamma(
    face: Option<&Face>,
    scalers: &mut Scalers,
    scaler_id: u32,
    key: GlyphKey,
    size_px: f32,
    gamma: &[u8; 256],
) -> Glyph {
    let mut glyph = face
        .and_then(|face| rasterize_face(face, scalers, scaler_id, key, size_px))
        .unwrap_or(Glyph {
            width: 0,
            height: 0,
            left: 0,
            top: 0,
            format: GlyphFormat::Coverage,
            data: Arc::from([]),
        });
    if key.raster == Raster::Monochrome
        && glyph.format == GlyphFormat::Coverage
        && let Some(data) = Arc::get_mut(&mut glyph.data)
    {
        threshold(data);
    }
    // 光栅化时即按 `gamma` 换算单色和亚像素字形的覆盖率，绘制时只需混色：
    // 逐像素查表约占字形绘制一半以上的时间。
    if glyph.format != GlyphFormat::Color
        && let Some(data) = Arc::get_mut(&mut glyph.data)
    {
        for coverage in data {
            *coverage = gamma[usize::from(*coverage)];
        }
    }
    glyph
}

/// 限制内嵌彩色字形的尺寸不超过字号的 4 倍，避免畸形位图字体撑爆字形缓存或画布。
pub(super) fn cap_color_glyph(
    width: u32,
    height: u32,
    left: i32,
    top: i32,
    data: Vec<u8>,
    size_px: f32,
) -> Glyph {
    let max_dim = (size_px * 4.0).ceil().clamp(1.0, f32::from(u16::MAX)) as usize;
    let (w, h) = (width as usize, height as usize);
    if (w <= max_dim && h <= max_dim) || w == 0 || h == 0 || data.len() < w * h * 4 {
        return Glyph {
            width: w.min(usize::from(u16::MAX)) as u16,
            height: h.min(usize::from(u16::MAX)) as u16,
            left: left.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            top: top.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            format: GlyphFormat::Color,
            data: data.into(),
        };
    }
    let scale = max_dim as f32 / w.max(h) as f32;
    let dst_w = ((w as f32 * scale).round() as usize).clamp(1, max_dim);
    let dst_h = ((h as f32 * scale).round() as usize).clamp(1, max_dim);
    let mut scaled = vec![0u8; dst_w * dst_h * 4];
    for dy in 0..dst_h {
        let sy = (dy * h / dst_h).min(h - 1);
        for dx in 0..dst_w {
            let sx = (dx * w / dst_w).min(w - 1);
            let src = (sy * w + sx) * 4;
            let dst = (dy * dst_w + dx) * 4;
            scaled[dst..dst + 4].copy_from_slice(&data[src..src + 4]);
        }
    }
    Glyph {
        width: dst_w as u16,
        height: dst_h as u16,
        left: (left as f32 * scale)
            .round()
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16,
        top: (top as f32 * scale)
            .round()
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16,
        format: GlyphFormat::Color,
        data: scaled.into(),
    }
}

/// 用单个已打开的 `face` 光栅化 `key` 对应的字形；字体里没有可用的轮廓或位图时返回 `None`。
///
/// 由系统提供轮廓的字体不做微调和亚像素过滤；彩色字形不做亚像素、二值化和压窄。
fn rasterize_face(
    face: &Face,
    scalers: &mut Scalers,
    scaler_id: u32,
    key: GlyphKey,
    size_px: f32,
) -> Option<Glyph> {
    let dx = key.subpixel as f32 / 4.0;
    // 笔画加宽的总量（物理像素）：补足字重的部分与模拟粗体之和。
    let bold = if key.bold { BOLD_RATIO } else { 0.0 };
    let widen = size_px * (face.embolden + bold);
    let squeeze = 1.0 - f32::from(key.squeeze) / 16.0;
    let slant = if key.oblique {
        OBLIQUE_DEGREES.to_radians().tan()
    } else {
        0.0
    };
    match face.fill_system(key.glyph, size_px, dx, (slant, squeeze), widen) {
        SystemFill::Mask(mask) => {
            let mask = mask?;
            return Some(Glyph {
                width: mask.width as u16,
                height: mask.height as u16,
                left: mask.left as i16,
                top: mask.top as i16,
                format: GlyphFormat::Coverage,
                data: mask.data.into(),
            });
        }
        SystemFill::NotSystem => {}
    }
    if let Some(glyph) = super::color::glyph(face.font(), key.glyph, size_px, dx, slant) {
        return Some(glyph);
    }
    let optical_font;
    let font = if key.optical != 0 {
        optical_font = face.font_at_optical(key.optical);
        &optical_font
    } else {
        face.font()
    };
    let scaler = scalers.get(font, scaler_id, size_px, key.optical, key.hinted);
    let mut path = outline(scaler, key.glyph)?;
    // 先压窄再斜切以保持倾斜角，两者都在描边加宽前进行以保持笔画宽度均匀。
    if slant != 0.0 || squeeze != 1.0 {
        for point in &mut path.points {
            point.x = point.x * squeeze + point.y * slant;
        }
    }
    if let Raster::Subpixel(order, filter) = key.raster {
        return rasterize_subpixel(&path, (widen, dx), order, filter);
    }
    let offset = Vector::new(dx, 0.0);
    let (mut data, mut placement) = mask(&path, Style::Fill(Fill::NonZero), None, offset);
    if widen > 0.0 {
        (data, placement) = embolden(&path, (data, placement), widen, None, offset);
    }
    Some(coverage(data, placement, GlyphFormat::Coverage))
}

/// 沿子像素排列方向将轮廓放大 3 倍光栅化并加宽、偏移后，滤波合成为每像素三通道的子像素覆盖率位图。
fn rasterize_subpixel(
    path: &GlyphPath,
    (widen, dx): (f32, f32),
    order: SubpixelOrder,
    filter: LcdFilter,
) -> Option<Glyph> {
    let (sx, sy) = if order.vertical() {
        (1.0, 3.0)
    } else {
        (3.0, 1.0)
    };
    let transform = Some(Transform::scale(sx, sy));
    let offset = Vector::new(dx * sx, 0.0);
    let mut fill = mask(path, Style::Fill(Fill::NonZero), transform, offset);
    if widen > 0.0 {
        fill = embolden(path, fill, widen, transform, offset);
    }
    let (data, p) = subpixel_mask(&fill.0, fill.1, order, filter)?;
    Some(coverage(data, p, GlyphFormat::Subpixel))
}

fn coverage(data: Vec<u8>, p: Placement, format: GlyphFormat) -> Glyph {
    Glyph {
        width: p.width as u16,
        height: p.height as u16,
        left: p.left as i16,
        top: p.top as i16,
        format,
        data: data.into(),
    }
}

/// 合并字形与宽 `widen`（物理像素）的描边，得到加粗的字形：笔画两侧各加宽一半。
fn embolden(
    path: &GlyphPath,
    (fill, at): (Vec<u8>, Placement),
    widen: f32,
    transform: Option<Transform>,
    offset: Vector,
) -> (Vec<u8>, Placement) {
    let mut stroke = Stroke::new(widen);
    stroke.join(Join::Miter);
    let (mut stroked, placement) = mask(path, Style::Stroke(stroke), transform, offset);
    merge_coverage(&mut stroked, placement, &fill, at);
    (stroked, placement)
}

/// 把覆盖率位图 `src` 叠加到 `dst` 上，每个像素取较大的值；超出 `dst` 的部分丢弃。
fn merge_coverage(dst: &mut [u8], at: Placement, src: &[u8], from: Placement) {
    let width = at.width as usize;
    for (row, line) in src.chunks_exact((from.width as usize).max(1)).enumerate() {
        let y = i64::from(at.top) - i64::from(from.top) + row as i64;
        if y < 0 || y >= i64::from(at.height) {
            continue;
        }
        for (column, &coverage) in line.iter().enumerate() {
            let x = i64::from(from.left) - i64::from(at.left) + column as i64;
            if x < 0 || x >= i64::from(at.width) {
                continue;
            }
            let pixel = &mut dst[y as usize * width + x as usize];
            *pixel = (*pixel).max(coverage);
        }
    }
}

#[cfg(test)]
mod tests;
