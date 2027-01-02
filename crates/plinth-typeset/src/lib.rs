//! Markdown 预览的排版：把解析好的块排成一项项待绘制的内容（文字、底色、图片、链接范围）。
//!
//! [`LaidBlock`] 是排好的一块，[`Item`] 是其中一项，[`Cx`] 带着排版上下文逐块排；行内文字、
//! 公式、流程图、饼图和时序图在子模块中。坐标都是逻辑像素，相对顶层块的左上角。排版不依赖
//! 应用层：配色、图片的状态和图片地址的解析由调用方通过 [`Cx`] 传入。

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use plinth_markdown::{Alert, Align, Block, Inline, Item as ListItem, SourceMap, Style};
use plinth_render::{Color, Faux, FontKind, FontMeasurer, Rect, Stroke};
use plinth_syntax::TokenKind;

mod static_diagram;
pub use static_diagram::DiagramRenderer;
mod out;
pub use out::{BlockGap, BlockLayoutOptions, Out};

/// 排版阶段所需的单张图片加载状态与尺寸元数据，不携带像素或解码对象。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageStatus {
    /// 正在后台读取。
    Loading,
    /// 已读取，具备原图像素尺寸和每逻辑像素对应的像素数（例如 `@2x` 图为 `2`）。
    Ready {
        /// 原图的宽度（像素）。
        width: u32,
        /// 原图的高度（像素）。
        height: u32,
        /// 每个逻辑像素对应的像素数（至少为 `1`）。
        density: u32,
    },
    /// 无法读取（文件不存在或格式不支持）：显示替代文字。
    Failed,
}

/// 当前工作区索引对 `![[笔记]]` 的解析结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteEmbed {
    /// 索引尚未准备好。
    Pending,
    /// 笔记不存在。
    Missing,
    /// 需选择同名笔记。
    Ambiguous,
    /// 唯一匹配的工作区相对路径。
    Found(PathBuf),
}

/// Safe, localized reasons for a failed preview. Never retain a URL or transport log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteImageFailure {
    /// The destination failed the public network checks.
    Address,
    /// A synthetic DNS answer needs a proxy that resolves the hostname.
    Proxy,
    /// The server denied access.
    Denied,
    /// The requested object was missing.
    Missing,
    /// The image exceeded the download limit.
    Size,
    /// Transport or server error.
    Network,
    /// The local preview cache is inaccessible.
    Cache,
    /// The file could not be read or decoded.
    Invalid,
}

impl RemoteImageFailure {
    /// Short reason for the inline retry control.
    pub fn label(self) -> &'static str {
        use plinth_i18n::t;
        match self {
            Self::Address => t!("preview-remote-image-address"),
            Self::Proxy => t!("preview-remote-image-proxy"),
            Self::Denied => t!("preview-remote-image-denied"),
            Self::Missing => t!("preview-remote-image-missing"),
            Self::Size => t!("preview-remote-image-size"),
            Self::Network => t!("preview-markdown-download-failed"),
            Self::Cache => t!("preview-markdown-cache-folder-invalid"),
            Self::Invalid => t!("preview-remote-image-failed"),
        }
    }
}

/// A network image that cannot be painted as pixels yet. Only an interactive
/// host supplies these states. Exporters keep their normal alt text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteImage {
    /// The user has not enabled network images.
    Blocked,
    /// The cache key also identifies which blocks need reflow on completion.
    Loading(PathBuf),
    /// The host can retry this particular cache entry on demand.
    Failed(PathBuf, RemoteImageFailure),
}

impl RemoteImage {
    /// Status and optional action, shared by measurement and painting.
    pub fn labels(&self) -> (&'static str, &'static str) {
        use plinth_i18n::t;
        match self {
            Self::Blocked => (
                t!("preview-remote-image-off"),
                t!("preview-remote-image-settings"),
            ),
            Self::Loading(_) => (t!("preview-remote-image-loading"), ""),
            Self::Failed(_, reason) => (reason.label(), t!("preview-remote-image-retry")),
        }
    }
}

/// 向排版器提供图片加载状态与尺寸的只读查询接口。
pub trait ImageMetrics {
    /// 查询规范化本地路径 `path` 对应的图片状态；尚未请求加载时返回 `None`。
    fn image_status(&self, path: &Path) -> Option<ImageStatus>;

    /// Interactive previews may replace the normal fallback with an action.
    fn remote_placeholder(&self, _url: &str, _path: Option<&Path>) -> Option<RemoteImage> {
        None
    }

    /// 仅非图片的 Wiki 笔记嵌入返回索引结果。
    fn note_embed(&self, _url: &str) -> Option<&NoteEmbed> {
        None
    }

    /// Wiki 原路径失败后，返回工作区完整路径或本文唯一已显示的同名图片。
    fn wiki_image_fallback(&self, _name: &str) -> Option<&Path> {
        None
    }
}

impl ImageMetrics for () {
    fn image_status(&self, _path: &Path) -> Option<ImageStatus> {
        None
    }
}

impl ImageMetrics for HashMap<PathBuf, ImageStatus> {
    fn image_status(&self, path: &Path) -> Option<ImageStatus> {
        self.get(path).copied()
    }
}

mod source_drawer;
pub use source_drawer::{
    ActiveSourceDrawer, DRAWER_TOOLS_H, DRAWER_TOOLS_W, DRAWER_TOOLS_W_THREE, SourceBlockKind,
    SourceDrawerInput, SourceDrawerLayout, SourceTarget,
};
mod base_embed;
mod block;
mod code;
pub use code::code_copy_button;
mod colors;
mod diagram;
mod inline;
mod math;
mod memo;
mod patch;
mod properties;
mod raw;
mod table;

pub use base_embed::{BaseEmbedData, BaseEmbedResolver, BaseEmbedResult, summary_short_label};
use block::is_fence;
pub use block::{LaidBlock, Scroller};
pub use colors::Colors;
pub use item::PreviewAction;
pub use plinth_markdown::note_links::LinkTarget;
mod line_box;
pub use line_box::{LineBox, LineCell};
pub use math::{MathBox, layout_display_math, layout_inline_math};
pub use memo::Memo;
pub use memo::key as memo_key;
use raw::{LiveCell, RawState, trailing_blank};
pub use raw::{Raw, RawKind};
pub use table::MIN_TABLE_COL_WIDTH;

/// Stable foreground and background for a select label in either theme.
pub fn property_chip_colors(label: &str, dark: bool) -> (Color, Color) {
    const PALETTE: [(u32, u32, u32, u32); 7] = [
        (0x4a3d33, 0xf3ece4, 0xd9cbbd, 0x342d27),
        (0x364454, 0xe8eef5, 0xc3d2e3, 0x2b333d),
        (0x364a41, 0xe7efe9, 0xc1d6cb, 0x2a3630),
        (0x473f54, 0xeeeaf3, 0xcfc7de, 0x322d3a),
        (0x523b45, 0xf2eaee, 0xd8c3cd, 0x382c32),
        (0x4b432e, 0xf2eee1, 0xd6ceb5, 0x353126),
        (0x364b4e, 0xe7eff0, 0xc0d5d7, 0x2a3638),
    ];
    let hash = label.bytes().fold(2_166_136_261_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16_777_619)
    });
    let (fg, bg, night_fg, night_bg) = PALETTE[(hash % PALETTE.len() as u32) as usize];
    if dark {
        (Color::hex(night_fg), Color::hex(night_bg))
    } else {
        (Color::hex(fg), Color::hex(bg))
    }
}

