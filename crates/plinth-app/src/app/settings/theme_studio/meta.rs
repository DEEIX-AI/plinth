//! 主题工作室的可视化元数据：每个 Token 的人类可读名称、所在位置说明、定位聚焦目标与调色板色彩转换。

use plinth_theme::Rgba;

use super::{
    StudioSpotlight, ThemeStudioChoice, ThemeStudioField, ThemeStudioMetric, ThemeStudioPart,
};

/// 调色板快捷语义变量列表（点击后直接写入 `$token` 引用，随核心板联动）。
pub(crate) const SEMANTIC_VARS: [(&str, &str, &str); 6] = [
    ("$frame", "$frame 窗框", "$frame"),
    ("$card", "$card 纸面", "$card"),
    ("$text", "$text 正文", "$text"),
    ("$text_muted", "$text_muted", "$muted"),
    ("$accent", "$accent 强调", "$accent"),
    ("$border", "$border 边框", "$border"),
];

/// 按当前深浅极性返回 12 个协调预置色块，供选色器一键点选。
pub(crate) const fn curated_swatches(dark: bool) -> &'static [u32] {
    if dark {
        &[
            0x78AEF2, 0x5B9BD5, 0x4EC9B0, 0x67C28C, 0xD7BA7D, 0xE29E56, 0xE06C75, 0xC678DD,
            0x9AA5CE, 0xE6EAF0, 0x232834, 0x1A1E28,
        ]
    } else {
        &[
            0x2557A7, 0x3975B1, 0x157A5A, 0x2F7D32, 0xB45309, 0xB84A39, 0x9D3B72, 0x6D4C9D,
            0x4A5568, 0x1F242D, 0xF3F4F6, 0xFAF8F5,
        ]
    }
}

