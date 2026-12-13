//! 识别并转换飞书 / Quiet `DocxXML` 文档（`.xml`）为 Markdown，用于只读预览与导入迁移。
//!
//! `DocxXML` 常为多顶层元素片段（例如 `<title>...</title><p>...</p>`），且可能带有可选的
//! `<?xml ...?>` 声明或 BOM。本模块先通过前缀标签白名单严格区分 `DocxXML` 与普通 XML
//! （如 `pom.xml`、`svg`、`plist`、`html`），再用 `roxmltree` 禁 DTD 解析并转换为标准
//! `CommonMark` + GFM Markdown。

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use roxmltree::{Document, Node, ParsingOptions};

use crate::convert::destination;

/// 能读的 `DocxXML` 文件大小上限（字节，64 MiB）。
const MAX_FILE: u64 = 64 * 1024 * 1024;

/// 探测时最多检查的文件开头字节数，与普通 XML 区分。
const SNIFF_BYTES: usize = 4096;

/// 沿父目录向上查找库根目录相对资源（如 Quiet 的 `.assets/` / `assets/`）的最大层级。
const MAX_ASSET_ANCESTORS: usize = 4;

/// 转换结果：Markdown 文本及按需收集到的本地相对图片资源。
#[derive(Debug, Default)]
pub struct Converted {
    /// 转换得到的 Markdown 文本。
    pub markdown: String,
    /// 图片：Markdown 中引用的相对地址和图片文件内容。
    pub media: Vec<(String, Arc<[u8]>)>,
}

/// `path` 是否具有 `.xml` 扩展名（忽略大小写）。
pub fn is_docxml_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xml"))
}

/// 判断内存片段 `bytes` 是否属于飞书 / Quiet `DocxXML` 文档。
///
/// 仅检查前 4 KiB：跳过 UTF-8 BOM、空白、`<?xml ...?>` 与 `<!-- ... -->` 后，要求首个元素
/// 属于 `DocxXML` 块/文档标签白名单，且排除显式声明 XHTML/SVG 命名空间的文档。
pub fn is_docxml_bytes(bytes: &[u8]) -> bool {
    let prefix = utf8_prefix(&bytes[..bytes.len().min(SNIFF_BYTES)]);
    let mut rest = prefix
        .strip_prefix('\u{feff}')
        .unwrap_or(prefix)
        .trim_start();
    if rest.is_empty() {
        return false;
    }

    loop {
        rest = rest.trim_start();
        if let Some(after_pi) = rest.strip_prefix("<?") {
            let Some(end) = after_pi.find("?>") else {
                return false;
            };
            rest = &after_pi[end + 2..];
            continue;
        }
        if let Some(after_comment) = rest.strip_prefix("<!--") {
            let Some(end) = after_comment.find("-->") else {
                return false;
            };
            rest = &after_comment[end + 3..];
            continue;
        }
        break;
    }

    let Some(after_lt) = rest.strip_prefix('<') else {
        return false;
    };
    if after_lt.starts_with('!') || after_lt.starts_with('/') || after_lt.starts_with('?') {
        return false;
    }

    let name_end = after_lt
        .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
        .unwrap_or(after_lt.len());
    let tag = &after_lt[..name_end];
    if tag.is_empty() {
        return false;
    }

    let open_end = after_lt.find('>').unwrap_or(after_lt.len());
    let open_tag = &after_lt[..open_end];
    let lower_open = open_tag.to_ascii_lowercase();
    if lower_open.contains("http://www.w3.org/1999/xhtml")
        || lower_open.contains("http://www.w3.org/2000/svg")
    {
        return false;
    }

    is_docxml_root_tag(&tag.to_ascii_lowercase())
}

/// 读取文件 `path` 的内容，判断它是否为有效的非空 `DocxXML` 文档。
pub fn is_docxml_file(path: &Path) -> bool {
    if !is_docxml_extension(path) {
        return false;
    }
    let Ok(meta) = plinth_backend::fs::metadata(path) else {
        return false;
    };
    if meta.len == 0 || meta.len > MAX_FILE {
        return false;
    }
    let Ok(bytes) = plinth_backend::fs::read(path) else {
        return false;
    };
    is_docxml_bytes(&bytes)
}

