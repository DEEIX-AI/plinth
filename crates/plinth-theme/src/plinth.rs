//! Plinth 默认主题的深色和浅色配色。
//!
//! 取色按可测量的对比度约束：底色不用纯黑纯白；正文至少 7:1（WCAG AAA），次要文字与注释至少
//! 4.5:1，其余语法色至少 6:1，强调色底上的文字至少 4.5:1。语法色按 `OKLCH` 取相同的明度和彩度，
//! 只在色相上拉开距离，色相感知较弱的用户仍能靠明度区分；Git 新增用偏青的绿、删除用偏橙的红，
//! 冲突用品红。

use super::*;

const fn hex(rgb: u32) -> Rgba {
    Rgba::hex(rgb)
}

/// 「Plinth 夜航」：默认的深色主题，蓝灰炭底。
///
/// 橙色关键字、浅蓝函数、青色类型、海绿字符串、兰紫数字、浅金装饰器、粉色属性名；底色不用纯黑，
/// 避免长时间阅读时纯黑底与亮字之间的强对比。
pub static PLINTH_NIGHT: Palette = Palette::build(NIGHT);

const NIGHT: Tokens = Tokens {
    dark: true,
    frame: hex(0x16181D),
    card: hex(0x1B1E24),
    popup: hex(0x23272E),
    text: hex(0xD4D8DF),
    text_muted: hex(0x959CA8),
    text_dim: hex(0x656C78),
    accent: hex(0x78AEF2),
    accent_fill: hex(0x3D6FC4),
    selection: hex(0x2C4468),
    gutter: [hex(0x4E5562), hex(0xA9B0BC)],
    error: hex(0xF07F7F),
    warning: hex(0xE2BA6A),
    git: [hex(0x72A7EC), hex(0x5FBFA0), hex(0xEB7F6C), hex(0xD898E0)],
    tinted_tab: true,
    syntax: [
        hex(0xD4D8DF),
        hex(0xD7915C),
        hex(0x6DDAD6),
        hex(0x75B18B),
        hex(0xC28EC4),
        hex(0x7F8796),
        hex(0x6FB7F0),
        hex(0xE4CF7A),
        hex(0xF9AEB9),
    ],
    ansi: [
        hex(0x2A2E36),
        hex(0xEC7A7A),
        hex(0x8EC48A),
        hex(0xDDBB6E),
        hex(0x6FA6EE),
        hex(0xC890D0),
        hex(0x5FC6C2),
        hex(0xC9CED6),
        hex(0x6B7280),
        hex(0xF59A98),
        hex(0xA6D6A0),
        hex(0xEBCD88),
        hex(0x91BCF5),
        hex(0xDAAAE0),
        hex(0x80DAD6),
        hex(0xEEF0F4),
    ],
};

/// 「Plinth 晴昼」：默认的浅色主题，略带灰的白底。
///
/// 柔和炭灰正文（`#333333`）与低饱和钢蓝链接（`#3975B1`），搭配砖红关键字、蓝色函数、钢青类型、
/// 深绿字符串、靛紫数字、橄榄装饰器、梅红属性名；底色不用纯白，以降低屏幕亮度高时的眩光。
pub static PLINTH_DAY: Palette = Palette::build(DAY);

const DAY: Tokens = Tokens {
    dark: false,
    frame: hex(0xFAFAFA),
    card: hex(0xFFFFFF),
    popup: hex(0xFFFFFF),
    text: hex(0x333333),
    text_muted: hex(0x737373),
    text_dim: hex(0xA0A4AC),
    accent: hex(0x3975B1),
    accent_fill: hex(0x3673B2),
    selection: hex(0xCFE2F8),
    gutter: [hex(0xA8ADB7), hex(0x6E727A)],
    error: hex(0xC2373A),
    warning: hex(0x9A6200),
    git: [hex(0x3673B2), hex(0x16805F), hex(0xC4432F), hex(0xA43F98)],
    tinted_tab: true,
    syntax: [
        hex(0x333333),
        hex(0xA43E3A),
        hex(0x156686),
        hex(0x1D691A),
        hex(0x58309D),
        hex(0x70747C),
        hex(0x0A59CA),
        hex(0x574504),
        hex(0x7E2166),
    ],
    ansi: [
        hex(0x333333),
        hex(0xC23B3B),
        hex(0x2E7D32),
        hex(0x8A6400),
        hex(0x2563C9),
        hex(0x8E3FB0),
        hex(0x0F7480),
        hex(0x6B7280),
        hex(0x575E6A),
        hex(0xD14B4B),
        hex(0x3C8F3F),
        hex(0x9E7400),
        hex(0x3577E0),
        hex(0xA052C4),
        hex(0x1A8794),
        hex(0xB4B9C2),
    ],
};

impl Palette {
    /// 从基础配色覆盖生成窗口、代码、终端与交互颜色。返回无法识别的名称。
    pub fn from_token_colors<'a>(
        dark: bool,
        tinted_tab: Option<bool>,
        colors: impl IntoIterator<Item = (&'a str, Rgba)>,
    ) -> (Self, Vec<&'a str>) {
        let mut t = if dark { NIGHT } else { DAY };
        if let Some(tinted) = tinted_tab {
            t.tinted_tab = tinted
        }
        let mut unknown = Vec::new();
        for (name, color) in colors {
            let target = match name {
                "frame" => &mut t.frame,
                "card" => &mut t.card,
                "popup" => &mut t.popup,
                "text" => &mut t.text,
                "textMuted" => &mut t.text_muted,
                "textDim" => &mut t.text_dim,
                "accent" => &mut t.accent,
                "accentFill" => &mut t.accent_fill,
                "selection" => &mut t.selection,
                "error" => &mut t.error,
                "warning" => &mut t.warning,
                _ => {
                    let pair = name.split_once('.').and_then(|(group, key)| {
                        let (labels, items): (&[&str], &mut [Rgba]) = match group {
                            "gutter" => (&["normal", "current"], &mut t.gutter),
                            "git" => (&["modified", "added", "deleted", "conflict"], &mut t.git),
                            "syntax" => (
                                &[
                                    "text",
                                    "keyword",
                                    "type",
                                    "string",
                                    "number",
                                    "comment",
                                    "function",
                                    "decorator",
                                    "property",
                                ],
                                &mut t.syntax,
                            ),
                            "ansi" => (
                                &[
                                    "black",
                                    "red",
                                    "green",
                                    "yellow",
                                    "blue",
                                    "magenta",
                                    "cyan",
                                    "white",
                                    "brightBlack",
                                    "brightRed",
                                    "brightGreen",
                                    "brightYellow",
                                    "brightBlue",
                                    "brightMagenta",
                                    "brightCyan",
                                    "brightWhite",
                                ],
                                &mut t.ansi,
                            ),
                            _ => return None,
                        };
                        let i = labels.iter().position(|s| *s == key)?;
                        items.get_mut(i)
                    });
                    let Some(item) = pair else {
                        unknown.push(name);
                        continue;
                    };
                    item
                }
            };
            *target = color;
        }
        (Self::build(t), unknown)
    }
}
