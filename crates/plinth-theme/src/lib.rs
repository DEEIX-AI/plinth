//! GUI 无关的 Plinth 主题数据、配色推导与排版样式。

pub mod cascade;
mod draft;
mod fields;
pub mod font_catalog;
pub mod generator;
mod interaction;
mod manifest;
mod options;
mod overlay;
mod palettes;
mod plinth;
mod style;
mod style_presets;
mod validate;

pub use draft::*;
pub use fields::*;
pub use generator::{
    FontCandidate, FontPairing, ThemeDimension, ThemeLocks, ThemeRecipe, ThemeRecipeSummary,
};
pub use interaction::*;
pub use manifest::*;
pub use options::*;
pub use overlay::*;
pub use palettes::*;
pub use plinth::*;
pub use style::*;
pub use style_presets::*;
pub use validate::*;

const BADGE_COLORS: usize = 10;

/// 颜色，非预乘的 sRGB 分量，范围 0–1。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    /// 红色分量，0–1。
    pub r: f32,
    /// 绿色分量，0–1。
    pub g: f32,
    /// 蓝色分量，0–1。
    pub b: f32,
    /// 不透明度，0（全透明）–1（不透明）。
    pub a: f32,
}

impl Rgba {
    /// 用 `0xRRGGBB` 形式的颜色值创建不透明颜色。
    pub const fn hex(rgb: u32) -> Rgba {
        Rgba {
            r: ((rgb >> 16) & 0xff) as f32 / 255.0,
            g: ((rgb >> 8) & 0xff) as f32 / 255.0,
            b: (rgb & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    /// 返回颜色分量不变、不透明度为 `a` 的颜色。
    pub const fn alpha(self, a: f32) -> Rgba {
        Rgba { a, ..self }
    }

    /// 按比例在底色上调和 RGB，返回不透明颜色。
    pub const fn mix(self, background: Self, ratio: f32) -> Self {
        mix(self, background, ratio)
    }

    /// 颜色在 WCAG 2.1 中的相对亮度。
    pub fn luminance(self) -> f32 {
        luminance(self)
    }

    /// 当前颜色与另一颜色的对比度。
    pub fn contrast(self, other: Self) -> f32 {
        contrast(self, other)
    }

    /// 返回相对指定底色更容易辨读的前景色。
    pub fn readable(self, background: Self, minimum: f32) -> Self {
        readable(self, background, minimum)
    }

    /// 在不透明背景上合成当前颜色。
    pub const fn over(self, background: Self) -> Self {
        mix(self, background, self.a)
    }
}

/// 一套配色。内置主题的明暗变体见 [`builtin_themes`]。
///
/// 颜色字段按用途分组：底色、线条与阴影、文字、交互状态、编辑区、语法高亮。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// 为特定交互状态提供的可选颜色。
    pub interaction: InteractionOverrides,
    /// 是否为深色配色。
    pub dark: bool,

    // 底色
    /// 窗口底色：侧栏、编辑区两张卡片四周和之间的留白，以及状态栏。
    pub frame_bg: Rgba,
    /// 顶栏 / 标签条轨道底色。
    pub top_bar_bg: Rgba,
    /// 侧栏卡片的底色；所有配色里都与编辑区相同。
    pub sidebar_bg: Rgba,
    /// 编辑区卡片的底色，代码和差异都画在此颜色上。
    pub editor_bg: Rgba,
    /// 底部状态栏底色。
    pub status_bar_bg: Rgba,
    /// 浮层底色：快速打开、菜单和设置卡片。
    pub popup_bg: Rgba,
    /// 当前标签的底色和外圈细边，带一点强调色；未选中的标签是凸起的一块灰。
    pub tab_fill: Rgba,
    /// 设置页中一组设置项的底色：叠在编辑区底色之上，浅色配色下比编辑区底色略深，深色配色下略浅。
    pub group_bg: Rgba,
    /// 设置卡片、贴边边栏与状态栏分割线使用的极淡 `1px` 轮廓色。
    pub group_border: Rgba,
    /// 表单控件（按钮、下拉、输入框、步进器）的底色。
    pub control_bg: Rgba,
    /// 表单控件（按钮、下拉、输入框、步进器）的描边色。
    pub control_border: Rgba,

    // 线条与阴影
    /// 卡片内部的分隔线、设置项的描边。
    pub border: Rgba,
    /// 浮层的描边；比 `border` 淡，浮层叠在卡片上时不显重。
    pub popup_border: Rgba,
    /// 浮层的投影颜色（半透明的黑）。
    pub shadow: Rgba,
    /// 相邻两个未选中标签之间的竖线。
    pub tab_divider: Rgba,
    /// 设置等模态浮层后方覆盖整个窗口的半透明遮罩。
    pub scrim: Rgba,

    // 文字
    /// 界面正文：文件树、标签、按钮。
    pub text: Rgba,
    /// 次要文字：路径、说明、未选中的标签。
    pub text_muted: Rgba,
    /// 更淡的文字：占位符、快捷键提示。
    pub text_dim: Rgba,
    /// 铺满强调色的底上的文字颜色。
    pub text_on_accent: Rgba,
    /// 细线、图标和链接字用的强调色；整块铺满时改用 `accent_fill`。
    pub accent: Rgba,
    /// 整块铺满强调色的底（主按钮、勾上的勾选框、当前分支的标签），上面的字用
    /// `text_on_accent`。
    ///
    /// 深色配色里比 `accent` 暗、灰一些：`accent` 是给细线、图标和字用的
    /// 亮蓝，整块铺开太刺眼。
    pub accent_fill: Rgba,
    /// 出错时的文字、图标和描边颜色。
    pub error: Rgba,
    /// 不算出错但需要留意的提醒（例如工具未安装），比 `error` 温和。
    pub warning: Rgba,
    /// 状态栏中提示文字的颜色；与 `warning` 同色，不算出错。
    pub status_message: Rgba,

    // 交互状态
    /// 鼠标悬停的列表行和按钮的底色，半透明，叠在下面的卡片上。
    pub hover: Rgba,
    /// 列表和侧栏中选中项的底色。
    pub selected: Rgba,
    /// 窗口没有焦点时选中项的底色，比 `selected` 淡。
    pub selected_inactive: Rgba,
    /// 列表（文件树、搜索结果、改动列表）没有焦点时选中行的底色。
    ///
    /// 带少量强调色，深度为 `selected` 的一半。若使用中性灰，与悬停的浅灰差别过小，
    /// 焦点在编辑区时无法分辨选中的是哪一行。
    pub selected_unfocused: Rgba,
    /// 关闭状态的开关底色；开启状态使用 `accent`。
    pub switch_off: Rgba,
    /// 开关滑块的底色。
    pub switch_knob: Rgba,
    /// 设置页一组内，行与行之间的细线颜色。
    pub separator: Rgba,
    /// 文件树中目录名的颜色，与次要文字同色，和文件名区分。
    pub folder: Rgba,

    // 编辑区
    /// 行号栏中普通行号的颜色。
    pub gutter_text: Rgba,
    /// 行号栏中光标所在行的行号颜色，比 `gutter_text` 亮。
    pub gutter_text_current: Rgba,
    /// 光标所在行的底色。
    pub current_line: Rgba,
    /// 选区中文字的底色。
    pub selection: Rgba,
    /// 编辑区没有键盘焦点时选区的底色。
    ///
    /// 焦点在查找条、文件树、终端，或窗口在后台时使用：由三成 `selection` 与中性灰混合而成，
    /// 颜色淡且偏灰，使用户能够直接分辨键入的文字不会进入编辑区。
    pub selection_inactive: Rgba,
    /// 光标竖线的颜色。
    pub caret: Rgba,
    /// 缩进参考线的颜色。
    pub indent_guide: Rgba,
    /// 光标所在代码块的缩进参考线颜色，比 `indent_guide` 深。
    pub indent_guide_active: Rgba,
    /// 查找结果中非当前匹配的底色。
    pub search_match: Rgba,
    /// 查找结果中当前匹配的底色，比 `search_match` 浓。
    pub search_current: Rgba,
    /// 配对括号的底色。
    pub match_brace: Rgba,
    /// 光标所在的词在其他位置的出现；比选区淡得多，并与括号匹配的灰色区分开。
    pub occurrence: Rgba,
    /// 滚动条滑块的颜色，半透明，叠在卡片上。
    pub scrollbar: Rgba,
    /// 滚动条上标出光标所在词的其他出现所在行的颜色：不带色相的灰，和 Git 改动的蓝、绿分开。
    pub ruler_occurrence: Rgba,
    /// 滚动条上标出光标所在行的颜色。
    pub ruler_caret: Rgba,
    /// 鼠标悬停在滚动条上或正在拖动滚动条时，滑块的颜色。
    pub scrollbar_active: Rgba,
    /// 在文件树中拖动时，放置目标目录及其子行的底色。
    pub drop_target: Rgba,
    /// 标签上表示有未保存修改的圆点颜色。
    pub modified_dot: Rgba,
    /// Git 状态：新增、未跟踪的文件名和行号栏标记。
    pub git_added: Rgba,
    /// Git 状态：删除的文件名和行号栏标记。
    pub git_deleted: Rgba,
    /// Git 合并冲突的颜色。
    pub git_conflict: Rgba,
    /// 差异里修改的一段（两侧都有行）。
    pub diff_modified: DiffShade,
    /// 差异里新增的一段（只有右侧有行）。
    pub diff_added: DiffShade,
    /// 差异里删掉的一段（只有左侧有行）。
    pub diff_deleted: DiffShade,
    /// 项目徽章的（底色，字色）；下标是最近列表为每个目录选定的颜色序号（`State::badge_color`）。
    ///
    /// 各色的色相在色环上相隔，十种颜色并列时仍可区分。
    pub badges: [(Rgba, Rgba); BADGE_COLORS],

    // 语法高亮
    /// 代码正文；与界面正文 `text` 同色，使文件树、标签与代码在相同字号下的笔画粗细一致。
    pub syntax_text: Rgba,
    /// 关键字。
    pub syntax_keyword: Rgba,
    /// 内建的类型与函数名。
    pub syntax_builtin: Rgba,
    /// 字符串字面量。
    pub syntax_string: Rgba,
    /// 数字字面量。
    pub syntax_number: Rgba,
    /// 注释。
    pub syntax_comment: Rgba,
    /// 函数名与函数定义。
    pub syntax_function: Rgba,
    /// 装饰器、注解。
    pub syntax_decorator: Rgba,
    /// 配置文件中的键、样式表中的属性名。
    pub syntax_property: Rgba,

    /// 终端的 16 色（黑、红、绿、黄、蓝、品红、青、白，再是各自的亮色）。
    pub ansi: [Rgba; 16],
}

/// 差异里一种改动的三层颜色，都是不透明的柔和色，长时间看也不刺眼。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffShade {
    /// 改动的行和中间带子的底色。
    pub line: Rgba,
    /// 行里改了的字的底色。
    pub word: Rgba,
    /// 带子的边和一侧没有行时的插入线。
    pub edge: Rgba,
    /// 行号栏里的改动标记：比边线深一些，细细一条也看得出，但不像 Git 状态色那样刺眼。
    pub mark: Rgba,
}

fn linear_channel(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// 颜色的相对亮度（0–1，按 WCAG 2.1 的定义）。
pub fn luminance(c: Rgba) -> f32 {
    0.2126 * linear_channel(c.r) + 0.7152 * linear_channel(c.g) + 0.0722 * linear_channel(c.b)
}

/// 两个颜色的对比度（1–21，按 WCAG 2.1 的定义）。
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// 返回调整后的 `fg`：在 `bg` 上的对比度至少为 `min`。
///
/// 方向跟随 `fg` 本身：比底色亮的往白调，暗的往黑调，色相大致不变；朝该方向调到极端仍不够时
/// 才翻到另一方向。判断方向不看底色的明暗：终端程序常在浅色底上写黑字，这类底色按明度算偏
/// 深，按底色方向调会把黑字推成白字。
///
/// `min` 不大于 1，或 `fg` 与 `bg` 相同时原样返回，终端程序用相同的字色与底色隐去文字。
pub fn readable(fg: Rgba, bg: Rgba, min: f32) -> Rgba {
    if min <= 1.0 || fg == bg || contrast(fg, bg) >= min {
        return fg;
    }
    let lighter = luminance(fg) > luminance(bg);
    let (near, far) = if lighter {
        (WHITE, BLACK)
    } else {
        (BLACK, WHITE)
    };
    let toward = if contrast(near, bg) >= min || contrast(near, bg) >= contrast(far, bg) {
        near
    } else {
        far
    };
    // 反向调整时直接取纯黑或纯白：原有颜色已无法保留，取刚好达标的中间值时文字呈灰色。
    if toward == far {
        return far;
    }
    // 翻到另一头时要先越过底色，对比度先变小再变大：只算越过以后的。
    let past = |c: Rgba| (luminance(c) > luminance(bg)) == (toward == WHITE);
    // 二分找最小的调和比例：越过底色以后，对比度随比例单调变大。
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..12 {
        let mid = (lo + hi) / 2.0;
        let c = mix(toward, fg, mid);
        if past(c) && contrast(c, bg) >= min {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(toward, fg, hi)
}

const WHITE: Rgba = Rgba::hex(0xFFFFFF);
const BLACK: Rgba = Rgba::hex(0x000000);

/// 解析六位十六进制 RGB 颜色（允许带或不带 `#` 前缀），非法格式返回 `None`。
pub fn parse_hex_rgb(raw: &str) -> Option<Rgba> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    Some(Rgba::hex(rgb))
}

/// 将颜色的不透明 RGB 分量格式化为大写 `#RRGGBB`。
pub fn format_hex_rgb(color: Rgba) -> String {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", ch(color.r), ch(color.g), ch(color.b))
}

// 每个主题只写基本颜色（`Tokens`），其余按同一套规则算（`Palette::build`）：各主题的层次和
// 对比度一致，换主题只换色相。两张卡片（侧栏、编辑区）在所有主题里是同一个颜色；窗框（四周的
// 留白、状态栏）由各主题的 `frame` 决定，比卡片深一档或浅一档。

/// 项目徽章：深色主题用浅色底、深色字，各色的色相在色环上相隔。
const BADGES_DARK: [(Rgba, Rgba); BADGE_COLORS] = {
    let ink = Rgba::hex(0x1A1B1F);
    [
        (Rgba::hex(0xF2949F), ink),
        (Rgba::hex(0xF5B07E), ink),
        (Rgba::hex(0xEBCB72), ink),
        (Rgba::hex(0x9AD3A2), ink),
        (Rgba::hex(0x7DD3CB), ink),
        (Rgba::hex(0x86C5EE), ink),
        (Rgba::hex(0x9FB4F7), ink),
        (Rgba::hex(0xC4A8F2), ink),
        (Rgba::hex(0xEBA0D2), ink),
        (Rgba::hex(0xB6BFCC), ink),
    ]
};

/// 项目徽章的配色：浅色主题用饱和度较高的底色、白字。
const BADGES_LIGHT: [(Rgba, Rgba); BADGE_COLORS] = [
    (Rgba::hex(0xD9475D), WHITE),
    (Rgba::hex(0xDE7333), WHITE),
    (Rgba::hex(0xB98618), WHITE),
    (Rgba::hex(0x3E9C58), WHITE),
    (Rgba::hex(0x1F948C), WHITE),
    (Rgba::hex(0x2E86C7), WHITE),
    (Rgba::hex(0x4767DB), WHITE),
    (Rgba::hex(0x8454D4), WHITE),
    (Rgba::hex(0xC14596), WHITE),
    (Rgba::hex(0x637189), WHITE),
];

// 推导配色使用的基础色。
#[derive(Clone, Copy)]
struct Tokens {
    /// 是否为深色主题；决定后续层次是叠白还是叠黑。
    dark: bool,
    /// 窗框：两张卡片四周的留白、顶栏和状态栏。
    frame: Rgba,
    /// 两张卡片（侧栏、编辑区）共用的底色。
    card: Rgba,
    /// 浮层（快速打开、菜单、设置）的底色。
    popup: Rgba,
    /// 界面文字：文件树、标签、按钮。
    text: Rgba,
    /// 次要文字：路径、说明、没选中的标签。
    text_muted: Rgba,
    /// 更淡的文字：占位、提示。
    text_dim: Rgba,
    /// 细线、图标和链接字用的强调色。
    accent: Rgba,
    /// 整块铺满的强调色（主按钮、勾选框），上面是白字。
    accent_fill: Rgba,
    /// 编辑区选中文字的底色。
    selection: Rgba,
    /// 行号：普通的、光标所在行的。
    gutter: [Rgba; 2],
    error: Rgba,
    warning: Rgba,
    /// Git 状态：修改、新增、删除、冲突。
    ///
    /// 文件名、行号栏标记、差异的底色都从这里来，同一种改动在哪里都是同一个颜色；差异里的删除
    /// 例外，见 [`DELETED_DARK`]。
    git: [Rgba; 4],
    /// 当前标签是否带强调色；为 `false` 时是凸起的一块灰。
    tinted_tab: bool,
    /// 语法色：正文、关键字、类型和内建名、字符串、数字、注释、函数、装饰器、属性名。
    ///
    /// 浅色主题的语法色按色相压暗：在卡片底色上对比度至少 6:1，注释至少 4.5:1，否则细笔画
    /// 的彩色字在白底上显得发虚。
    syntax: [Rgba; 9],
    /// 终端的 16 色（黑、红、绿、黄、蓝、品红、青、白，再是各自的亮色），与所在主题的语法色
    /// 同一色系。
    ///
    /// 除了深色主题的黑、浅色主题的亮白（这两色本来就接近底色），其余 15 色在卡片底色上的
    /// 对比度至少 3:1。
    ansi: [Rgba; 16],
}

/// 把 `fg` 按 `t`（0–1）叠在不透明的 `bg` 上，得到不透明的颜色。
const fn mix(fg: Rgba, bg: Rgba, t: f32) -> Rgba {
    Rgba {
        r: bg.r + (fg.r - bg.r) * t,
        g: bg.g + (fg.g - bg.g) * t,
        b: bg.b + (fg.b - bg.b) * t,
        a: 1.0,
    }
}

/// 差异里一种改动的颜色：改动色 `mark` 按四档比例叠在卡片底色上。
///
/// 四档比例依次用于行、行内改动的字、边线和行号栏标记；深色主题叠得浓一些，否则在深色底上
/// 看不出来。比例取自调参，按两种配色下改动可见程度相当校准。
/// 深色主题下差异里删除的颜色：比编辑区底色亮、不带色相的灰。
const DELETED_DARK: Rgba = Rgba::hex(0x9DA1A8);
/// 浅色主题下差异里删除的颜色：比编辑区底色暗、不带色相的灰。
const DELETED_LIGHT: Rgba = Rgba::hex(0x70737D);

const fn shade(mark: Rgba, card: Rgba, dark: bool) -> DiffShade {
    let t = if dark {
        [0.21, 0.36, 0.46, 0.75]
    } else {
        [0.16, 0.30, 0.42, 0.62]
    };
    DiffShade {
        line: mix(mark, card, t[0]),
        word: mix(mark, card, t[1]),
        edge: mix(mark, card, t[2]),
        mark: mix(mark, card, t[3]),
    }
}

impl Palette {
    /// 正文悬停按钮与编辑、预览工具栏共用的底色。
    pub fn toolbar_bg(&self, hovered: bool) -> Rgba {
        // 悬停只加深底色。深色主题的正文是浅色，混入的比例相应减小。
        let tint = match (self.dark, hovered) {
            (true, true) => 0.05,
            (false, false) => 0.055,
            _ => 0.10,
        };
        self.text.mix(self.editor_bg, tint)
    }

    /// 按基本颜色 `t` 算出整套配色。
    ///
    /// 深色主题在卡片上叠白、浅色主题叠黑，得到悬停、选中、边线、当前行这些层次；两边的浓度
    /// 各自调过，看上去一样深。
    const fn build(t: Tokens) -> Palette {
        let dark = t.dark;
        let ink = if dark { WHITE } else { BLACK };
        // 当前标签：叠在卡片上的颜色和底叠多少。
        let (tab, fill) = match (t.tinted_tab, dark) {
            (true, true) => (t.accent_fill, 0.24),
            (true, false) => (t.accent_fill, 0.1),
            (false, true) => (ink, 0.085),
            (false, false) => (ink, 0.04),
        };
        let tab_fill = mix(tab, t.card, fill);
        let derived_border = mix(ink, t.card, if dark { 0.165 } else { 0.145 });
        Palette {
            interaction: InteractionOverrides::EMPTY,
            dark,
            frame_bg: t.frame,
            top_bar_bg: t.frame,
            sidebar_bg: t.frame,
            editor_bg: t.card,
            status_bar_bg: t.card,
            popup_bg: t.popup,
            tab_fill,
            group_bg: mix(ink, t.card, if dark { 0.042 } else { 0.038 }),
            group_border: ink.alpha(if dark { 0.125 } else { 0.115 }),
            control_bg: if dark {
                mix(WHITE, t.card, 0.088)
            } else {
                t.popup
            },
            control_border: derived_border,
            border: derived_border,
            popup_border: ink.alpha(if dark { 0.09 } else { 0.08 }),
            shadow: BLACK.alpha(if dark { 0.5 } else { 0.14 }),
            tab_divider: ink.alpha(if dark { 0.08 } else { 0.1 }),
            scrim: BLACK.alpha(if dark { 0.4 } else { 0.08 }),
            text: t.text,
            text_muted: t.text_muted,
            text_dim: t.text_dim,
            text_on_accent: WHITE,
            accent: t.accent,
            accent_fill: t.accent_fill,
            error: t.error,
            warning: t.warning,
            status_message: t.warning,
            hover: ink.alpha(if dark { 0.05 } else { 0.045 }),
            selected: if dark {
                mix(t.accent_fill, t.card, 0.32)
            } else {
                mix(t.accent_fill, t.card, 0.16)
            },
            selected_inactive: mix(ink, t.card, if dark { 0.12 } else { 0.07 }),
            selected_unfocused: if dark {
                mix(t.accent_fill, t.card, 0.16)
            } else {
                mix(t.accent_fill, t.card, 0.08)
            },
            switch_off: ink.alpha(if dark { 0.16 } else { 0.14 }),
            switch_knob: WHITE,
            separator: ink.alpha(if dark { 0.08 } else { 0.085 }),
            folder: t.text_muted,
            gutter_text: t.gutter[0],
            gutter_text_current: t.gutter[1],
            current_line: ink.alpha(if dark { 0.03 } else { 0.025 }),
            selection: t.selection,
            selection_inactive: mix(
                t.selection,
                mix(ink, t.card, if dark { 0.12 } else { 0.08 }),
                0.3,
            ),
            caret: if dark { mix(WHITE, t.text, 0.4) } else { BLACK },
            indent_guide: ink.alpha(if dark { 0.07 } else { 0.08 }),
            indent_guide_active: ink.alpha(if dark { 0.2 } else { 0.24 }),
            // 查找结果取主题的 Git 新增色（绿）：黄色压低浓度叠在深色卡片上偏褐，蓝色又与选区、
            // 选中行撞色，只有绿色既能看清又不与已有的标记混淆。
            search_match: t.git[1].alpha(if dark { 0.34 } else { 0.24 }),
            search_current: t.git[1].alpha(if dark { 0.62 } else { 0.46 }),
            match_brace: ink.alpha(if dark { 0.12 } else { 0.1 }),
            occurrence: t.accent.alpha(if dark { 0.14 } else { 0.1 }),
            scrollbar: ink.alpha(if dark { 0.16 } else { 0.18 }),
            ruler_occurrence: ink.alpha(if dark { 0.34 } else { 0.24 }),
            ruler_caret: ink.alpha(if dark { 0.55 } else { 0.45 }),
            scrollbar_active: ink.alpha(if dark { 0.32 } else { 0.36 }),
            drop_target: t.accent.alpha(if dark { 0.14 } else { 0.1 }),
            badges: if dark { BADGES_DARK } else { BADGES_LIGHT },
            modified_dot: t.text,
            git_added: t.git[1],
            git_deleted: t.git[2],
            git_conflict: t.git[3],
            diff_modified: shade(t.git[0], t.card, dark),
            diff_added: shade(t.git[1], t.card, dark),
            // 删除用中性灰，不随主题的 Git 状态色变红：红色留给合并冲突。
            diff_deleted: shade(
                if dark { DELETED_DARK } else { DELETED_LIGHT },
                t.card,
                dark,
            ),
            syntax_text: t.syntax[0],
            syntax_keyword: t.syntax[1],
            syntax_builtin: t.syntax[2],
            syntax_string: t.syntax[3],
            syntax_number: t.syntax[4],
            syntax_comment: t.syntax[5],
            syntax_function: t.syntax[6],
            syntax_decorator: t.syntax[7],
            syntax_property: t.syntax[8],
            ansi: t.ansi,
        }
    }

    /// 以新的强调色 `accent` 重算界面强调系派生颜色，保留原有底色与语法色。
    pub fn with_accent(mut self, accent: Rgba) -> Self {
        let accent = accent.alpha(1.0);
        let accent_fill = if contrast(accent, WHITE) >= 4.5 {
            accent
        } else if accent == WHITE {
            BLACK
        } else {
            readable(accent, WHITE, 4.5)
        };
        let ink = if self.dark { WHITE } else { BLACK };
        self.accent = accent;
        self.accent_fill = accent_fill;
        self.text_on_accent = WHITE;
        self.tab_fill = mix(
            accent_fill,
            self.editor_bg,
            if self.dark { 0.24 } else { 0.10 },
        );
        self.selected = mix(
            accent_fill,
            self.editor_bg,
            if self.dark { 0.32 } else { 0.16 },
        );
        self.selected_unfocused = mix(
            accent_fill,
            self.editor_bg,
            if self.dark { 0.16 } else { 0.08 },
        );
        self.selection = accent.alpha(0.24);
        self.selection_inactive = mix(
            self.selection,
            mix(ink, self.editor_bg, if self.dark { 0.12 } else { 0.08 }),
            0.3,
        );
        self.occurrence = accent.alpha(if self.dark { 0.14 } else { 0.10 });
        self.drop_target = accent.alpha(if self.dark { 0.14 } else { 0.10 });
        // 用户自定义强调色时清掉主题原有的主操作悬停/按下覆写，避免残留旧色相。
        self.interaction.primary_hover = None;
        self.interaction.primary_pressed = None;
        self
    }
}

#[cfg(test)]
mod tests;
