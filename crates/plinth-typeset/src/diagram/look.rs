//! Mermaid 图表的配色、默认几何常数与主题覆盖。

use plinth_render::Color;

use super::rank::Route;
use super::{Cx, Env};

/// 连线的线宽（逻辑像素）：不随缩小的字号变细，图缩小后线条仍保持清晰。
pub(super) const EDGE_WIDTH: f32 = 1.25;
/// 粗连线（`==>`）的线宽（逻辑像素），为普通连线的 2 倍。
pub(super) const EDGE_THICK: f32 = 2.5;

/// 节点矩形的圆角半径（逻辑像素）。
const NODE_RADIUS: f32 = 4.0;
/// 圆角矩形节点（`(…)`）的圆角半径（逻辑像素）。
const ROUND_RADIUS: f32 = 10.0;
/// 子图框的圆角半径（逻辑像素）。
const GROUP_RADIUS: f32 = 8.0;
/// 时序图注释框的基准色（琥珀色），与预览背景色混合后得到注释框的填充色和边框色。
const NOTE_TINT: Color = Color::hex(0xe8b339);

/// 饼图各块、思维导图各分支、Git 提交图各分支的颜色（`0xRRGGBB`），按顺序轮流使用，共 10 种，
/// 更多时从头重复。色值取自 mermaid 默认主题。
const PALETTE: [u32; 10] = [
    0x4e79a7, 0xf28e2b, 0xe15759, 0x76b7b2, 0x59a14f, 0xedc948, 0xb07aa1, 0xff9da7, 0x9c755f,
    0xbab0ac,
];

/// 第 `k` 种轮流使用的颜色，见 [`PALETTE`]。
fn palette(k: usize) -> Color {
    Color::hex(PALETTE[k % PALETTE.len()])
}

/// 图的配色。
///
/// 各颜色由预览的背景色和正文颜色按比例混合得出，不另设色板：深浅主题使用同一组比例，图与
/// 正文的明暗、色调保持一致；子图标题使用强调色。
#[derive(Clone, Copy)]
pub(crate) struct Look {
    /// 节点上的文字颜色。
    pub(super) text: Color,
    /// 连线上的文字颜色：比节点上的文字浅，区分连线说明与节点内容的主次。
    pub(super) soft_text: Color,
    /// 节点的填充色。
    pub(super) fill: Color,
    /// 节点的边框色。
    pub(super) border: Color,
    /// 节点边框宽度。
    pub(super) border_width: f32,
    /// 连线和箭头的颜色。
    pub(super) line: Color,
    /// 子图外的连线文字的底色，即预览的背景色；穿过文字的连线在文字处被底色遮住。
    ///
    /// 子图内的连线文字使用子图的填充色 `group_fill`。
    pub(super) label_bg: Color,
    /// 子图框的填充色；不透明，子图内连线文字的底色与之相同。
    pub(super) group_fill: Color,
    /// 子图框的边框色。
    pub(super) group_border: Color,
    /// 子图标题的颜色。
    pub(super) title: Color,
    /// 时序图注释框的填充色。
    pub(super) note_fill: Color,
    /// 时序图注释框的边框色。
    pub(super) note_border: Color,
    /// 类图、实体关系图方框标题栏的填充色，比节点的填充色略深。
    pub(super) head: Color,
    /// 是否为深色主题：图中按色相区分的颜色（分支、任务状态）与背景混合时据此调整比例。
    pub(super) dark: bool,
    /// 自定义多系列调色板（最多 12 色）。
    pub(super) palette: [Color; 12],
    /// `palette` 中有效颜色数量；`0` 表示使用内置 10 色板。
    pub(super) palette_len: u8,
    /// 矩形节点圆角（逻辑像素）。
    pub(super) node_radius: f32,
    /// 圆角节点圆角（逻辑像素）。
    pub(super) round_radius: f32,
    /// 子图框圆角（逻辑像素）。
    pub(super) group_radius: f32,
    /// 普通连线线宽（逻辑像素）。
    pub(super) edge_width: f32,
    /// 粗连线线宽（逻辑像素）。
    pub(super) edge_thick: f32,
}

impl Look {
    /// 由预览的背景色 `page`、正文颜色 `text`、强调色 `accent` 生成一组颜色；`dark` 表示深色主题。
    ///
    /// 混合比例取自调参：节点底色略深于背景，边框、连线依次加深；深色主题下同样比例的节点底色
    /// 与背景几乎无法区分，因此节点底色和子图填充色混入更多正文颜色。
    fn new(text: Color, page: Color, accent: Color, dark: bool) -> Look {
        let ink = |t: f32| mix(page, text, t);
        Look {
            text,
            soft_text: ink(0.72),
            fill: ink(if dark { 0.07 } else { 0.045 }),
            border: ink(0.2),
            line: ink(0.48),
            label_bg: page,
            group_fill: ink(if dark { 0.03 } else { 0.018 }),
            group_border: ink(0.14),
            title: accent,
            note_fill: mix(page, NOTE_TINT, if dark { 0.16 } else { 0.2 }),
            note_border: mix(page, NOTE_TINT, 0.55),
            head: ink(if dark { 0.13 } else { 0.09 }),
            dark,
            palette: [Color::hex(0); 12],
            palette_len: 0,
            node_radius: NODE_RADIUS,
            round_radius: ROUND_RADIUS,
            group_radius: GROUP_RADIUS,
            border_width: 1.0,
            edge_width: EDGE_WIDTH,
            edge_thick: EDGE_THICK,
        }
    }