/// 读取本地 `DocxXML` 文件 `path` 并转换成 Markdown（同时收集可解析到的本地相对图片）。
///
/// # Errors
///
/// 文件无法读取、超过大小上限（64 MiB），或内容不是有效的 `DocxXML` 时返回错误说明。
pub fn load(path: &Path) -> Result<Converted, String> {
    let meta = plinth_backend::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len > MAX_FILE {
        return Err("DocxXML file exceeds 64 MiB limit.".to_owned());
    }
    let bytes = plinth_backend::fs::read(path).map_err(|e| e.to_string())?;
    let mut converted = convert(&bytes)?;
    if let Some(base_dir) = path.parent() {
        collect_local_media(base_dir, &mut converted);
    }
    Ok(converted)
}

/// 把内存中的 `DocxXML` 字节 `bytes` 转换成 Markdown。
///
/// # Errors
///
/// 内容不是合法 UTF-8、未识别为 `DocxXML` 或 XML 解析失败时返回错误说明。
pub fn convert(bytes: &[u8]) -> Result<Converted, String> {
    if !is_docxml_bytes(bytes) {
        return Err("Not a recognized DocxXML document.".to_owned());
    }
    let raw = std::str::from_utf8(bytes)
        .map_err(|_| "DocxXML document is not valid UTF-8.".to_owned())?;
    let body = strip_xml_prolog(raw);
    let wrapped = format!("<__plinth_docxml_root__>{body}</__plinth_docxml_root__>");
    let doc = Document::parse_with_options(
        &wrapped,
        ParsingOptions {
            allow_dtd: false,
            ..Default::default()
        },
    )
    .map_err(|e| format!("Failed to parse DocxXML: {e}"))?;

    let mut ctx = RenderCtx::default();
    let mut blocks = Vec::new();
    let root = doc.root_element();
    for child in root.children() {
        if child.is_element() {
            let name = child.tag_name().name().to_ascii_lowercase();
            if matches!(name.as_str(), "document" | "doc" | "fragment") {
                for inner in child.children() {
                    if inner.is_element()
                        && let Some(rendered) = ctx.render_block(inner)
                    {
                        blocks.push(rendered);
                    }
                }
                continue;
            }
            if let Some(rendered) = ctx.render_block(child) {
                blocks.push(rendered);
            }
        }
    }

    let mut markdown = String::new();
    if let Some(front) = ctx.front_matter.take() {
        markdown.push_str(&front);
    }
    for (idx, block) in blocks.iter().enumerate() {
        if idx > 0 && !markdown.ends_with("\n\n") {
            if !markdown.ends_with('\n') {
                markdown.push('\n');
            }
            markdown.push('\n');
        }
        markdown.push_str(block);
    }
    if !markdown.is_empty() && !markdown.ends_with('\n') {
        markdown.push('\n');
    }

    Ok(Converted {
        markdown,
        media: Vec::new(),
    })
}

fn utf8_prefix(bytes: &[u8]) -> &str {
    let mut len = bytes.len();
    while len > 0 {
        if let Ok(s) = std::str::from_utf8(&bytes[..len]) {
            return s;
        }
        len -= 1;
    }
    ""
}

fn is_docxml_root_tag(tag: &str) -> bool {
    matches!(
        tag,
        "title"
            | "document"
            | "doc"
            | "fragment"
            | "properties"
            | "p"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "h7"
            | "h8"
            | "h9"
            | "ul"
            | "ol"
            | "li"
            | "checkbox"
            | "blockquote"
            | "callout"
            | "pre"
            | "table"
            | "grid"
            | "hr"
            | "img"
            | "figure"
            | "whiteboard"
            | "datatable"
            | "source"
    )
}

fn strip_xml_prolog(raw: &str) -> String {
    let mut rest = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim_start();
    while let Some(after_pi) = rest.strip_prefix("<?") {
        if let Some(end) = after_pi.find("?>") {
            rest = after_pi[end + 2..].trim_start();
        } else {
            break;
        }
    }
    rest.to_owned()
}

fn collect_local_media(base_dir: &Path, converted: &mut Converted) {
    let mut seen = HashSet::new();
    let targets = extract_image_targets(&converted.markdown);
    for raw_target in targets {
        let decoded = crate::export::percent_decode(&raw_target);
        let rel = decoded.trim();
        if rel.is_empty()
            || rel.starts_with("http://")
            || rel.starts_with("https://")
            || rel.starts_with("data:")
            || !seen.insert(raw_target.clone())
        {
            continue;
        }
        let rel_path = Path::new(rel);
        if rel_path.is_absolute() {
            continue;
        }
        if let Some(found) = resolve_asset_file(base_dir, rel_path)
            && let Ok(bytes) = plinth_backend::fs::read(&found)
            && bytes.len() as u64 <= MAX_FILE
        {
            converted.media.push((raw_target, Arc::from(bytes)));
        }
    }
}

