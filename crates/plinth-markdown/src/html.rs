//! 文件里写的 HTML：按 GFM 中 README 的常见用法识别一部分标签（见 [`crate`] 的说明），
//! 其余标签移除，只保留文字。

use pulldown_cmark::TagEnd;

use super::{Align, Block, Builder, Container, Image, Inline, Leaf, Length, SourceMap, Style};

impl Builder<'_> {
    fn push_html(&mut self, container: Container) {
        self.stack.push(container);
        self.html_containers.push(self.stack.len());
    }

    pub(super) fn html_top(&self) -> Option<&Container> {
        if self.html_containers.last() == Some(&self.stack.len()) {
            self.stack.last()
        } else {
            None
        }
    }

    /// HTML 可以跨多个 Markdown 段落（例如单元格里的粗体）。
    /// 到达所在项或引用末尾时才收束，不能让未闭合标签吞下同级项。
    pub(super) fn finish_nested_html(&mut self) {
        if self.html_top().is_none() {
            return;
        }
        let was_html = std::mem::replace(&mut self.in_html, true);
        while let Some(top) = self.html_top() {
            if matches!(top, Container::Table(..)) {
                self.end_html_row();
            }
            self.end_any();
        }
        self.in_html = was_html;
    }

    /// `</details>`：最里面未关闭的容器是 `<details>` 时结束它，生成一块。
    pub(super) fn end_details(&mut self) {
        if !matches!(self.html_top(), Some(Container::Details(..))) {
            return;
        }
        if let Some(Container::Details(open, summary, blocks)) = self.pop_container() {
            let summary = summary.unwrap_or_else(|| {
                let mut inline = Inline::default();
                inline.push("Details", Style::default());
                inline
            });
            self.push_container(Block::Details {
                open,
                summary,
                blocks,
            });
        }
    }

    /// 处理一段 HTML：`block` 为真时是整个 HTML 块（包括其中的文字），否则是行内的一个标签。
    ///
    /// 注释被移除；文字中的连续空白合并成一个空格，并解码 HTML 字符实体。
    pub(super) fn html(&mut self, html: &str, block: bool) {
        let mut rest = html;
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix("<!--") {
                rest = after.find("-->").map_or("", |end| &after[end + 3..]);
                continue;
            }
            if block && let Some(after) = self.pre(rest) {
                rest = after;
                continue;
            }
            if rest.starts_with('<')
                && let Some(end) = tag_end(rest)
            {
                self.tag(&rest[1..end], block);
                rest = &rest[end + 1..];
                continue;
            }
            // 文字到下一个 `<` 为止（行内 HTML 的文字不在这里，由 pulldown-cmark 当普通文字给出）。
            // 跳过开头的一个字（可能是 `<`，也可能是多字节的汉字）再查找。
            let first = rest.chars().next().map_or(1, char::len_utf8);
            let end = rest[first..].find('<').map_or(rest.len(), |i| i + first);
            let text = collapse(&decode_entities(&rest[..end]));
            if !text.trim().is_empty() || self.inline.is_some() {
                self.text(&text, 0);
            }
            rest = &rest[end..];
        }
    }

    /// 返回当前 HTML 块中下一个 `<img` 在原文中的位置；找不到时为块的开头。
    fn html_image_at(&mut self) -> usize {
        let n = self.html_images;
        self.html_images += 1;
        let block = self.source.get(self.start..self.end).unwrap_or_default();
        let lower = block.to_ascii_lowercase();
        let found = lower.match_indices("<img").filter(|(i, _)| {
            lower[i + 4..].starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>')
        });
        found
            .map(|(i, _)| i)
            .nth(n)
            .map_or(self.start, |i| self.start + i)
    }

    /// 处理一个 HTML 标签，`tag` 是尖括号里的内容。
    fn tag(&mut self, tag: &str, block: bool) {
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        match (name.as_str(), closing) {
            ("br", _) => {
                self.text("\n", 0);
                // 标签不占显示字符，末尾没有后续文字可提供下一行的原文落点。
                if !block && self.in_cell() {
                    let end = self.end;
                    let inline = self.inline();
                    inline.map.push(inline.text.len(), end, 0);
                }
            }
            ("img", false) => {
                let attr = |key: &str| attribute(tag, key);
                let size =
                    |key: &str| attr(key).and_then(|v| v.trim_end_matches("px").parse().ok());
                // 图片来自 picture 时：其中的 source 声明的浅色地址优先于 img 的地址。
                let (light, dark) = &mut self.sources;
                // `style` 中写明的宽高优先于属性。
                let style = attr("style").map(|s| css_size(&s)).unwrap_or_default();
                let image = Image {
                    source_len: u32::try_from(tag.len() + 2).unwrap_or_default(),
                    wiki: false,
                    url: light.take().or_else(|| attr("src")).unwrap_or_default(),
                    alt: attr("alt").unwrap_or_default(),
                    width: style.0.or_else(|| attr("width").and_then(|v| length(&v))),
                    height: style.1.or_else(|| size("height")),
                    zoom: style.2,
                    dark: dark.take(),
                };
                // HTML 块中的图片记录各自 `<img` 的位置。
                let at = match block {
                    true => self.html_image_at(),
                    false => self.start,
                };
                self.push_image_at(image, at);
            }
            ("a", false) => {
                // 没有地址、带 `id` 或 `name` 的是锚点；`<a id="…"/>` 没有结束标签，不压样式。
                if let Some(id) = attribute(tag, "id").or_else(|| attribute(tag, "name")) {
                    self.anchor_id(id.to_lowercase());
                }
                match attribute(tag, "href") {
                    Some(href) => self.start_link(href),
                    None if tag.trim_end().ends_with('/') => {}
                    None => self.push_style(0, None),
                }
            }
            ("source", false) => {
                // `srcset` 可能写了多张（带宽度、倍数），取第一张。
                let url = attribute(tag, "srcset").and_then(|s| {
                    s.split([',', ' '])
                        .find(|u| !u.is_empty())
                        .map(str::to_owned)
                });
                let media = attribute(tag, "media").unwrap_or_default();
                if media.contains("dark") {
                    self.sources.1 = url;
                } else if media.contains("light") {
                    self.sources.0 = url;
                }
            }
            ("picture", true) => self.sources = (None, None),
            ("sup", false) => self.push_style(Style::SUP, None),
            ("sub", false) => self.push_style(Style::SUB, None),
            ("sup" | "sub", true) => {
                self.styles.pop();
            }
            ("b" | "strong", false) => self.push_style(Style::STRONG, None),
            ("i" | "em", false) => self.push_style(Style::EMPHASIS, None),
            ("s" | "del" | "strike", false) => self.push_style(Style::STRIKE, None),
            ("code" | "kbd" | "tt" | "samp", false) => self.push_style(Style::CODE, None),
            ("u" | "ins", false) => self.push_style(Style::UNDERLINE, None),
            ("mark", false) => self.push_style(Style::MARK, None),
            ("small", false) => self.push_style(Style::SMALL, None),
            (
                "a" | "b" | "strong" | "i" | "em" | "s" | "del" | "strike" | "code" | "kbd" | "tt"
                | "samp" | "u" | "ins" | "mark" | "small",
                true,
            ) => {
                self.styles.pop();
            }
            (heading, false) if block && is_heading(heading) => {
                let level = heading.as_bytes()[1] - b'0';
                self.start_leaf(Leaf::Heading(level));
                self.push_align(tag, false);
            }
            (heading, true) if block && is_heading(heading) => {
                self.finish_html_leaf();
                self.aligns.pop();
            }
            ("summary", false) if block => self.start_leaf(Leaf::Summary),
            ("summary", true) if block => self.finish_html_leaf(),
            ("details", false) if block => {
                self.finish_html_leaf();
                let open = attribute(tag, "open").is_some() || has_flag(tag, "open");
                self.push_html(Container::Details(open, None, Vec::new()));
            }
            ("details", true) if block => {
                self.finish_html_leaf();
                self.end_details();
            }
            ("p" | "div" | "center", closing) if block => {
                // 单元格里分段：另起一行，单元格不结束。
                if self.in_cell() {
                    if !closing && !self.inline().text.trim().is_empty() {
                        self.text("\n", 0);
                    }
                } else {
                    self.finish_html_leaf();
                }
                if closing {
                    self.aligns.pop();
                } else {
                    self.push_align(tag, name == "center");
                }
            }
            ("table", false) if block => {
                self.finish_html_leaf();
                self.push_html(Container::Table(Vec::new(), Vec::new(), Vec::new(), false));
            }
            ("table", true) if block => {
                self.end_html_row();
                if matches!(self.html_top(), Some(Container::Table(..))) {
                    self.end(TagEnd::Table);
                }
            }
            ("tr", _) if block => self.end_html_row(),
            ("td" | "th", false) if block => {
                self.end_html_cell();
                let header = name == "th";
                let Some(Container::Table(aligns, rows, row, head)) = self.stack.last_mut() else {
                    return;
                };
                // 第一行定下各列的对齐，第一格是 `<th>` 时第一行是表头。
                if rows.is_empty() {
                    if row.is_empty() {
                        *head = header;
                    }
                    let align = match attribute(tag, "align").as_deref() {
                        Some("center") => Align::Center,
                        Some("right") => Align::Right,
                        Some("left") => Align::Left,
                        _ => Align::None,
                    };
                    aligns.resize(row.len(), Align::None);
                    aligns.push(align);
                }
                self.start_leaf(Leaf::Cell);
                if header {
                    self.push_style(Style::STRONG, None);
                    self.cell_style = true;
                }
            }
            ("td" | "th", true) if block => self.end_html_cell(),
            ("ul" | "ol", false) if block => {
                self.finish_html_leaf();
                let start = (name == "ol").then(|| {
                    attribute(tag, "start")
                        .and_then(|s| s.trim().parse().ok())
                        .unwrap_or(1)
                });
                self.push_html(Container::List(start, Vec::new()));
            }
            ("ul" | "ol", true) if block => {
                self.end_html_item();
                if matches!(self.html_top(), Some(Container::List(..))) {
                    self.end(TagEnd::List(false));
                }
            }
            ("li", false) if block => {
                self.end_html_item();
                if matches!(self.html_top(), Some(Container::List(..))) {
                    self.push_html(Container::Item(self.start, None, Vec::new()));
                }
            }
            ("li", true) if block => self.end_html_item(),
            ("blockquote", false) if block => {
                self.finish_html_leaf();
                self.push_html(Container::Quote(None, Vec::new()));
            }
            ("blockquote", true) if block => {
                self.finish_html_leaf();
                if matches!(self.html_top(), Some(Container::Quote(..))) {
                    self.end(TagEnd::BlockQuote(None));
                }
            }
            ("hr", _) if block => {
                self.finish_html_leaf();
                self.push_block(Block::Rule(None));
            }
            // 定义列表：被定义的词加粗成一段，解释另起一段。
            ("dt", false) if block => {
                self.finish_html_leaf();
                self.start_leaf(Leaf::Paragraph);
                self.push_style(Style::STRONG, None);
                self.cell_style = true;
            }
            ("dt" | "dd" | "dl", _) if block => {
                self.finish_html_leaf();
                if std::mem::take(&mut self.cell_style) {
                    self.styles.pop();
                }
            }
            _ => {}
        }
    }

    /// 进入 HTML 标签 `tag` 后内容的对齐：取 `align` 属性，`center` 标签总是居中。
    ///
    /// 没有写 `align` 属性时沿用外层的对齐。
    fn push_align(&mut self, tag: &str, center: bool) {
        let outer = self.aligns.last().copied().unwrap_or_default();
        let align = match attribute(tag, "align")
            .map(|a| a.to_ascii_lowercase())
            .as_deref()
        {
            _ if center => Align::Center,
            Some("center") => Align::Center,
            Some("right") => Align::Right,
            Some("left") => Align::Left,
            _ => outer,
        };
        self.aligns.push(align);
    }

    /// 处理 `rest` 开头的 `pre` 元素（代码块），返回其后的文本；不是代码块时返回 `None`。
    ///
    /// 代码内容不合并空白，只移除其中的标签。语言取 `pre` 或其中 `code` 的 `class` 属性。
    fn pre<'a>(&mut self, rest: &'a str) -> Option<&'a str> {
        let name = rest.get(..4)?;
        let after = rest[4..].chars().next()?;
        if !name.eq_ignore_ascii_case("<pre") || !(after == '>' || after.is_whitespace()) {
            return None;
        }
        let open = tag_end(rest)?;
        let close = rest
            .to_ascii_lowercase()
            .find("</pre>")
            .unwrap_or(rest.len());
        let body = &rest[open + 1..close.max(open + 1)];
        let mut lang = attribute(&rest[1..open], "class");
        let mut code = String::new();
        let mut s = body;
        while let Some(i) = s.find('<') {
            code.push_str(&s[..i]);
            let Some(end) = tag_end(&s[i..]) else {
                s = "";
                break;
            };
            if lang.is_none() {
                lang = attribute(&s[i + 1..i + end], "class");
            }
            s = &s[i + end + 1..];
        }
        code.push_str(s);
        let code = decode_entities(&code);
        let code = code.strip_prefix('\n').unwrap_or(&code);
        let lang = lang
            .and_then(|c| {
                c.split_whitespace()
                    .find_map(|c| c.strip_prefix("language-").or(c.strip_prefix("lang-")))
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        self.finish_html_leaf();
        self.push_block(Block::Code {
            lang,
            text: code.trim_end_matches('\n').to_owned(),
            map: SourceMap::default(),
            fence: None,
        });
        Some(rest.get(close + "</pre>".len()..).unwrap_or_default())
    }

    /// HTML 表格的一格结束（`</td>`，或者没写 `</td>` 就开始了下一格、下一行）。
    fn end_html_cell(&mut self) {
        if self.in_cell() {
            self.finish_html_leaf();
        }
        if std::mem::take(&mut self.cell_style) {
            self.styles.pop();
        }
    }

    /// HTML 表格的一行结束（`</tr>`、下一个 `<tr>`、`</table>`）。
    fn end_html_row(&mut self) {
        self.end_html_cell();
        self.finish_html_leaf();
        if let Some(Container::Table(_, rows, row, _)) = self.stack.last_mut()
            && !row.is_empty()
        {
            rows.push(std::mem::take(row));
        }
    }

    /// HTML 列表的一项结束（`</li>`，或者没写 `</li>` 就开始了下一项、列表结束）。
    fn end_html_item(&mut self) {
        self.finish_html_leaf();
        if matches!(self.html_top(), Some(Container::Item(..))) {
            self.end(TagEnd::Item);
        }
    }

    /// 记下锚点 `id`：正在收集的文字是段落或标题时记在上面，否则留给下一个段落或标题。
    fn anchor_id(&mut self, id: String) {
        if id.is_empty() {
            return;
        }
        match &mut self.inline {
            Some((Leaf::Paragraph | Leaf::Loose | Leaf::Heading(_), inline)) => inline.ids.push(id),
            _ => self.ids.push(id),
        }
    }

    /// HTML 块里一段（段落、标题）结束：去掉首尾空白再收下。
    fn finish_html_leaf(&mut self) {
        if let Some((leaf, inline)) = self.inline.take() {
            self.inline = Some((leaf, inline.trim()));
        }
        self.finish_inline();
    }
}