/// 将 `Rgba`（0..1）转换为 `(h: 0..360, s: 0..1, v: 0..1, a: 0..1)`。
pub(crate) fn rgba_to_hsv(c: Rgba) -> (f32, f32, f32, f32) {
    let r = c.r.clamp(0.0, 1.0);
    let g = c.g.clamp(0.0, 1.0);
    let b = c.b.clamp(0.0, 1.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let h: f32 = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-6 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (
        h.rem_euclid(360.0),
        s.clamp(0.0, 1.0),
        max,
        c.a.clamp(0.0, 1.0),
    )
}

/// 将 HSVA 转换为 `Rgba`。
pub(crate) fn hsv_to_rgba(h: f32, s: f32, v: f32, a: f32) -> Rgba {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    Rgba {
        r: (r1 + m).clamp(0.0, 1.0),
        g: (g1 + m).clamp(0.0, 1.0),
        b: (b1 + m).clamp(0.0, 1.0),
        a: a.clamp(0.0, 1.0),
    }
}

/// 返回界面控件或行悬停时对应的预览定位目标。
pub(crate) fn part_spotlight(part: ThemeStudioPart) -> Option<StudioSpotlight> {
    match part {
        ThemeStudioPart::FieldEdit(f)
        | ThemeStudioPart::FieldReset(f)
        | ThemeStudioPart::SwatchToggle(f)
        | ThemeStudioPart::RowSpot(f) => field_spotlight(f),
        ThemeStudioPart::MetricStep(m, _) | ThemeStudioPart::MetricRow(m) => metric_spotlight(m),
        ThemeStudioPart::ChoiceCycle(c) | ThemeStudioPart::ChoiceRow(c) => choice_spotlight(c),
        ThemeStudioPart::FontOpen(slot) => font_spotlight(slot),
        _ => None,
    }
}

/// 返回定位目标在预览卡片右上角胶囊中展示的简短说明。
pub(crate) fn spotlight_label(spot: StudioSpotlight, zh: bool) -> &'static str {
    match (spot, zh) {
        (StudioSpotlight::Frame, true) => "定位 · 窗口外框与底层背景",
        (StudioSpotlight::Frame, false) => "Spot · Window Frame",
        (StudioSpotlight::TopBar, true) => "定位 · 顶部栏与标题区域",
        (StudioSpotlight::TopBar, false) => "Spot · Top Bar",
        (StudioSpotlight::Tabs, true) => "定位 · 顶部标签与分割线",
        (StudioSpotlight::Tabs, false) => "Spot · Tab Bar & Dividers",
        (StudioSpotlight::Sidebar, true) => "定位 · 左侧文件树侧栏",
        (StudioSpotlight::Sidebar, false) => "Spot · Sidebar",
        (StudioSpotlight::Folder, true) => "定位 · 侧栏目录图标与引导线",
        (StudioSpotlight::Folder, false) => "Spot · Folder & Guides",
        (StudioSpotlight::HoverRow, true) => "定位 · 列表与行悬停高亮",
        (StudioSpotlight::HoverRow, false) => "Spot · Hover Highlight",
        (StudioSpotlight::SelectedRow, true) => "定位 · 侧栏/列表当前选中行",
        (StudioSpotlight::SelectedRow, false) => "Spot · Selected Row",
        (StudioSpotlight::GroupCard, true) => "定位 · 设置卡片与模块面板",
        (StudioSpotlight::GroupCard, false) => "Spot · Card & Panel Surface",
        (StudioSpotlight::ControlBtn, true) => "定位 · 按钮、输入框与微件边框",
        (StudioSpotlight::ControlBtn, false) => "Spot · Controls & Borders",
        (StudioSpotlight::PrimaryBtn, true) => "定位 · 主强调色与确认按钮",
        (StudioSpotlight::PrimaryBtn, false) => "Spot · Accent & Primary Fill",
        (StudioSpotlight::Switch, true) => "定位 · 开关轨道与滑钮",
        (StudioSpotlight::Switch, false) => "Spot · Switch Toggle",
        (StudioSpotlight::Popup, true) => "定位 · 弹出菜单与模态阴影",
        (StudioSpotlight::Popup, false) => "Spot · Popup & Scrim",
        (StudioSpotlight::EditorBg, true) => "定位 · 编辑器与文档纸面",
        (StudioSpotlight::EditorBg, false) => "Spot · Editor & Page Canvas",
        (StudioSpotlight::Gutter, true) => "定位 · 编辑器行号栏",
        (StudioSpotlight::Gutter, false) => "Spot · Line Gutter",
        (StudioSpotlight::Git, true) => "定位 · 行号旁 Git 变更标记",
        (StudioSpotlight::Git, false) => "Spot · Git Gutter Markers",
        (StudioSpotlight::CurrentLine, true) => "定位 · 光标当前行背景",
        (StudioSpotlight::CurrentLine, false) => "Spot · Current Line",
        (StudioSpotlight::Selection, true) => "定位 · 文本选区与括号匹配",
        (StudioSpotlight::Selection, false) => "Spot · Text Selection",
        (StudioSpotlight::SearchMatch, true) => "定位 · 查找命中高亮",
        (StudioSpotlight::SearchMatch, false) => "Spot · Search Highlights",
        (StudioSpotlight::Caret, true) => "定位 · 文本输入光标",
        (StudioSpotlight::Caret, false) => "Spot · Editor Caret",
        (StudioSpotlight::Scrollbar, true) => "定位 · 滚动条滑块",
        (StudioSpotlight::Scrollbar, false) => "Spot · Scrollbar",
        (StudioSpotlight::StatusBar, true) => "定位 · 底部状态栏",
        (StudioSpotlight::StatusBar, false) => "Spot · Status Bar",
        (StudioSpotlight::Heading, true) => "定位 · 文档标题 H1–H6",
        (StudioSpotlight::Heading, false) => "Spot · Document Headings",
        (StudioSpotlight::BodyText, true) => "定位 · 正文排版与文字颜色",
        (StudioSpotlight::BodyText, false) => "Spot · Body Typography",
        (StudioSpotlight::MutedText, true) => "定位 · 次要与占位说明文字",
        (StudioSpotlight::MutedText, false) => "Spot · Muted & Dim Text",
        (StudioSpotlight::Blockquote, true) => "定位 · 引用块与左侧竖线",
        (StudioSpotlight::Blockquote, false) => "Spot · Blockquote",
        (StudioSpotlight::InlineCode, true) => "定位 · 行内代码胶囊",
        (StudioSpotlight::InlineCode, false) => "Spot · Inline Code",
        (StudioSpotlight::CodeBlock, true) => "定位 · 多行代码块容器",
        (StudioSpotlight::CodeBlock, false) => "Spot · Code Block",
        (StudioSpotlight::SyntaxToken, true) => "定位 · 代码语法着色",
        (StudioSpotlight::SyntaxToken, false) => "Spot · Syntax Colors",
        (StudioSpotlight::Table, true) => "定位 · Markdown 表格样式",
        (StudioSpotlight::Table, false) => "Spot · Markdown Table",
        (StudioSpotlight::List, true) => "定位 · 列表项目符号",
        (StudioSpotlight::List, false) => "Spot · List Bullets",
        (StudioSpotlight::Hr, true) => "定位 · 水平分隔线",
        (StudioSpotlight::Hr, false) => "Spot · Horizontal Rule",
        (StudioSpotlight::Link, true) => "定位 · 超链接下划线与色彩",
        (StudioSpotlight::Link, false) => "Spot · Links",
        (StudioSpotlight::Mark, true) => "定位 · 文本强调与荧光高亮",
        (StudioSpotlight::Mark, false) => "Spot · Strong / Em / Mark",
        (StudioSpotlight::Alert, true) => "定位 · Callout / Alert 提示框",
        (StudioSpotlight::Alert, false) => "Spot · Callout Alerts",
        (StudioSpotlight::Ansi, true) => "定位 · 集成终端 16 色 ANSI",
        (StudioSpotlight::Ansi, false) => "Spot · Terminal ANSI Colors",
        (StudioSpotlight::ErrorWarn, true) => "定位 · 错误与警告语义状态",
        (StudioSpotlight::ErrorWarn, false) => "Spot · Error & Warning",
    }
}

