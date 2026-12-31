//! 单文件与独立资源目录 HTML 导出器：忠实承接当前主题配色与印刷排版规则。

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::markdown::{ExportLinks, format_wikilink_dest};
use pulldown_cmark::{Event, LinkType, Tag, html};

use super::{
    MAX_INLINE_ASSET_BYTES, escape_html_attr, escape_html_text, resolve_local_asset,
    sanitize_css_color, sanitize_css_font_stack, sanitize_css_page_size, sanitize_image_url,
    sanitize_link_url, split_front_matter,
};

/// 标题装饰线样式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HtmlHeadingRule {
    /// 无装饰线。
    #[default]
    None,
    /// 底部单线。
    Below,
    /// 底部双线。
    Double,
    /// 左侧竖条（居中时为底部短条）。
    LeftBar,
}

/// 标题等级徽章位置。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HtmlHeadingBadge {
    /// 不显示徽章。
    #[default]
    None,
    /// 行内前缀徽章。
    Prefix,
    /// 左侧槽位徽章。
    Gutter,
}

/// 标题字体槽位。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HtmlHeadingFont {
    /// 标题字体栈。
    #[default]
    Heading,
    /// 正文字体栈。
    Body,
    /// 等宽代码字体栈。
    Mono,
}

/// 单个标题级别（H1–H6）的导出样式。
#[derive(Debug, Clone, PartialEq)]
pub struct HtmlHeadingStyle {
    /// 字号相对正文的比例。
    pub scale: f32,
    /// 字重；`None` 使用浏览器默认粗体。
    pub weight: Option<u16>,
    /// 行高倍数。
    pub line_height: f32,
    /// 上外边距（em）。
    pub margin_top: f32,
    /// 下外边距（em）。
    pub margin_bottom: f32,
    /// 是否居中对齐。
    pub center: bool,
    /// 是否将 ASCII 字母转为大写。
    pub uppercase: bool,
    /// 字体槽位。
    pub font: HtmlHeadingFont,
    /// 独立字间距（em）。
    pub letter_spacing: Option<f32>,
    /// 装饰线样式。
    pub rule: HtmlHeadingRule,
    /// 装饰线粗细（px）。
    pub rule_width: f32,
    /// 前景色。
    pub color: Option<String>,
    /// 装饰线颜色。
    pub rule_color: Option<String>,
    /// 盒背景色。
    pub bg: Option<String>,
    /// 盒边框色。
    pub border: Option<String>,
    /// 盒边框宽（px）。
    pub border_width: f32,
    /// 盒圆角（px）。
    pub radius: f32,
    /// 盒水平内边距（em）。
    pub padding_x: f32,
    /// 盒垂直内边距（em）。
    pub padding_y: f32,
    /// 等级徽章位置。
    pub badge: HtmlHeadingBadge,
    /// 徽章文字色。
    pub badge_color: Option<String>,
    /// 徽章背景色。
    pub badge_bg: Option<String>,
    /// 徽章圆角（px）。
    pub badge_radius: f32,
}

impl Default for HtmlHeadingStyle {
    fn default() -> Self {
        Self {
            scale: 1.0,
            weight: None,
            line_height: 1.3,
            margin_top: 1.25,
            margin_bottom: 0.6,
            center: false,
            uppercase: false,
            font: HtmlHeadingFont::Heading,
            letter_spacing: None,
            rule: HtmlHeadingRule::None,
            rule_width: 1.0,
            color: None,
            rule_color: None,
            bg: None,
            border: None,
            border_width: 1.0,
            radius: 0.0,
            padding_x: 0.0,
            padding_y: 0.0,
            badge: HtmlHeadingBadge::None,
            badge_color: None,
            badge_bg: None,
            badge_radius: 4.0,
        }
    }
}

/// 引用块导出样式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HtmlQuoteStyle {
    /// 侧边线。
    #[default]
    Bar,
    /// 仅缩进无边线。
    Plain,
    /// 底色加侧边线。
    Tinted,
}

/// 表格导出样式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HtmlTableStyle {
    /// 完整横竖网格线。
    #[default]
    Grid,
    /// 仅横线（支持三线表外/表头/内线宽）。
    Horizontal,
    /// 交替行底色。
    Striped,
    /// 网格线叠加斑马纹。
    GridStriped,
}

/// 无序列表项目符号导出样式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HtmlListBullet {
    /// 实心圆点。
    #[default]
    Disc,
    /// 短横线。
    Dash,
    /// 实心方块。
    Square,
    /// 双圆点。
    Twin,
    /// 空心圆环。
    Ring,
    /// 实心菱形。
    Diamond,
    /// 无符号。
    None,
}

/// 链接下划线策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HtmlLinkUnderline {
    /// 默认：悬停显示。
    #[default]
    Default,
    /// 始终显示。
    Always,
    /// 悬停显示。
    Hover,
    /// 隐藏下划线。
    None,
}