fn resolve_asset_file(base_dir: &Path, rel_path: &Path) -> Option<PathBuf> {
    let mut cur = Some(base_dir);
    for _ in 0..=MAX_ASSET_ANCESTORS {
        let dir = cur?;
        let candidate = dir.join(rel_path);
        if plinth_backend::fs::is_file(&candidate) {
            return Some(candidate);
        }
        cur = dir.parent();
    }
    None
}

fn extract_image_targets(markdown: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = markdown.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'!'
            && bytes.get(i + 1) == Some(&b'[')
            && let Some(close_bracket) = find_unescaped(markdown, i + 2, b']')
            && bytes.get(close_bracket + 1) == Some(&b'(')
            && let Some(close_paren) = find_closing_paren(markdown, close_bracket + 2)
        {
            let raw = markdown[close_bracket + 2..close_paren].trim();
            let target = raw
                .strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .unwrap_or_else(|| raw.split_once(" \"").map_or(raw, |(u, _)| u.trim()));
            out.push(target.to_owned());
            i = close_paren + 1;
            continue;
        }
        i += 1;
    }
    out
}

fn find_unescaped(s: &str, start: usize, needle: u8) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_closing_paren(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = start;
    let mut depth = 1usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

#[derive(Default)]
struct RenderCtx {
    front_matter: Option<String>,
    heading_seq: [usize; 9],
}

impl RenderCtx {
    fn next_heading_seq(&mut self, level: usize) -> String {
        let idx = level.clamp(1, 9) - 1;
        self.heading_seq[idx] += 1;
        for slot in &mut self.heading_seq[idx + 1..] {
            *slot = 0;
        }
        let mut parts = Vec::new();
        for &n in &self.heading_seq[..=idx] {
            if n > 0 {
                parts.push(n.to_string());
            }
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("{}. ", parts.join("."))
        }
    }

    fn render_block(&mut self, node: Node<'_, '_>) -> Option<String> {
        if !node.is_element() {
            return None;
        }
        let tag = node.tag_name().name().to_ascii_lowercase();
        match tag.as_str() {
            "comments" => None,
            "properties" => {
                let yaml = collect_plain_text(node).trim().to_owned();
                if !yaml.is_empty() {
                    self.front_matter = Some(format!("---\n{yaml}\n---\n\n"));
                }
                None
            }
            "title" => {
                let text = render_inline_children(node, false);
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(format!("# {trimmed}"))
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "h7" | "h8" | "h9" => {
                let level = tag[1..].parse::<usize>().unwrap_or(1);
                let hashes = "#".repeat(level.min(6));
                let seq = if node.attribute("seq") == Some("auto") {
                    self.next_heading_seq(level)
                } else {
                    String::new()
                };
                let text = render_inline_children(node, false);
                let trimmed = text.trim();
                if trimmed.is_empty() && seq.is_empty() {
                    None
                } else {
                    Some(format!("{hashes} {seq}{trimmed}"))
                }
            }
            "p" => Some(self.render_paragraph(node)),
            "ul" => self.render_list(node, false),
            "ol" => self.render_list(node, true),
            "checkbox" => Some(self.render_checkbox(node, 0)),
            "blockquote" => self.render_blockquote(node, None),
            "callout" => self.render_callout(node),
            "pre" => Some(render_code_block(node)),
            "hr" => Some("---".to_owned()),
            "img" => render_image(node),
            "figure" => self.render_figure(node),
            "table" => render_table(node),
            "grid" => self.render_grid(node),
            "column" => self.render_children_joined(node),
            "whiteboard" => {
                let label = node
                    .attribute("name")
                    .or_else(|| node.attribute("src"))
                    .unwrap_or("Whiteboard");
                Some(format!("> [!NOTE]\n> Whiteboard: {}", label.trim()))
            }
            "datatable" => {
                let label = node
                    .attribute("name")
                    .or_else(|| node.attribute("src"))
                    .unwrap_or("Data Table");
                Some(format!("> [!NOTE]\n> Data Table: {}", label.trim()))
            }
            "source" => render_source_link(node),
            _ => self.render_children_joined(node),
        }
    }

    fn render_paragraph(&mut self, node: Node<'_, '_>) -> String {
        let mut inline_nodes = Vec::new();
        let mut child_blocks = Vec::new();
        for child in node.children() {
            if child.is_element() && is_block_tag(child.tag_name().name()) {
                if let Some(b) = self.render_block(child) {
                    child_blocks.push(b);
                }
            } else {
                inline_nodes.push(child);
            }
        }

        if let Some(display_math) = sole_display_math(&inline_nodes) {
            if child_blocks.is_empty() {
                return display_math;
            }
            let mut out = display_math;
            for b in child_blocks {
                out.push_str("\n\n");
                out.push_str(&b);
            }
            return out;
        }

        let inline = render_inline_slice(&inline_nodes, false);
        let inline_trimmed = inline.trim_end();
        let mut parts = Vec::new();
        if !inline_trimmed.is_empty() {
            parts.push(inline_trimmed.to_owned());
        }
        parts.extend(child_blocks);
        parts.join("\n\n")
    }

    fn render_list(&mut self, node: Node<'_, '_>, ordered: bool) -> Option<String> {
        let mut seq = node
            .attribute("start")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(1);
        let mut out = Vec::new();
        for child in node.children() {
            if !child.is_element() {
                continue;
            }
            let tag = child.tag_name().name().to_ascii_lowercase();
            match tag.as_str() {
                "li" => {
                    let marker = if ordered {
                        let m = format!("{seq}. ");
                        seq += 1;
                        m
                    } else {
                        "- ".to_owned()
                    };
                    out.push(self.render_list_item(child, &marker));
                }
                "checkbox" => {
                    out.push(self.render_checkbox(child, 0));
                }
                _ => {
                    if let Some(b) = self.render_block(child) {
                        out.push(b);
                    }
                }
            }
        }
        (!out.is_empty()).then(|| out.join("\n"))
    }

    fn render_list_item(&mut self, node: Node<'_, '_>, marker: &str) -> String {
        let mut inline_nodes = Vec::new();
        let mut nested_blocks = Vec::new();
        for child in node.children() {
            if child.is_element() && is_block_tag(child.tag_name().name()) {
                nested_blocks.push(child);
            } else {
                inline_nodes.push(child);
            }
        }

        let mut head = render_inline_slice(&inline_nodes, false).trim().to_owned();
        let mut start_idx = 0usize;
        if head.is_empty()
            && let Some(first) = nested_blocks.first().copied()
            && first.tag_name().name().eq_ignore_ascii_case("p")
        {
            head = self.render_paragraph(first);
            start_idx = 1;
        }

        let indent = " ".repeat(marker.len());
        let mut out = format!("{marker}{head}");
        for child in &nested_blocks[start_idx..] {
            if let Some(rendered) = self.render_block(*child) {
                for line in rendered.lines() {
                    out.push('\n');
                    if !line.is_empty() {
                        out.push_str(&indent);
                        out.push_str(line);
                    }
                }
            }
        }
        out
    }

    fn render_checkbox(&mut self, node: Node<'_, '_>, depth: usize) -> String {
        let done = node.attribute("done") == Some("true");
        let check = if done { "x" } else { " " };
        let indent = "  ".repeat(depth);

        let mut inline_nodes = Vec::new();
        let mut nested_blocks = Vec::new();
        for child in node.children() {
            if child.is_element() && is_block_tag(child.tag_name().name()) {
                nested_blocks.push(child);
            } else {
                inline_nodes.push(child);
            }
        }

        let mut head = render_inline_slice(&inline_nodes, false).trim().to_owned();
        let mut start_idx = 0usize;
        if head.is_empty()
            && let Some(first) = nested_blocks.first().copied()
            && first.tag_name().name().eq_ignore_ascii_case("p")
        {
            head = self.render_paragraph(first);
            start_idx = 1;
        }

        let mut out = format!("{indent}- [{check}] {head}");
        for child in &nested_blocks[start_idx..] {
            if child.tag_name().name().eq_ignore_ascii_case("checkbox") {
                out.push('\n');
                out.push_str(&self.render_checkbox(*child, depth + 1));
            } else if let Some(rendered) = self.render_block(*child) {
                let child_indent = "  ".repeat(depth + 1);
                for line in rendered.lines() {
                    out.push('\n');
                    if !line.is_empty() {
                        out.push_str(&child_indent);
                        out.push_str(line);
                    }
                }
            }
        }
        out
    }

    fn render_blockquote(&mut self, node: Node<'_, '_>, alert: Option<&str>) -> Option<String> {
        let mut inner_blocks = Vec::new();
        let mut inline_buf = Vec::new();
        for child in node.children() {
            if child.is_element() && is_block_tag(child.tag_name().name()) {
                if !inline_buf.is_empty() {
                    let s = render_inline_slice(&inline_buf, false);
                    if !s.trim().is_empty() {
                        inner_blocks.push(s.trim().to_owned());
                    }
                    inline_buf.clear();
                }
                if let Some(b) = self.render_block(child)
                    && !b.is_empty()
                {
                    inner_blocks.push(b);
                }
            } else {
                inline_buf.push(child);
            }
        }
        if !inline_buf.is_empty() {
            let s = render_inline_slice(&inline_buf, false);
            if !s.trim().is_empty() {
                inner_blocks.push(s.trim().to_owned());
            }
        }
        if inner_blocks.is_empty() && alert.is_none() {
            return None;
        }
        let mut lines = Vec::new();
        if let Some(tag) = alert {
            lines.push(format!("> [!{tag}]"));
        }
        for (idx, block) in inner_blocks.iter().enumerate() {
            if idx > 0 {
                lines.push(">".to_owned());
            }
            for line in block.lines() {
                if line.is_empty() {
                    lines.push(">".to_owned());
                } else {
                    lines.push(format!("> {line}"));
                }
            }
        }
        Some(lines.join("\n"))
    }

    fn render_callout(&mut self, node: Node<'_, '_>) -> Option<String> {
        let md_type = node
            .attribute("md-type")
            .unwrap_or_default()
            .trim_end_matches(['+', '-'])
            .to_ascii_lowercase();
        let emoji = node.attribute("emoji").unwrap_or_default();
        let border = node
            .attribute("border-color")
            .unwrap_or_default()
            .to_ascii_lowercase();

        let alert = match md_type.as_str() {
            "tip" => "TIP",
            "warning" | "warn" => "WARNING",
            "caution" | "danger" | "error" => "CAUTION",
            "important" => "IMPORTANT",
            "note" => "NOTE",
            _ if emoji == "💡" => "TIP",
            _ if emoji == "⚠️" || emoji == "⚠" || border.contains("yellow") => "WARNING",
            _ if emoji == "❗" || emoji == "❌" || emoji == "🚨" || border.contains("red") => {
                "CAUTION"
            }
            _ => "NOTE",
        };
        self.render_blockquote(node, Some(alert))
    }

    fn render_figure(&mut self, node: Node<'_, '_>) -> Option<String> {
        if let Some(img) = node
            .children()
            .find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("img"))
        {
            return render_image(img);
        }
        self.render_children_joined(node)
    }

    fn render_grid(&mut self, node: Node<'_, '_>) -> Option<String> {
        let mut cols = Vec::new();
        for child in node.children() {
            if child.is_element()
                && let Some(rendered) = self.render_block(child)
                && !rendered.is_empty()
            {
                cols.push(rendered);
            }
        }
        (!cols.is_empty()).then(|| cols.join("\n\n"))
    }

    fn render_children_joined(&mut self, node: Node<'_, '_>) -> Option<String> {
        let mut parts = Vec::new();
        for child in node.children() {
            if child.is_element()
                && let Some(b) = self.render_block(child)
                && !b.is_empty()
            {
                parts.push(b);
            }
        }
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }
}

fn is_block_tag(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "title"
            | "properties"
            | "p"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "h7"
            | "h8"
            | "h9"
            | "ul"
            | "ol"
            | "li"
            | "checkbox"
            | "blockquote"
            | "callout"
            | "pre"
            | "hr"
            | "img"
            | "figure"
            | "table"
            | "grid"
            | "column"
            | "whiteboard"
            | "datatable"
            | "source"
            | "comments"
    )
}

