//! 流程图（`graph`、`flowchart`、`flowchart-elk`）的解析：节点形状、连线样式与文字、
//! `subgraph` 嵌套与局部方向，以及 `classDef` / `class` / `style` / `:::类名` 的安全颜色子集。

use std::collections::HashMap;

use super::{
    Dir, Edge, EdgeStyle, Flow, Group, Head, Line, MAX_EDGES, MAX_NODES, Node, NodeStyle,
    ParseError, Shape, direction, label,
};

/// 解析流程图的正文；节点超过 `MAX_NODES` 或连线超过 `MAX_EDGES` 条时返回超限错误。
pub(super) fn parse(dir: Dir, inline: &str, lines: &[&str]) -> Result<Flow, ParseError> {
    let mut b = FlowBuilder::new(dir);
    let mut lines = std::iter::once(inline).chain(lines.iter().copied());
    let mut joined = String::new();
    let mut pending = None;
    while let Some(mut line) = lines.next() {
        joined.clear();
        loop {
            let count = markdown_continuation(line, lines.clone());
            if count == 0 {
                break;
            }
            for part in lines.by_ref().take(count) {
                joined.push_str(line);
                joined.push('\n');
                line = part;
            }
        }
        let line = if joined.is_empty() {
            line
        } else {
            joined.push_str(line);
            &joined
        };
        for (i, statement) in flow_statements(line).enumerate() {
            // A semicolon ends a chain even if one side of it is empty.
            if i > 0 {
                pending = None;
            }
            b.statement(statement.trim(), &mut pending);
        }
    }
    b.finish()
}

/// Only join a Markdown string if the next quote closes it. Look ahead without
/// consuming lines so an unfinished node cannot hide later statements.
fn markdown_continuation<'a>(line: &str, lines: impl Iterator<Item = &'a str>) -> usize {
    let Some((before, tail)) = line.rsplit_once('"') else {
        return 0;
    };
    if !tail.starts_with('`') || !before.trim_end().ends_with(['[', '(', '{', '>']) {
        return 0;
    }
    for (index, next) in lines.enumerate() {
        if let Some((text, rest)) = next.split_once('"') {
            return if text.ends_with('`') && rest.trim_start().starts_with([']', ')', '}']) {
                index + 1
            } else {
                0
            };
        }
    }
    0
}

#[derive(Default)]
struct Attributes<'a> {
    shape: Option<Shape>,
    text: Option<&'a str>,
    edge_style: bool,
}

/// Read flat flowchart attributes, leaving quoted punctuation in the label.
fn attributes(s: &str) -> Option<(Attributes<'_>, &str)> {
    let body = s.strip_prefix("@{")?;
    let mut attrs = Attributes::default();
    let mut start = 0;
    let mut quote = None;
    for (i, c) in body.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        if c == '"' || (c == '\'' && body[start..i].trim_end().ends_with(':')) {
            quote = Some(c);
            continue;
        }
        if !matches!(c, ',' | '}') {
            continue;
        }
        if let Some((key, value)) = body[start..i].split_once(':') {
            let value = value.trim();
            match key.trim() {
                "shape" => attrs.shape = Some(named_shape(super::unquote(value))),
                "label" => attrs.text = Some(value),
                "animate" | "animation" | "curve" => attrs.edge_style = true,
                _ => {}
            }
        }
        if c == '}' {
            return Some((attrs, &body[i + 1..]));
        }
        start = i + 1;
    }
    None
}

fn named_shape(name: &str) -> Shape {
    match name {
        "cyl" | "cylinder" | "database" | "db" => Shape::Cylinder,
        "diam" | "diamond" | "decision" | "question" => Shape::Diamond,
        "rounded" | "event" => Shape::Round,
        "stadium" | "terminal" | "pill" => Shape::Stadium,
        "subproc" | "subroutine" | "subprocess" => Shape::Subroutine,
        "circle" | "circ" => Shape::Circle,
        "dbl-circ" | "double-circle" => Shape::DoubleCircle,
        "hex" | "hexagon" | "prepare" => Shape::Hexagon,
        "lean-r" | "lean-right" => Shape::Lean,
        "lean-l" | "lean-left" => Shape::LeanLeft,
        "trap-t" | "trapezoid-top" => Shape::TrapezoidDown,
        "trap-b" | "trapezoid-bottom" => Shape::Trapezoid,
        _ => Shape::Rect,
    }
}