/// 与主题 `TypesetStyle` 和 `DocColors` 对齐的 HTML 导出排版与元素样式。
#[derive(Debug, Clone, PartialEq)]
pub struct HtmlDocumentStyle {
    /// 标题字体族栈（空时回退到 `body_font`）。
    pub heading_font: Option<String>,
    /// 数学字体族栈。
    pub math_font: Option<String>,
    /// 段落间垂直外边距（em）。
    pub paragraph_gap: f32,
    /// H1–H6 标题样式。
    pub headings: [HtmlHeadingStyle; 6],
    /// 引用块风格。
    pub quote_style: HtmlQuoteStyle,
    /// 引用块边线宽度（px）。
    pub quote_bar_width: f32,
    /// 引用块圆角（px）。
    pub quote_radius: f32,
    /// 引用块水平内边距（em）。
    pub quote_padding_x: f32,
    /// 引用块垂直内边距（em）。
    pub quote_padding_y: f32,
    /// 引用块文字色。
    pub quote_color: Option<String>,
    /// 引用块边线色。
    pub quote_bar_color: Option<String>,
    /// 行内代码字号比例。
    pub inline_code_scale: f32,
    /// 行内代码圆角（px）。
    pub inline_code_radius: f32,
    /// 行内代码边框宽度（px）。
    pub inline_code_border_width: f32,
    /// 行内代码文字色。
    pub inline_code_color: Option<String>,
    /// 行内代码背景色。
    pub inline_code_bg: Option<String>,
    /// 行内代码边框色。
    pub inline_code_border: Option<String>,
    /// 代码块字号比例。
    pub code_scale: f32,
    /// 代码块行高倍数。
    pub code_line_height: f32,
    /// 代码块圆角（px）。
    pub code_radius: f32,
    /// 代码块边框宽度（px）。
    pub code_border_width: f32,
    /// 代码块独立字间距（em）。
    pub code_letter_spacing: f32,
    /// 代码块边框色。
    pub code_border: Option<String>,
    /// 表格风格。
    pub table_style: HtmlTableStyle,
    /// 表格是否使用等宽字体。
    pub table_mono: bool,
    /// 表格字号比例。
    pub table_scale: f32,
    /// 表格单元格行高倍数。
    pub table_line_height: f32,
    /// 表头字重。
    pub table_header_weight: u16,
    /// 表格外框及顶底线宽度（px）。
    pub table_outer_border_width: f32,
    /// 表头分隔线宽度（px）。
    pub table_header_border_width: f32,
    /// 表格内部行列分隔线宽度（px）。
    pub table_inner_border_width: f32,
    /// 表头背景色。
    pub table_head_bg: Option<String>,
    /// 表头文字色。
    pub table_head_color: Option<String>,
    /// 斑马纹交替行背景色。
    pub table_stripe_bg: Option<String>,
    /// 表格外框颜色。
    pub table_border_color: Option<String>,
    /// 表格内部分隔线颜色。
    pub table_line_color: Option<String>,
    /// 无序列表项目符号。
    pub list_bullet: HtmlListBullet,
    /// 列表行高倍数。
    pub list_line_height: Option<f32>,
    /// 列表字间距（em）。
    pub list_letter_spacing: Option<f32>,
    /// 列表项间距（em）。
    pub list_gap: f32,
    /// 列表符号颜色。
    pub list_marker_color: Option<String>,
    /// 有序列表序号是否使用等宽字体。
    pub list_ordered_mono: bool,
    /// 有序列表序号颜色。
    pub list_ordered_marker_color: Option<String>,
    /// 任务复选框勾选填充色。
    pub checkbox_fill: Option<String>,
    /// 已完成任务项文字色。
    pub checkbox_done_color: Option<String>,
    /// 已完成任务项是否加删除线。
    pub checkbox_done_strike: bool,
    /// 链接颜色。
    pub link_color: Option<String>,
    /// 链接下划线策略。
    pub link_underline: HtmlLinkUnderline,
    /// 加粗字重。
    pub strong_weight: u16,
    /// 加粗文字色。
    pub strong_color: Option<String>,
    /// 斜体文字色。
    pub em_color: Option<String>,
    /// 高亮背景色。
    pub mark_bg: Option<String>,
    /// 高亮文字色。
    pub mark_color: Option<String>,
    /// 高亮圆角（px）。
    pub mark_radius: f32,
    /// 分割线高度（px）。
    pub hr_height: f32,
    /// 分割线上下外边距（em）。
    pub hr_margin: f32,
    /// 分割线颜色。
    pub hr_color: Option<String>,
    /// 是否使用显式自定义排版规则（为 `false` 时保留内置默认 CSS）。
    pub custom: bool,
}

impl Default for HtmlDocumentStyle {
    fn default() -> Self {
        Self {
            heading_font: None,
            math_font: None,
            paragraph_gap: 0.9,
            headings: std::array::from_fn(|i| match i {
                0 => HtmlHeadingStyle {
                    scale: 2.0,
                    margin_top: 2.0,
                    rule: HtmlHeadingRule::Below,
                    ..HtmlHeadingStyle::default()
                },
                1 => HtmlHeadingStyle {
                    scale: 1.5,
                    margin_top: 1.75,
                    rule: HtmlHeadingRule::Below,
                    ..HtmlHeadingStyle::default()
                },
                2 => HtmlHeadingStyle {
                    scale: 1.25,
                    margin_top: 1.5,
                    ..HtmlHeadingStyle::default()
                },
                3 => HtmlHeadingStyle {
                    scale: 1.0,
                    margin_top: 1.25,
                    ..HtmlHeadingStyle::default()
                },
                4 => HtmlHeadingStyle {
                    scale: 0.9,
                    margin_top: 1.1,
                    ..HtmlHeadingStyle::default()
                },
                _ => HtmlHeadingStyle {
                    scale: 0.85,
                    margin_top: 1.0,
                    ..HtmlHeadingStyle::default()
                },
            }),
            quote_style: HtmlQuoteStyle::Bar,
            quote_bar_width: 3.0,
            quote_radius: 6.0,
            quote_padding_x: 1.0,
            quote_padding_y: 0.6,
            quote_color: None,
            quote_bar_color: None,
            inline_code_scale: 0.9,
            inline_code_radius: 4.0,
            inline_code_border_width: 0.0,
            inline_code_color: None,
            inline_code_bg: None,
            inline_code_border: None,
            code_scale: 0.88,
            code_line_height: 1.5,
            code_radius: 8.0,
            code_border_width: 0.0,
            code_letter_spacing: 0.0,
            code_border: None,
            table_style: HtmlTableStyle::Grid,
            table_mono: false,
            table_scale: 1.0,
            table_line_height: 1.5,
            table_header_weight: 600,
            table_outer_border_width: 1.0,
            table_header_border_width: 1.0,
            table_inner_border_width: 1.0,
            table_head_bg: None,
            table_head_color: None,
            table_stripe_bg: None,
            table_border_color: None,
            table_line_color: None,
            list_bullet: HtmlListBullet::Disc,
            list_line_height: None,
            list_letter_spacing: None,
            list_gap: 0.25,
            list_marker_color: None,
            list_ordered_mono: false,
            list_ordered_marker_color: None,
            checkbox_fill: None,
            checkbox_done_color: None,
            checkbox_done_strike: false,
            link_color: None,
            link_underline: HtmlLinkUnderline::Default,
            strong_weight: 700,
            strong_color: None,
            em_color: None,
            mark_bg: None,
            mark_color: None,
            mark_radius: 3.0,
            hr_height: 1.0,
            hr_margin: 1.8,
            hr_color: None,
            custom: false,
        }
    }
}