    /// 返回第 `k` 种多系列配色（优先使用主题自定义调色板）。
    pub(super) fn palette(&self, k: usize) -> Color {
        if self.palette_len > 0 {
            self.palette[k % usize::from(self.palette_len)]
        } else {
            palette(k)
        }
    }

    /// 连线文字的底色：文字在子图内时为子图的填充色，否则为预览的背景色。
    pub(super) fn behind(&self, route: &Route) -> Color {
        if route.group.is_some() {
            self.group_fill
        } else {
            self.label_bg
        }
    }

    pub(super) fn stroke_color(&self, rgb: [u8; 3]) -> Color {
        let stroke = rgb_color(rgb);
        if self.dark && luma(stroke) < 0.25 {
            mix(stroke, self.text, 0.45)
        } else {
            stroke
        }
    }

    /// 结合 `classDef` / `class` / `style` 的安全颜色覆盖生成单个节点的配色，并确保深浅主题
    /// 下填充色、边框色与文字色保持可读对比度。
    pub(super) fn node_look(&self, style: plinth_markdown::mermaid::NodeStyle) -> Look {
        if style.is_empty() {
            return *self;
        }
        let mut look = *self;
        if let Some(rgb) = style.fill {
            let fill = rgb_color(rgb);
            look.fill = if self.dark {
                mix(
                    self.label_bg,
                    fill,
                    if luma(fill) > 0.45 { 0.34 } else { 0.58 },
                )
            } else {
                mix(self.label_bg, fill, 0.92)
            };
        }
        if let Some(rgb) = style.stroke {
            look.border = self.stroke_color(rgb);
        }
        if let Some(width) = style.stroke_width {
            look.border_width = width;
        }
        let auto_ink = || {
            if luma(look.fill) > 0.55 {
                Color::hex(0x1f1f1f)
            } else {
                Color::hex(0xf5f5f5)
            }
        };
        if let Some(rgb) = style.color {
            let text = rgb_color(rgb);
            look.text = if (luma(text) - luma(look.fill)).abs() < 0.25 {
                auto_ink()
            } else {
                text
            };
        } else if style.fill.is_some() {
            look.text = auto_ink();
        }
        look
    }
}

fn rgb_color([r, g, b]: [u8; 3]) -> Color {
    Color {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: 1.0,
    }
}

fn luma(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// 返回 `a` 与 `b` 按 `t`（0–1，0 为 `a`）线性混合的不透明颜色。
pub(super) fn mix(a: Color, b: Color, t: f32) -> Color {
    let at = |x: f32, y: f32| x + (y - x) * t;
    Color {
        r: at(a.r, b.r),
        g: at(a.g, b.g),
        b: at(a.b, b.b),
        a: 1.0,
    }
}

impl Cx<'_, '_> {
    /// 由正文颜色 `env.color` 和当前主题配置生成图的颜色与几何。
    pub(super) fn look(&self, env: Env, diagram: &plinth_markdown::mermaid::Diagram) -> Look {
        let mut look = Look::new(env.color, self.surface, self.accent, self.dark);
        let style = &self.style.mermaid;
        let colors = &self.colors.elements.mermaid;
        let ink = |t: f32| mix(self.surface, env.color, t);
        match style.preset {
            plinth_theme::MermaidPreset::Clean => {
                if matches!(diagram, plinth_markdown::mermaid::Diagram::Flow(_)) {
                    // 节点底色轻微跟随主题强调色，连线比轮廓更醒目。显式配色仍优先。
                    look.fill = mix(
                        ink(if self.dark { 0.075 } else { 0.016 }),
                        self.accent,
                        if self.dark { 0.055 } else { 0.035 },
                    );
                    look.border = ink(if self.dark { 0.29 } else { 0.17 });
                    look.line = ink(if self.dark { 0.68 } else { 0.67 });
                    look.soft_text = ink(0.86);
                }
            }
            plinth_theme::MermaidPreset::Outline => {
                look.fill = self.surface;
                look.border = ink(0.45);
                look.group_fill = self.surface;
                look.group_border = ink(0.28);
            }
            plinth_theme::MermaidPreset::Filled => {
                look.fill = ink(if self.dark { 0.14 } else { 0.10 });
                look.border = ink(0.12);
                look.head = ink(if self.dark { 0.22 } else { 0.16 });
            }
        }
        if let Some(c) = colors.node_text {
            look.text = c;
        }
        if let Some(c) = colors.edge_label_color {
            look.soft_text = c;
        }
        if let Some(c) = colors.node_fill {
            look.fill = c;
        }
        if let Some(c) = colors.node_border {
            look.border = c;
        }
        if let Some(c) = colors.edge_color {
            look.line = c;
        }
        if let Some(c) = colors.group_fill {
            look.group_fill = c;
        }
        if let Some(c) = colors.group_border {
            look.group_border = c;
        }
        if let Some(c) = colors.group_title {
            look.title = c;
        }
        if let Some(c) = colors.note_fill {
            look.note_fill = c;
        }
        if let Some(c) = colors.note_border {
            look.note_border = c;
        }
        if let Some(c) = colors.head_fill {
            look.head = c;
        }
        look.palette = colors.palette;
        look.palette_len = colors.palette_len;
        look.node_radius = style.node_radius;
        look.round_radius = style.round_radius;
        look.group_radius = style.group_radius;
        look.edge_width = style.edge_width;
        look.edge_thick = style.edge_thick;
        look
    }
}