pub(crate) fn field_spotlight(field: ThemeStudioField) -> Option<StudioSpotlight> {
    Some(match field {
        ThemeStudioField::PaletteFrame => StudioSpotlight::Frame,
        ThemeStudioField::PaletteCard => StudioSpotlight::EditorBg,
        ThemeStudioField::PalettePopup => StudioSpotlight::Popup,
        ThemeStudioField::PaletteText => StudioSpotlight::BodyText,
        ThemeStudioField::PaletteTextMuted | ThemeStudioField::PaletteTextDim => {
            StudioSpotlight::MutedText
        }
        ThemeStudioField::PaletteAccent | ThemeStudioField::PaletteAccentFill => {
            StudioSpotlight::PrimaryBtn
        }
        ThemeStudioField::PaletteSelection => StudioSpotlight::Selection,
        ThemeStudioField::PaletteError | ThemeStudioField::PaletteWarning => {
            StudioSpotlight::ErrorWarn
        }
        ThemeStudioField::PaletteGutterNormal | ThemeStudioField::PaletteGutterCurrent => {
            StudioSpotlight::Gutter
        }
        ThemeStudioField::PaletteGitModified
        | ThemeStudioField::PaletteGitAdded
        | ThemeStudioField::PaletteGitDeleted
        | ThemeStudioField::PaletteGitConflict => StudioSpotlight::Git,
        ThemeStudioField::Chrome(0) => StudioSpotlight::TopBar,
        ThemeStudioField::Chrome(1) => StudioSpotlight::Sidebar,
        ThemeStudioField::Chrome(2) => StudioSpotlight::EditorBg,
        ThemeStudioField::Chrome(3) => StudioSpotlight::StatusBar,
        ThemeStudioField::Chrome(4 | 5) => StudioSpotlight::Tabs,
        ThemeStudioField::Chrome(6..=8) => StudioSpotlight::GroupCard,
        ThemeStudioField::Chrome(9..=11) => StudioSpotlight::ControlBtn,
        ThemeStudioField::Chrome(12..=14) => StudioSpotlight::Popup,
        ThemeStudioField::Chrome(15) => StudioSpotlight::HoverRow,
        ThemeStudioField::Chrome(16..=18) => StudioSpotlight::SelectedRow,
        ThemeStudioField::Chrome(19 | 20) => StudioSpotlight::Switch,
        ThemeStudioField::Chrome(21 | 23 | 24) => StudioSpotlight::Folder,
        ThemeStudioField::Chrome(22) => StudioSpotlight::CurrentLine,
        ThemeStudioField::Chrome(25) => StudioSpotlight::Selection,
        ThemeStudioField::Chrome(26 | 27) => StudioSpotlight::SearchMatch,
        ThemeStudioField::Chrome(28) => StudioSpotlight::Caret,
        ThemeStudioField::Chrome(29 | 30) => StudioSpotlight::Scrollbar,
        ThemeStudioField::Syntax(_) => StudioSpotlight::SyntaxToken,
        ThemeStudioField::Alert(_) => StudioSpotlight::Alert,
        ThemeStudioField::Ansi(_) => StudioSpotlight::Ansi,
        ThemeStudioField::FontSlot(0 | 1) => StudioSpotlight::TopBar,
        ThemeStudioField::FontSlot(2 | 3) => StudioSpotlight::BodyText,
        ThemeStudioField::FontSlot(4 | 5) => StudioSpotlight::Heading,
        ThemeStudioField::FontSlot(6 | 7) => StudioSpotlight::CodeBlock,
        ThemeStudioField::FontSlot(8) => StudioSpotlight::Mark,
        ThemeStudioField::HeadingsColor
        | ThemeStudioField::HeadingColor(_)
        | ThemeStudioField::HeadingRuleColor(_) => StudioSpotlight::Heading,
        ThemeStudioField::QuoteColor
        | ThemeStudioField::QuoteBarColor
        | ThemeStudioField::QuoteBg => StudioSpotlight::Blockquote,
        ThemeStudioField::InlineCodeColor
        | ThemeStudioField::InlineCodeBg
        | ThemeStudioField::InlineCodeBorder => StudioSpotlight::InlineCode,
        ThemeStudioField::CodeBg | ThemeStudioField::CodeBorder => StudioSpotlight::CodeBlock,
        ThemeStudioField::TableHeaderBg
        | ThemeStudioField::TableHeaderColor
        | ThemeStudioField::TableStripeBg
        | ThemeStudioField::TableBorder
        | ThemeStudioField::TableLine => StudioSpotlight::Table,
        ThemeStudioField::ListColor => StudioSpotlight::List,
        ThemeStudioField::HrColor => StudioSpotlight::Hr,
        ThemeStudioField::LinkColor => StudioSpotlight::Link,
        ThemeStudioField::StrongColor
        | ThemeStudioField::EmColor
        | ThemeStudioField::MarkBg
        | ThemeStudioField::MarkColor => StudioSpotlight::Mark,
        ThemeStudioField::MetaName
        | ThemeStudioField::MetaId
        | ThemeStudioField::MetaAuthor
        | ThemeStudioField::MetaDesc
        | ThemeStudioField::Chrome(_)
        | ThemeStudioField::FontSlot(_) => return None,
    })
}

fn metric_spotlight(m: ThemeStudioMetric) -> Option<StudioSpotlight> {
    Some(match m {
        ThemeStudioMetric::FontSize
        | ThemeStudioMetric::LineHeight
        | ThemeStudioMetric::ParagraphGap
        | ThemeStudioMetric::LetterSpacing
        | ThemeStudioMetric::ContentWidth => StudioSpotlight::BodyText,
        ThemeStudioMetric::HeadingsWeight
        | ThemeStudioMetric::HeadingsLineHeight
        | ThemeStudioMetric::HeadingsMarginTop
        | ThemeStudioMetric::HeadingsMarginBottom
        | ThemeStudioMetric::HeadingScale(_)
        | ThemeStudioMetric::HeadingWeight(_)
        | ThemeStudioMetric::HeadingLineHeight(_)
        | ThemeStudioMetric::HeadingMarginTop(_)
        | ThemeStudioMetric::HeadingMarginBottom(_) => StudioSpotlight::Heading,
        ThemeStudioMetric::QuoteBarWidth
        | ThemeStudioMetric::QuoteIndent
        | ThemeStudioMetric::QuoteRadius => StudioSpotlight::Blockquote,
        ThemeStudioMetric::InlineCodeScale | ThemeStudioMetric::InlineCodeRadius => {
            StudioSpotlight::InlineCode
        }
        ThemeStudioMetric::CodeScale
        | ThemeStudioMetric::CodeLineHeight
        | ThemeStudioMetric::CodeRadius => StudioSpotlight::CodeBlock,
        ThemeStudioMetric::TableScale | ThemeStudioMetric::TableRadius => StudioSpotlight::Table,
        ThemeStudioMetric::ListIndent | ThemeStudioMetric::ListGap => StudioSpotlight::List,
        ThemeStudioMetric::HrHeight | ThemeStudioMetric::HrMargin => StudioSpotlight::Hr,
        ThemeStudioMetric::StrongWeight => StudioSpotlight::Mark,
    })
}