fn is_heading(name: &str) -> bool {
    matches!(name.as_bytes(), [b'h', b'1'..=b'6'])
}

/// Track inline HTML verbatim text without treating similarly named tags as code.
pub(super) fn code_depth(depth: usize, raw: &str) -> usize {
    let tag = raw.trim_start_matches('<');
    let name = tag
        .trim_start_matches('/')
        .split([' ', '\t', '\n', '\r', '/', '>'])
        .next()
        .unwrap_or_default();
    if !["code", "pre", "kbd", "tt", "samp"]
        .iter()
        .any(|t| name.eq_ignore_ascii_case(t))
    {
        return depth;
    }
    if tag.starts_with('/') {
        depth.saturating_sub(1)
    } else {
        depth + usize::from(!tag.ends_with("/>"))
    }
}

// A quoted attribute can contain `>`, including in a multiline tag.
pub(super) fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (index, byte) in tag.bytes().enumerate() {
        match quote {
            Some(open) if open == byte => quote = None,
            None if matches!(byte, b'\'' | b'"') => quote = Some(byte),
            None if byte == b'>' => return Some(index),
            _ => {}
        }
    }
    None
}

/// Read only the source and alternative text of a single image tag, including
/// the markup produced by the editor when resizing a Markdown image. Callers
/// must validate the source separately and escape the text for their output.
pub fn single_html_image(raw: &str) -> Option<(String, String)> {
    let tag = raw.trim().strip_prefix('<')?;
    if !tag.get(..3)?.eq_ignore_ascii_case("img")
        || !tag[3..].starts_with(char::is_whitespace)
        || tag_end(tag)? != tag.len() - 1
    {
        return None;
    }
    Some((
        attribute(tag, "src")?,
        attribute(tag, "alt").unwrap_or_default(),
    ))
}