/// 返回沿 `rect` 内侧描一圈、圆角半径为 `radius` 的外框的线段和圆弧：线宽 1 时恰好落在 `rect` 的
/// 最外一圈像素上。
fn rounded_frame(rect: Rect, radius: f32) -> Vec<Stroke> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let (l, t) = (rect.x + 0.5, rect.y + 0.5);
    let (r, b) = (rect.right() - 0.5, rect.bottom() - 0.5);
    let k = radius.min((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    vec![
        Stroke::Line(l + k, t, r - k, t),
        Stroke::Line(r, t + k, r, b - k),
        Stroke::Line(r - k, b, l + k, b),
        Stroke::Line(l, b - k, l, t + k),
        Stroke::Arc(l + k, t + k, k, -PI, -FRAC_PI_2),
        Stroke::Arc(r - k, t + k, k, -FRAC_PI_2, 0.0),
        Stroke::Arc(r - k, b - k, k, 0.0, FRAC_PI_2),
        Stroke::Arc(l + k, b - k, k, FRAC_PI_2, PI),
    ]
}

/// 生成块级阴影项（硬阴影绘制锐利偏移块，模糊阴影以多层渐变矩形近似）。
pub(crate) fn block_shadow_items(
    rect: Rect,
    radius: f32,
    shadow: plinth_theme::BoxShadow,
    default_color: Color,
) -> Vec<Item> {
    if shadow.x == 0.0 && shadow.y == 0.0 && shadow.blur <= 0.0 {
        return Vec::new();
    }
    let color = shadow.color.unwrap_or(default_color);
    if color.a <= 0.0 {
        return Vec::new();
    }
    if shadow.blur <= 0.5 {
        vec![Item::Fill {
            rect: Rect::new(rect.x + shadow.x, rect.y + shadow.y, rect.w, rect.h),
            color,
            radius,
        }]
    } else {
        let mut out = Vec::with_capacity(3);
        for (expand_ratio, alpha_scale) in [(0.70_f32, 0.16_f32), (0.40, 0.28), (0.14, 0.45)] {
            let expand = shadow.blur * expand_ratio;
            out.push(Item::Fill {
                rect: Rect::new(
                    rect.x + shadow.x - expand,
                    rect.y + shadow.y - expand,
                    rect.w + expand * 2.0,
                    rect.h + expand * 2.0,
                ),
                color: color.alpha(color.a * alpha_scale),
                radius: (radius + expand * 0.45).max(0.0),
            });
        }
        out
    }
}

/// 按主题 `BorderStyle` 绘制块边框（实线、双线、虚线或 3D 凸起/凹陷斜角框）。
#[allow(
    clippy::too_many_arguments,
    reason = "helper centralizing border stroke primitives across block renderers"
)]
pub(crate) fn push_styled_border(
    items: &mut Vec<Item>,
    rect: Rect,
    radius: f32,
    width: f32,
    style: plinth_theme::BorderStyle,
    color: Color,
    bevel_light: Color,
    bevel_dark: Color,
) {
    if width <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    match style {
        plinth_theme::BorderStyle::Solid => {
            items.push(Item::path(rounded_frame(rect, radius), width, color));
        }
        plinth_theme::BorderStyle::Double => {
            let w = (width * 0.45).max(1.0);
            items.push(Item::path(rounded_frame(rect, radius), w, color));
            let gap = (width * 0.75).max(2.5);
            if rect.w > gap * 2.0 + 2.0 && rect.h > gap * 2.0 + 2.0 {
                let inner = Rect::new(
                    rect.x + gap,
                    rect.y + gap,
                    rect.w - gap * 2.0,
                    rect.h - gap * 2.0,
                );
                items.push(Item::path(
                    rounded_frame(inner, (radius - gap).max(0.0)),
                    w,
                    color,
                ));
            }
        }
        plinth_theme::BorderStyle::Dashed => {
            let (l, t) = (rect.x + 0.5, rect.y + 0.5);
            let (r, b) = (rect.right() - 0.5, rect.bottom() - 0.5);
            let dash = (width * 4.0).max(5.0);
            let step = dash + (width * 3.0).max(4.0);
            let mut strokes = Vec::new();
            let mut x = l;
            while x < r {
                let nx = (x + dash).min(r);
                strokes.push(Stroke::Line(x, t, nx, t));
                strokes.push(Stroke::Line(x, b, nx, b));
                x += step;
            }
            let mut y = t;
            while y < b {
                let ny = (y + dash).min(b);
                strokes.push(Stroke::Line(l, y, l, ny));
                strokes.push(Stroke::Line(r, y, r, ny));
                y += step;
            }
            items.push(Item::path(strokes, width, color));
        }
        plinth_theme::BorderStyle::BevelRaised | plinth_theme::BorderStyle::BevelSunken => {
            let raised = style == plinth_theme::BorderStyle::BevelRaised;
            let (tl_outer, br_outer) = if raised {
                (bevel_light, bevel_dark)
            } else {
                (bevel_dark, bevel_light)
            };
            let w1 = if width >= 2.0 {
                (width * 0.5).floor().max(1.0)
            } else {
                width
            };
            // Top & left outer highlight/shadow
            items.push(Item::Fill {
                rect: Rect::new(rect.x, rect.y, rect.w, w1),
                color: tl_outer,
                radius: 0.0,
            });
            items.push(Item::Fill {
                rect: Rect::new(rect.x, rect.y, w1, rect.h),
                color: tl_outer,
                radius: 0.0,
            });
            // Bottom & right outer shadow/highlight
            items.push(Item::Fill {
                rect: Rect::new(rect.x, rect.bottom() - w1, rect.w, w1),
                color: br_outer,
                radius: 0.0,
            });
            items.push(Item::Fill {
                rect: Rect::new(rect.right() - w1, rect.y, w1, rect.h),
                color: br_outer,
                radius: 0.0,
            });
            // Inner bevel step for width >= 2.0 (classic Win95/97 2-tone bevel)
            let w2 = width - w1;
            if w2 > 0.25 && rect.w > width * 2.0 + 2.0 && rect.h > width * 2.0 + 2.0 {
                let (tl_inner, br_inner) = if raised {
                    (bevel_light.alpha(bevel_light.a * 0.65), color)
                } else {
                    (color, bevel_light.alpha(bevel_light.a * 0.65))
                };
                let ix = rect.x + w1;
                let iy = rect.y + w1;
                let iw = rect.w - w1 * 2.0;
                let ih = rect.h - w1 * 2.0;
                items.push(Item::Fill {
                    rect: Rect::new(ix, iy, iw, w2),
                    color: tl_inner,
                    radius: 0.0,
                });
                items.push(Item::Fill {
                    rect: Rect::new(ix, iy, w2, ih),
                    color: tl_inner,
                    radius: 0.0,
                });
                items.push(Item::Fill {
                    rect: Rect::new(ix, iy + ih - w2, iw, w2),
                    color: br_inner,
                    radius: 0.0,
                });
                items.push(Item::Fill {
                    rect: Rect::new(ix + iw - w2, iy, w2, ih),
                    color: br_inner,
                    radius: 0.0,
                });
            }
        }
    }
}

/// 可横向滚动的表格下方为滚动条留出的高度（逻辑像素）。
pub const SCROLL_BAR_ROOM: f32 = 10.0;

impl Item {
    /// 上下边缘（块里的坐标）；文字算上选中时铺底色的范围。
    pub fn span_y(&self) -> (f32, f32) {
        match self {
            Item::Text { baseline, size, .. } => (baseline - size * 1.2, baseline + size * 0.5),
            Item::Fill { rect, .. }
            | Item::Corners { rect, .. }
            | Item::Image { rect, .. }
            | Item::RemoteImage { rect, .. }
            | Item::Control { rect, .. }
            | Item::Link { rect, .. }
            | Item::Action { rect, .. }
            | Item::Spot { rect, .. }
            | Item::Check { rect, .. }
            | Item::Code { rect, .. }
            | Item::Table { rect, .. }
            | Item::Path { rect, .. }
            | Item::Polygon { rect, .. } => (rect.y, rect.bottom()),
            Item::Marker { inner, .. } => inner.span_y(),
        }
    }

    /// 左右边缘（块内坐标）；文字按各字符的宽度计算，宽度未知时只计算起点。
    pub fn span_x(&self) -> (f32, f32) {
        match self {
            Item::Text { x, span, .. } => {
                let w = span.as_ref().map_or(0.0, |s| s.advances.iter().sum());
                (*x, x + w)
            }
            Item::Fill { rect, .. }
            | Item::Corners { rect, .. }
            | Item::Image { rect, .. }
            | Item::RemoteImage { rect, .. }
            | Item::Control { rect, .. }
            | Item::Link { rect, .. }
            | Item::Action { rect, .. }
            | Item::Spot { rect, .. }
            | Item::Check { rect, .. }
            | Item::Code { rect, .. }
            | Item::Table { rect, .. }
            | Item::Path { rect, .. }
            | Item::Polygon { rect, .. } => (rect.x, rect.right()),
            Item::Marker { inner, .. } => inner.span_x(),
        }
    }

    /// 按输入长度差 `delta` 平移该绘制项记录的原文位置（用于异步解析完成前，
    /// 同一容器块内位于当前编辑叶子块之后的兄弟块不与新光标撞车）。
    pub(crate) fn shift_source(&mut self, delta: isize) {
        let shift = |s: u32| u32::try_from((s as isize + delta).max(0)).unwrap_or(u32::MAX);
        match self {
            Item::Text {
                span: Some(span), ..
            } => {
                if let Some(source) = &mut span.source {
                    *source = shift(*source);
                }
            }
            Item::Image {
                at: Some((_, s)), ..
            }
            | Item::Spot { at: (_, s), .. } => {
                *s = shift(*s);
            }
            Item::Check { source, .. } => {
                *source = shift(*source);
            }
            Item::Marker { source, inner } => {
                *source = shift(*source);
                inner.shift_source(delta);
            }
            _ => {}
        }
    }

    /// 原位平移该绘制项的纵坐标 `dy`、字符序号 `dc` 与原文偏移 `ds`（用于超大块局部原位修补）。
    pub(crate) fn shift_in_place(&mut self, dy: f32, dc: isize, ds: isize) {
        let shift_src = |s: u32| u32::try_from((s as isize + ds).max(0)).unwrap_or(u32::MAX);
        match self {
            Item::Text { baseline, span, .. } => {
                *baseline += dy;
                if let Some(span) = span {
                    if dc != 0 {
                        span.start = (span.start as isize + dc).max(0) as usize;
                    }
                    if ds != 0
                        && let Some(source) = &mut span.source
                    {
                        *source = shift_src(*source);
                    }
                }
            }
            Item::Fill { rect, .. }
            | Item::Corners { rect, .. }
            | Item::RemoteImage { rect, .. }
            | Item::Control { rect, .. }
            | Item::Link { rect, .. }
            | Item::Action { rect, .. }
            | Item::Code { rect, .. }
            | Item::Table { rect, .. } => {
                rect.y += dy;
            }
            Item::Image { rect, at, .. } => {
                rect.y += dy;
                if let Some((c, s)) = at {
                    if dc != 0 {
                        *c = (*c as isize + dc).max(0) as usize;
                    }
                    if ds != 0 {
                        *s = shift_src(*s);
                    }
                }
            }
            Item::Spot { rect, at: (c, s) } => {
                rect.y += dy;
                if dc != 0 {
                    *c = (*c as isize + dc).max(0) as usize;
                }
                if ds != 0 {
                    *s = shift_src(*s);
                }
            }
            Item::Check { rect, source, .. } => {
                rect.y += dy;
                if ds != 0 {
                    *source = shift_src(*source);
                }
            }
            Item::Marker { source, inner } => {
                if ds != 0 {
                    *source = shift_src(*source);
                }
                inner.shift_in_place(dy, dc, ds);
            }
            Item::Path { rect, strokes, .. } => {
                rect.y += dy;
                if dy != 0.0 {
                    *strokes = strokes.iter().map(|&s| shift(s, 0.0, dy)).collect();
                }
            }
            Item::Polygon { rect, points, .. } => {
                rect.y += dy;
                if dy != 0.0 {
                    *points = points.iter().map(|&(x, y)| (x, y + dy)).collect();
                }
            }
        }
    }