fn choice_spotlight(c: ThemeStudioChoice) -> Option<StudioSpotlight> {
    Some(match c {
        ThemeStudioChoice::TintedTab => StudioSpotlight::Tabs,
        ThemeStudioChoice::HeadingsAlign
        | ThemeStudioChoice::HeadingAlign(_)
        | ThemeStudioChoice::HeadingRule(_) => StudioSpotlight::Heading,
        ThemeStudioChoice::QuoteStyle => StudioSpotlight::Blockquote,
        ThemeStudioChoice::CodeStyle => StudioSpotlight::CodeBlock,
        ThemeStudioChoice::TableStyle => StudioSpotlight::Table,
        ThemeStudioChoice::ListBullet => StudioSpotlight::List,
        ThemeStudioChoice::LinkUnderline => StudioSpotlight::Link,
        ThemeStudioChoice::EmStyle => StudioSpotlight::Mark,
    })
}

fn font_spotlight(slot: usize) -> Option<StudioSpotlight> {
    Some(match slot {
        0 | 1 => StudioSpotlight::TopBar,
        2 | 3 => StudioSpotlight::BodyText,
        4 | 5 => StudioSpotlight::Heading,
        6 | 7 => StudioSpotlight::CodeBlock,
        8 => StudioSpotlight::Mark,
        _ => return None,
    })
}