/// 取 HTML 标签 `tag`（尖括号里的内容）中属性 `key` 的值；引号可有可无。
pub(super) fn attribute(tag: &str, key: &str) -> Option<String> {
    attribute_range(tag, key).map(|range| decode_entities(&tag[range]))
}

/// Locate the exact source bytes so a path edit cannot touch another attribute or its quotes.
pub(super) fn attribute_range(tag: &str, key: &str) -> Option<std::ops::Range<usize>> {
    let mut rest = &tag[tag.find(char::is_whitespace)?..];
    loop {
        rest = rest.trim_start();
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '=' | '/' | '>'))?;
        if end == 0 {
            return None;
        }
        let name = &rest[..end];
        rest = rest[end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            continue;
        };
        rest = after.trim_start();
        let start = tag.len() - rest.len();
        let (start, value) = match rest.chars().next()? {
            quote @ ('"' | '\'') => {
                let (value, tail) = rest[1..].split_once(quote)?;
                rest = tail;
                (start + 1, value)
            }
            _ => {
                let end = rest
                    .find(|ch: char| ch.is_whitespace() || ch == '>')
                    .unwrap_or(rest.len());
                let (value, tail) = rest.split_at(end);
                rest = tail;
                (start, value)
            }
        };
        if name.eq_ignore_ascii_case(key) {
            return Some(start..start + value.len());
        }
    }
}