    /// 原位平移该绘制项的横坐标 `dx`（用于长表格单列变宽时平移右侧各列）。
    pub(crate) fn shift_x(&mut self, dx: f32) {
        if dx == 0.0 {
            return;
        }
        match self {
            Item::Text { x, .. } => *x += dx,
            Item::Fill { rect, .. }
            | Item::Corners { rect, .. }
            | Item::Image { rect, .. }
            | Item::RemoteImage { rect, .. }
            | Item::Control { rect, .. }
            | Item::Link { rect, .. }
            | Item::Action { rect, .. }
            | Item::Spot { rect, .. }
            | Item::Check { rect, .. }
            | Item::Code { rect, .. }
            | Item::Table { rect, .. } => rect.x += dx,
            Item::Path { rect, strokes, .. } => {
                rect.x += dx;
                *strokes = strokes.iter().map(|&s| shift(s, dx, 0.0)).collect();
            }
            Item::Polygon { rect, points, .. } => {
                rect.x += dx;
                *points = points.iter().map(|&(x, y)| (x + dx, y)).collect();
            }
            Item::Marker { inner, .. } => inner.shift_x(dx),
        }
    }

    /// 挪到 `(dx, dy)`，文字的位置往后挪 `dc` 个字符。
    pub(crate) fn moved(&self, dx: f32, dy: f32, dc: usize) -> Item {
        let rect = |r: &Rect| Rect::new(r.x + dx, r.y + dy, r.w, r.h);
        match self {
            Item::Text {
                x,
                baseline,
                text,
                font,
                faux,
                size,
                color,
                span,
            } => Item::Text {
                x: x + dx,
                baseline: baseline + dy,
                text: Arc::clone(text),
                font: *font,
                faux: *faux,
                size: *size,
                color: *color,
                span: span.as_ref().map(|s| Span {
                    line: s.line,
                    rise: s.rise,
                    row_size: s.row_size,
                    start: s.start + dc,
                    advances: Arc::clone(&s.advances),
                    lead_shift: s.lead_shift,
                    rtl: s.rtl,
                    preedit: s.preedit,
                    source: s.source,
                    jumps: s.jumps.clone(),
                    shaped: s.shaped.clone(),
                }),
            },
            Item::Fill {
                rect: r,
                color,
                radius,
            } => Item::Fill {
                rect: rect(r),
                color: *color,
                radius: *radius,
            },
            Item::Corners {
                rect: r,
                color,
                radii,
            } => Item::Corners {
                rect: rect(r),
                color: *color,
                radii: *radii,
            },
            Item::Image {
                rect: r,
                path,
                at,
                source_len,
            } => Item::Image {
                rect: rect(r),
                path: path.clone(),
                at: at.map(|(c, s)| (c + dc, s)),
                source_len: *source_len,
            },
            Item::RemoteImage {
                rect: r,
                state,
                alt,
            } => Item::RemoteImage {
                rect: rect(r),
                state: state.clone(),
                alt: Arc::clone(alt),
            },
            Item::Control { rect: r, handle } => Item::Control {
                rect: rect(r),
                handle: handle.clone(),
            },
            Item::Link {
                rect: r,
                target,
                underline,
            } => Item::Link {
                rect: rect(r),
                target: target.clone(),
                underline: underline.map(|(line, color)| (rect(&line), color)),
            },
            Item::Action { rect: r, action } => Item::Action {
                rect: rect(r),
                action: action.clone(),
            },
            Item::Spot { rect: r, at } => Item::Spot {
                rect: rect(r),
                at: (at.0 + dc, at.1),
            },
            Item::Check {
                rect: r,
                checked,
                source,
            } => Item::Check {
                rect: rect(r),
                checked: *checked,
                source: *source,
            },
            Item::Marker { source, inner } => Item::Marker {
                source: *source,
                inner: Box::new(inner.moved(dx, dy, dc)),
            },
            Item::Table {
                source,
                rect: r,
                align,
                aligns,
                cols,
                rows,
            } => Item::Table {
                source: *source,
                rect: rect(r),
                align: *align,
                aligns: Arc::clone(aligns),
                cols: Arc::clone(cols),
                rows: Arc::clone(rows),
            },
            Item::Code {
                rect: r,
                text,
                lang,
                fence,
                diagram,
                editing,
                label_width,
                slot_cy,
            } => Item::Code {
                rect: rect(r),
                text: Arc::clone(text),
                lang: Arc::clone(lang),
                fence: *fence,
                diagram: *diagram,
                editing: *editing,
                label_width: *label_width,
                slot_cy: *slot_cy,
            },
            Item::Path {
                rect: r,
                strokes,
                width,
                color,
            } => Item::Path {
                rect: rect(r),
                strokes: strokes.iter().map(|&s| shift(s, dx, dy)).collect(),
                width: *width,
                color: *color,
            },
            Item::Polygon {
                rect: r,
                points,
                color,
            } => Item::Polygon {
                rect: rect(r),
                points: points.iter().map(|&(x, y)| (x + dx, y + dy)).collect(),
                color: *color,
            },
        }
    }
}

/// 线 `s` 挪 `(dx, dy)`。
pub fn shift(s: Stroke, dx: f32, dy: f32) -> Stroke {
    match s {
        Stroke::Line(ax, ay, bx, by) => Stroke::Line(ax + dx, ay + dy, bx + dx, by + dy),
        Stroke::Circle(cx, cy, r) => Stroke::Circle(cx + dx, cy + dy, r),
        Stroke::Arc(cx, cy, r, from, to) => Stroke::Arc(cx + dx, cy + dy, r, from, to),
    }
}

/// Scales a vector stroke around the origin by `factor`.
pub fn scale_stroke(s: Stroke, factor: f32) -> Stroke {
    match s {
        Stroke::Line(ax, ay, bx, by) => {
            Stroke::Line(ax * factor, ay * factor, bx * factor, by * factor)
        }
        Stroke::Circle(cx, cy, r) => Stroke::Circle(cx * factor, cy * factor, r * factor),
        Stroke::Arc(cx, cy, r, from, to) => {
            Stroke::Arc(cx * factor, cy * factor, r * factor, from, to)
        }
    }
}

/// 一段能选中的文字在块文字（[`LaidBlock::text`]）里从哪个字符开始、每个字的宽度，以及在
/// 原文中的位置。
#[derive(Clone)]
pub struct Span {
    /// 此段所在完整行框，以自身基线为原点，移动块或单元格时无需平移。
    pub line: TextLine,
    /// 该段基线相对所在显示行标准基线的上移量（逻辑像素；上标为正，下标为负，常规文字为 `0.0`）。
    pub rise: f32,
    /// 所在显示行的标准字号（逻辑像素；上下标、行内代码与 `<small>` 仍记录行基准字号）。
    pub row_size: f32,
    /// 这一段在块文字里的起点（字符偏移）。
    pub start: usize,
    /// 每个字的宽度（逻辑像素）。
    pub advances: Arc<[f32]>,
    /// 行首开括号挤压时第一个字形相对 `x` 的左移量（逻辑像素）；常规文本段为 `0.0`。
    pub lead_shift: f32,
    /// 双向段落里的 RTL 段，其文本仍按源码顺序存储。
    pub rtl: bool,
    /// Whether this span belongs to the current IME composition.
    pub preedit: bool,
    /// 第一个字在原文中的位置（字节偏移，相对所在顶层块的起点）；由原文生成的文字（提示块的
    /// 标题、图里的字）为 `None`。
    pub source: Option<u32>,
    /// 原文不连续之处：（第几个字，该字相对 `source` 的字节偏移），按字的先后排列。
    ///
    /// 其余的字在原文中紧接前一个字。
    /// 不连续时才分配。共享原来的 Vec，避免每个行内片段都携带切片长度。
    pub jumps: Option<Arc<Vec<(u32, u32)>>>,
    /// 排版阶段生成的预整形字形（比例文本非 RTL 段）；为 `None` 时绘制期回退逐字查表。
    pub shaped: Option<Arc<plinth_render::ShapedSpan>>,
}

impl Span {
    /// Scale line metrics, advances and cached glyph positions in logical pixels.
    pub fn scaled(&self, factor: f32) -> Span {
        if factor == 1.0 {
            return self.clone();
        }
        // The painter reads offsets directly, without reconstructing them from advances.
        // Keep the original run intact for the next zoom level.
        let shaped = self.shaped.as_ref().map(|run| {
            let mut scaled = (**run).clone();
            for glyph in &mut scaled.glyphs {
                glyph.x *= factor;
                glyph.y *= factor;
            }
            Arc::new(scaled)
        });
        Span {
            line: TextLine {
                above: self.line.above * factor,
                below: self.line.below * factor,
            },
            rise: self.rise * factor,
            row_size: self.row_size * factor,
            start: self.start,
            advances: self
                .advances
                .iter()
                .map(|a| a * factor)
                .collect::<Vec<_>>()
                .into(),
            lead_shift: self.lead_shift * factor,
            rtl: self.rtl,
            preedit: self.preedit,
            source: self.source,
            jumps: self.jumps.clone(),
            shaped,
        }
    }

    /// Returns the canonical `(row_baseline, row_font_size)` of the visual line containing
    /// this span, cancelling out superscript/subscript `rise` and inline script/code scaling.
    pub fn row_geometry(&self, item_baseline: f32) -> (f32, f32) {
        (item_baseline + self.rise, self.row_size)
    }