/// A semicolon only terminates a statement outside node shapes and quoted or piped labels.
/// Restart on each line so a half-typed label cannot swallow the rest of the chart.
pub(super) fn flow_statements(line: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    let mut piped = false;
    let mut depth = 0usize;
    line.split(move |c| {
        match c {
            '"' => quoted = !quoted,
            _ if quoted => {}
            '|' if depth == 0 => piped = !piped,
            _ if piped => {}
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => return true,
            _ => {}
        }
        false
    })
}

// Only carry parsed nodes and a plain arrow across a newline. Never concatenate
// arbitrary source lines: an open label must not consume the next statement.
struct Continuation {
    nodes: Vec<usize>,
    arrow: Option<Edge>,
}

pub(super) struct FlowBuilder {
    pub(super) flow: Flow,
    /// 尚未遇到 `end` 的 `subgraph`，内容为 [`Flow::groups`] 的序号，用于确定嵌套层级。
    pub(super) open: Vec<usize>,
    /// 节点名到 [`Flow::nodes`] 中序号的对应关系。
    pub(super) ids: HashMap<String, usize>,
    /// `classDef` 定义的命名样式。
    class_defs: HashMap<String, NodeStyle>,
    /// 每个节点 ID 绑定的类名（来自 `class` 与 `:::类名`，按出现顺序应用）。
    id_classes: HashMap<String, Vec<String>>,
    /// `style <id> ...` 指定的节点内联样式（优先级高于类样式）。
    inline_styles: HashMap<String, NodeStyle>,
    default_link: EdgeStyle,
    link_styles: HashMap<usize, EdgeStyle>,
    /// 是否已在构图期间触及规模上限（避免提前返回后被误判为空图）。
    limit_exceeded: bool,
}

impl FlowBuilder {
    /// 创建一个指定默认方向的构图器。
    pub(super) fn new(dir: Dir) -> Self {
        Self {
            flow: Flow {
                title: None,
                dir,
                nodes: Vec::new(),
                edges: Vec::new(),
                groups: Vec::new(),
            },
            open: Vec::new(),
            ids: HashMap::new(),
            class_defs: HashMap::new(),
            id_classes: HashMap::new(),
            inline_styles: HashMap::new(),
            default_link: EdgeStyle::default(),
            link_styles: HashMap::new(),
            limit_exceeded: false,
        }
    }

    /// 整理子图成员并合并节点样式（`default` < `class`/`:::` < `style`）。
    pub(super) fn finish(mut self) -> Result<Flow, ParseError> {
        if self.limit_exceeded
            || self.flow.edges.len() > MAX_EDGES
            || self.flow.nodes.len() > MAX_NODES
            || self.flow.groups.len() > MAX_NODES
        {
            return Err(ParseError::LimitExceeded);
        }
        if self.flow.nodes.is_empty() {
            return Err(ParseError::InvalidSyntax);
        }
        // 按连线声明顺序编号。指定序号的属性始终优先于 default，允许样式先于连线出现。
        for (index, edge) in self.flow.edges.iter_mut().enumerate() {
            edge.style = self.default_link;
            if let Some(&style) = self.link_styles.get(&index) {
                edge.style.merge(style);
            }
        }
        let default_style = self.class_defs.get("default").copied();
        for node in &mut self.flow.nodes {
            if let Some(def) = default_style {
                node.style.merge(def);
            }
            if let Some(classes) = self.id_classes.get(&node.id) {
                for cls in classes {
                    if let Some(&def) = self.class_defs.get(cls) {
                        node.style.merge(def);
                    }
                }
            }
            if let Some(&inline) = self.inline_styles.get(&node.id) {
                node.style.merge(inline);
            }
        }
        // 子图的成员也算进外面的子图。
        let groups = &mut self.flow.groups;
        for g in groups.iter_mut() {
            // 对子图自身的引用属于外框，不能在框内再次创建同名节点。
            if let Some(anchor) = g.id.as_ref().and_then(|id| self.ids.get(id)) {
                g.members.retain(|i| i != anchor);
            }
            g.members.sort_unstable();
            g.members.dedup();
        }
        self.flow.groups.retain(|g| !g.members.is_empty());
        Ok(self.flow)
    }

