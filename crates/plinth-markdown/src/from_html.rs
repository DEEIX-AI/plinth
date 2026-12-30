//! 把剪贴板中的 HTML 转换为 Markdown：按元素语义转换，不应用样式表。
//!
//! 容忍不配对的标签、不关闭的 `<br>`、`<img>` 和不加引号的属性；未识别的元素只保留文字，
//! 仅提取明确标注的 TeX 源码，跳过普通脚本、样式和文档头。

mod math;

use crate::convert::destination;

/// 转换结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// Markdown 原文。
    pub text: String,
    /// 是否含有文字以外的结构（标题、列表、链接、强调、表格、代码、图片、引用、公式）。
    pub rich: bool,
}

/// 把 HTML `html` 转换为 Markdown。
pub fn from_html(html: &str) -> Converted {
    from_html_with_images(html, |_| true)
}

/// 剪贴板 HTML 的文字若只是纯文本的开头一段，返回 `None`，让粘贴保留完整原文。
pub fn from_clipboard_html(html: &str, plain: &str) -> Option<Converted> {
    let writer = convert(
        html,
        |src| usable_url(src).then(|| src.to_owned()),
        false,
        plain,
    );
    (!writer.truncated).then(|| writer.finish())
}

/// Convert HTML and retain only images whose source is accepted by the caller.
pub fn from_html_with_images(html: &str, allow_image: impl FnMut(&str) -> bool) -> Converted {
    let mut allow_image = allow_image;
    convert(
        html,
        |src| (usable_url(src) && allow_image(src)).then(|| src.to_owned()),
        false,
        "",
    )
    .finish()
}

/// Resolve imported images to safe document-relative links. The callback
/// receives the original source, including embedded data, before URL filtering.
pub fn from_html_resolving_images(
    html: &str,
    resolve: impl FnMut(&str) -> Option<String>,
) -> Converted {
    convert(html, resolve, false, "").finish()
}

fn convert(
    html: &str,
    mut resolve: impl FnMut(&str) -> Option<String>,
    collect_tables: bool,
    plain: &str,
) -> Writer {
    let mut w = Writer {
        collect_tables,
        ..Writer::default()
    };
    // 边解析边比对可见文字，忽略标签间的空白，不构造第二份剪贴板内容。
    let mut remaining = plain.chars().filter(|c| !c.is_whitespace());
    let mut comparable = !plain.is_empty();
    let mut matched = false;
    let mut tokens = Tokens(html);
    while let Some(token) = tokens.next() {
        match token {
            Token::Open(name, attrs) => {
                if w.skip == 0
                    && let Some((tex, display)) = math::read(&mut tokens, &name, attrs)
                {
                    comparable = false;
                    w.math(&tex, display);
                } else {
                    // 图片和公式可能在纯文本里有额外描述，不能据此推断截断。
                    if name == "img" && w.skip == 0 {
                        comparable = false;
                    }
                    w.open(&name, attrs, &mut resolve);
                }
            }
            Token::Tex(tex, display) => {
                comparable = false;
                w.math(tex, display);
            }
            Token::Close(name) => w.close(&name),
            Token::Text(text) => {
                let decoded = super::html::decode_entities(text);
                if comparable && w.skip == 0 {
                    for c in decoded.chars().filter(|c| !c.is_whitespace()) {
                        if remaining.next() != Some(c) {
                            comparable = false;
                            break;
                        }
                        matched = true;
                    }
                }
                w.text(&decoded);
            }
        }
    }
    w.truncated = comparable && matched && remaining.next().is_some();
    if w.table.is_some() {
        w.finish_table();
    }
    w
}