/// HTML 导出沿用的主题配色与排版指标。
#[derive(Debug, Clone)]
pub struct HtmlTheme<'a> {
    /// 页面背景色（CSS 十六进制，如 `#ffffff`）。
    pub bg: &'a str,
    /// 正文文字色。
    pub fg: &'a str,
    /// 次要说明文字色。
    pub muted: &'a str,
    /// 强调色（链接与提示块边条）。
    pub accent: &'a str,
    /// 分隔线与表格边框色。
    pub border: &'a str,
    /// 代码块与行内代码底色。
    pub code_bg: &'a str,
    /// 引用块底色。
    pub quote_bg: &'a str,
    /// 正文字体族栈。
    pub body_font: &'a str,
    /// 等宽代码字体族栈。
    pub code_font: &'a str,
    /// 正文字号（逻辑像素）。
    pub base_size: f32,
    /// 行高倍数。
    pub line_height: f32,
    /// 字间距（em）。
    pub letter_spacing: f32,
    /// 顶层纯文本段落首行缩进（字符 / `em`，`0` 为关闭）。
    pub first_line_indent: u8,
    /// 双向文本基准方向（`"auto"` / `"ltr"` / `"rtl"`）。
    pub text_direction: &'a str,
    /// 正文栏宽（像素）。
    pub content_width: f32,
    /// 打印 `@page` 纸张规格（如 `"A4"`、`"Letter"`、`"A5"`）。
    pub page_size_css: &'a str,
    /// 与当前主题对齐的文档元素排版与配色细节。
    pub style: HtmlDocumentStyle,
}

/// HTML 导出选项。
#[derive(Debug, Clone)]
pub struct HtmlExportOptions<'a> {
    /// 文档默认标题（YAML 中含 `title` 字段时优先使用后者）。
    pub title: &'a str,
    /// 源 Markdown 所在目录，用于解析相对图片路径。
    pub source_dir: Option<&'a Path>,
    /// 工作区根目录边界；提供且包含 `source_dir` 时允许同工作区内相对路径，否则限制在 `source_dir` 内。
    pub workspace_root: Option<&'a Path>,
    /// 为 `true` 时将本地图片转为 Base64 `data:` URI 内联进单个 HTML 文件；为 `false` 时
    /// 收集到 `assets` 并改写为相对路径。
    pub inline_assets: bool,
    /// Include a fixed left table-of-contents sidebar and heading anchors when the document has headings.
    pub include_outline: bool,
    /// Render ordinary single newlines as visible `<br>` line breaks.
    pub preserve_line_breaks: bool,
    /// Markdown syntax parsing options.
    pub parse_options: crate::markdown::ParseOptions,
    /// 主题外观配置。
    pub theme: HtmlTheme<'a>,
}

/// HTML 导出生成结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlExportOutput {
    /// A referenced private file was blocked. Do not publish this document.
    pub blocked_metadata: bool,
    /// 完整的 HTML5 文档内容。
    pub html: String,
    /// 当 `inline_assets == false` 时需要随页面一同复制的资源 `(相对目标路径, 源路径)`。
    pub assets: Vec<(String, PathBuf)>,
    /// 内联进 HTML 的本地图片数量。
    pub inlined_images: usize,
}

/// HTML export and sandboxed previews share document metadata, Markdown extensions
/// and line-break semantics. Each consumer still controls which resources may load.
/// The returned events may contain untrusted HTML and URLs.
pub fn document_events(
    source: &str,
    options: crate::markdown::ParseOptions,
) -> (Option<String>, impl Iterator<Item = Event<'_>>) {
    let (title, body) = split_front_matter(source);
    let options = options.effective();
    let events = crate::markdown::linked_body_events(body, options).map(move |event| match event {
        Event::SoftBreak if options.preserve_line_breaks => Event::HardBreak,
        other => other,
    });
    (title, events)
}