    /// Returns the exact `(top, bottom)` vertical bounds of this span's visual line in block
    /// coordinates.
    pub fn line_bounds(&self, item_baseline: f32) -> (f32, f32) {
        (
            item_baseline - self.line.above,
            item_baseline + self.line.below,
        )
    }

    /// Hit-tests a local horizontal offset `x_from_left` (`x - item_x`) against extended
    /// grapheme cluster boundaries in `text`, returning a cluster-aligned character index
    /// in `0..=self.advances.len()`.
    pub fn cluster_at_x(&self, text: &str, x_from_left: f32) -> usize {
        use unicode_segmentation::UnicodeSegmentation;
        let width: f32 = self.advances.iter().sum();
        let x_in_span = if self.rtl {
            width - x_from_left
        } else {
            x_from_left
        };
        let mut pen = 0.0;
        let mut ci = 0usize;
        for grapheme in text.graphemes(true) {
            let count = grapheme.chars().count();
            let end = (ci + count).min(self.advances.len());
            let w: f32 = self.advances[ci..end].iter().sum();
            if x_in_span < pen + w * 0.5 {
                return ci;
            }
            pen += w;
            ci = end;
        }
        self.advances.len()
    }

    /// Snaps a character index `k` to the start of its enclosing extended grapheme cluster
    /// (or `self.advances.len()` when at/past the end of the span).
    pub fn snap_char_to_cluster(&self, text: &str, k: usize) -> usize {
        use unicode_segmentation::UnicodeSegmentation;
        let len = self.advances.len();
        if k == 0 || k >= len {
            return k.min(len);
        }
        let mut ci = 0usize;
        for grapheme in text.graphemes(true) {
            let next = (ci + grapheme.chars().count()).min(len);
            if k < next {
                return ci;
            }
            ci = next;
        }
        len
    }

    /// Visual X coordinate of character index `k` after snapping to the enclosing extended
    /// grapheme cluster boundary.
    pub fn cluster_x_at(&self, text: &str, k: usize) -> f32 {
        self.x_at(self.snap_char_to_cluster(text, k))
    }

    /// 源码中第 `k` 个字符边界在文字段中的视觉横坐标。
    pub fn x_at(&self, k: usize) -> f32 {
        let k = k.min(self.advances.len());
        if self.rtl {
            self.advances[k..].iter().sum()
        } else {
            self.advances[..k].iter().sum()
        }
    }

    /// 选区在本段里覆盖的视觉区间。
    pub fn visual_range(&self, a: usize, b: usize) -> (f32, f32) {
        let (a, b) = (self.x_at(a), self.x_at(b));
        (a.min(b), a.max(b))
    }

    /// 第 `k` 个字（`k` 可以等于字数，即末尾）在原文中的位置，`text` 是这一段的文字。
    pub fn source_of(&self, text: &str, k: usize) -> Option<usize> {
        let at = self.source? as usize;
        let (from, base) = self
            .jumps
            .iter()
            .flat_map(|j| j.iter())
            .rev()
            .find(|&&(i, _)| i as usize <= k)
            .map_or((0, 0), |&(i, d)| (i as usize, d as usize));
        // 建立行框时通常只需要整段的末端。跳转点之后的偏移仍逐字换算。
        if from == 0 && k == self.advances.len() && (k >= text.len() || k >= text.chars().count()) {
            return Some(at + base + text.len());
        }
        let bytes: usize = text
            .chars()
            .skip(from)
            .take(k - from)
            .map(char::len_utf8)
            .sum();
        Some(at + base + bytes)
    }

    /// 原文位置在 `source`（相对顶层块）之前的字有几个：选区的两端换成这一段里的字。
    pub fn chars_before(&self, text: &str, source: usize) -> usize {
        match self.char_at_source(text, source) {
            Some(k) if self.source_of(text, k).is_some_and(|s| s < source) => {
                (k + 1).min(self.advances.len())
            }
            Some(k) => k,
            None => 0,
        }
    }

    /// 原文位置 `source`（相对顶层块）落在第几个字之前：取原文位置不超过它的最后一个字；
    /// 比第一个字还靠前时为 `None`。
    pub fn char_at_source(&self, text: &str, source: usize) -> Option<usize> {
        let at = self.source? as usize;
        if at > source {
            return None;
        }
        let jumps = self.jumps.as_deref().map(Vec::as_slice).unwrap_or_default();
        let (mut next, mut pos) = (0, at);
        for (k, c) in text.chars().enumerate() {
            // 被折叠的软换行和行内标记不占字宽。跳过它们前的字尾仍是同一个插入点。
            let previous_end = pos;
            while let Some(&(i, d)) = jumps.get(next)
                && i as usize <= k
            {
                pos = at + d as usize;
                next += 1;
            }
            // 第一个字的位置就是 `at`，不超过 `source`，所以这里的 `k` 至少是 1。
            if pos > source {
                return Some(if previous_end <= source {
                    k
                } else {
                    k.saturating_sub(1)
                });
            }
            pos += c.len_utf8();
        }
        let count = self.advances.len();
        Some(if pos <= source {
            count
        } else {
            count.saturating_sub(1)
        })
    }
}

mod item;
pub use item::Item;
pub mod paint;

impl Item {
    /// 返回宽 `width`（逻辑像素）的线 `strokes` 组成的一项；`rect` 取所有线段的包围盒，
    /// 四周加上一半线宽。
    pub fn path(strokes: Vec<Stroke>, width: f32, color: Color) -> Item {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut grow = |x: f32, y: f32, r: f32| {
            (x0, y0, x1, y1) = (x0.min(x - r), y0.min(y - r), x1.max(x + r), y1.max(y + r));
        };
        for &stroke in &strokes {
            match stroke {
                Stroke::Line(ax, ay, bx, by) => {
                    grow(ax, ay, 0.0);
                    grow(bx, by, 0.0);
                }
                Stroke::Circle(cx, cy, r) | Stroke::Arc(cx, cy, r, ..) => grow(cx, cy, r),
            }
        }
        let half = width / 2.0;
        Item::Path {
            rect: Rect::new(x0 - half, y0 - half, x1 - x0 + width, y1 - y0 + width),
            strokes: strokes.into(),
            width,
            color,
        }
    }

    /// 返回填色的凸多边形 `points` 组成的一项；`rect` 取各点的包围盒。
    pub fn polygon(points: Vec<(f32, f32)>, color: Color) -> Item {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in &points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        Item::Polygon {
            rect: Rect::new(x0, y0, x1 - x0, y1 - y0),
            points: points.into(),
            color,
        }
    }
}

/// 排版时的上下文。
pub struct Cx<'a, 'f> {
    /// 已解析的排版参数。
    pub style: &'a plinth_theme::TypesetStyle,
    /// 量字宽、查字体度量的轻量测量视图。
    pub fonts: &'a mut FontMeasurer<'f>,
    /// 正文字号（逻辑像素），标题、代码按它缩放。
    pub base: f32,
    /// 正文行高倍数（默认为 [`BODY_LINE`]）。
    pub line_height: f32,
    /// 段落间距倍数（em，默认为 [`PARAGRAPH_GAP`]）。
    pub paragraph_gap: f32,
    /// 顶层纯文本段落首行缩进倍数（em，默认为 `0.0`）。
    pub first_line_indent: f32,
    /// Markdown 正文与块级容器的文字方向（自动 / LTR / RTL）。
    pub text_direction: TextDirection,
    /// 正文字间距（em），默认 0。
    pub letter_spacing: f32,
    /// 正文字重覆盖（如 `350` / `400` / `450`）；为空时保持默认常规体。
    pub body_weight: Option<u16>,
    /// 返回语法标记对应的颜色，用于代码的高亮。
    pub token: &'a dyn Fn(TokenKind) -> Color,
    /// 可选的完整语法样式回调（颜色 + 粗体/斜体）；为空时回退到 [`Self::token`]。
    pub token_style: Option<&'a dyn Fn(TokenKind) -> (Color, Faux)>,
    /// 编辑区的底色，图的填充色由它与强调色混合得到。
    pub surface: Color,
    /// 强调色。
    pub accent: Color,
    /// 由配色推出的排版颜色。
    pub colors: Colors,
    /// 是否深色主题。
    pub dark: bool,
    /// 已读好的图片，按路径查。
    pub images: &'a dyn ImageMetrics,
    /// 返回图片地址对应的本地文件；不显示该图片时返回 `None`。
    pub image_path: &'a dyn Fn(&str) -> Option<PathBuf>,
    /// Explicit fallback to show when an expected offline image file cannot be rendered.
    pub missing_image: Option<&'a str>,
    /// 排版时遇到、还没读过的图片：本地路径和文件里写的地址。
    pub wanted: Vec<(PathBuf, String)>,
    /// 跨次排版留着的排版缓存。
    pub memo: &'a mut Memo,
    /// 点过、和原来开合相反的折叠块（见 `details_id`）。
    pub toggled: &'a HashSet<u64>,
    /// 正在排的块的文字（见 [`LaidBlock::text`]）和它的字符数。
    pub text: String,
    /// `text` 的字符数。
    pub chars: usize,
    /// 可编辑的预览中，正在排的顶层块里光标所在的叶子块：显示原文，见 [`Raw`]。
    pub raw: Option<Raw>,
    /// 当前顶层块若打开了顶部源码抽屉，记录抽屉原文与范围。
    pub drawer: Option<SourceDrawerInput>,
    /// 是否正在排版 YAML 属性面板（属性面板内部不产生源码抽屉按钮）。
    pub in_property_panel: bool,
    /// 光标所在的表格里显示原文的那一格，见 `Cx::live_cell`；排这张表时取走。
    pub cell: Option<LiveCell>,
    /// 这一块中是否排入了输入法组字（[`Raw::preedit`]）；为真时，绘制光标时不再重复绘制组字文字。
    pub preedit: bool,
    /// 代码块是否在左侧显示从 1 起的行号。
    pub line_numbers: bool,
    /// 代码行中真实制表符的显示列宽，沿用文档的制表位。
    pub code_tab_width: usize,
    /// mermaid 图的高度上限（逻辑像素），不限时为无穷大。
    pub tall: f32,
    /// Whether wide elements can scroll independently in this view.
    pub horizontal_scroll: bool,
    /// 当前表格块自定义的各列宽度覆盖值（逻辑像素），未覆盖或列数不匹配时为 `None`。
    pub table_widths: Option<&'a [f32]>,
    /// Optional resolver for embedded Obsidian Bases (```` ```base ```` & `![[...base]]`).
    pub base_embeds: Option<&'a dyn BaseEmbedResolver>,
    /// 当前顶层块是文中第几个内容相同的块（从 0 起），见 `Cx::toggle_id`。
    pub repeat: u32,
    /// 当前顶层块中各开合标识出现的次数，见 `Cx::toggle_id`。
    pub toggles: HashMap<u64, u32>,
    /// 展开 Mermaid 源码抽屉期间临时固定的开合标识（避免编辑修改哈希导致图重新折叠）。
    pub mermaid_toggle_override: Option<u64>,
}