/// 返回任意字段的 `(中文/英文名称, 所在界面或文档位置描述)`。
pub(crate) fn field_meta(field: ThemeStudioField, zh: bool) -> (&'static str, &'static str) {
    match (field, zh) {
        (ThemeStudioField::MetaName, true) => {
            ("主题名称", "外观主题选择器与工作室预览中显示的标题")
        }
        (ThemeStudioField::MetaName, false) => (
            "Theme Name",
            "Shown in Appearance settings and Studio preview",
        ),
        (ThemeStudioField::MetaId, true) => ("主题标识 ID", "用户主题目录名与配置文件中的稳定 ID"),
        (ThemeStudioField::MetaId, false) => {
            ("Theme ID", "Stable directory name and config identifier")
        }
        (ThemeStudioField::MetaAuthor, true) => ("作者", "主题清单中的创作者署名"),
        (ThemeStudioField::MetaAuthor, false) => ("Author", "Creator attribution in theme.toml"),
        (ThemeStudioField::MetaDesc, true) => ("主题简介", "可选的一句话风格描述"),
        (ThemeStudioField::MetaDesc, false) => {
            ("Description", "Optional short summary of the theme")
        }

        (ThemeStudioField::PaletteFrame, true) => {
            ("窗口外框底色 · frame", "窗口背景、默认侧栏与标题栏外框底色")
        }
        (ThemeStudioField::PaletteFrame, false) => (
            "Window Frame · frame",
            "Outer window chrome, default sidebar and title bar",
        ),
        (ThemeStudioField::PaletteCard, true) => (
            "编辑器与文档纸面 · card",
            "代码编辑区与 Markdown 预览卡片主底色",
        ),
        (ThemeStudioField::PaletteCard, false) => (
            "Editor & Page Surface · card",
            "Main editor and Markdown document canvas",
        ),
        (ThemeStudioField::PalettePopup, true) => (
            "弹出浮层底色 · popup",
            "右键菜单、命令面板与下拉列表面板背景",
        ),
        (ThemeStudioField::PalettePopup, false) => (
            "Popup Surface · popup",
            "Context menus, command palette, and dropdown panels",
        ),
        (ThemeStudioField::PaletteText, true) => (
            "主文字前景色 · text",
            "正文段落、窗口标题与高对比度标签文字",
        ),
        (ThemeStudioField::PaletteText, false) => (
            "Primary Text · text",
            "Main body copy, primary titles, and labels",
        ),
        (ThemeStudioField::PaletteTextMuted, true) => (
            "次要说明文字 · text_muted",
            "描述文本、侧栏次级条目与状态信息",
        ),
        (ThemeStudioField::PaletteTextMuted, false) => (
            "Muted Text · text_muted",
            "Descriptions, secondary tree items, and metadata",
        ),
        (ThemeStudioField::PaletteTextDim, true) => {
            ("占位与弱提示 · text_dim", "输入框占位符与禁用意图文字")
        }
        (ThemeStudioField::PaletteTextDim, false) => {
            ("Dim Text · text_dim", "Placeholders and disabled hints")
        }
        (ThemeStudioField::PaletteAccent, true) => (
            "主强调色 · accent",
            "激活标签点缀、焦点边框、链接与按钮高亮",
        ),
        (ThemeStudioField::PaletteAccent, false) => (
            "Accent Color · accent",
            "Active highlights, focus rings, links, and selection",
        ),
        (ThemeStudioField::PaletteAccentFill, true) => (
            "实心主按钮底色 · accent_fill",
            "主按钮与强高亮胶囊的填充色（搭配白色文字）",
        ),
        (ThemeStudioField::PaletteAccentFill, false) => (
            "Primary Button Fill · accent_fill",
            "Solid fill for primary action buttons",
        ),
        (ThemeStudioField::PaletteSelection, true) => (
            "文本选区底色 · selection",
            "编辑区与只读预览中拖选文字的半透明高亮",
        ),
        (ThemeStudioField::PaletteSelection, false) => (
            "Selection Highlight · selection",
            "Text selection background across editor and preview",
        ),
        (ThemeStudioField::PaletteError, true) => {
            ("错误状态色 · error", "校验失败提示、危险按钮与诊断报错标红")
        }
        (ThemeStudioField::PaletteError, false) => (
            "Error Color · error",
            "Validation errors and destructive indicators",
        ),
        (ThemeStudioField::PaletteWarning, true) => {
            ("警告状态色 · warning", "对比度警示与非阻塞提醒徽章")
        }
        (ThemeStudioField::PaletteWarning, false) => (
            "Warning Color · warning",
            "Contrast warnings and caution indicators",
        ),
        (ThemeStudioField::PaletteGutterNormal, true) => (
            "常规行号文字 · gutter[0]",
            "编辑区左侧行号栏的常规行号数字色",
        ),
        (ThemeStudioField::PaletteGutterNormal, false) => (
            "Gutter Line Numbers · gutter[0]",
            "Default line numbers in the editor gutter",
        ),
        (ThemeStudioField::PaletteGutterCurrent, true) => (
            "当前行号文字 · gutter[1]",
            "光标所在行在左侧行号栏中的强调颜色",
        ),
        (ThemeStudioField::PaletteGutterCurrent, false) => (
            "Current Line Number · gutter[1]",
            "Active line number in the editor gutter",
        ),
        (ThemeStudioField::PaletteGitModified, true) => {
            ("Git 修改标记 · git[0]", "行号旁提示已修改行的竖条标识颜色")
        }
        (ThemeStudioField::PaletteGitModified, false) => (
            "Git Modified · git[0]",
            "Gutter indicator bar for modified lines",
        ),
        (ThemeStudioField::PaletteGitAdded, true) => {
            ("Git 新增标记 · git[1]", "行号旁提示新增行的竖条标识颜色")
        }
        (ThemeStudioField::PaletteGitAdded, false) => {
            ("Git Added · git[1]", "Gutter indicator bar for added lines")
        }
        (ThemeStudioField::PaletteGitDeleted, true) => {
            ("Git 删除标记 · git[2]", "行号旁提示删除行位置的颜色")
        }
        (ThemeStudioField::PaletteGitDeleted, false) => {
            ("Git Deleted · git[2]", "Gutter indicator for deleted lines")
        }
        (ThemeStudioField::PaletteGitConflict, true) => {
            ("Git 冲突标记 · git[3]", "合并冲突行号指示颜色")
        }
        (ThemeStudioField::PaletteGitConflict, false) => (
            "Git Conflict · git[3]",
            "Gutter indicator for merge conflicts",
        ),

        (ThemeStudioField::Chrome(i), zh) => chrome_meta(i, zh),
        (ThemeStudioField::Syntax(i), zh) => syntax_meta(i, zh),
        (ThemeStudioField::Alert(i), zh) => alert_meta(i, zh),
        (ThemeStudioField::Ansi(i), zh) => ansi_meta(i, zh),

        (ThemeStudioField::HeadingsColor, true) => {
            ("标题统一默认色", "H1–H6 未单独指定颜色时的通用文字色")
        }
        (ThemeStudioField::HeadingsColor, false) => {
            ("All Headings Color", "Fallback color shared across H1–H6")
        }
        (ThemeStudioField::HeadingColor(_), true) => {
            ("当前级标题文字色", "所选标题层级的前景文字颜色")
        }
        (ThemeStudioField::HeadingColor(_), false) => {
            ("Heading Color", "Foreground color of this heading level")
        }
        (ThemeStudioField::HeadingRuleColor(_), true) => {
            ("当前级标题装饰线色", "底线、双线或左侧色条的颜色")
        }
        (ThemeStudioField::HeadingRuleColor(_), false) => (
            "Heading Rule Color",
            "Color of underline, double rule, or left bar",
        ),
        (ThemeStudioField::QuoteColor, true) => ("引用正文文字色", "Markdown 引用块内部的文字颜色"),
        (ThemeStudioField::QuoteColor, false) => {
            ("Blockquote Text", "Text color inside Markdown blockquotes")
        }
        (ThemeStudioField::QuoteBarColor, true) => ("引用左侧竖线色", "引用块左缘装饰竖条的颜色"),
        (ThemeStudioField::QuoteBarColor, false) => {
            ("Blockquote Bar", "Accent bar along blockquote left edge")
        }
        (ThemeStudioField::QuoteBg, true) => {
            ("引用卡片底色", "当引用样式为 tinted/背景填充时的底色")
        }
        (ThemeStudioField::QuoteBg, false) => {
            ("Blockquote Background", "Fill color for tinted blockquotes")
        }
        (ThemeStudioField::InlineCodeColor, true) => {
            ("行内代码文字色", "正文里 `code` 胶囊中的等宽文字颜色")
        }
        (ThemeStudioField::InlineCodeColor, false) => {
            ("Inline Code Text", "Foreground inside inline `code` pills")
        }
        (ThemeStudioField::InlineCodeBg, true) => {
            ("行内代码底色", "正文里 `code` 胶囊的背景填充色")
        }
        (ThemeStudioField::InlineCodeBg, false) => (
            "Inline Code Background",
            "Background fill of inline `code` pills",
        ),
        (ThemeStudioField::InlineCodeBorder, true) => {
            ("行内代码边框色", "行内 `code` 胶囊的细描边颜色")
        }
        (ThemeStudioField::InlineCodeBorder, false) => (
            "Inline Code Border",
            "Stroke color around inline `code` pills",
        ),
        (ThemeStudioField::CodeBg, true) => ("代码块底色", "多行 ``` 代码块卡片背景色"),
        (ThemeStudioField::CodeBg, false) => (
            "Code Block Background",
            "Container fill for fenced code blocks",
        ),
        (ThemeStudioField::CodeBorder, true) => {
            ("代码块边框色", "outline 样式代码块的外围描边颜色")
        }
        (ThemeStudioField::CodeBorder, false) => {
            ("Code Block Border", "Stroke color for outlined code blocks")
        }
        (ThemeStudioField::TableHeaderBg, true) => ("表头背景色", "Markdown 表格第一行表头的底色"),
        (ThemeStudioField::TableHeaderBg, false) => {
            ("Table Header Bg", "Background fill of table header row")
        }
        (ThemeStudioField::TableHeaderColor, true) => {
            ("表头文字色", "Markdown 表格表头单元格的文字色")
        }
        (ThemeStudioField::TableHeaderColor, false) => {
            ("Table Header Text", "Foreground text of table header row")
        }
        (ThemeStudioField::TableStripeBg, true) => {
            ("斑马纹隔行底色", "striped/grid_striped 表格偶数行背景")
        }
        (ThemeStudioField::TableStripeBg, false) => {
            ("Table Stripe Bg", "Alternating row fill in striped tables")
        }
        (ThemeStudioField::TableBorder, true) => ("表格外框线色", "Markdown 表格四周边界线颜色"),
        (ThemeStudioField::TableBorder, false) => {
            ("Table Outer Border", "Outer border around Markdown tables")
        }
        (ThemeStudioField::TableLine, true) => ("单元格分隔线色", "表内行列之间的发丝分隔线颜色"),
        (ThemeStudioField::TableLine, false) => {
            ("Table Grid Line", "Inner cell divider stroke in tables")
        }
        (ThemeStudioField::ListColor, true) => {
            ("列表项目符号色", "无序/有序列表圆点、短横或序号颜色")
        }
        (ThemeStudioField::ListColor, false) => {
            ("List Marker Color", "Color of list bullets and numbers")
        }
        (ThemeStudioField::HrColor, true) => ("水平分割线颜色", "Markdown `---` 分隔横线的颜色"),
        (ThemeStudioField::HrColor, false) => {
            ("Horizontal Rule Color", "Stroke color of `---` rules")
        }
        (ThemeStudioField::LinkColor, true) => ("超链接文字色", "Markdown `[链接](url)` 的前景色"),
        (ThemeStudioField::LinkColor, false) => ("Link Text Color", "Color of Markdown hyperlinks"),
        (ThemeStudioField::StrongColor, true) => {
            ("加粗文本颜色", "`**加粗**` 片段的文字颜色（留空跟随正文）")
        }
        (ThemeStudioField::StrongColor, false) => ("Strong Text Color", "Color of `**bold**` text"),
        (ThemeStudioField::EmColor, true) => ("斜体/强调颜色", "`*斜体*` 或楷体强调片段的文字颜色"),
        (ThemeStudioField::EmColor, false) => {
            ("Emphasis Color", "Color of `*italic*` or emphasized spans")
        }
        (ThemeStudioField::MarkBg, true) => ("荧光标记底色", "`==高亮==` 行内标记的背景颜色"),
        (ThemeStudioField::MarkBg, false) => (
            "Highlight Background",
            "Fill color for `==highlight==` marks",
        ),
        (ThemeStudioField::MarkColor, true) => ("荧光标记文字色", "`==高亮==` 内部的前景文字颜色"),
        (ThemeStudioField::MarkColor, false) => (
            "Highlight Text",
            "Foreground color inside `==highlight==` marks",
        ),
        (ThemeStudioField::FontSlot(_), true) => ("字体优先链", "按顺序匹配的字族与降级链"),
        (ThemeStudioField::FontSlot(_), false) => {
            ("Font Fallback Chain", "Ordered family chain for this slot")
        }
    }
}