    /// 解析 `classDef <name1,name2,...> <props>`。
    pub(super) fn apply_class_def(&mut self, rest: &str) {
        let rest = rest.trim().trim_end_matches(';').trim();
        let Some((names, props)) = rest.split_once(char::is_whitespace) else {
            return;
        };
        let parsed = parse_style_props(props);
        if parsed.is_empty() {
            return;
        }
        for name in names.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if self.class_defs.len() >= MAX_NODES && !self.class_defs.contains_key(name) {
                return;
            }
            self.class_defs
                .entry(name.to_owned())
                .or_default()
                .merge(parsed);
        }
    }

    /// 为节点 ID 记录一个样式类名（每节点至多 32 个，总节点键不超过 `MAX_NODES`）。
    pub(super) fn push_class(&mut self, id: &str, cls: &str) {
        let cls = cls.trim();
        if id.is_empty() || cls.is_empty() {
            return;
        }
        if self.id_classes.len() >= MAX_NODES && !self.id_classes.contains_key(id) {
            return;
        }
        let list = self.id_classes.entry(id.to_owned()).or_default();
        if list.len() < 32 {
            list.push(cls.to_owned());
        }
    }

    /// 解析 `class <id1,id2,...> <class1,class2,...>`。
    pub(super) fn apply_class(&mut self, rest: &str) {
        let rest = rest.trim().trim_end_matches(';').trim();
        let Some((ids, class_names)) = rest.rsplit_once(char::is_whitespace) else {
            return;
        };
        for id in ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            for cls in class_names
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                self.push_class(id, cls);
            }
        }
    }

    /// 解析 `style <id> <props>`。
    pub(super) fn apply_style(&mut self, rest: &str) {
        let rest = rest.trim().trim_end_matches(';').trim();
        let Some((id, props)) = rest.split_once(char::is_whitespace) else {
            return;
        };
        let id = id.trim();
        if id.is_empty()
            || (self.inline_styles.len() >= MAX_NODES && !self.inline_styles.contains_key(id))
        {
            return;
        }
        let parsed = parse_style_props(props);
        if !parsed.is_empty() {
            self.inline_styles
                .entry(id.to_owned())
                .or_default()
                .merge(parsed);
        }
    }

    /// 名字是 `id` 的节点，没有时新建一个（形状、文字先按名字）。
    pub(super) fn node(&mut self, id: &str) -> usize {
        let i = match self.ids.get(id) {
            Some(&i) => i,
            None => {
                self.flow.nodes.push(Node {
                    id: id.to_owned(),
                    label: id.to_owned(),
                    shape: Shape::Rect,
                    style: NodeStyle::default(),
                });
                let i = self.flow.nodes.len() - 1;
                self.ids.insert(id.to_owned(), i);
                i
            }
        };
        for &g in &self.open {
            self.flow.groups[g].members.push(i);
        }
        i
    }

    fn apply_link_style(&mut self, rest: &str) {
        let Some((target, props)) = rest.split_once(char::is_whitespace) else {
            return;
        };
        let props = props.trim_start();
        let props = props
            .strip_prefix("interpolate")
            .filter(|s| s.starts_with(char::is_whitespace))
            .and_then(|s| s.trim_start().split_once(char::is_whitespace))
            .map_or(props, |(_, props)| props);
        let parsed = parse_style_props(props);
        let style = EdgeStyle {
            stroke: parsed.stroke,
            stroke_width: parsed.stroke_width,
        };
        if target.eq_ignore_ascii_case("default") {
            self.default_link.merge(style);
        } else {
            for index in target.split(',').filter_map(|i| i.parse::<usize>().ok()) {
                if index < MAX_EDGES {
                    self.link_styles.entry(index).or_default().merge(style);
                }
            }
        }
    }

    fn statement(&mut self, s: &str, pending: &mut Option<Continuation>) {
        let previous = pending.take();
        if s.is_empty()
            || self.limit_exceeded
            || self.flow.edges.len() > MAX_EDGES
            || self.flow.nodes.len() > MAX_NODES
        {
            return;
        }
        let word = s.split_whitespace().next().unwrap_or("");
        match word {
            "subgraph" => {
                if self.flow.groups.len() >= MAX_NODES {
                    self.limit_exceeded = true;
                    return;
                }
                let rest = s["subgraph".len()..].trim();
                // `subgraph id [标题]`、`subgraph id["标题"]`、`subgraph 标题`。
                let title = match rest.find('[') {
                    Some(i) if rest.ends_with(']') => label(&rest[i + 1..rest.len() - 1]),
                    _ => label(rest),
                };
                let id = rest.split('[').next().unwrap_or_default().trim();
                self.flow.groups.push(Group {
                    id: (!id.is_empty()).then(|| id.to_owned()),
                    dir: self.open.last().and_then(|&i| self.flow.groups[i].dir),
                    title,
                    members: Vec::new(),
                });
                self.open.push(self.flow.groups.len() - 1);
                return;
            }
            "end" => {
                self.open.pop();
                return;
            }
            "direction" => {
                if let Some(&i) = self.open.last() {
                    self.flow.groups[i].dir = Some(direction(s[word.len()..].trim()));
                }
                return;
            }
            "classDef" => {
                self.apply_class_def(s[word.len()..].trim());
                return;
            }
            "class" => {
                self.apply_class(s[word.len()..].trim());
                return;
            }
            "style" => {
                self.apply_style(s[word.len()..].trim());
                return;
            }
            "linkStyle" => {
                self.apply_link_style(s[word.len()..].trim_start());
                return;
            }
            "click" | "accTitle" | "accDescr" => {
                return;
            }
            _ => {}
        }
        // 一串：节点组 (连线 节点组)*。
        let (mut prev, mut rest, mut arrow) = match previous {
            Some(chain) if chain.arrow.is_some() || s.starts_with("-->") => {
                (chain.nodes, s, chain.arrow)
            }
            _ => {
                let Some((nodes, rest)) = self.nodes(s) else {
                    return;
                };
                (nodes, rest, None)
            }
        };
        while let Some((spec, after)) = arrow.take().map(|e| (e, rest)).or_else(|| edge(rest)) {
            if after.is_empty() && rest.trim() == "-->" {
                *pending = Some(Continuation {
                    nodes: prev,
                    arrow: Some(spec),
                });
                return;
            }
            let Some((next, after)) = self.nodes(after) else {
                return;
            };
            for &from in &prev {
                for &to in &next {
                    // 已经超过上限，整张图不画（见 [`FlowBuilder::finish`]），不必再生成。
                    if self.flow.edges.len() >= MAX_EDGES || self.flow.nodes.len() > MAX_NODES {
                        self.limit_exceeded = true;
                        return;
                    }
                    self.flow.edges.push(Edge {
                        from,
                        to,
                        ..spec.clone()
                    });
                }
            }
            prev = next;
            rest = after;
        }
        if rest.trim().is_empty() {
            *pending = Some(Continuation {
                nodes: prev,
                arrow: None,
            });
        }
    }

    /// `A & B[文字] & C` 这样的一组节点，返回序号和后面剩下的。
    fn nodes<'s>(&mut self, s: &'s str) -> Option<(Vec<usize>, &'s str)> {
        let mut out = Vec::new();
        let mut rest = s.trim_start();
        loop {
            if self.flow.nodes.len() > MAX_NODES {
                self.limit_exceeded = true;
                return None;
            }
            let (i, after) = self.one_node(rest)?;
            out.push(i);
            rest = after.trim_start();
            match rest.strip_prefix('&') {
                Some(after) => rest = after.trim_start(),
                None => return Some((out, rest)),
            }
        }
    }

    /// 一个节点：名字，后面可以跟形状括号和文字、`:::类名`。
    fn one_node<'s>(&mut self, s: &'s str) -> Option<(usize, &'s str)> {
        let end = id_end(s);
        if end == 0 {
            return None;
        }
        let id = &s[..end];
        let mut rest = &s[end..];
        let props = attributes(rest);
        if let Some((attrs, after)) = &props
            && attrs.edge_style
            && attrs.shape.is_none()
            && attrs.text.is_none()
            && after.trim().is_empty()
        {
            return None;
        }
        let i = self.node(id);
        if let Some((attrs, after)) = props {
            let node = &mut self.flow.nodes[i];
            if let Some(shape) = attrs.shape {
                node.shape = shape;
            }
            if let Some(text) = attrs.text {
                node.label = label(text);
            }
            rest = after;
        } else if let Some((shape, text, after)) = shape(rest) {
            let node = &mut self.flow.nodes[i];
            node.shape = shape;
            node.label = label(text);
            rest = after;
        }
        while let Some(after) = rest.strip_prefix(":::") {
            let cls_end = id_end(after);
            if cls_end == 0 {
                break;
            }
            let cls = &after[..cls_end];
            self.push_class(id, cls);
            rest = &after[cls_end..];
        }
        Some((i, rest))
    }
}