/// 把 HTML 里的连续空白（包括换行）合成一个空格。
fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

/// 常见的 HTML 命名字符实体 `&name;` 表示的字符；不认识的名字返回 `None`。
///
/// 只收常用于正文排版的一部分（引号、破折号、空格、常用符号），名字依据 HTML 标准的命名
/// 字符引用表。
pub fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "num" => '#',
        "quest" => '?',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "shy" => '\u{ad}',
        "zwnj" => '\u{200c}',
        "zwj" => '\u{200d}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "sbquo" => '‚',
        "ldquo" => '“',
        "rdquo" => '”',
        "bdquo" => '„',
        "laquo" => '«',
        "raquo" => '»',
        "lsaquo" => '‹',
        "rsaquo" => '›',
        "middot" => '·',
        "bull" => '•',
        "deg" => '°',
        "times" => '×',
        "divide" => '÷',
        "plusmn" => '±',
        "sect" => '§',
        "para" => '¶',
        "dagger" => '†',
        "Dagger" => '‡',
        "prime" => '′',
        "Prime" => '″',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "cent" => '¢',
        "iexcl" => '¡',
        "iquest" => '¿',
        "frac12" => '½',
        "frac14" => '¼',
        "frac34" => '¾',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        _ => return None,
    })
}

/// 换掉常见的 HTML 字符实体和数字实体。
pub(super) fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.as_bytes().iter().take(11).position(|&b| b == b';');
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name.strip_prefix('#') {
                None => named_entity(name)?,
                Some(number) => {
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// HTML 标签 `tag` 里是否写了不带值的属性 `name`（如 `<details open>`）。
fn has_flag(tag: &str, name: &str) -> bool {
    tag.split(|c: char| c.is_whitespace() || c == '/')
        .skip(1)
        .any(|word| word.eq_ignore_ascii_case(name))
}

/// 返回 `style` 中写明的宽度、高度（像素）和缩放比例（百分数）。
fn css_size(style: &str) -> (Option<Length>, Option<u32>, Option<u32>) {
    let mut out = (None, None, None);
    for decl in style.split(';') {
        let Some((key, value)) = decl.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim().to_ascii_lowercase().as_str() {
            "width" => out.0 = length(value),
            "height" => {
                out.1 = (value.trim_end_matches("px").trim().parse::<f32>().ok())
                    .filter(|px| *px >= 1.0)
                    .map(|px| px.round() as u32);
            }
            "zoom" => {
                let percent = match value.strip_suffix('%') {
                    Some(p) => p.trim().parse::<f32>().ok(),
                    None => value.parse::<f32>().ok().map(|z| z * 100.0),
                };
                out.2 = percent.filter(|p| *p > 0.0).map(|p| p.round() as u32);
            }
            _ => {}
        }
    }
    out
}

/// HTML 的宽度属性：像素或百分比。
fn length(value: &str) -> Option<Length> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        let percent: f32 = percent.trim().parse().ok()?;
        return (percent > 0.0)
            .then(|| Length::Percent((percent.min(100.0) * 100.0).round() as u32));
    }
    let px: f32 = value.trim_end_matches("px").trim().parse().ok()?;
    (px >= 1.0).then(|| Length::Px(px.round() as u32))
}