/// 从剪贴板 HTML 中提取结构化表格并序列化为制表符分隔文本（TSV）；
/// 仅当存在至少两行或两列的 `<table>` 时返回 `Some`，供表格框选粘贴优先保持单元格结构。
pub fn html_table_tsv(html: &str) -> Option<String> {
    let w = convert(html, |src| Some(src.to_owned()), true, "");
    let rows = w.tables.into_iter().find(|rows| {
        let non_empty: Vec<_> = rows.iter().filter(|r| !r.is_empty()).collect();
        let cols = non_empty.iter().map(|r| r.len()).max().unwrap_or(0);
        non_empty.len() > 1 || cols > 1
    })?;
    let rows: Vec<Vec<String>> = rows.into_iter().filter(|r| !r.is_empty()).collect();
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if rows.is_empty() || cols == 0 {
        return None;
    }
    let mut out = String::new();
    for (r_idx, row) in rows.iter().enumerate() {
        if r_idx > 0 {
            out.push('\n');
        }
        for c_idx in 0..cols {
            if c_idx > 0 {
                out.push('\t');
            }
            if let Some(cell) = row.get(c_idx) {
                let sanitized = cell
                    .replace('\t', " ")
                    .replace("\r\n", "<br>")
                    .replace(['\n', '\r'], "<br>");
                out.push_str(sanitized.trim());
            }
        }
    }
    Some(out)
}

/// HTML 中的一项：开始标签（小写名字与属性原文）、结束标签或文字（实体未解码）。
enum Token<'a> {
    Open(String, &'a str),
    Close(String),
    Text(&'a str),
    Tex(&'a str, bool),
}

/// 依次读出 HTML 中的各项；跳过注释、文档类型声明和处理指令，不构成标签的 `<` 作为文字。
struct Tokens<'a>(&'a str);

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let rest = self.0;
            if rest.is_empty() {
                return None;
            }
            let Some(at) = rest.find('<') else {
                self.0 = "";
                return Some(Token::Text(rest));
            };
            if at > 0 {
                self.0 = &rest[at..];
                return Some(Token::Text(&rest[..at]));
            }
            if let Some(comment) = rest.strip_prefix("<!--") {
                self.0 = comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            }
            let close = rest.starts_with("</");
            let body = &rest[1 + usize::from(close)..];
            let name_len = body
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(body.len());
            if body.starts_with(['!', '?']) {
                self.0 = body.find('>').map_or("", |end| &body[end + 1..]);
                continue;
            }
            if name_len == 0 || !body.starts_with(|c: char| c.is_ascii_alphabetic()) {
                self.0 = &rest[1..];
                return Some(Token::Text("<"));
            }
            let end = tag_end(body).unwrap_or(body.len());
            self.0 = body.get(end + 1..).unwrap_or("");
            let name = body[..name_len].to_ascii_lowercase();
            if !close && matches!(name.as_str(), "script" | "style" | "title") {
                let (raw, rest) = raw_text(self.0, &name).unwrap_or_default();
                self.0 = rest;
                if name == "script"
                    && let Some(display) = math::script_display(&body[name_len..end])
                {
                    return Some(Token::Tex(raw, display));
                }
                continue;
            }
            return Some(match close {
                true => Token::Close(name),
                false => Token::Open(name, &body[name_len..end]),
            });
        }
    }
}

/// Raw text may itself contain strings that look like opening tags.
fn raw_text<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    for (at, _) in text.match_indices("</") {
        let tail = &text[at + 2..];
        if tail
            .get(..name.len())
            .is_some_and(|tag| tag.eq_ignore_ascii_case(name))
            && tail
                .as_bytes()
                .get(name.len())
                .is_some_and(|ch| ch.is_ascii_whitespace() || matches!(ch, b'>' | b'/'))
        {
            return Some((&text[..at], &tail[tag_end(tail)? + 1..]));
        }
    }
    None
}

/// 标签里引号之外的第一个 `>` 的位置。
fn tag_end(body: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in body.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

/// 返回属性 `key` 的值（实体已解码）。
fn attr(attrs: &str, key: &str) -> Option<String> {
    super::html::attribute(&format!(" {attrs}"), key)
}

/// 包含后续内容的块：引用，或列表中的一项（续行缩进 `indent` 个空格）。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Frame {
    Quote,
    List { ordered: bool, next: u64 },
    Item { indent: usize },
}

