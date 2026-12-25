//! 文档默认配色以及主题覆盖。

use plinth_markdown::Alert;
use plinth_render::Color;

/// 排版用到的颜色，由配色推出来，换主题时跟着变。
///
/// 边框、底色都是正文色的低不透明度值：深色主题取 20%/12%/5%/6%，浅色主题取
/// 13%/6%/3%/3%。
#[derive(Clone, Copy)]
pub struct Colors {
    /// 各元素的主题配色覆盖。
    pub elements: plinth_theme::DocColors,
    /// 正文和标题的颜色。
    pub text: Color,
    /// 次要颜色，六级标题、引用正文、提示块的说明用。
    pub muted: Color,
    /// 链接颜色，取配色的强调色。
    pub(super) link: Color,
    /// Wiki 双链与本地路径链接文字颜色。
    pub(super) wikilink_text: Color,
    /// Wiki 双链按钮/胶囊背景填充色。
    pub(super) wikilink_bg: Color,
    /// Wiki 双链按钮描边色。
    pub(super) wikilink_border: Color,
    /// Wiki 双链按钮悬停叠加底色。
    pub(super) wikilink_hover: Color,
    /// 边框、分隔线、表格线的颜色。
    pub(super) border: Color,
    /// 行内代码的底色。
    pub(super) code_inline: Color,
    /// 代码块的底色，编辑时显示原文的代码框同样使用。
    pub(super) code_block: Color,
    /// 表格表头的底色。
    pub(super) table_head: Color,
    /// 表格斑马纹交替行底色。
    pub(super) table_stripe: Color,
    /// 表格外框的颜色：比分隔线（`border`）淡，表格不显得沉重。
    pub(super) table_frame: Color,
    /// 表格行之间横线的颜色：比外框更淡。
    pub(super) table_line: Color,
    /// 文档纸面底色（供带阴影的透明块如表格遮挡底部投影）。
    pub(super) surface: Color,
    /// 3D 凸起/凹陷边框的高光色（左上边）。
    pub(super) bevel_light: Color,
    /// 3D 凸起/凹陷边框的暗边色（右下边）。
    pub(super) bevel_dark: Color,
}

impl Colors {
    /// 由正文色 `text`、次要色 `muted`、强调色 `accent` 推出排版用的颜色；`dark` 为深色主题，
    /// 深色、浅色主题各取一组不透明度。
    pub fn new(text: Color, muted: Color, accent: Color, dark: bool) -> Colors {
        Colors {
            elements: plinth_theme::DocColors::default(),
            text,
            muted,
            link: accent,
            wikilink_text: text,
            wikilink_bg: text.alpha(if dark { 0.085 } else { 0.048 }),
            wikilink_border: text.alpha(if dark { 0.18 } else { 0.13 }),
            wikilink_hover: text.alpha(if dark { 0.14 } else { 0.09 }),
            border: text.alpha(if dark { 0.2 } else { 0.13 }),
            code_inline: text.alpha(if dark { 0.12 } else { 0.06 }),
            code_block: text.alpha(if dark { 0.05 } else { 0.03 }),
            table_head: text.alpha(if dark { 0.06 } else { 0.03 }),
            table_stripe: text.alpha(if dark { 0.04 } else { 0.025 }),
            table_frame: text.alpha(if dark { 0.14 } else { 0.10 }),
            table_line: text.alpha(if dark { 0.09 } else { 0.06 }),
            surface: Color::hex(if dark { 0x1e1e1e } else { 0xffffff }),
            bevel_light: Color::hex(0xffffff).alpha(if dark { 0.22 } else { 0.85 }),
            bevel_dark: Color::hex(0x000000).alpha(if dark { 0.55 } else { 0.35 }),
        }
    }

    /// 根据已解析主题变体生成文档配色。
    pub fn from_theme(variant: &plinth_theme::ThemeVariant) -> Self {
        let p = &variant.palette;
        let mut colors = Self::new(p.text, p.text_muted, p.accent, p.dark);
        colors.elements = variant.colors;
        colors.link = variant.colors.link.unwrap_or(colors.link);
        let tint = variant.colors.wikilink;
        colors.wikilink_text = tint.unwrap_or(colors.wikilink_text);
        colors.wikilink_bg = variant.colors.wikilink_bg.unwrap_or_else(|| {
            tint.map_or(colors.wikilink_bg, |c| {
                c.alpha(if p.dark { 0.13 } else { 0.07 })
            })
        });
        colors.wikilink_border = variant.colors.wikilink_border.unwrap_or_else(|| {
            tint.map_or(colors.wikilink_border, |c| {
                c.alpha(if p.dark { 0.30 } else { 0.22 })
            })
        });
        colors.wikilink_hover = variant.colors.wikilink_hover_bg.unwrap_or_else(|| {
            tint.map_or(colors.wikilink_hover, |c| {
                c.alpha(if p.dark { 0.16 } else { 0.11 })
            })
        });
        colors.code_block = variant.colors.code_bg.unwrap_or(colors.code_block);
        colors.code_inline = variant.colors.inline_code_bg.unwrap_or(colors.code_inline);
        colors.table_head = variant.colors.table_head.unwrap_or(colors.table_head);
        colors.table_stripe = variant
            .colors
            .table_stripe
            .or(variant.colors.table_head)
            .unwrap_or(colors.table_stripe);
        colors.table_frame = variant.colors.table_border.unwrap_or(colors.table_frame);
        colors.table_line = variant.colors.table_line.unwrap_or(colors.table_line);
        colors.surface = p.editor_surface();
        if let Some(c) = variant.bevel_light {
            colors.bevel_light = c;
        }
        if let Some(c) = variant.bevel_dark {
            colors.bevel_dark = c;
        }
        colors
    }

    /// 返回双链与本地路径链接按钮悬停时叠加的底色。
    pub fn wikilink_hover(&self) -> Color {
        self.wikilink_hover
    }

    /// 提示块（`[!NOTE]` 这类）的竖条和标题颜色，按种类区分。
    pub fn alert(&self, dark: bool, alert: Alert) -> Color {
        let (index, light, night) = match alert {
            Alert::Note => (0, 0x0969da, 0x4493f8),
            Alert::Tip => (1, 0x1a7f37, 0x3fb950),
            Alert::Important => (2, 0x8250df, 0xab7df8),
            Alert::Warning => (3, 0x9a6700, 0xd29922),
            Alert::Caution => (4, 0xd1242f, 0xf85149),
        };
        self.elements.alerts[index].unwrap_or_else(|| Color::hex(if dark { night } else { light }))
    }
}