fn sole_display_math(nodes: &[Node<'_, '_>]) -> Option<String> {
    let mut latex: Option<String> = None;
    for node in nodes {
        if node.is_text() {
            if !node.text().unwrap_or_default().trim().is_empty() {
                return None;
            }
        } else if node.is_element() && node.tag_name().name().eq_ignore_ascii_case("latex") {
            if latex.is_some() {
                return None;
            }
            let src = collect_plain_text(*node);
            let trimmed = src.trim();
            if trimmed.is_empty() {
                return None;
            }
            latex = Some(trimmed.to_owned());
        } else {
            return None;
        }
    }
    latex.map(|src| format!("$$\n{src}\n$$"))
}

fn render_inline_children(node: Node<'_, '_>, in_table: bool) -> String {
    let children: Vec<_> = node.children().collect();
    render_inline_slice(&children, in_table)
}

fn escape_str(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '~' | '$'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn render_inline_slice(nodes: &[Node<'_, '_>], in_table: bool) -> String {
    let mut out = String::new();
    for &node in nodes {
        if node.is_text() {
            let text = node.text().unwrap_or_default();
            if in_table {
                out.push_str(&escape_str(text).replace('|', "\\|").replace('\n', " "));
            } else {
                out.push_str(&escape_str(text));
            }
            continue;
        }
        if !node.is_element() {
            continue;
        }
        let tag = node.tag_name().name().to_ascii_lowercase();
        match tag.as_str() {
            "b" | "strong" => {
                let inner = render_inline_children(node, in_table);
                if !inner.is_empty() {
                    let _ = write!(out, "**{inner}**");
                }
            }
            "em" | "i" => {
                let inner = render_inline_children(node, in_table);
                if !inner.is_empty() {
                    let _ = write!(out, "*{inner}*");
                }
            }
            "del" | "s" => {
                let inner = render_inline_children(node, in_table);
                if !inner.is_empty() {
                    let _ = write!(out, "~~{inner}~~");
                }
            }
            "u" => {
                let inner = render_inline_children(node, in_table);
                if !inner.is_empty() {
                    let _ = write!(out, "<u>{inner}</u>");
                }
            }
            "code" => {
                let raw = collect_plain_text(node);
                let code = if in_table {
                    raw.replace('|', "\\|").replace('\n', " ")
                } else {
                    raw
                };
                out.push_str(&inline_code_span(&code));
            }
            "br" => {
                if in_table {
                    out.push_str("<br>");
                } else {
                    out.push_str("  \n");
                }
            }
            "a" => {
                let label = render_inline_children(node, in_table);
                let href = node.attribute("href").unwrap_or_default().trim();
                if href.is_empty() {
                    out.push_str(&label);
                } else {
                    let dest = destination(href);
                    let text = if label.is_empty() { href } else { &label };
                    let _ = write!(out, "[{text}]({dest})");
                }
            }
            "cite" => {
                let label = render_inline_children(node, in_table);
                if let Some(href) = node
                    .attribute("href")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let dest = destination(href);
                    let text = if label.is_empty() { href } else { &label };
                    let _ = write!(out, "[{text}]({dest})");
                } else if let Some(doc_id) = node.attribute("doc-id") {
                    let text = if label.is_empty() { doc_id } else { &label };
                    out.push_str(text);
                } else {
                    out.push_str(&label);
                }
            }
            "latex" => {
                let raw = collect_plain_text(node);
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    if in_table {
                        let escaped = trimmed.replace('|', "\\|").replace('\n', " ");
                        let _ = write!(out, "${escaped}$");
                    } else {
                        let _ = write!(out, "${trimmed}$");
                    }
                }
            }
            "footnote-ref" => {
                let id = node.attribute("id").unwrap_or("1").trim();
                let _ = write!(out, "[^{id}]");
            }
            "button" => {
                let label = render_inline_children(node, in_table);
                let text = label.trim();
                if let Some(src) = node
                    .attribute("src")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let _ = write!(
                        out,
                        "[{}]({})",
                        if text.is_empty() { src } else { text },
                        destination(src)
                    );
                } else if !text.is_empty() {
                    out.push_str(&inline_code_span(text));
                }
            }
            "reminder" => {
                let text = node
                    .attribute("date")
                    .or_else(|| node.attribute("at"))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| collect_plain_text(node));
                if !text.is_empty() {
                    out.push_str(&escape_str(&text));
                }
            }
            "img" => {
                if let Some(md) = render_image(node) {
                    out.push_str(&md);
                }
            }
            "source" => {
                if let Some(md) = render_source_link(node) {
                    out.push_str(&md);
                }
            }
            _ => {
                out.push_str(&render_inline_children(node, in_table));
            }
        }
    }
    out
}