/// 行内的强调、代码或链接。
#[derive(Debug, Clone, PartialEq)]
enum Span {
    /// 强调：结束标签名和标记（`**`、`*`、`~~`）。
    Mark(String, &'static str),
    Code(String),
    Link(String),
    /// 不改变样式的标签（如 `<b style="font-weight:normal">`），仅用于配对。
    Plain(String),
}

#[derive(Default)]
struct Writer {
    truncated: bool,
    out: String,
    rich: bool,
    stack: Vec<Frame>,
    /// 列表项第一块的记号，写出后清空。
    marker: Option<String>,
    /// 上一块是否位于列表项中：是时下一项不加空行。
    after_item: bool,
    /// 上一块续行的前缀；块之间的空行只保留两块共有的前缀。
    last_prefix: String,
    /// 尚未写出的行内文字。
    inline: String,
    spans: Vec<(Span, usize)>,
    in_code: bool,
    heading: Option<usize>,
    /// 预排版文字的内容和语言。
    pre: Option<(String, String)>,
    table: Option<Table>,
    collect_tables: bool,
    tables: Vec<Vec<Vec<String>>>,
    /// 位于内容不输出的元素中的层数。
    skip: usize,
}

#[derive(Default)]
struct Table {
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    /// 行内缓冲是否属于当前单元格。
    in_cell: bool,
    /// 嵌套表格的层数：嵌套的表格只保留文字。
    nested: usize,
}

impl Writer {
    fn open(&mut self, name: &str, attrs: &str, resolve: &mut impl FnMut(&str) -> Option<String>) {
        // 只按同类的开始、结束标签计层数，其中的其他标签不计入。
        if is_skipped(name) {
            self.skip += 1;
            return;
        }
        if self.skip > 0 {
            return;
        }
        if let Some((text, lang)) = self.pre.as_mut() {
            match name {
                "br" => text.push('\n'),
                "code" if lang.is_empty() => *lang = code_lang(attrs),
                _ => {}
            }
            return;
        }
        if let Some(table) = self.table.as_mut() {
            match name {
                "table" => {
                    table.nested += 1;
                    return;
                }
                "tr" | "thead" | "tbody" | "tfoot" if table.nested == 0 => {
                    self.finish_row();
                    return;
                }
                "td" | "th" if table.nested == 0 => {
                    self.finish_cell();
                    if let Some(table) = &mut self.table {
                        table.in_cell = true;
                    }
                    return;
                }
                "br" => {
                    self.inline.push_str("<br>");
                    return;
                }
                // 单元格中的块元素只作为分隔，内容合并为一行。
                _ if is_block(name) => {
                    self.inline.push(' ');
                    return;
                }
                _ => {}
            }
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.heading = Some(usize::from(name.as_bytes()[1] - b'0'));
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "figure"
            | "figcaption" | "dt" | "dd" | "address" | "center" | "nav" | "aside" => self.flush(),
            "blockquote" => {
                self.flush();
                self.stack.push(Frame::Quote);
            }
            "ul" | "ol" => {
                self.flush();
                // 有序列表的序号最多 9 位。
                let next = attr(attrs, "start")
                    .and_then(|s| s.trim().parse().ok())
                    .filter(|&n| n <= crate::list_syntax::MAX_ORDERED_MARKER)
                    .unwrap_or(1);
                let ordered = name == "ol";
                self.stack.push(Frame::List { ordered, next });
            }
            "li" => {
                self.flush();
                self.end_item();
                let list = self.stack.iter_mut().rev().find_map(|f| match f {
                    Frame::List { ordered, next } => Some((ordered, next)),
                    _ => None,
                });
                let marker = match list {
                    Some((true, next)) => {
                        let number = *next;
                        *next = crate::list_syntax::next_marker(number);
                        format!("{number}. ")
                    }
                    _ => "- ".to_owned(),
                };
                self.stack.push(Frame::Item {
                    indent: marker.len(),
                });
                self.marker = Some(marker);
            }
            "pre" => {
                self.flush();
                self.pre = Some((String::new(), code_lang(attrs)));
            }
            "table" => {
                self.flush();
                self.table = Some(Table::default());
            }
            "hr" => {
                self.flush();
                self.emit("---");
                self.rich = true;
            }
            "br" => self.inline.push_str("\\\n"),
            "img" => {
                let alt = attr(attrs, "alt").unwrap_or_default();
                match attr(attrs, "src")
                    .and_then(|s| resolve(&s))
                    .filter(|s| usable_url(s))
                {
                    Some(src) => self.image(&alt, &src),
                    None => self.inline.push_str(&escape(&alt)),
                }
            }
            "input" if attrs.to_ascii_lowercase().contains("checkbox") => {
                let checked = attrs.to_ascii_lowercase().contains("checked");
                self.inline.push_str(if checked { "[x] " } else { "[ ] " });
            }
            "a" => {
                let href = attr(attrs, "href").unwrap_or_default();
                self.open_span(Span::Link(href));
            }
            "code" | "kbd" | "samp" | "tt" => self.open_span(Span::Code(name.to_owned())),
            "strong" | "b" | "em" | "i" | "del" | "s" | "strike" | "span" => {
                let style = attr(attrs, "style")
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let style = style.replace(' ', "");
                let normal =
                    style.contains("font-weight:normal") || style.contains("font-weight:400");
                let bold = ["font-weight:bold", "font-weight:600", "font-weight:700"];
                let mark = match name {
                    "strong" | "b" if normal => None,
                    "strong" | "b" => Some("**"),
                    "em" | "i" => Some("*"),
                    "del" | "s" | "strike" => Some("~~"),
                    _ if bold.iter().any(|b| style.contains(b)) => Some("**"),
                    _ if style.contains("font-style:italic") => Some("*"),
                    _ => None,
                };
                let span = match mark {
                    Some(mark) => Span::Mark(name.to_owned(), mark),
                    None => Span::Plain(name.to_owned()),
                };
                self.open_span(span);
            }
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        if self.skip > 0 {
            if is_skipped(name) {
                self.skip -= 1;
            }
            return;
        }
        if name == "pre"
            && let Some((text, lang)) = self.pre.take()
        {
            let text = text.trim_matches('\n');
            let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
            self.emit(&format!("{fence}{lang}\n{text}\n{fence}"));
            self.rich = true;
            return;
        }
        if self.pre.is_some() {
            return;
        }
        if let Some(table) = self.table.as_mut() {
            match name {
                "table" if table.nested > 0 => table.nested -= 1,
                "td" | "th" if table.nested == 0 => {
                    self.finish_cell();
                    return;
                }
                "tr" | "thead" | "tbody" | "tfoot" if table.nested == 0 => {
                    self.finish_row();
                    return;
                }
                "table" => {
                    self.finish_table();
                    return;
                }
                _ if is_block(name) => return,
                _ => {}
            }
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "section" | "article"
            | "header" | "footer" | "main" | "figure" | "figcaption" | "dt" | "dd" | "address"
            | "center" | "nav" | "aside" => self.flush(),
            "blockquote" => {
                self.flush();
                self.end_item();
                if let Some(i) = self.stack.iter().rposition(|f| *f == Frame::Quote) {
                    self.stack.truncate(i);
                }
                self.rich = true;
                self.after_item = false;
            }
            "ul" | "ol" => {
                self.flush();
                self.end_item();
                if let Some(i) = (self.stack.iter()).rposition(|f| matches!(f, Frame::List { .. }))
                {
                    self.stack.truncate(i);
                }
                self.rich = true;
                self.after_item = self.stack.iter().any(|f| matches!(f, Frame::Item { .. }));
            }
            "li" => {
                self.flush();
                self.end_item();
            }
            _ => {
                if let Some(i) = self
                    .spans
                    .iter()
                    .rposition(|(span, _)| span_name(span) == name)
                {
                    self.close_spans(i);
                }
            }
        }
    }

    fn image(&mut self, alt: &str, src: &str) {
        let alt = escape(alt.trim());
        self.inline
            .push_str(&format!("![{alt}]({})", destination(src)));
        self.rich = true;
    }

    fn text(&mut self, text: &str) {
        if self.skip > 0 {
            return;
        }
        if let Some((pre, _)) = self.pre.as_mut() {
            pre.push_str(text);
            return;
        }
        let mut collapsed = String::with_capacity(text.len());
        let mut space = self.inline.is_empty() || self.inline.ends_with([' ', '\n']);
        for c in text.chars() {
            if c.is_whitespace() {
                if !space {
                    collapsed.push(' ');
                    space = true;
                }
            } else {
                collapsed.push(c);
                space = false;
            }
        }
        if self.in_code {
            self.inline.push_str(&collapsed);
        } else {
            self.inline.push_str(&escape(&collapsed));
        }
    }

    fn open_span(&mut self, span: Span) {
        let at = self.inline.len();
        // 代码内的标签只参与配对，不能生成格式标记或提前关闭代码外的同名标签。
        if self.in_code {
            self.spans
                .push((Span::Plain(span_name(&span).to_owned()), at));
            return;
        }
        self.in_code = matches!(span, Span::Code(_));
        if let Span::Mark(_, mark) = &span {
            self.inline.push_str(mark);
        }
        self.spans.push((span, at));
    }

    /// 关闭第 `from` 层及更内层的行内样式。
    fn close_spans(&mut self, from: usize) {
        while self.spans.len() > from {
            let Some((span, at)) = self.spans.pop() else {
                break;
            };
            let at = at.min(self.inline.len());
            let inner = self.inline.split_off(at);
            match span {
                Span::Plain(_) => self.inline.push_str(&inner),
                Span::Mark(_, mark) => {
                    let inner = inner.strip_prefix(mark).unwrap_or(&inner);
                    self.wrap(inner, mark, mark);
                }
                Span::Code(_) => {
                    self.in_code = false;
                    let body = inner.trim();
                    if body.is_empty() {
                        continue;
                    }
                    let ticks = "`".repeat(longest_run(body, '`') + 1);
                    let pad = if body.starts_with('`') || body.ends_with('`') {
                        " "
                    } else {
                        ""
                    };
                    self.inline
                        .push_str(&format!("{ticks}{pad}{body}{pad}{ticks}"));
                    self.rich = true;
                }
                Span::Link(href) => {
                    let usable = usable_url(&href);
                    if usable && !inner.trim().is_empty() {
                        let close = format!("]({})", destination(&href));
                        self.wrap(&inner, "[", &close);
                    } else {
                        self.inline.push_str(&inner);
                    }
                }
            }
        }
    }

    /// 用 `open`、`close` 包住 `inner`，两端空白移到标记外；只有空白时不加标记。
    fn wrap(&mut self, inner: &str, open: &str, close: &str) {
        let body = inner.trim();
        if body.is_empty() {
            self.inline.push_str(inner);
            return;
        }
        let lead = &inner[..inner.len() - inner.trim_start().len()];
        let trail = &inner[inner.trim_end().len()..];
        self.inline
            .push_str(&format!("{lead}{open}{body}{close}{trail}"));
        self.rich = true;
    }

    /// 写出行内缓冲中的文字。
    fn flush(&mut self) {
        self.close_spans(0);
        let text = std::mem::take(&mut self.inline);
        let text = trim_breaks(&text);
        let heading = self.heading.take();
        if text.is_empty() {
            return;
        }
        match heading {
            Some(level) => {
                let text = text.replace("\\\n", " ");
                self.emit(&format!("{} {text}", "#".repeat(level)));
                self.rich = true;
            }
            None => {
                let text = text.to_owned();
                self.emit(&escape_start(&text));
            }
        }
    }

    /// 结束当前列表项；没有内容的项只写出记号。
    fn end_item(&mut self) {
        if let Some(i) = self
            .stack
            .iter()
            .rposition(|f| matches!(f, Frame::Item { .. }))
            && !self.stack[i + 1..]
                .iter()
                .any(|f| matches!(f, Frame::List { .. }))
        {
            if self.marker.is_some() {
                self.emit("");
            }
            self.stack.truncate(i);
        }
    }

    /// 写出一块 `text`，每行加上所在引用、列表项的前缀。
    fn emit(&mut self, text: &str) {
        let marker = self.marker.take();
        let (mut first, mut rest) = (String::new(), String::new());
        let innermost = self
            .stack
            .iter()
            .rposition(|f| matches!(f, Frame::Item { .. }));
        for (i, frame) in self.stack.iter().enumerate() {
            match frame {
                Frame::Quote => {
                    first.push_str("> ");
                    rest.push_str("> ");
                }
                Frame::Item { indent } => {
                    let pad = " ".repeat(*indent);
                    match (&marker, Some(i) == innermost) {
                        (Some(marker), true) => first.push_str(marker),
                        _ => first.push_str(&pad),
                    }
                    rest.push_str(&pad);
                }
                Frame::List { .. } => {}
            }
        }
        if !self.out.is_empty() {
            self.out.push('\n');
            if !(marker.is_some() && self.after_item) {
                let shared = (self.last_prefix.chars().zip(rest.chars()))
                    .take_while(|(a, b)| a == b)
                    .count();
                let blank: String = rest.chars().take(shared).collect();
                self.out.push_str(blank.trim_end());
                self.out.push('\n');
            }
        }
        for (k, line) in text.split('\n').enumerate() {
            if k > 0 {
                self.out.push('\n');
            }
            let prefix = if k == 0 { &first } else { &rest };
            self.out.push_str(format!("{prefix}{line}").trim_end());
        }
        if marker.is_some() {
            self.rich = true;
        }
        self.after_item = innermost.is_some();
        self.last_prefix = rest;
    }

    // HTML 允许省略单元格和行的结束标签。遇到下一格、下一行或表尾时逐层收尾。
    fn finish_cell(&mut self) {
        self.close_spans(0);
        if let Some(table) = &mut self.table
            && table.in_cell
        {
            let cell = self
                .inline
                .trim()
                .replace('|', "\\|")
                .replace("\\\n", "<br>");
            table.row.push(cell);
            table.in_cell = false;
        }
        self.inline.clear();
    }

    fn finish_row(&mut self) {
        self.finish_cell();
        if let Some(table) = &mut self.table
            && !table.row.is_empty()
        {
            table.rows.push(std::mem::take(&mut table.row));
        }
    }

    fn finish_table(&mut self) {
        self.finish_row();
        if let Some(table) = self.table.take() {
            self.write_table(table.rows);
        }
    }

    fn write_table(&mut self, rows: Vec<Vec<String>>) {
        let rows: Vec<Vec<String>> = rows.into_iter().filter(|r| !r.is_empty()).collect();
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        if rows.is_empty() || columns == 0 {
            return;
        }
        if self.collect_tables {
            self.tables.push(rows.clone());
        }
        // 只有一格的表格作为一段文字。
        if rows.len() == 1 && columns == 1 {
            self.emit(&rows[0][0]);
            return;
        }
        let line = |row: &[String]| {
            let cells: Vec<&str> = (0..columns)
                .map(|c| row.get(c).map_or("", String::as_str))
                .collect();
            format!("| {} |", cells.join(" | "))
        };
        let mut text = line(&rows[0]);
        text.push('\n');
        text.push_str(&line(&vec!["---".to_owned(); columns]));
        for row in &rows[1..] {
            text.push('\n');
            text.push_str(&line(row));
        }
        self.emit(&text);
        self.rich = true;
    }

    fn finish(mut self) -> Converted {
        if self.pre.is_some() {
            self.close("pre");
        }
        self.flush();
        let mut text = self.out;
        text.push('\n');
        Converted {
            text,
            rich: self.rich,
        }
    }
}

/// 是否为块元素（段落、标题、列表、引用等）。
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "h1" | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "p"
            | "div"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "figure"
            | "figcaption"
            | "dt"
            | "dd"
            | "address"
            | "center"
            | "nav"
            | "aside"
            | "blockquote"
            | "ul"
            | "ol"
            | "li"
            | "pre"
            | "hr"
    )
}