fn chrome_meta(i: usize, zh: bool) -> (&'static str, &'static str) {
    let zh_table: [(&str, &str); 31] = [
        (
            "顶部栏底色 · top_bar_bg",
            "主窗口顶部标签栏与工具栏整条底色",
        ),
        ("侧栏底色 · sidebar_bg", "左侧工作区文件树与大纲侧栏背景"),
        (
            "编辑器背景覆写 · editor_bg",
            "单独覆写编辑器区域底色（默认跟随 card）",
        ),
        (
            "底部状态栏底色 · status_bar_bg",
            "窗口最底部字数、行列与 Git 分支栏底色",
        ),
        ("激活标签填充 · tab_fill", "当前打开文件标签卡片的底色"),
        (
            "标签分隔竖线 · tab_divider",
            "顶部多个未激活标签之间的细分隔线",
        ),
        (
            "设置卡片底色 · group_bg",
            "设置项分组卡片、侧栏模块卡片填充底色",
        ),
        (
            "卡片与栏分隔边框 · group_border",
            "侧栏/顶栏分界线与设置卡片外框线",
        ),
        (
            "卡片行间细线 · separator",
            "同一设置卡片内部各设置行之间的发丝线",
        ),
        (
            "按钮与输入框底色 · control_bg",
            "普通按钮、输入框、下拉触发器默认底色",
        ),
        (
            "控件描边色 · control_border",
            "普通按钮与表单输入框的常规边框线",
        ),
        (
            "全局细边框 · border",
            "通用窗口描边、表格/分割线默认引用色 `$border`",
        ),
        ("弹窗边框 · popup_border", "右键菜单与弹出面板外圈细描边"),
        (
            "弹窗投影色 · shadow",
            "浮层与弹出菜单下方的软阴影 RGBA 颜色",
        ),
        (
            "模态遮罩色 · scrim",
            "打开设置/对话框时盖在主窗口上的半透明遮罩",
        ),
        (
            "控件与列表悬停 · hover",
            "鼠标移到按钮、菜单项或文件树行时的底色",
        ),
        (
            "激活选中行 · selected",
            "窗口聚焦时侧栏/菜单当前选中项的底色",
        ),
        (
            "非主区选中底色 · selected_inactive",
            "窗口未聚焦时仍保留的浅选中标记底色",
        ),
        (
            "失焦编辑器选中 · selected_unfocused",
            "焦点离开编辑器后选区文字保持的背景色",
        ),
        (
            "开关关闭轨道 · switch_off",
            "开关按钮处于关闭状态时的胶囊底色",
        ),
        ("开关圆形滑钮 · switch_knob", "开关胶囊内部滑动小圆点颜色"),
        ("文件夹图标色 · folder", "文件树中目录文件夹图标的颜色"),
        (
            "当前行高亮 · current_line",
            "代码编辑区光标所在整行的微妙背景底色",
        ),
        (
            "缩进参考线 · indent_guide",
            "编辑区内非激活嵌套层级的竖直对齐参考线",
        ),
        (
            "当前块缩进线 · indent_guide_active",
            "光标所在代码块层级的高亮对齐线",
        ),
        (
            "配对括号高亮 · match_brace",
            "光标紧邻括号时一对 `()`/`{}` 的提示底色",
        ),
        (
            "查找命中高亮 · search_match",
            "页面查找（⌘F）所有匹配结果的半透明标记色",
        ),
        (
            "当前查找焦点 · search_current",
            "页面查找中当前正跳到的第 N 项聚焦亮色",
        ),
        (
            "输入光标颜色 · caret",
            "编辑器与各类文本输入框闪烁竖线的颜色",
        ),
        (
            "滚动条默认滑块 · scrollbar",
            "编辑器、预览与设置面板常规状态的滚动条",
        ),
        (
            "滚动条悬停激活 · scrollbar_active",
            "鼠标移上或正在拖动滚动条滑块时的颜色",
        ),
    ];
    let en_table: [(&str, &str); 31] = [
        (
            "Top Bar Bg · top_bar_bg",
            "Background strip of window title and tab bar",
        ),
        (
            "Sidebar Bg · sidebar_bg",
            "Left file tree and outline sidebar fill",
        ),
        (
            "Editor Bg · editor_bg",
            "Override editor canvas separately from card",
        ),
        (
            "Status Bar Bg · status_bar_bg",
            "Bottom status bar background strip",
        ),
        (
            "Active Tab Fill · tab_fill",
            "Background of the currently active tab",
        ),
        (
            "Tab Divider · tab_divider",
            "Hairline divider between inactive tabs",
        ),
        (
            "Group Card Bg · group_bg",
            "Fill color of settings cards and panel groups",
        ),
        (
            "Panel Border · group_border",
            "Border of cards, sidebar, and bar edges",
        ),
        (
            "Row Separator · separator",
            "Hairline divider between rows inside a card",
        ),
        (
            "Control Bg · control_bg",
            "Default fill for buttons, inputs, and dropdowns",
        ),
        (
            "Control Border · control_border",
            "Outline stroke on buttons and text fields",
        ),
        (
            "Global Border · border",
            "Shared hairline stroke referenced by `$border`",
        ),
        (
            "Popup Border · popup_border",
            "Border around menus and floating popovers",
        ),
        (
            "Drop Shadow · shadow",
            "Soft shadow color under popups and cards",
        ),
        (
            "Modal Scrim · scrim",
            "Backdrop dim layer behind modal dialogs",
        ),
        (
            "Hover Fill · hover",
            "Background fill when hovering controls or rows",
        ),
        (
            "Selected Row · selected",
            "Active selection fill in trees and lists",
        ),
        (
            "Inactive Selection · selected_inactive",
            "Selection fill when pane lacks focus",
        ),
        (
            "Unfocused Selection · selected_unfocused",
            "Text selection when editor is unfocused",
        ),
        (
            "Switch Track Off · switch_off",
            "Toggle switch track when turned off",
        ),
        (
            "Switch Knob · switch_knob",
            "Circular thumb color inside toggle switches",
        ),
        (
            "Folder Icon · folder",
            "Folder glyph tint in the workspace tree",
        ),
        (
            "Current Line · current_line",
            "Subtle highlight across the caret's line",
        ),
        (
            "Indent Guide · indent_guide",
            "Vertical indentation guides in the editor",
        ),
        (
            "Active Indent Guide · indent_guide_active",
            "Highlighted indent guide for active block",
        ),
        (
            "Bracket Match · match_brace",
            "Highlight behind matching delimiters",
        ),
        (
            "Search Match · search_match",
            "Highlight color for all Find matches",
        ),
        (
            "Current Match · search_current",
            "Emphasized highlight for active Find hit",
        ),
        (
            "Caret Color · caret",
            "Text cursor color across editor and inputs",
        ),
        ("Scrollbar · scrollbar", "Resting scrollbar thumb color"),
        (
            "Active Scrollbar · scrollbar_active",
            "Hovered or dragged scrollbar thumb color",
        ),
    ];
    let table = if zh { &zh_table } else { &en_table };
    table
        .get(i)
        .copied()
        .unwrap_or(("Chrome Token", "UI chrome color"))
}