fn collect_plain_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for desc in node.descendants() {
        if desc.is_text() {
            out.push_str(desc.text().unwrap_or_default());
        } else if desc.is_element() && desc.tag_name().name().eq_ignore_ascii_case("br") {
            out.push('\n');
        }
    }
    out
}

fn inline_code_span(code: &str) -> String {
    let max_run = max_backtick_run(code);
    let ticks = "`".repeat(max_run + 1);
    if code.starts_with('`') || code.ends_with('`') {
        format!("{ticks} {code} {ticks}")
    } else {
        format!("{ticks}{code}{ticks}")
    }
}

fn max_backtick_run(text: &str) -> usize {
    let mut max_run = 0usize;
    let mut cur = 0usize;
    for b in text.bytes() {
        if b == b'`' {
            cur += 1;
            max_run = max_run.max(cur);
        } else {
            cur = 0;
        }
    }
    max_run
}

fn render_code_block(node: Node<'_, '_>) -> String {
    let lang = node.attribute("lang").unwrap_or_default().trim();
    let caption = node
        .attribute("caption")
        .map(str::trim)
        .filter(|c| !c.is_empty());
    let code = collect_plain_text(node);
    let body = code.trim_end_matches('\n');
    let fence_len = max_backtick_run(body).max(2) + 1;
    let fence = "`".repeat(fence_len);

    let mut out = String::new();
    if let Some(caption) = caption {
        let _ = writeln!(out, "*{}*\n", escape_str(caption));
    }
    let _ = writeln!(out, "{fence}{lang}");
    if !body.is_empty() {
        let _ = writeln!(out, "{body}");
    }
    let _ = write!(out, "{fence}");
    out
}