/// 是否为内容不输出的元素。
fn is_skipped(name: &str) -> bool {
    matches!(name, "script" | "style" | "head" | "title" | "template")
}

/// 地址 `url` 是否安全且可用于链接/图片（允许安全绝对协议与文档内相对路径，拒绝脚本/`data:`/页内锚点及根路径）。
fn usable_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.chars().any(char::is_control) {
        return false;
    }
    let before_sep = trimmed.split(['/', '?', '#']).next().unwrap_or_default();
    if let Some((scheme, _)) = before_sep.split_once(':') {
        let scheme = scheme.trim();
        return ["http", "https", "ftp", "file", "mailto"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed));
    }
    !trimmed.starts_with('/')
}

fn span_name(span: &Span) -> &str {
    match span {
        Span::Mark(name, _) | Span::Plain(name) | Span::Code(name) => name,
        Span::Link(_) => "a",
    }
}

/// 返回 `class` 中 `language-`、`lang-` 之后的语言名。
fn code_lang(attrs: &str) -> String {
    let class = attr(attrs, "class").unwrap_or_default();
    (class.split_whitespace())
        .find_map(|c| {
            c.strip_prefix("language-")
                .or_else(|| c.strip_prefix("lang-"))
        })
        .unwrap_or_default()
        .to_owned()
}