/// 块里文字继承的样式：颜色和嵌套深度。
#[derive(Clone, Copy)]
pub struct Env {
    /// 文字颜色，标题、链接会另外覆盖。
    pub color: Color,
    /// 嵌套深度（列表、引用各算一层），决定项目符号的形状和块引用里外边距是否紧凑。
    pub depth: usize,
    /// 已勾选任务项的首段文字是否附加删除线。
    pub strike: bool,
    /// 是否允许顶层纯文本段落使用首行缩进（进入容器或脚注时置 `false`）。
    pub allow_first_line_indent: bool,
    /// 是否处于列表项内（决定是否应用列表独立行高与字间距）。
    pub in_list: bool,
}

/// 一段行内文字的样式。
#[derive(Clone, Copy)]
struct Para {
    font: FontKind,
    weight: Option<u16>,
    /// 字号（逻辑像素）。
    size: f32,
    /// 是否加粗（行内代码不加粗）。
    bold: bool,
    /// 是否附加删除线（如已勾选任务项自身文字）。
    strike: bool,
    color: Color,
    /// 行高与字号之比。
    line: f32,
    /// 独立字间距（em）；为空时继承 [`Cx::letter_spacing`]。
    letter_spacing: Option<f32>,
    align: Align,
    /// 实时编辑块中保留纯空格文字段，保证空格能推动光标且可命中。
    keep_spaces: bool,
    /// 首行缩进（逻辑像素；仅顶层纯文本段落非零）。
    first_line_indent: f32,
    /// 该段文字的基准排向（自动 / LTR / RTL）。
    direction: TextDirection,
    /// 顶层左对齐段落行首的行内代码只将底色内边距向左溢出，首个可见字形对齐版心。
    flush_leading_code: bool,
}

/// 排版引擎使用的双向文本基准方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextDirection {
    /// 按段落首强方向字符自动判断。
    #[default]
    Auto,
    /// 强制从左到右（LTR）。
    Ltr,
    /// 强制从右到左（RTL），并镜像块级缩进与引用/列表标线。
    Rtl,
}

/// 代码块里一行的排法。
#[derive(Clone, Copy)]
struct Row {
    /// 一行最宽多少（逻辑像素），再宽就折。
    room: f32,
    /// 字号（逻辑像素）。
    size: f32,
    /// 行高（逻辑像素）。
    line_h: f32,
    /// 基线以上的高度（逻辑像素）。
    ascent: f32,
    /// 基线以下的深度（逻辑像素）。
    descent: f32,
}

impl Row {
    fn line(self) -> TextLine {
        let above = (self.line_h - self.ascent - self.descent) * 0.5 + self.ascent;
        TextLine {
            above,
            below: self.line_h - above,
        }
    }
}

/// 排一段行内文字的结果。
#[derive(Default, Clone, Copy)]
pub struct Flow {
    /// 占用的高度（逻辑像素）。
    pub height: f32,
    /// 第一行的基线（逻辑像素，相对 `y`）；没有文字时为 `None`。
    first_baseline: Option<f32>,
    /// Override baseline for list/container markers when the first line holds only tall images.
    first_marker_baseline: Option<f32>,
}

#[derive(Clone, Copy)]
enum BlockMode<'a> {
    Normal,
    Checked,
    Revealed {
        clean_blocks: &'a [Block],
        caret: Option<usize>,
    },
}

/// 正文行框的上下沿由字体度量和行距共同决定，基线相对行顶。
#[derive(Clone, Copy)]
pub struct TextLine {
    /// 基线上方的空间。
    pub above: f32,
    /// 基线下方的空间。
    pub below: f32,
}

impl TextLine {
    fn new(ascent: f32, descent: f32, line_height: f32) -> Self {
        let leading = ((line_height - ascent - descent) * 0.5).max(0.0);
        Self {
            above: ascent + leading,
            below: descent + leading,
        }
    }

    /// 含上下行距的完整行高。
    pub fn height(self) -> f32 {
        self.above + self.below
    }
}

impl Flow {
    /// Baseline for aligning list markers (`first_marker_baseline.or(first_baseline)`).
    pub(crate) fn marker_baseline(self) -> Option<f32> {
        self.first_marker_baseline.or(self.first_baseline)
    }
}

impl Cx<'_, '_> {
    fn blocks(
        &mut self,
        blocks: &[Block],
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        self.block_sequence(blocks, x, y, width, env, out, BlockMode::Normal)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(crate) fn list_item_blocks(
        &mut self,
        blocks: &[Block],
        checked: bool,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        let done_strike = self
            .style
            .checkbox
            .done_strike
            .unwrap_or(out.options.task_strikethrough);
        let mode = if checked {
            if done_strike {
                BlockMode::Checked
            } else {
                BlockMode::Normal
            }
        } else {
            BlockMode::Normal
        };
        self.block_sequence(blocks, x, y, width, env, out, mode)
    }

    /// 标记显露与任务完成态只影响文字。子块的边界、首基线与高度沿用同一套计算。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn block_sequence(
        &mut self,
        blocks: &[Block],
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
        mode: BlockMode<'_>,
    ) -> Flow {
        let mut top = y;
        let mut result = Flow::default();
        let mut below: Option<f32> = None;
        let has_rows = !out.blank_slots.is_empty() && !matches!(mode, BlockMode::Revealed { .. });
        let line = if has_rows {
            self.body_line().height()
        } else {
            0.
        };
        for (index, block) in blocks.iter().enumerate() {
            let (before, after) = themed_margins(
                block,
                self.base,
                self.paragraph_gap,
                env.depth > 0,
                self.style,
            );
            if let Some(prev) = below {
                let gap = if has_rows && env.in_list {
                    block.list_gap_anchor().and_then(|at| {
                        // 空段已经含有前后正文段距。标题与子列表各自只补超出正文的部分。
                        let body = self.base * self.paragraph_gap;
                        let above = (prev - body).max(0.);
                        let below = (before - body).max(0.);
                        out.list_gap(at, x, top + above)
                            .map(|height| above + height + below)
                    })
                } else {
                    None
                };
                top += gap.unwrap_or_else(|| prev.max(before));
            }
            let laid = match (mode, block) {
                (
                    BlockMode::Revealed {
                        clean_blocks,
                        caret,
                    },
                    Block::Paragraph(inline),
                ) => {
                    out.anchors
                        .extend(inline.ids.iter().map(|id| (id.clone(), top)));
                    let para = self.paragraph_para(inline, env, true);
                    let clean = (clean_blocks.len() == blocks.len())
                        .then(|| clean_blocks.get(index))
                        .flatten();
                    if let (Some(caret), Some(Block::Paragraph(clean_inline))) = (caret, clean)
                        && (inline.text != clean_inline.text || inline.runs != clean_inline.runs)
                    {
                        let clean_para = self.paragraph_para(clean_inline, env, false);
                        let pins =
                            self.clean_upstream_breaks(clean_inline, width, clean_para, caret);
                        if !pins.is_empty() {
                            self.flow_pinned(inline, x, top, width, para, &pins, &mut out.items)
                        } else {
                            self.flow(inline, x, top, width, para, &mut out.items)
                        }
                    } else {
                        self.flow(inline, x, top, width, para, &mut out.items)
                    }
                }
                (
                    BlockMode::Revealed {
                        clean_blocks,
                        caret,
                    },
                    Block::Heading(level, inline),
                ) => {
                    out.anchors
                        .extend(inline.ids.iter().map(|id| (id.clone(), top)));
                    let clean = (clean_blocks.len() == blocks.len())
                        .then(|| clean_blocks.get(index))
                        .flatten();
                    let clean_heading = match (caret, clean) {
                        (Some(caret), Some(Block::Heading(clean_lvl, clean_inline)))
                            if *clean_lvl == *level
                                && (inline.text != clean_inline.text
                                    || inline.runs != clean_inline.runs) =>
                        {
                            Some((clean_inline, caret))
                        }
                        _ => None,
                    };
                    self.heading_live(*level, inline, clean_heading, x, top, width, env, out)
                }
                (BlockMode::Checked, Block::Paragraph(_)) if index == 0 => {
                    let checked = Env {
                        color: self
                            .colors
                            .elements
                            .checkbox_done_text
                            .unwrap_or(self.colors.muted),
                        strike: true,
                        ..env
                    };
                    self.block(block, x, top, width, checked, out)
                }
                _ => self.block(block, x, top, width, env, out),
            };
            if result.first_baseline.is_none() {
                result.first_baseline = laid.first_baseline;
                result.first_marker_baseline = laid.first_marker_baseline;
            }
            top += laid.height;
            let (extra, adjacent) = if has_rows {
                out.continuation(block, blocks.get(index + 1), x, top, line)
            } else {
                (0., false)
            };
            top += extra;
            below = (!adjacent).then_some(after);
        }
        result.height = top - y;
        result
    }