/// 只接受颜色和有界线宽，忽略其余 CSS。
fn parse_style_props(props: &str) -> NodeStyle {
    let mut style = NodeStyle::default();
    let mut cur = String::new();
    let mut paren = 0usize;
    let mut flush = |entry: &str| {
        let entry = entry.trim().trim_end_matches(';').trim();
        let Some((key, value)) = entry.split_once(':') else {
            return;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if key == "stroke-width" {
            let number = value
                .strip_suffix("px")
                .or_else(|| value.strip_suffix("PX"))
                .unwrap_or(value);
            if let Ok(width) = number.trim().parse::<f32>()
                && (0.0..=20.0).contains(&width)
            {
                style.stroke_width = Some(width);
            }
            return;
        }
        let Some(rgb) = parse_color(value) else {
            return;
        };
        match key.as_str() {
            "fill" => style.fill = Some(rgb),
            "stroke" => style.stroke = Some(rgb),
            "color" => style.color = Some(rgb),
            _ => {}
        }
    };
    for c in props.chars() {
        match c {
            '(' => {
                paren += 1;
                cur.push(c);
            }
            ')' => {
                paren = paren.saturating_sub(1);
                cur.push(c);
            }
            ',' if paren == 0 => {
                flush(&cur);
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    flush(&cur);
    style
}

/// 解析安全的 CSS 颜色写法：`#RGB`、`#RRGGBB`、`#RRGGBBAA`、`rgb(r, g, b)` 与常用色名。
fn parse_color(raw: &str) -> Option<[u8; 3]> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s == "none" || s == "transparent" {
        return None;
    }
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return match hex.len() {
            3 => {
                let mut rgb = [0u8; 3];
                for (dst, b) in rgb.iter_mut().zip(hex.bytes()) {
                    let v = hex_digit(b)?;
                    *dst = v * 17;
                }
                Some(rgb)
            }
            6 | 8 => {
                if hex.len() == 8 {
                    let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                    if a == 0 {
                        return None;
                    }
                }
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some([r, g, b])
            }
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|t| t.strip_suffix(')')) {
        let mut parts = inner.split(',').map(|p| p.trim().parse::<u8>().ok());
        let r = parts.next()??;
        let g = parts.next()??;
        let b = parts.next()??;
        if parts.next().is_some() {
            return None;
        }
        return Some([r, g, b]);
    }
    match s.as_str() {
        "red" => Some([0xff, 0x00, 0x00]),
        "green" => Some([0x00, 0x80, 0x00]),
        "blue" => Some([0x00, 0x00, 0xff]),
        "yellow" => Some([0xff, 0xff, 0x00]),
        "orange" => Some([0xff, 0xa5, 0x00]),
        "purple" => Some([0x80, 0x00, 0x80]),
        "pink" => Some([0xff, 0xc0, 0xcb]),
        "cyan" | "aqua" => Some([0x00, 0xff, 0xff]),
        "teal" => Some([0x00, 0x80, 0x80]),
        "gray" | "grey" => Some([0x80, 0x80, 0x80]),
        "lightgray" | "lightgrey" => Some([0xd3, 0xd3, 0xd3]),
        "darkgray" | "darkgrey" => Some([0xa9, 0xa9, 0xa9]),
        "black" => Some([0x00, 0x00, 0x00]),
        "white" => Some([0xff, 0xff, 0xff]),
        "navy" => Some([0x00, 0x00, 0x80]),
        "indigo" => Some([0x4b, 0x00, 0x82]),
        "violet" => Some([0xee, 0x82, 0xee]),
        "lime" => Some([0x00, 0xff, 0x00]),
        "gold" => Some([0xff, 0xd7, 0x00]),
        "coral" => Some([0xff, 0x7f, 0x50]),
        "salmon" => Some([0xfa, 0x80, 0x72]),
        "brown" => Some([0xa5, 0x2a, 0x2a]),
        "olive" => Some([0x80, 0x80, 0x00]),
        "maroon" => Some([0x80, 0x00, 0x00]),
        "silver" => Some([0xc0, 0xc0, 0xc0]),
        "crimson" => Some([0xdc, 0x14, 0x3c]),
        "skyblue" => Some([0x87, 0xce, 0xeb]),
        "lightgreen" => Some([0x90, 0xee, 0x90]),
        "lightblue" => Some([0xad, 0xd8, 0xe6]),
        "lightyellow" => Some([0xff, 0xff, 0xe0]),
        _ => None,
    }
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

/// 节点名字到哪里为止：字母、数字、`_`、非 ASCII 的字；`-` 后面接字母数字时也算（`my-node`），
/// 接 `-`、`.`、`>` 是连线。
pub(super) fn id_end(s: &str) -> usize {
    let mut end = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, n)| n);
        let ok = c.is_alphanumeric()
            || c == '_'
            || (c == '-' && i > 0 && next.is_some_and(|n| n.is_alphanumeric() || n == '_'))
            || (c == '.' && i > 0 && next.is_some_and(char::is_alphanumeric));
        if !ok {
            break;
        }
        end = i + c.len_utf8();
    }
    end
}

/// 节点名字后面的形状括号：形状、里面的文字、后面剩下的。
fn shape(s: &str) -> Option<(Shape, &str, &str)> {
    // 长的开头先认。
    const SHAPES: &[(&str, &str, Shape)] = &[
        ("(((", ")))", Shape::DoubleCircle),
        ("((", "))", Shape::Circle),
        ("([", "])", Shape::Stadium),
        ("[[", "]]", Shape::Subroutine),
        ("[(", ")]", Shape::Cylinder),
        ("{{", "}}", Shape::Hexagon),
        ("[/", "/]", Shape::Lean),
        ("[/", "\\]", Shape::Trapezoid),
        ("[\\", "\\]", Shape::LeanLeft),
        ("[\\", "/]", Shape::TrapezoidDown),
        ("{", "}", Shape::Diamond),
        ("(", ")", Shape::Round),
        ("[", "]", Shape::Rect),
        (">", "]", Shape::Asym),
    ];
    for &(open, close, shape) in SHAPES {
        let Some(after) = s.strip_prefix(open) else {
            continue;
        };
        let Some(i) = super::label_end(after, close) else {
            continue;
        };
        // `[/文字/]` 和 `[/文字\]` 开头一样：找到的收尾里面不能再有另一种收尾。
        if (open == "[/" || open == "[\\")
            && after[..i].contains(['/', '\\'])
            && !after.trim_start().starts_with('"')
        {
            let other = if close.starts_with('/') { "\\]" } else { "/]" };
            if after.find(other).is_some_and(|j| j < i) {
                continue;
            }
        }
        return Some((shape, &after[..i], &after[i + close.len()..]));
    }
    None
}

/// 一条连线（及上面的文字）：样子和后面剩下的。
fn edge(s: &str) -> Option<(Edge, &str)> {
    let s = s.trim_start();
    // An edge ID precedes the stroke. Keep the connection even when
    // its animation or curve is unsupported.
    let end = id_end(s);
    let mut rest = if end > 0 {
        s[end..].strip_prefix('@').unwrap_or(s)
    } else {
        s
    };
    let mut tail = Head::None;
    for (mark, head) in [('<', Head::Arrow), ('o', Head::Circle), ('x', Head::Cross)] {
        if let Some(after) = rest.strip_prefix(mark)
            && after.starts_with(['-', '=', '.'])
        {
            tail = head;
            rest = after;
            break;
        }
    }
    let body_len = super::edge_body_len(rest)?;
    let mut body = rest[..body_len].to_owned();
    rest = &rest[body_len..];
    let mut head = arrow_head(&mut rest);
    let mut text = String::new();
    // Line labels can touch the opener and closer. An unspaced closing marker must have an arrow.
    if head == Head::None
        && matches!(body.as_str(), "--" | "==" | "-.")
        && let Some((start, len)) = label_close(rest, &body)
    {
        text = label(&rest[..start]);
        body.push_str(&rest[start..start + len]);
        rest = &rest[start + len..];
        head = arrow_head(&mut rest);
    }
    // `-->|文字|`。
    let trimmed = rest.trim_start();
    if let Some(after) = trimmed.strip_prefix('|')
        && let Some(end) = super::label_end(after, "|")
    {
        text = label(&after[..end]);
        rest = &after[end + 1..];
    }
    let line = if body.contains('~') {
        Line::Hidden
    } else if body.contains('.') {
        Line::Dotted
    } else if body.contains('=') {
        Line::Thick
    } else {
        Line::Solid
    };
    let dashes = body.chars().filter(|&c| c == '-' || c == '=').count();
    Some((
        Edge {
            from: 0,
            to: 0,
            label: text,
            line,
            head,
            tail,
            style: EdgeStyle::default(),
            span: dashes.saturating_sub(2).clamp(1, 16),
        },
        rest,
    ))
}

/// 连线末尾的线头：`>`、`o`、`x`（后面是空白或节点时才算）。
fn arrow_head(rest: &mut &str) -> Head {
    if let Some(after) = rest.strip_prefix('>') {
        *rest = after;
        return Head::Arrow;
    }
    for (mark, head) in [('o', Head::Circle), ('x', Head::Cross)] {
        if let Some(after) = rest.strip_prefix(mark)
            && after.starts_with(char::is_whitespace)
        {
            *rest = after;
            return head;
        }
    }
    Head::None
}

/// Locate the closing line outside quoted label text.
fn label_close(text: &str, opener: &str) -> Option<(usize, usize)> {
    let spaced = text.starts_with(char::is_whitespace);
    let mut quoted = false;
    let mut escaped = false;
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = c == '\\' && !escaped;
        if start == 0 || quoted || !matches!(c, '-' | '=' | '.') {
            continue;
        }
        let right = &text[start..];
        let mut marks = 1;
        while chars
            .next_if(|&(_, c)| matches!(c, '-' | '=' | '.'))
            .is_some()
        {
            marks += 1;
        }
        let line = &right[..marks];
        let fits = match opener {
            "--" => marks >= 2 && line.bytes().all(|b| b == b'-'),
            "==" => marks >= 2 && line.bytes().all(|b| b == b'='),
            "-." => line.contains('.') && line.contains('-'),
            _ => false,
        };
        if fits && (spaced || right[marks..].starts_with('>')) && !text[..start].trim().is_empty() {
            return Some((start, marks));
        }
    }
    None
}