fn longest_run(text: &str, c: char) -> usize {
    let (mut best, mut run) = (0, 0);
    for ch in text.chars() {
        run = if ch == c { run + 1 } else { 0 };
        best = best.max(run);
    }
    best
}

/// 转义会被解析为标记的字符：反斜杠、`*`、反引号、方括号、`<`、`~`、`$`，以及不在词中的 `_`。
fn escape(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        let inside_word = |k: Option<&char>| k.is_some_and(|c| c.is_alphanumeric());
        let underscore = c == '_'
            && !(inside_word(i.checked_sub(1).and_then(|k| chars.get(k)))
                && inside_word(chars.get(i + 1)));
        if matches!(c, '\\' | '*' | '`' | '[' | ']' | '<' | '~' | '$') || underscore {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// 去掉 `text` 两端的空白和换行（`\` 加换行）。
fn trim_breaks(text: &str) -> &str {
    let mut text = text.trim();
    loop {
        let trimmed = (text.strip_prefix("\\\n").map(str::trim_start)).or_else(|| {
            text.strip_suffix('\\')
                .filter(|t| !escaped(t))
                .map(str::trim_end)
        });
        match trimmed {
            Some(t) => text = t,
            None => return text,
        }
    }
}

/// `text` 末尾是否有奇数个反斜杠，即紧随其后的字符被转义。
fn escaped(text: &str) -> bool {
    text.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1
}

/// 段首像标题、引用或列表记号时在前面加反斜杠。
fn escape_start(text: &str) -> String {
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    let listy = (digits > 0 && text[digits..].starts_with(". "))
        || ["- ", "+ ", "> ", "#"].iter().any(|p| text.starts_with(p));
    match listy {
        true => format!("\\{text}"),
        false => text.to_owned(),
    }
}

#[cfg(test)]
mod tests;