    /// 排一个块，左上角在 `(x, y)`、宽 `width`（逻辑像素），要画的项追加到 `out`。
    ///
    /// 返回块的高度和第一行的基线（相对 `y`）。
    pub fn block(
        &mut self,
        block: &Block,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        let base = self.base;
        match self.raw_state(block, out.options.mermaid_enabled) {
            RawState::Laid => {}
            RawState::Show => return self.raw_with_preview(block, x, y, width, env, out),
            RawState::Reveal {
                leading_blanks,
                blocks,
                clean_blocks,
                caret,
                trailing,
            } => {
                let lead = self.leading_quote_blanks(&leading_blanks, x, y, env, out);
                let raw = self.raw.take();
                let previous = std::mem::replace(&mut out.revealing, true);
                let mut body = self.block_sequence(
                    &blocks,
                    x,
                    y + lead.height,
                    width,
                    env,
                    out,
                    BlockMode::Revealed {
                        clean_blocks: &clean_blocks,
                        caret,
                    },
                );
                out.revealing = previous;
                self.raw = raw;
                body.height += lead.height;
                body.first_baseline = lead.first_baseline.or(body.first_baseline);
                let extra = self.blank_line(trailing, x, y + body.height, width, out);
                out.editing_blank_height += extra;
                body.height += extra;
                return body;
            }
            RawState::Skip => {
                return Flow::default();
            }
            RawState::Rule => return self.raw_rule(x, y, width, env, out),
        }
        let shift_after = (!matches!(
            block,
            Block::Quote(..)
                | Block::List(..)
                | Block::Table(..)
                | Block::Footnote(..)
                | Block::Details { .. }
        ))
        .then(|| {
            self.raw
                .as_ref()
                .filter(|r| r.done)
                .map(|r| r.source_delta)
                .filter(|&d| d != 0)
        })
        .flatten();
        let first_item = out.items.len();
        if let Block::Paragraph(inline) | Block::Heading(_, inline) = block {
            out.anchors
                .extend(inline.ids.iter().map(|id| (id.clone(), y)));
        }
        let mut flow = match block {
            Block::Paragraph(inline) => {
                if self.base_embeds.is_some()
                    && inline.images.len() == 1
                    && inline.text.trim() == "\u{FFFC}"
                    && let Some((target, view_name)) =
                        plinth_markdown::base::parse_base_embed_url(&inline.images[0].url)
                    && let Some(flow) =
                        self.base_embed_file(&target, view_name.as_deref(), x, y, width, out)
                {
                    flow
                } else {
                    let para = self.paragraph_para(inline, env, out.revealing);
                    self.flow(inline, x, y, width, para, &mut out.items)
                }
            }
            Block::Heading(level, inline) => self.heading(*level, inline, x, y, width, env, out),
            Block::Code {
                lang,
                text,
                map,
                fence,
            } => {
                if lang.eq_ignore_ascii_case("base")
                    && let Some(flow) = self.base_embed_inline(text, x, y, width, out)
                {
                    flow
                } else {
                    let fence = fence.and_then(|f| u32::try_from(f).ok());
                    let diagram = (out.options.mermaid_enabled && lang == "mermaid")
                        .then(|| self.diagram(text, fence, (x, y), width, env, out))
                        .flatten();
                    diagram.unwrap_or_else(|| self.code(lang, text, map, fence, x, y, width, out))
                }
            }
            Block::Quote(alert, blocks) => self.quote(*alert, blocks, x, y, width, env, out),
            Block::List(start, items) => self.list(*start, items, x, y, width, env, out),
            Block::Table(aligns, rows, head) => {
                let record = env.depth == 0 && x == 0.0 && y == 0.0;
                self.table(aligns, rows, *head, x, y, width, env, record, out)
            }
            Block::Math(tex, source) => self.math_block(tex, *source, x, y, width, env, out),
            Block::Rule(at) => {
                let h = self.style.hr_height;
                out.items.push(Item::Fill {
                    rect: Rect::new(x, y, width, h),
                    color: self.colors.elements.hr.unwrap_or(self.colors.border),
                    radius: 0.0,
                });
                // 分隔线上没有文字：点击分隔线及其上下各半个外边距时，光标移到它的原文处。
                if let Some(at) = at.and_then(|a| u32::try_from(a).ok()) {
                    let reach = base * self.style.hr_margin.unwrap_or(0.625) / 2.0;
                    out.items.push(Item::Spot {
                        rect: Rect::new(x, y - reach, width, h + reach * 2.0),
                        at: (self.chars, at),
                    });
                }
                Flow {
                    height: h,
                    ..Flow::default()
                }
            }
            Block::Footnote(label, blocks) => {
                let env = Env {
                    color: self.colors.muted,
                    strike: false,
                    allow_first_line_indent: false,
                    ..env
                };
                let indent = base_list_indent(base, self.style);
                // 正文里的编号链到这里（见 `plinth_markdown` 的脚注引用）。
                out.anchors.push((format!("fn-{label}"), y));
                let rtl = self.text_direction == TextDirection::Rtl;
                let flow = self.blocks(
                    blocks,
                    if rtl { x } else { x + indent },
                    y,
                    width - indent,
                    env,
                    out,
                );
                let marker = format!("{label}.");
                let edge = if rtl { x + width - indent } else { x + indent };
                out.items.push(self.marker(
                    &marker,
                    edge,
                    rtl,
                    y,
                    flow.marker_baseline(),
                    env.color,
                ));
                flow
            }
            Block::Details {
                open,
                summary,
                blocks,
            } => {
                let id = self.toggle_id(details_id(block));
                self.details(id, *open, summary, blocks, x, y, width, env, out)
            }
        };
        if let Some(delta) = shift_after {
            for item in &mut out.items[first_item..] {
                item.shift_source(delta);
            }
        }
        if self.drawer.is_some() {
            flow.height +=
                self.place_image_drawer(out, first_item, (x, y + flow.height, width), false);
        }
        flow
    }