fn render_image(node: Node<'_, '_>) -> Option<String> {
    let src = node.attribute("src")?.trim();
    if src.is_empty() {
        return None;
    }
    let alt = node
        .attribute("alt")
        .or_else(|| node.attribute("caption"))
        .unwrap_or_default()
        .trim()
        .replace('\n', " ");
    let alt = escape_str(&alt);
    Some(format!("![{alt}]({})", destination(src)))
}

fn render_source_link(node: Node<'_, '_>) -> Option<String> {
    let path = node
        .attribute("path")
        .or_else(|| node.attribute("src"))?
        .trim();
    if path.is_empty() {
        return None;
    }
    let name = node
        .attribute("name")
        .or_else(|| Path::new(path).file_name().and_then(|n| n.to_str()))
        .unwrap_or(path)
        .trim();
    Some(format!("[{}]({})", escape_str(name), destination(path)))
}

fn render_table(node: Node<'_, '_>) -> Option<String> {
    let mut header_rows: Vec<Vec<String>> = Vec::new();
    let mut body_rows: Vec<Vec<String>> = Vec::new();

    for child in node.children() {
        if !child.is_element() {
            continue;
        }
        let tag = child.tag_name().name().to_ascii_lowercase();
        match tag.as_str() {
            "thead" => {
                for tr in child.children().filter(|c| c.is_element()) {
                    if tr.tag_name().name().eq_ignore_ascii_case("tr") {
                        header_rows.push(extract_table_row(tr));
                    }
                }
            }
            "tbody" | "tfoot" => {
                for tr in child.children().filter(|c| c.is_element()) {
                    if tr.tag_name().name().eq_ignore_ascii_case("tr") {
                        body_rows.push(extract_table_row(tr));
                    }
                }
            }
            "tr" => body_rows.push(extract_table_row(child)),
            _ => {}
        }
    }

    if header_rows.is_empty() && !body_rows.is_empty() {
        header_rows.push(body_rows.remove(0));
    }
    if header_rows.is_empty() {
        return None;
    }

    let cols = header_rows
        .iter()
        .chain(body_rows.iter())
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    if cols == 0 {
        return None;
    }

    let format_row = |cells: &[String]| -> String {
        let mut line = String::from("|");
        for col in 0..cols {
            let cell = cells.get(col).map_or("", String::as_str);
            let _ = write!(line, " {cell} |");
        }
        line
    };

    let mut out = Vec::new();
    let first_head = &header_rows[0];
    out.push(format_row(first_head));
    let mut sep = String::from("|");
    for _ in 0..cols {
        sep.push_str(" --- |");
    }
    out.push(sep);
    for extra_head in &header_rows[1..] {
        out.push(format_row(extra_head));
    }
    for row in &body_rows {
        out.push(format_row(row));
    }
    Some(out.join("\n"))
}