/// GFM tagfilter 只转义正文指定标签的左尖括号。它保留普通 HTML，
/// 不能代替显示不受信任网页所需的隔离和完整过滤。
fn filter_raw_tags(raw: &str) -> Option<String> {
    const TAGS: [&str; 9] = [
        "title",
        "textarea",
        "style",
        "xmp",
        "iframe",
        "noembed",
        "noframes",
        "script",
        "plaintext",
    ];
    let mut out = String::new();
    let mut start = 0;
    for (i, _) in raw.match_indices('<') {
        let rest = &raw[i + 1..];
        let tag = rest.strip_prefix('/').unwrap_or(rest);
        let name = tag
            .split(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>' | '<'))
            .next()
            .unwrap_or_default();
        if TAGS.iter().any(|t| name.eq_ignore_ascii_case(t)) {
            out.push_str(&raw[start..i]);
            out.push_str("&lt;");
            start = i + 1;
        }
    }
    if start == 0 {
        return None;
    }
    out.push_str(&raw[start..]);
    Some(out)
}

/// 将 Markdown 文本渲染为带完整样式与打印分节保护的 HTML5 文档。
pub fn render_html(
    source: &str,
    out_stem: &str,
    options: &HtmlExportOptions<'_>,
) -> HtmlExportOutput {
    render_with_diagrams(source, out_stem, options, None, &mut |_| None)
}

fn render_with_diagrams(
    source: &str,
    out_stem: &str,
    options: &HtmlExportOptions<'_>,
    links: Option<&ExportLinks>,
    diagram: super::reading::Diagram<'_>,
) -> HtmlExportOutput {
    let mut parse_options = options.parse_options;
    parse_options.preserve_line_breaks |= options.preserve_line_breaks;
    let (yaml_title, parser) = super::reading::document(source, parse_options);
    let title = yaml_title.as_deref().unwrap_or(options.title);
    let files_dir = format!("{}_files", sanitize_stem(out_stem));
    let mut used_names = HashSet::new();
    let mut assets = Vec::new();
    let mut inlined_images = 0usize;
    let mut blocked_metadata = false;

    let events = parser.map(|mut event| {
        match &mut event {
            Event::Html(raw) | Event::InlineHtml(raw) => {
                if let Some(filtered) = filter_raw_tags(raw) {
                    *raw = filtered.into();
                }
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                if let Some(links) = links {
                    match link_type {
                        LinkType::WikiLink { .. } => {
                            *dest_url = format_wikilink_dest(dest_url, Some(links)).into()
                        }
                        LinkType::Autolink | LinkType::Email => {}
                        _ => {
                            if let Some(target) = links.relative_link(dest_url) {
                                *dest_url = target.into();
                            }
                        }
                    }
                }
                if !sanitize_link_url(dest_url) {
                    *dest_url = "#".into();
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                if let Some(asset_path) = resolve_local_asset(
                    options.source_dir,
                    options.workspace_root,
                    dest_url,
                    &mut blocked_metadata,
                ) {
                    if options.inline_assets {
                        if let Some(data_uri) = inline_data_uri(&asset_path) {
                            *dest_url = data_uri.into();
                            inlined_images += 1;
                        } else if plinth_backend::is_workspace_metadata(&asset_path) {
                            blocked_metadata = true;
                            *dest_url = "".into();
                        } else if !sanitize_image_url(dest_url) {
                            *dest_url = "".into();
                        }
                    } else {
                        let name = super::unique_asset_name(&asset_path, &mut used_names, "image");
                        let rel = format!("{files_dir}/{name}");
                        assets.push((rel.clone(), asset_path));
                        *dest_url = format!("./{rel}").into();
                    }
                } else if blocked_metadata || !sanitize_image_url(dest_url) {
                    *dest_url = "".into();
                }
            }
            _ => {}
        }
        event
    });

    let mut body_html = String::new();
    let headings = if options.include_outline {
        let mut collected: Vec<Event<'_>> = events.collect();
        let headings = super::reading::contents::assign_headings(&mut collected);
        html::push_html(
            &mut body_html,
            super::reading::present(collected.into_iter(), parse_options, diagram),
        );
        headings
    } else {
        html::push_html(
            &mut body_html,
            super::reading::present(events, parse_options, diagram),
        );
        Vec::new()
    };

    let theme = &options.theme;
    let page_size = sanitize_css_page_size(theme.page_size_css);
    let bg = sanitize_css_color(theme.bg, "#ffffff");
    let fg = sanitize_css_color(theme.fg, "#1f2328");
    let muted = sanitize_css_color(theme.muted, "#656d76");
    let accent = sanitize_css_color(theme.accent, "#0969da");
    let border = sanitize_css_color(theme.border, "#d0d7de");
    let code_bg = sanitize_css_color(theme.code_bg, "#f6f8fa");
    let quote_bg = sanitize_css_color(theme.quote_bg, "#f6f8fa");
    let body_font = sanitize_css_font_stack(theme.body_font, "sans-serif");
    let code_font = sanitize_css_font_stack(theme.code_font, "monospace");
    let base_size = if theme.base_size.is_finite() {
        theme.base_size
    } else {
        16.0
    };
    let line_height = if theme.line_height.is_finite() {
        theme.line_height
    } else {
        1.5
    };
    let letter_spacing = if theme.letter_spacing.is_finite() {
        theme.letter_spacing
    } else {
        0.0
    };
    let content_width = if theme.content_width.is_finite() {
        theme.content_width
    } else {
        720.0
    };
    let letter_spacing_css = if letter_spacing.abs() > f32::EPSILON {
        format!("\n  letter-spacing: {letter_spacing}em;")
    } else {
        String::new()
    };
    let first_line_indent = theme.first_line_indent.min(8);
    let first_line_indent_css = if first_line_indent > 0 {
        format!(
            "\nmain > p {{ text-indent: {}em; }}\nmain > p:has(> img:only-child) {{ text-indent: 0; }}",
            first_line_indent
        )
    } else {
        String::new()
    };
    let custom_css = if theme.style.custom {
        build_document_style_css(&theme.style, &accent, &border, &muted, &code_bg, &body_font)
    } else {
        String::new()
    };
    let css = format!(
        r#"@page {{ size: {page_size}; margin: 18mm; }}
:root {{
  --bg: {bg};
  --fg: {fg};
  --muted: {muted};
  --accent: {accent};
  --border: {border};
  --code-bg: {code_bg};
  --quote-bg: {quote_bg};
  --body-font: {body_font};
  --code-font: {code_font};
  --base-size: {base_size:.1}px;
}}
* {{ box-sizing: border-box; }}
body {{
  margin: 0;
  padding: 40px 24px 64px;
  background: var(--bg);
  color: var(--fg);
  font-family: var(--body-font);
  font-size: {base_size:.1}px;
  line-height: {line_height:.2};{letter_spacing_css}
  -webkit-font-smoothing: antialiased;
}}
main {{
  max-width: {content_width:.0}px;
  margin: 0 auto;
}}
h1, h2, h3, h4, h5, h6 {{
  line-height: 1.3;
  margin: calc(var(--base-size) * 1.25) 0 0.6em;
  break-after: avoid;
}}
h1 {{ font-size: 2em; margin-top: calc(var(--base-size) * 2); border-bottom: 1px solid var(--border); padding-bottom: 0.3em; }}
h2 {{ font-size: 1.5em; margin-top: calc(var(--base-size) * 1.75); border-bottom: 1px solid var(--border); padding-bottom: 0.25em; }}
h3 {{ margin-top: calc(var(--base-size) * 1.5); }}
p, ul, ol, blockquote, table, pre {{ margin: 0.9em 0; }}{first_line_indent_css}
a {{ color: var(--accent); text-decoration: underline; }}
a:hover {{ text-decoration: underline; }}
code {{
  font-family: var(--code-font);
  font-size: 0.9em;
  background: var(--code-bg);
  padding: 0.15em 0.35em;
  border-radius: 4px;
}}
pre {{
  background: var(--code-bg);
  padding: 14px 16px;
  border-radius: 8px;
  overflow-x: auto;
  break-inside: avoid;
}}
pre code {{ background: transparent; padding: 0; font-size: 0.88em; }}
blockquote {{
  margin: 1em 0;
  padding: 0.6em 1em;
  border-inline-start: 3px solid var(--accent);
  background: var(--quote-bg);
  color: var(--muted);
  border-start-end-radius: 6px;
  border-end-end-radius: 6px;
  break-inside: avoid;
}}
table {{
  border-collapse: collapse;
  width: 100%;
  break-inside: avoid;
}}
th, td {{
  border: 1px solid var(--border);
  padding: 8px 12px;
  text-align: start;
}}
th {{ background: var(--code-bg); font-weight: 600; }}
hr {{ border: none; border-top: 1px solid var(--border); margin: 1.8em 0; }}
img {{ max-width: 100%; height: auto; border-radius: 6px; break-inside: avoid; }}{custom_css}
h1[id], h2[id], h3[id], h4[id], h5[id], h6[id] {{ scroll-margin-top: 24px; }}
.page-layout {{
  display: grid;
  grid-template-columns: 240px minmax(0, {content_width:.0}px);
  gap: 40px;
  justify-content: center;
  align-items: start;
}}
.page-layout > main {{
  margin: 0;
  max-width: none;
  min-width: 0;
}}
.toc {{
  position: sticky;
  top: 32px;
  max-height: calc(100vh - 64px);
  overflow-y: auto;
  padding-inline-end: 16px;
  border-inline-end: 1px solid var(--border);
  font-size: 0.875em;
  scrollbar-width: thin;
  scrollbar-color: var(--border) transparent;
}}
.toc-toggle {{ display: none; }}
.toc-title {{
  display: block;
  margin: 0 0 0.6em;
  font-weight: 600;
  color: var(--fg);
  pointer-events: none;
}}
.toc ul {{
  list-style: none;
  margin: 0;
  padding: 0;
}}
.toc ul ul {{ padding-inline-start: 1em; }}
.toc li {{
  margin: 0;
  line-height: 1.4;
}}
.toc a {{
  display: block;
  padding: 0.25em 0.5em;
  border-radius: 5px;
  color: var(--muted);
  text-decoration: none;
  overflow-wrap: anywhere;
}}
.toc li.toc-h1 > a {{
  color: var(--fg);
  font-weight: 600;
}}
.toc a:hover, .toc a:focus-visible {{
  color: var(--accent);
  background: var(--code-bg);
  text-decoration: none;
}}
@media (max-width: 900px) {{
  body.has-toc {{ padding: 24px 16px 48px; }}
  .page-layout {{
    display: block;
    max-width: {content_width:.0}px;
    margin: 0 auto;
  }}
  .toc {{
    position: static;
    max-height: none;
    overflow: visible;
    margin-bottom: 24px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--code-bg);
  }}
  .toc-toggle {{
    display: block;
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    overflow: hidden;
    clip-path: inset(50%);
  }}
  .toc-title {{
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 10px 14px;
    pointer-events: auto;
    cursor: default;
    user-select: none;
  }}
  .toc-title::before {{
    content: "▸";
    display: inline-block;
    font-size: 0.85em;
    color: var(--muted);
    transition: transform 0.15s ease;
  }}
  .toc-toggle:checked + .toc-title::before {{ transform: rotate(90deg); }}
  .toc-toggle:focus-visible + .toc-title {{
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: 8px;
  }}
  .toc-list {{
    display: none;
    max-height: 50vh;
    overflow-y: auto;
    padding: 8px 10px 12px;
    border-top: 1px solid var(--border);
  }}
  .toc-toggle:checked ~ .toc-list {{ display: block; }}
}}
@media print {{
  body, body.has-toc {{ padding: 0; background: #ffffff; }}
  .page-layout {{ display: block; max-width: none; }}
  .toc {{ display: none !important; }}
  main, .page-layout > main {{ max-width: none; }}
}}"#,
    );

    let css = format!("{css}\n{}", super::reading::CSS);
    let dir = match theme.text_direction {
        "ltr" => "ltr",
        "rtl" => "rtl",
        _ => "auto",
    };
    let toc_html = if options.include_outline && !headings.is_empty() {
        let label = plinth_i18n::trusted!("menu-toc");
        let list = super::reading::contents::render_toc_list(&headings);
        Some((escape_html_text(label), escape_html_attr(label), list))
    } else {
        None
    };
    let mut html = String::with_capacity(css.len() + body_html.len() + 512);
    let _ = write!(
        html,
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>\n{css}\n</style>\n</head>\n",
        escape_html_attr(title)
    );
    if let Some((label_text, label_attr, list)) = toc_html {
        let _ = write!(
            html,
            "<body class=\"has-toc\">\n<div class=\"page-layout\">\n<nav class=\"toc\" dir=\"{dir}\" aria-label=\"{label_attr}\">\n<input type=\"checkbox\" id=\"plinth-toc-toggle\" class=\"toc-toggle\">\n<label for=\"plinth-toc-toggle\" class=\"toc-title\">{label_text}</label>\n<div class=\"toc-list\">\n{list}</div>\n</nav>\n<main dir=\"{dir}\">\n{body_html}\n</main>\n</div>\n</body>\n</html>\n"
        );
    } else {
        let _ = write!(
            html,
            "<body>\n<main dir=\"{dir}\">\n{body_html}\n</main>\n</body>\n</html>\n"
        );
    }

    HtmlExportOutput {
        blocked_metadata,
        html,
        assets,
        inlined_images,
    }
}

/// 将 Markdown 导出为 HTML 文件；若关闭内联则在同目录下写入 `<stem>_files/` 资源目录。
///
/// # Errors
///
/// 创建目标目录、读取引用图片或写入输出文件失败时返回 `std::io::Error`。
pub fn write_html_export(
    source: &str,
    out_path: &Path,
    options: &HtmlExportOptions<'_>,
) -> std::io::Result<usize> {
    write_with_diagrams(source, out_path, options, &mut |_| None)
}

/// Write HTML with a host-supplied offline diagram renderer.
///
/// # Errors
/// Returns the same resource and publication errors as [`write_html_export`].
pub fn write_with_diagrams(
    source: &str,
    out_path: &Path,
    options: &HtmlExportOptions<'_>,
    diagram: super::reading::Diagram<'_>,
) -> std::io::Result<usize> {
    write_staged_with_diagrams(source, out_path, out_path, options, diagram)
}

/// Write to a staging file while resolving links from the published document.
///
/// # Errors
/// Returns the same resource and publication errors as [`write_html_export`].
pub fn write_staged_with_diagrams(
    source: &str,
    out_path: &Path,
    target: &Path,
    options: &HtmlExportOptions<'_>,
    diagram: super::reading::Diagram<'_>,
) -> std::io::Result<usize> {
    let stem = out_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("export");
    // Keep workspace directory names out of HTML shared outside the workspace.
    let links = ExportLinks::new(options.workspace_root, options.source_dir, target.parent())
        .filter(|links| links.output_dir.is_some());
    let rendered = render_with_diagrams(source, stem, options, links.as_ref(), diagram);
    if rendered.blocked_metadata {
        return Err(super::private_asset_error());
    }
    super::write_bundle(out_path, rendered.html.as_bytes(), &rendered.assets)?;
    Ok(rendered.inlined_images + rendered.assets.len())
}

fn sanitize_f32(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn opt_color<'a>(raw: &'a Option<String>, fallback: &'a str) -> String {
    raw.as_deref()
        .map_or_else(|| fallback.to_owned(), |c| sanitize_css_color(c, fallback))
}

fn build_document_style_css(
    s: &HtmlDocumentStyle,
    accent: &str,
    border: &str,
    muted: &str,
    code_bg: &str,
    body_font: &str,
) -> String {
    let mut css = String::new();
    let heading_font = s.heading_font.as_deref().map_or_else(
        || body_font.to_owned(),
        |f| sanitize_css_font_stack(f, body_font),
    );
    let math_font = s
        .math_font
        .as_deref()
        .map(|f| sanitize_css_font_stack(f, "serif"));
    let _ = write!(css, "\n:root {{ --heading-font: {heading_font};");
    if let Some(mf) = math_font {
        let _ = write!(css, " --math-font: {mf};");
    }
    css.push_str(" }");

    let pg = sanitize_f32(s.paragraph_gap, 0.9, 0.0, 4.0);
    let _ = write!(
        css,
        "\np, ul, ol, blockquote, table, pre {{ margin: {pg:.2}em 0; }}"
    );

    for (idx, h) in s.headings.iter().enumerate() {
        let level = idx + 1;
        let scale = sanitize_f32(h.scale, 1.0, 0.5, 4.0);
        let lh = sanitize_f32(h.line_height, 1.3, 0.9, 3.0);
        let mt = sanitize_f32(h.margin_top, 1.25, 0.0, 6.0);
        let mb = sanitize_f32(h.margin_bottom, 0.6, 0.0, 4.0);
        let rw = sanitize_f32(h.rule_width, 1.0, 0.0, 12.0);
        let bw = sanitize_f32(h.border_width, 1.0, 0.0, 12.0);
        let rad = sanitize_f32(h.radius, 0.0, 0.0, 32.0);
        let px = sanitize_f32(h.padding_x, 0.0, 0.0, 4.0);
        let py = sanitize_f32(h.padding_y, 0.0, 0.0, 4.0);
        let font = match h.font {
            HtmlHeadingFont::Heading => "var(--heading-font)",
            HtmlHeadingFont::Body => "var(--body-font)",
            HtmlHeadingFont::Mono => "var(--code-font)",
        };
        let _ = write!(
            css,
            "\nh{level} {{ font-family: {font}; font-size: {scale:.3}em; line-height: {lh:.2}; margin-top: {mt:.2}em; margin-bottom: {mb:.2}em;"
        );
        if let Some(w) = h.weight {
            let _ = write!(css, " font-weight: {};", w.clamp(100, 900));
        }
        if h.center {
            css.push_str(" text-align: center;");
        }
        if h.uppercase {
            css.push_str(" text-transform: uppercase;");
        }
        if let Some(ls) = h.letter_spacing {
            let _ = write!(
                css,
                " letter-spacing: {:.3}em;",
                sanitize_f32(ls, 0.0, -0.2, 0.5)
            );
        }
        if let Some(c) = h.color.as_deref() {
            let _ = write!(css, " color: {};", sanitize_css_color(c, "inherit"));
        }
        if let Some(bg) = h.bg.as_deref() {
            let _ = write!(
                css,
                " background: {};",
                sanitize_css_color(bg, "transparent")
            );
        }
        if let Some(bc) = h.border.as_deref()
            && bw > 0.0
        {
            let _ = write!(
                css,
                " border: {bw:.1}px solid {};",
                sanitize_css_color(bc, border)
            );
        }
        if rad > 0.0 {
            let _ = write!(css, " border-radius: {rad:.1}px;");
        }
        if px > 0.0 || py > 0.0 {
            let _ = write!(css, " padding: {py:.2}em {px:.2}em;");
        }
        let rule_color = opt_color(&h.rule_color, border);
        match h.rule {
            HtmlHeadingRule::None => css.push_str(" border-bottom: none;"),
            HtmlHeadingRule::Below => {
                let _ = write!(
                    css,
                    " border-bottom: {rw:.1}px solid {rule_color}; padding-bottom: 0.25em;"
                );
            }
            HtmlHeadingRule::Double => {
                let _ = write!(
                    css,
                    " border-bottom: {:.1}px double {rule_color}; padding-bottom: 0.25em;",
                    (rw * 3.0).max(3.0)
                );
            }
            HtmlHeadingRule::LeftBar => {
                if h.center {
                    let _ = write!(
                        css,
                        " border-bottom: {rw:.1}px solid {rule_color}; padding-bottom: 0.25em;"
                    );
                } else {
                    let _ = write!(
                        css,
                        " border-bottom: none; border-inline-start: {rw:.1}px solid {rule_color}; padding-inline-start: 0.5em;"
                    );
                }
            }
        }
        if h.badge == HtmlHeadingBadge::Gutter {
            css.push_str(" position: relative;");
        }
        css.push_str(" }");

        if h.badge != HtmlHeadingBadge::None {
            let bc = opt_color(&h.badge_color, accent);
            let bbg = h.badge_bg.as_deref().map_or_else(
                || "transparent".to_owned(),
                |c| sanitize_css_color(c, "transparent"),
            );
            let brad = sanitize_f32(h.badge_radius, 4.0, 0.0, 24.0);
            let pos = if h.badge == HtmlHeadingBadge::Gutter {
                "position: absolute; inset-inline-start: -2.6em; top: 50%; transform: translateY(-50%);"
            } else {
                "display: inline-block; margin-inline-end: 0.45em; vertical-align: middle;"
            };
            let _ = write!(
                css,
                "\nh{level}::before {{ content: \"H{level}\"; {pos} font-size: 0.55em; font-weight: 600; line-height: 1.2; padding: 0.15em 0.4em; border-radius: {brad:.1}px; color: {bc}; background: {bbg}; }}"
            );
        }
    }

    let qbw = sanitize_f32(s.quote_bar_width, 3.0, 0.0, 16.0);
    let qrad = sanitize_f32(s.quote_radius, 6.0, 0.0, 32.0);
    let qpx = sanitize_f32(s.quote_padding_x, 1.0, 0.0, 4.0);
    let qpy = sanitize_f32(s.quote_padding_y, 0.6, 0.0, 4.0);
    let qbar = opt_color(&s.quote_bar_color, accent);
    let qtext = opt_color(&s.quote_color, muted);
    let _ = write!(
        css,
        "\nblockquote {{ padding: {qpy:.2}em {qpx:.2}em; color: {qtext}; border-radius: {qrad:.1}px;"
    );
    match s.quote_style {
        HtmlQuoteStyle::Bar => {
            let _ = write!(
                css,
                " background: transparent; border-inline-start: {qbw:.1}px solid {qbar};"
            );
        }
        HtmlQuoteStyle::Plain => {
            css.push_str(" background: transparent; border-inline-start: none;");
        }
        HtmlQuoteStyle::Tinted => {
            let _ = write!(
                css,
                " background: var(--quote-bg); border-inline-start: {qbw:.1}px solid {qbar};"
            );
        }
    }
    css.push_str(" }");

    let ics = sanitize_f32(s.inline_code_scale, 0.9, 0.5, 1.5);
    let icrad = sanitize_f32(s.inline_code_radius, 4.0, 0.0, 24.0);
    let icbw = sanitize_f32(s.inline_code_border_width, 0.0, 0.0, 8.0);
    let _ = write!(
        css,
        "\ncode {{ font-size: {ics:.3}em; border-radius: {icrad:.1}px;"
    );
    if let Some(c) = s.inline_code_color.as_deref() {
        let _ = write!(css, " color: {};", sanitize_css_color(c, "inherit"));
    }
    if let Some(bg) = s.inline_code_bg.as_deref() {
        let _ = write!(css, " background: {};", sanitize_css_color(bg, code_bg));
    }
    if let Some(bc) = s.inline_code_border.as_deref()
        && icbw > 0.0
    {
        let _ = write!(
            css,
            " border: {icbw:.1}px solid {};",
            sanitize_css_color(bc, border)
        );
    }
    css.push_str(" }");

    let cs = sanitize_f32(s.code_scale, 0.88, 0.5, 1.5);
    let clh = sanitize_f32(s.code_line_height, 1.5, 1.0, 3.0);
    let crad = sanitize_f32(s.code_radius, 8.0, 0.0, 32.0);
    let cbw = sanitize_f32(s.code_border_width, 0.0, 0.0, 8.0);
    let cls = sanitize_f32(s.code_letter_spacing, 0.0, -0.1, 0.3);
    let _ = write!(css, "\npre {{ border-radius: {crad:.1}px;");
    if let Some(bc) = s.code_border.as_deref()
        && cbw > 0.0
    {
        let _ = write!(
            css,
            " border: {cbw:.1}px solid {};",
            sanitize_css_color(bc, border)
        );
    }
    let _ = write!(
        css,
        " }}\npre code {{ border: none; font-size: {cs:.3}em; line-height: {clh:.2};"
    );
    if cls.abs() > f32::EPSILON {
        let _ = write!(css, " letter-spacing: {cls:.3}em;");
    }
    css.push_str(" }");

    let ts = sanitize_f32(s.table_scale, 1.0, 0.5, 1.5);
    let tlh = sanitize_f32(s.table_line_height, 1.5, 1.0, 3.0);
    let obw = sanitize_f32(s.table_outer_border_width, 1.0, 0.0, 8.0);
    let hbw = sanitize_f32(s.table_header_border_width, 1.0, 0.0, 8.0);
    let ibw = sanitize_f32(s.table_inner_border_width, 1.0, 0.0, 8.0);
    let t_border = opt_color(&s.table_border_color, border);
    let t_line = opt_color(&s.table_line_color, border);
    let t_font = if s.table_mono {
        " font-family: var(--code-font);"
    } else {
        ""
    };
    let _ = write!(
        css,
        "\ntable {{ font-size: {ts:.3}em; line-height: {tlh:.2};{t_font}"
    );
    match s.table_style {
        HtmlTableStyle::Grid | HtmlTableStyle::GridStriped => {
            if obw > 0.0 {
                let _ = write!(css, " border: {obw:.1}px solid {t_border};");
            }
            css.push_str(" }");
            let _ = write!(
                css,
                "\nth, td {{ border: {} ; }}",
                if ibw > 0.0 {
                    format!("{ibw:.1}px solid {t_line}")
                } else {
                    "none".to_owned()
                }
            );
            if hbw > 0.0 {
                let _ = write!(css, "\nth {{ border-bottom: {hbw:.1}px solid {t_line}; }}");
            }
        }
        HtmlTableStyle::Horizontal | HtmlTableStyle::Striped => {
            if obw > 0.0 {
                let _ = write!(
                    css,
                    " border-top: {obw:.1}px solid {t_border}; border-bottom: {obw:.1}px solid {t_border};"
                );
            } else {
                css.push_str(" border: none;");
            }
            css.push_str(" }");
            let _ = write!(
                css,
                "\nth, td {{ border: none;{} }}",
                if ibw > 0.0 {
                    format!(" border-bottom: {ibw:.1}px solid {t_line};")
                } else {
                    String::new()
                }
            );
            if hbw > 0.0 {
                let _ = write!(css, "\nth {{ border-bottom: {hbw:.1}px solid {t_line}; }}");
            }
            css.push_str("\ntbody tr:last-child td { border-bottom: none; }");
        }
    }
    let th_bg = opt_color(&s.table_head_bg, code_bg);
    let _ = write!(
        css,
        "\nth {{ background: {th_bg}; font-weight: {};",
        s.table_header_weight.clamp(100, 900)
    );
    if let Some(c) = s.table_head_color.as_deref() {
        let _ = write!(css, " color: {};", sanitize_css_color(c, "inherit"));
    }
    css.push_str(" }");
    if matches!(
        s.table_style,
        HtmlTableStyle::Striped | HtmlTableStyle::GridStriped
    ) {
        let stripe = opt_color(&s.table_stripe_bg, code_bg);
        let _ = write!(
            css,
            "\ntbody tr:nth-child(even) {{ background: {stripe}; }}"
        );
    }

    let list_style = match s.list_bullet {
        HtmlListBullet::Disc => "disc",
        HtmlListBullet::Dash => "\"– \"",
        HtmlListBullet::Square => "square",
        HtmlListBullet::Twin => "\"‥ \"",
        HtmlListBullet::Ring => "circle",
        HtmlListBullet::Diamond => "\"◆ \"",
        HtmlListBullet::None => "none",
    };
    let _ = write!(css, "\nul {{ list-style-type: {list_style}; }}");
    let lg = sanitize_f32(s.list_gap, 0.25, 0.0, 2.5);
    let _ = write!(css, "\nli {{ margin: {lg:.2}em 0;");
    if let Some(lh) = s.list_line_height {
        let _ = write!(css, " line-height: {:.2};", sanitize_f32(lh, 1.5, 1.0, 3.0));
    }
    if let Some(ls) = s.list_letter_spacing {
        let _ = write!(
            css,
            " letter-spacing: {:.3}em;",
            sanitize_f32(ls, 0.0, -0.2, 0.5)
        );
    }
    css.push_str(" }");
    if let Some(c) = s.list_marker_color.as_deref() {
        let _ = write!(
            css,
            "\nli::marker {{ color: {}; }}",
            sanitize_css_color(c, accent)
        );
    }
    if s.list_ordered_mono || s.list_ordered_marker_color.is_some() {
        css.push_str("\nol > li::marker {");
        if s.list_ordered_mono {
            css.push_str(" font-family: var(--code-font);");
        }
        if let Some(c) = s.list_ordered_marker_color.as_deref() {
            let _ = write!(css, " color: {};", sanitize_css_color(c, accent));
        }
        css.push_str(" }");
    }
    if let Some(c) = s.checkbox_fill.as_deref() {
        let _ = write!(
            css,
            "\ninput[type=\"checkbox\"] {{ accent-color: {}; }}",
            sanitize_css_color(c, accent)
        );
    }
    if s.checkbox_done_strike || s.checkbox_done_color.is_some() {
        css.push_str("\nli:has(> input[type=\"checkbox\"]:checked) {");
        if s.checkbox_done_strike {
            css.push_str(" text-decoration: line-through;");
        }
        if let Some(c) = s.checkbox_done_color.as_deref() {
            let _ = write!(css, " color: {};", sanitize_css_color(c, muted));
        }
        css.push_str(" }");
    }

    let link_color = opt_color(&s.link_color, accent);
    let (link_dec, link_hover) = match s.link_underline {
        HtmlLinkUnderline::Always | HtmlLinkUnderline::Default => ("underline", "underline"),
        HtmlLinkUnderline::None => ("none", "none"),
        HtmlLinkUnderline::Hover => ("none", "underline"),
    };
    let _ = write!(
        css,
        "\na {{ color: {link_color}; text-decoration: {link_dec}; }}\na:hover {{ text-decoration: {link_hover}; }}"
    );
    let _ = write!(
        css,
        "\nstrong {{ font-weight: {};",
        s.strong_weight.clamp(100, 900)
    );
    if let Some(c) = s.strong_color.as_deref() {
        let _ = write!(css, " color: {};", sanitize_css_color(c, "inherit"));
    }
    css.push_str(" }");
    if let Some(c) = s.em_color.as_deref() {
        let _ = write!(
            css,
            "\nem {{ color: {}; }}",
            sanitize_css_color(c, "inherit")
        );
    }
    let mrad = sanitize_f32(s.mark_radius, 3.0, 0.0, 16.0);
    let _ = write!(
        css,
        "\nmark {{ border-radius: {mrad:.1}px; padding: 0 0.2em;"
    );
    if let Some(bg) = s.mark_bg.as_deref() {
        let _ = write!(
            css,
            " background: {};",
            sanitize_css_color(bg, "transparent")
        );
    }
    if let Some(c) = s.mark_color.as_deref() {
        let _ = write!(css, " color: {};", sanitize_css_color(c, "inherit"));
    }
    css.push_str(" }");
    let hrh = sanitize_f32(s.hr_height, 1.0, 0.5, 16.0);
    let hrm = sanitize_f32(s.hr_margin, 1.8, 0.0, 6.0);
    let hrc = opt_color(&s.hr_color, border);
    let _ = write!(
        css,
        "\nhr {{ border-top: {hrh:.1}px solid {hrc}; margin: {hrm:.2}em 0; }}"
    );
    css
}

fn sanitize_stem(stem: &str) -> String {
    let clean: String = stem
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | ' ') {
                '-'
            } else {
                c
            }
        })
        .collect();
    if clean.is_empty() {
        "export".to_owned()
    } else {
        clean
    }
}

fn inline_data_uri(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => return None,
    };
    let bytes = super::asset_bytes(path, MAX_INLINE_ASSET_BYTES).ok()?;
    Some(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}