    /// 块文字（[`Cx::text`]）里一段（段落、单元格、代码的一行）结束：接一个换行。
    pub fn end_paragraph(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
            self.chars += 1;
        }
    }

    /// 在内容边缘 `edge` 的外侧画列表记号（LTR 位于左侧右对齐，RTL 位于右侧左对齐），基线和内容第一行对齐。
    fn marker(
        &mut self,
        marker: &str,
        edge: f32,
        rtl: bool,
        y: f32,
        baseline: Option<f32>,
        color: Color,
    ) -> Item {
        let size = self.base;
        let baseline = baseline.unwrap_or_else(|| y + self.body_line().above);
        let gap = size * 0.35;
        let width = self.fonts.measure(FontKind::Body, size, marker);
        Item::Text {
            x: if rtl { edge + gap } else { edge - gap - width },
            baseline,
            text: marker.into(),
            font: FontKind::Body,
            faux: Faux::default(),
            size,
            color,
            span: None,
        }
    }

    /// 格式化有序列表序号文本。
    pub(crate) fn format_ordered_marker(index: u64, fmt: plinth_theme::ListNumberFormat) -> String {
        match fmt {
            plinth_theme::ListNumberFormat::Dot => format!("{index}."),
            plinth_theme::ListNumberFormat::Paren => format!("{index})"),
            plinth_theme::ListNumberFormat::ZeroPad => format!("{index:02}."),
        }
    }

    /// 按主题配置生成有序列表序号绘制项（供 `Cx::list` 与 `patch_list` 共用）。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(crate) fn ordered_marker_item(
        &mut self,
        index: u64,
        edge: f32,
        rtl: bool,
        y: f32,
        baseline: Option<f32>,
        fallback_color: Color,
    ) -> Item {
        let marker = Self::format_ordered_marker(index, self.style.list_ordered_format);
        let font = match self.style.list_ordered_font {
            plinth_theme::ListNumberFont::Body => FontKind::Body,
            plinth_theme::ListNumberFont::Mono => FontKind::Mono,
            plinth_theme::ListNumberFont::Heading => FontKind::Heading,
        };
        let size = self.base * self.style.list_ordered_scale;
        let weight = self.style.list_ordered_weight;
        let faux = Faux {
            bold: weight.is_some_and(|w| w >= 600),
            italic: false,
            weight,
        };
        let color = self
            .colors
            .elements
            .list_ordered_marker
            .or(self.colors.elements.list_marker)
            .unwrap_or(fallback_color);
        let baseline = baseline.unwrap_or_else(|| y + self.body_line().above);
        let gap = self.base * 0.35;
        let width = self.fonts.measure(font, size, &marker);
        Item::Text {
            x: if rtl { edge + gap } else { edge - gap - width },
            baseline,
            text: marker.into(),
            font,
            faux,
            size,
            color,
            span: None,
        }
    }

    /// 按主题配置计算任务列表复选框矩形（供 `Cx::list` 与 `patch_list` 共用）。
    pub(crate) fn checkbox_rect(
        &self,
        marker_edge: f32,
        rtl: bool,
        top: f32,
        baseline: Option<f32>,
    ) -> Rect {
        let base = self.base;
        let size = (base * self.style.checkbox.size).round();
        let line_mid = baseline.map_or(top + base * 0.75, |b| b - base * 0.35);
        let check_x = if rtl {
            marker_edge + base * 0.55
        } else {
            marker_edge - size - base * 0.55
        };
        Rect::new(check_x, line_mid - size / 2.0, size, size)
    }

    /// 计算列表内容缩进；有序列表会为最大序号预留足够宽度，避免零填充或等宽序号被左裁剪。
    pub fn list_indent(&mut self, start: Option<u64>, len: usize) -> f32 {
        let base_indent = base_list_indent(self.base, self.style);
        let Some(first) = start else {
            return base_indent;
        };
        let last = first.saturating_add(len.saturating_sub(1) as u64);
        let marker = Self::format_ordered_marker(last, self.style.list_ordered_format);
        let font = match self.style.list_ordered_font {
            plinth_theme::ListNumberFont::Body => FontKind::Body,
            plinth_theme::ListNumberFont::Mono => FontKind::Mono,
            plinth_theme::ListNumberFont::Heading => FontKind::Heading,
        };
        let size = self.base * self.style.list_ordered_scale;
        let width = self.fonts.measure(font, size, &marker);
        base_indent.max(width + self.base * 0.45)
    }

    pub(crate) fn layout_list_item(
        &mut self,
        item: &ListItem,
        index: usize,
        start: Option<u64>,
        geom: ListItemGeometry,
        env: Env,
        out: &mut Out,
    ) -> ListItemLayout {
        let inner = Env {
            depth: env.depth + 1,
            strike: false,
            allow_first_line_indent: false,
            in_list: true,
            ..env
        };
        let was_done = self.raw.as_ref().is_some_and(|r| r.done);
        // 记号之后没有空格的空项：记号按文字排在列表的左边缘，不画圆点和序号。
        let bare = item.bare
            || self
                .raw
                .as_mut()
                .is_some_and(|raw| raw.reveal_bare_list_marker(item));
        let (item_x, item_room) = if bare {
            (geom.x, geom.width)
        } else {
            (geom.content_x, geom.room)
        };
        let previous_blank = self.raw.as_mut().and_then(|raw| {
            let previous = raw.blank_origin;
            if let Some(prefix) = raw.list_blank_prefix(item) {
                raw.blank_origin = Some((prefix, item_x));
            }
            previous
        });
        // 编辑宿主把尚未确认的方括号纳入正文叶子。只在这个列表项收起勾选框，
        // 使原文、输入法组字和圆点一起排版，已勾选样式也等确认后再应用。
        let task = item.task.filter(|_| {
            !self.raw.as_ref().is_some_and(|raw| {
                !raw.done && raw.leaf.start == item.task_source && raw.leaf.len() == 3
            })
        });
        let flow = self.list_item_blocks(
            &item.blocks,
            task == Some(true),
            item_x,
            geom.top,
            item_room,
            inner,
            out,
        );
        // 离开当前项时还原外层缩进。顶层列表的旧值也可能为 None。
        if let Some(raw) = self.raw.as_mut() {
            raw.blank_origin = previous_blank;
        }
        let now_done = self.raw.as_ref().is_some_and(|r| r.done);
        let consumed_live = !was_done && now_done;
        let raw_shows_marker = consumed_live
            && item.task.is_none()
            && self.raw.as_ref().is_some_and(|raw| {
                block::raw_shows_list_marker(raw, &item.blocks, start.is_some())
            });
        let marker_shift = if was_done {
            self.raw.as_ref().map_or(0, |r| r.source_delta)
        } else {
            0
        };
        let shift_u32 = |raw_offset: usize| {
            u32::try_from((raw_offset as isize + marker_shift).max(0)).unwrap_or(u32::MAX)
        };
        let item_source = item
            .meta
            .as_ref()
            .map(|m| m.range.start)
            .or_else(|| block::first_block_source(&item.blocks))
            .map(shift_u32);
        let baseline = flow.marker_baseline();
        match (task, start) {
            _ if bare || raw_shows_marker => {}
            (Some(checked), _) => {
                let rect = self.checkbox_rect(geom.marker_edge, geom.rtl, geom.top, baseline);
                out.items.push(Item::Check {
                    rect,
                    checked,
                    source: shift_u32(item.task_source),
                });
            }
            (None, Some(start)) => {
                let marker = self.ordered_marker_item(
                    start + index as u64,
                    geom.marker_edge,
                    geom.rtl,
                    geom.top,
                    baseline,
                    env.color,
                );
                out.items.push(match item_source {
                    Some(source) => Item::Marker {
                        source,
                        inner: Box::new(marker),
                    },
                    None => marker,
                });
            }
            (None, None) => {
                let marker_start = out.items.len();
                self.bullet(
                    geom.marker_edge,
                    geom.rtl,
                    geom.top,
                    baseline,
                    env,
                    &mut out.items,
                );
                if let Some(source) = item_source {
                    for slot in &mut out.items[marker_start..] {
                        let inner = std::mem::replace(
                            slot,
                            Item::Fill {
                                rect: Rect::default(),
                                color: env.color,
                                radius: 0.0,
                            },
                        );
                        *slot = Item::Marker {
                            source,
                            inner: Box::new(inner),
                        };
                    }
                }
            }
        }
        // 空的一项也占一行。
        let height = self.item_height(item, flow.height);
        ListItemLayout {
            flow,
            height,
            consumed_live,
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn list(
        &mut self,
        start: Option<u64>,
        items: &[ListItem],
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        let base = self.base;
        let rtl = self.text_direction == TextDirection::Rtl;
        let indent = self.list_indent(start, items.len());
        let list_gap = self.style.list_gap.unwrap_or(self.paragraph_gap);
        let content_x = if rtl { x } else { x + indent };
        let marker_edge = if rtl { x + width - indent } else { content_x };
        let room = (width - indent).max(1.0);
        let record = env.depth == 0
            && x == 0.0
            && y == 0.0
            && items.len() >= block::HUGE_LIST_ITEMS
            && out.items.is_empty();
        let mut entries = if record {
            Vec::with_capacity(items.len())
        } else {
            Vec::new()
        };
        let mut live_item = None;
        let mut top = y;
        let mut first_baseline = None;
        let mut first_marker_baseline = None;
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                top += item
                    .meta
                    .as_ref()
                    .and_then(|m| out.list_gap(m.range.start, 0., top))
                    .unwrap_or(base * list_gap);
            }
            let item_top = top;
            let item_start = out.items.len() as u32;
            let tb_start = self.text.len();
            let ch_start = self.chars;
            let laid = self.layout_list_item(
                item,
                i,
                start,
                ListItemGeometry {
                    x,
                    content_x,
                    marker_edge,
                    width,
                    room,
                    top,
                    rtl,
                },
                env,
                out,
            );
            if laid.consumed_live {
                live_item = Some(i);
            }
            if first_baseline.is_none() {
                first_baseline = laid.flow.first_baseline;
                first_marker_baseline = laid.flow.first_marker_baseline;
            }
            top += laid.height;
            if record {
                let fallback_src = entries
                    .last()
                    .map_or(0, |e: &block::ListEntry| e.source_start);
                entries.push(block::ListEntry {
                    items: item_start..out.items.len() as u32,
                    text_bytes: tb_start..self.text.len(),
                    chars: ch_start..self.chars,
                    top: item_top,
                    height: laid.height,
                    source_start: block::first_block_source(&item.blocks).unwrap_or(fallback_src),
                    content_hash: block::list_item_content_hash(item),
                });
            }
        }
        if record
            && out.anchors.is_empty()
            && out.scrolls.is_empty()
            && out.editing_blank_height == 0.0
        {
            let live_delta = self
                .raw
                .as_ref()
                .filter(|r| r.done)
                .map_or(0, |r| r.source_delta);
            out.patch = Some(Box::new(block::PatchIndex::List(block::ListPatch {
                start,
                width,
                base,
                color: env.color,
                live_item,
                live_delta,
                entries,
            })));
        }
        Flow {
            height: top - y,
            first_baseline,
            first_marker_baseline,
        }
    }

    /// 空段、列表标记和普通正文共享同一行框，不逐行取整。
    pub fn body_line(&mut self) -> TextLine {
        let m = self.fonts.metrics(FontKind::Body, self.base);
        TextLine::new(m.ascent, m.descent, self.base * self.line_height)
    }

    fn item_height(&mut self, item: &ListItem, height: f32) -> f32 {
        if item.blocks.is_empty() {
            height.max(self.body_line().height())
        } else {
            height
        }
    }

    /// 仅绘制当前输入行。顶部间距包含已经登记的空段。
    fn blank_line(
        &mut self,
        trailing: Option<usize>,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Out,
    ) -> f32 {
        let Some(source) = trailing else {
            return 0.0;
        };
        let size = self.base;
        let line = self.body_line();
        let line_h = line.height();
        let room = width.max(size);
        let margin = size * self.paragraph_gap;
        let mut gap = ParagraphGap::between(margin, 0.0, margin, line_h);
        if self
            .raw
            .as_ref()
            .and_then(|raw| raw.block.get(..source))
            .is_some_and(|before| {
                plinth_markdown::line_prefix::follows_hard_break(before.bytes().rev())
            })
        {
            gap = gap.continuing();
        }
        let gap = gap.row_top(self.raw.as_ref().map_or(0, |r| r.empty_paragraphs));
        let body_baseline = line.above;
        let line_text = self
            .raw
            .as_ref()
            .and_then(|raw| raw.block.get(source..))
            .map(|rest| {
                rest.split('\n')
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches('\r')
            })
            .unwrap_or("");
        let origin = self.raw.as_ref().and_then(|raw| {
            let (row, prefix, _) = raw.active_blank_row()?;
            if row != source {
                return None;
            }
            raw.blank_origin
                .or_else(|| (prefix > 0).then_some((prefix, x)))
        });
        let (prefix, x) = origin.unwrap_or((0, if line_text.is_empty() { 0.0 } else { x }));
        let chars: Vec<char> = line_text[prefix..]
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();
        let source = u32::try_from(source + prefix).unwrap_or(0);
        let baseline = |top: f32| top + body_baseline;
        let base_top = y + gap;
        if chars.is_empty() {
            out.items.push(Item::Text {
                x,
                baseline: baseline(base_top),
                text: "".into(),
                font: FontKind::Body,
                faux: Faux::default(),
                size,
                color: self.colors.text,
                span: Some(Span {
                    line,
                    rise: 0.0,
                    row_size: size,
                    preedit: false,
                    start: self.chars,
                    advances: Arc::new([]),
                    lead_shift: 0.0,
                    rtl: false,
                    source: Some(source),
                    jumps: None,
                    shaped: None,
                }),
            });
            self.text.push('\n');
            self.chars += 1;
            return gap + line_h;
        }
        let widths = self
            .fonts
            .advances_faux(FontKind::Body, Faux::default(), size, &chars);
        let mut top = base_top;
        let mut pen = 0.0f32;
        let mut run_text = String::new();
        let mut run_adv = Vec::new();
        let mut run_start = self.chars;
        let mut run_source = source;
        let mut byte = 0u32;
        for (i, &c) in chars.iter().enumerate() {
            let w = widths[i];
            if pen + w > room && pen > 0.0 && !run_text.is_empty() {
                out.items.push(Item::Text {
                    x,
                    baseline: baseline(top),
                    text: std::mem::take(&mut run_text).into(),
                    font: FontKind::Body,
                    faux: Faux::default(),
                    size,
                    color: self.colors.text,
                    span: Some(Span {
                        line,
                        rise: 0.0,
                        row_size: size,
                        preedit: false,
                        start: run_start,
                        advances: std::mem::take(&mut run_adv).into(),
                        lead_shift: 0.0,
                        rtl: false,
                        source: Some(run_source),
                        jumps: None,
                        shaped: None,
                    }),
                });
                top += line_h;
                pen = 0.0;
                run_start = self.chars;
                run_source = source + byte;
            }
            if run_text.is_empty() {
                run_start = self.chars;
                run_source = source + byte;
            }
            byte += c.len_utf8() as u32;
            run_text.push(c);
            run_adv.push(w);
            self.text.push(c);
            self.chars += 1;
            pen += w;
        }
        if !run_text.is_empty() {
            out.items.push(Item::Text {
                x,
                baseline: baseline(top),
                text: run_text.into(),
                font: FontKind::Body,
                faux: Faux::default(),
                size,
                color: self.colors.text,
                span: Some(Span {
                    line,
                    rise: 0.0,
                    row_size: size,
                    preedit: false,
                    start: run_start,
                    advances: run_adv.into(),
                    lead_shift: 0.0,
                    rtl: false,
                    source: Some(run_source),
                    jumps: None,
                    shaped: None,
                }),
            });
        }
        self.text.push('\n');
        self.chars += 1;
        gap + (top - base_top) + line_h
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ListItemGeometry {
    pub(crate) x: f32,
    pub(crate) content_x: f32,
    pub(crate) marker_edge: f32,
    pub(crate) width: f32,
    pub(crate) room: f32,
    pub(crate) top: f32,
    pub(crate) rtl: bool,
}

pub(crate) struct ListItemLayout {
    pub(crate) flow: Flow,
    pub(crate) height: f32,
    pub(crate) consumed_live: bool,
}

/// 默认列表缩进倍数（em），与主题未配置 `list_indent` 时一致。
pub const DEFAULT_LIST_INDENT: f32 = 1.5;

/// 计算标准列表缩进（逻辑像素），供排版器与预览交互层共用。
pub fn base_list_indent(base: f32, style: &plinth_theme::TypesetStyle) -> f32 {
    base * style.list_indent.unwrap_or(DEFAULT_LIST_INDENT)
}

/// Vertical rhythm shared by prose, editable blank lines and empty lists.
pub const BODY_LINE: f32 = plinth_theme::TypesetStyle::BUILTIN.line_height;
/// 默认段落间距（em）。
pub const PARAGRAPH_GAP: f32 = plinth_theme::TypesetStyle::BUILTIN.paragraph_gap;

/// 两块之间的自然段距和编辑会话中保留的空段。源码分隔行不占正文行高。
#[derive(Clone, Copy)]
pub struct ParagraphGap {
    prev: f32,
    next: f32,
    body: f32,
    line: f32,
}

impl ParagraphGap {
    /// 前块下边距、后块上边距、正文段距及正文行高。
    pub fn between(prev: f32, next: f32, body: f32, line: f32) -> Self {
        Self {
            prev,
            next,
            body,
            line,
        }
    }

    /// 段内续行贴着上一行，只有末行结束后才折叠与下一块的间距。
    pub fn continuing(self) -> Self {
        Self { prev: 0.0, ..self }
    }

    /// 一段之内的两个断点之间只有行框。
    pub fn within_paragraph(self) -> Self {
        Self::between(0., 0., 0., self.line)
    }

    /// 每个空段都按一行正文参与外边距折叠。
    pub fn height(self, paragraphs: usize) -> f32 {
        match paragraphs.checked_sub(1) {
            None => self.prev.max(self.next),
            Some(last) => self.row_bottom(last) + self.body.max(self.next),
        }
    }

    /// 文末不需要为下一块添加段距。
    pub fn row_bottom(self, index: usize) -> f32 {
        self.row_top(index) + self.line
    }

    /// 第 index 个可编辑段首（从 0 开始）相对于前块底部的位置。
    pub fn row_top(self, index: usize) -> f32 {
        self.prev + index as f32 * (self.line + self.body)
    }
}

/// 块上下的外边距（逻辑像素）。
///
/// 列表项内由后一个子块提供间距，续行仍由段落本身排版。
pub fn margins(block: &Block, base: f32, tight: bool) -> (f32, f32) {
    margins_with(block, base, PARAGRAPH_GAP, tight)
}

/// 同 [`margins`]，使用自定义的段落间距（em）。
pub fn margins_with(block: &Block, base: f32, paragraph_gap: f32, tight: bool) -> (f32, f32) {
    themed_margins(
        block,
        base,
        paragraph_gap,
        tight,
        &plinth_theme::TypesetStyle::BUILTIN,
    )
}

/// 使用已解析主题计算块的上下外边距。
pub fn themed_margins(
    block: &Block,
    base: f32,
    paragraph_gap: f32,
    tight: bool,
    style: &plinth_theme::TypesetStyle,
) -> (f32, f32) {
    let list_gap = style.list_gap.unwrap_or(paragraph_gap);
    match block {
        Block::Paragraph(_) if tight => (base * paragraph_gap, 0.0),
        Block::List(..) if tight => (base * list_gap, 0.0),
        Block::List(..) => (
            base * style.list_margin_top.unwrap_or(0.0),
            base * style.list_margin_bottom.unwrap_or(paragraph_gap),
        ),
        Block::Quote(..) if !tight => (
            base * style.quote_margin_top.unwrap_or(0.0),
            base * style.quote_margin_bottom.unwrap_or(paragraph_gap),
        ),
        Block::Code { lang, .. } if !tight && lang == "mermaid" => (
            base * style.mermaid.margin_top.unwrap_or(0.0),
            base * style.mermaid.margin_bottom.unwrap_or(paragraph_gap),
        ),
        Block::Code { .. } if !tight => (
            base * style.code_margin_top.unwrap_or(0.0),
            base * style.code_margin_bottom.unwrap_or(paragraph_gap),
        ),
        Block::Table(..) if !tight => (
            base * style.table_margin_top.unwrap_or(0.0),
            base * style.table_margin_bottom.unwrap_or(paragraph_gap),
        ),
        Block::Math(..) if !tight => (
            base * style.math.margin_top.unwrap_or(0.0),
            base * style.math.margin_bottom.unwrap_or(paragraph_gap),
        ),
        Block::Heading(level, ..) => {
            let level = usize::from(*level).clamp(1, 6);
            let heading = style.headings[level - 1];
            let default_top = match level {
                1 => 2.35,
                2 => 2.10,
                3 => 1.75,
                4 => 1.40,
                _ => 1.25,
            };
            (
                base * heading.margin_top.unwrap_or(default_top),
                base * heading.margin_bottom.unwrap_or(paragraph_gap),
            )
        }
        Block::Rule(_) => {
            let margin = base * style.hr_margin.unwrap_or(0.625);
            (margin, margin)
        }
        Block::Footnote(..) => (0.0, base * paragraph_gap),
        _ if tight => (base * paragraph_gap, 0.0),
        _ => (0.0, base * paragraph_gap),
    }
}

/// `<summary>` 文本回退锚点的内部前缀，避免与显式 `id` 或标题锚点冲突。
pub const SUMMARY_ANCHOR_PREFIX: &str = "\0summary:";

/// 计算折叠块的内容哈希（供排版与锚点自动展开共用）。
pub fn details_id(block: &Block) -> u64 {
    memo::key(|h| block.hash(h))
}

/// 根据内容哈希、顶层块重复序号与块内出现次序计算统一的开合标识。
pub fn toggle_id_for(base: u64, repeat: u32, n: u32) -> u64 {
    memo::key(|h| (base, repeat, n).hash(h))
}

/// 判断 Mermaid 源码是否能被解析并绘制为受支持的图表。
pub fn is_supported_mermaid(source: &str) -> bool {
    diagram::is_supported(source)
}

/// 返回 Mermaid 源码无法绘制时的本地化原因说明；可正常绘制时返回 `None`。
pub fn mermaid_error_message(source: &str) -> Option<String> {
    diagram::error_message(source)
}

pub(crate) use plinth_markdown::slug;

#[cfg(test)]
mod tests;