fn extract_table_row(tr: Node<'_, '_>) -> Vec<String> {
    let mut cells = Vec::new();
    for cell in tr.children().filter(|c| c.is_element()) {
        let tag = cell.tag_name().name().to_ascii_lowercase();
        if tag != "td" && tag != "th" {
            continue;
        }
        let colspan = cell
            .attribute("colspan")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        cells.push(render_table_cell(cell));
        for _ in 1..colspan {
            cells.push(String::new());
        }
    }
    cells
}

fn render_table_cell(cell: Node<'_, '_>) -> String {
    let mut parts = Vec::new();
    let mut inline_buf = Vec::new();
    for child in cell.children() {
        if child.is_element() && is_block_tag(child.tag_name().name()) {
            if !inline_buf.is_empty() {
                let s = render_inline_slice(&inline_buf, true);
                if !s.trim().is_empty() {
                    parts.push(s.trim().to_owned());
                }
                inline_buf.clear();
            }
            let tag = child.tag_name().name().to_ascii_lowercase();
            let text = match tag.as_str() {
                "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "h7" | "h8" | "h9" => {
                    render_inline_children(child, true).trim().to_owned()
                }
                "checkbox" => {
                    let mark = if child.attribute("done") == Some("true") {
                        "[x]"
                    } else {
                        "[ ]"
                    };
                    format!("{mark} {}", render_inline_children(child, true).trim())
                }
                "ul" | "ol" => {
                    let mut items = Vec::new();
                    for (idx, li) in child.children().filter(|c| c.is_element()).enumerate() {
                        let prefix = if tag == "ol" {
                            format!("{}. ", idx + 1)
                        } else {
                            "• ".to_owned()
                        };
                        let item_text = render_table_cell(li);
                        if !item_text.is_empty() {
                            items.push(format!("{prefix}{item_text}"));
                        }
                    }
                    items.join("<br>")
                }
                _ => render_table_cell(child),
            };
            if !text.is_empty() {
                parts.push(text);
            }
        } else {
            inline_buf.push(child);
        }
    }
    if !inline_buf.is_empty() {
        let s = render_inline_slice(&inline_buf, true);
        if !s.trim().is_empty() {
            parts.push(s.trim().to_owned());
        }
    }
    parts.join("<br>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_rich_docxml_blocks_and_parses_cleanly() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<properties>author: Alice
tags:
  - guide
</properties>
<title>Welcome to Quiet</title>
<callout emoji="💡" background-color="light-blue"><p>Press <code>⌘ N</code> to start.</p></callout>
<h2 seq="auto">First Section</h2>
<h3 seq="auto">Sub Section</h3>
<p>Plain <b>bold</b>, <em>italic</em>, <del>gone</del>, <a href="https://example.com/a b">link</a>, and <latex>E=mc^2</latex>.</p>
<p><latex>\int_0^1 x\,dx</latex></p>
<checkbox done="true">Done item</checkbox>
<checkbox done="false">Todo item<checkbox done="true">Nested</checkbox></checkbox>
<grid><column width-ratio="0.5"><p>Left col</p></column><column width-ratio="0.5"><p>Right col</p></column></grid>
<pre lang="mermaid"><code>flowchart LR
  A --> B</code></pre>
<table><colgroup><col width="200"/><col width="300"/></colgroup><thead><tr><th><p>Key</p></th><th><p>Value</p></th></tr></thead><tbody><tr><td><p>A|B</p></td><td><p>Line 1</p><p>Line 2</p></td></tr></tbody></table>
<img src=".assets/home.jpg" caption="Home view"/>
"#;

        let converted = convert(xml.as_bytes()).expect("docxml converts");
        assert!(converted.markdown.starts_with("---\nauthor: Alice\n"));
        assert!(converted.markdown.contains("# Welcome to Quiet"));
        assert!(
            converted
                .markdown
                .contains("> [!TIP]\n> Press `⌘ N` to start.")
        );
        assert!(converted.markdown.contains("## 1. First Section"));
        assert!(converted.markdown.contains("### 1.1. Sub Section"));
        assert!(converted.markdown.contains("**bold**, *italic*, ~~gone~~"));
        assert!(
            converted
                .markdown
                .contains("[link](<https://example.com/a%20b>)")
        );
        assert!(converted.markdown.contains("$$\n\\int_0^1 x\\,dx\n$$"));
        assert!(converted.markdown.contains("- [x] Done item"));
        assert!(converted.markdown.contains("  - [x] Nested"));
        assert!(converted.markdown.contains("Left col\n\nRight col"));
        assert!(
            converted
                .markdown
                .contains("```mermaid\nflowchart LR\n  A --> B\n```")
        );
        assert!(converted.markdown.contains("| A\\|B | Line 1<br>Line 2 |"));
        assert!(
            converted
                .markdown
                .contains("![Home view](.assets/home.jpg)")
        );

        let parsed = crate::markdown::parse(&converted.markdown);
        assert!(parsed.properties.is_some());
        assert!(!parsed.blocks.is_empty());
    }
}