fn syntax_meta(i: usize, zh: bool) -> (&'static str, &'static str) {
    let zh_table: [(&str, &str); 9] = [
        (
            "代码默认文本 · text",
            "普通标识符、运算符与变量名基础前景色",
        ),
        (
            "关键字 · keyword",
            "`fn` / `let` / `if` / `return` / `async` 等语言关键字",
        ),
        ("内置与类型 · builtin", "标准库类型、内建函数与基础原语名"),
        ("字符串 · string", "单双引号字符串、模板字符与正则表达式"),
        (
            "数值与常量 · number",
            "数字字面量、`true`/`false` 与布尔/枚举常量",
        ),
        ("注释 · comment", "行注释 `//`、块注释 `/* */` 与文档注释"),
        ("函数与方法 · function", "函数声明名称与方法调用标识符"),
        (
            "装饰与宏 · decorator",
            "Rust 属性 `#[...]`、宏与 `@decorator` 标记",
        ),
        (
            "属性与字段 · property",
            "结构体字段、JSON/TOML 键名与对象成员",
        ),
    ];
    let en_table: [(&str, &str); 9] = [
        (
            "Plain Code · text",
            "Default identifiers, operators, and variables",
        ),
        (
            "Keyword · keyword",
            "Language keywords like fn, let, if, return",
        ),
        (
            "Builtin & Type · builtin",
            "Built-in types, primitives, and core symbols",
        ),
        ("String · string", "Quoted literals, escapes, and templates"),
        (
            "Number · number",
            "Numeric literals and boolean/nil constants",
        ),
        ("Comment · comment", "Line, block, and doc comments"),
        (
            "Function · function",
            "Function definitions and call identifiers",
        ),
        (
            "Decorator & Macro · decorator",
            "Attributes, macros, and `@annotations`",
        ),
        (
            "Property · property",
            "Struct fields, object keys, and TOML/JSON keys",
        ),
    ];
    let table = if zh { &zh_table } else { &en_table };
    table
        .get(i)
        .copied()
        .unwrap_or(("Syntax Token", "Code syntax color"))
}

fn alert_meta(i: usize, zh: bool) -> (&'static str, &'static str) {
    let zh_table: [(&str, &str); 5] = [
        ("信息提示 · [!NOTE]", "蓝色系背景与标题条，用于补充背景说明"),
        (
            "技巧建议 · [!TIP]",
            "绿色系背景与标题条，用于操作技巧与最佳实践",
        ),
        (
            "重点强调 · [!IMPORTANT]",
            "紫蓝系背景与标题条，用于关键前置条件说明",
        ),
        (
            "注意警示 · [!WARNING]",
            "琥珀色系背景与标题条，用于兼容性或风险提醒",
        ),
        (
            "高危警告 · [!CAUTION]",
            "红色系背景与标题条，用于破坏性操作提示",
        ),
    ];
    let en_table: [(&str, &str); 5] = [
        (
            "Note Callout · [!NOTE]",
            "Blue callout accent for helpful context",
        ),
        (
            "Tip Callout · [!TIP]",
            "Green callout accent for helpful advice",
        ),
        (
            "Important Callout · [!IMPORTANT]",
            "Indigo/purple callout accent for key info",
        ),
        (
            "Warning Callout · [!WARNING]",
            "Amber callout accent for caution notes",
        ),
        (
            "Caution Callout · [!CAUTION]",
            "Red callout accent for high-risk warnings",
        ),
    ];
    let table = if zh { &zh_table } else { &en_table };
    table
        .get(i)
        .copied()
        .unwrap_or(("Alert Color", "Callout alert color"))
}

fn ansi_meta(i: usize, zh: bool) -> (&'static str, &'static str) {
    const ZH_NAMES: [&str; 16] = [
        "0 · 黑色 (Black)",
        "1 · 红色 (Red)",
        "2 · 绿色 (Green)",
        "3 · 黄色 (Yellow)",
        "4 · 蓝色 (Blue)",
        "5 · 品红 (Magenta)",
        "6 · 青色 (Cyan)",
        "7 · 浅灰 (White)",
        "8 · 亮黑 (Bright Black)",
        "9 · 亮红 (Bright Red)",
        "10 · 亮绿 (Bright Green)",
        "11 · 亮黄 (Bright Yellow)",
        "12 · 亮蓝 (Bright Blue)",
        "13 · 亮品红 (Bright Magenta)",
        "14 · 亮青 (Bright Cyan)",
        "15 · 纯白 (Bright White)",
    ];
    const EN_NAMES: [&str; 16] = [
        "ANSI 0 · Black",
        "ANSI 1 · Red",
        "ANSI 2 · Green",
        "ANSI 3 · Yellow",
        "ANSI 4 · Blue",
        "ANSI 5 · Magenta",
        "ANSI 6 · Cyan",
        "ANSI 7 · White",
        "ANSI 8 · Bright Black",
        "ANSI 9 · Bright Red",
        "ANSI 10 · Bright Green",
        "ANSI 11 · Bright Yellow",
        "ANSI 12 · Bright Blue",
        "ANSI 13 · Bright Magenta",
        "ANSI 14 · Bright Cyan",
        "ANSI 15 · Bright White",
    ];
    let name = if zh {
        ZH_NAMES.get(i).copied().unwrap_or("ANSI")
    } else {
        EN_NAMES.get(i).copied().unwrap_or("ANSI")
    };
    let desc = if zh {
        "集成终端命令行输出与 TUI 应用使用的调色板"
    } else {
        "Terminal emulator ANSI color slot"
    };
    (name, desc)
}
