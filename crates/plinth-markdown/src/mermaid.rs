//! `` ```mermaid `` 代码块的解析：源码转成图的结构，布局和绘制由 `plinth-typeset::diagram` 完成。
//!
//! 支持的图：流程图（`graph`、`flowchart`、`flowchart-elk`，含 `subgraph`）、状态图
//! （`stateDiagram`、`stateDiagram-v2`）、时序图（`sequenceDiagram`）、饼图（`pie`）、类图
//! （`classDiagram`）、实体关系图（`erDiagram`）、思维导图（`mindmap`）、Git 提交图
//! （`gitGraph`）、甘特图（`gantt`）、桑基图（`sankey` / `sankey-beta`）、XY 图表（`xychart` /
//! `xychart-beta`）、四象限图（`quadrantChart`）、时间轴（`timeline`）、看板（`kanban`）、雷达图
//! （`radar` / `radar-beta`）、数据包结构图（`packet` / `packet-beta`）、架构图
//! （`architecture-beta` / `architecture`）和 C4 上下文图
//! （`C4Context`）。流程图与状态图支持 `classDef` / `class` / `style` / `:::类名` 的安全颜色
//! 子集（`fill`、`stroke`、`color`）与 `stroke-width`。流程图的 `linkStyle` 可设置线色和线宽。
//! 其余样式与点击事件被忽略；其余种类的图返回
//! [`Diagram::Unsupported`]（或 [`parse_detailed`] 中的 [`ParseError::Unsupported`]）。

pub mod architecture;
mod c4;
mod class;
mod er;
mod flow;
mod gantt;
mod git;
mod kanban;
mod mindmap;
mod packet;
mod pie;
mod quadrant;
mod radar;
mod sankey;
mod sequence;
mod state;
mod timeline;
mod xychart;

pub use c4::{Context, Role};
pub use class::{Class, ClassBox, End, Relation};
pub use er::{Attribute, Card, Entity, Er, Link};
pub use gantt::{Gantt, Task, format_time, month_start};
pub use git::{Commit, CommitKind, Git};
pub use kanban::{Kanban, KanbanColumn};
pub use mindmap::{MindNode, MindShape, Mindmap};
pub use packet::{Packet, PacketField};
pub use quadrant::{Quadrant, QuadrantPoint};
pub use radar::{Radar, RadarAxis, RadarCurve};
pub use sankey::{Sankey, SankeyLink};
pub use timeline::{Timeline, TimelinePeriod, TimelineSection};
pub use xychart::{XyAxis, XyChart, XySeries, XySeriesKind};

/// 一个 mermaid 图的结构。
#[derive(Debug, Clone, PartialEq)]
pub enum Diagram {
    /// 架构图。
    Architecture(architecture::Architecture),
    /// 流程图、状态图。
    Flow(Flow),
    /// 时序图。
    Sequence(Sequence),
    /// 饼图。
    Pie(Pie),
    /// 类图。
    Class(Class),
    /// 实体关系图。
    Er(Er),
    /// 思维导图。
    Mindmap(Mindmap),
    /// Git 提交图。
    Git(Git),
    /// 甘特图。
    Gantt(Gantt),
    /// 桑基图。
    Sankey(Sankey),
    /// XY 柱状/折线图。
    XyChart(XyChart),
    /// 四象限图。
    Quadrant(Quadrant),
    /// 时间轴。
    Timeline(Timeline),
    /// 看板图。
    Kanban(Kanban),
    /// 雷达图。
    Radar(Radar),
    /// 数据包结构图。
    Packet(Packet),
    /// C4 系统上下文图。
    Context(Context),
    /// 识别出种类但尚未支持绘制的图，内容为种类名。
    Unsupported(String),
}

/// 流程图从起点向终点绘制时的方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    /// 从上往下（`TD`、`TB`）。
    Down,
    /// 从下往上。
    Up,
    /// 从左往右。
    Right,
    /// 从右往左。
    Left,
}

/// 节点的形状，由源码中文字两侧的括号决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// `[文字]`：矩形。
    Rect,
    /// `(文字)`：圆角矩形。
    Round,
    /// `([文字])`：两头是半圆。
    Stadium,
    /// `[[文字]]`：两边多一道竖线。
    Subroutine,
    /// `[(文字)]`：圆柱（数据库）。
    Cylinder,
    /// `((文字))`：圆形。
    Circle,
    /// `(((文字)))`：双层圆形。
    DoubleCircle,
    /// `>文字]`：左边是个缺口的旗子。
    Asym,
    /// `{文字}`：菱形（判断）。
    Diamond,
    /// `{{文字}}`：六边形。
    Hexagon,
    /// `[/文字/]`：平行四边形。
    Lean,
    /// `[\文字\]`。
    LeanLeft,
    /// `[/文字\]`：梯形。
    Trapezoid,
    /// `[\文字/]`：倒梯形。
    TrapezoidDown,
    /// 状态图的开始 `[*]`：实心圆点。
    Start,
    /// 状态图的结束 `[*]`：圆圈里一个实心点。
    End,
    /// 状态图的 `<<fork>>`、`<<join>>`：一道粗横条。
    Bar,
}

/// Mermaid 源码无法绘制时的原因分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// 源码为空或仅含注释与 front matter。
    Empty,
    /// 首行图种关键字未被识别，内容为首行首个词。
    UnknownKind(String),
    /// 已识别图种但尚未支持绘制，内容为图种名。
    Unsupported(String),
    /// 节点、连线、事件或维度数量超出安全上限。
    LimitExceeded,
    /// 语法不完整或缺少有效元素。
    InvalidSyntax,
}

/// 节点样式覆盖（来自 `classDef`、`class`、`style` 与 `:::类名` 的安全样式子集）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NodeStyle {
    /// 填充色 RGB（`fill`）。
    pub fill: Option<[u8; 3]>,
    /// 边框色 RGB（`stroke`）。
    pub stroke: Option<[u8; 3]>,
    /// 边框线宽，单位为逻辑像素。
    pub stroke_width: Option<f32>,
    /// 文字色 RGB（`color`）。
    pub color: Option<[u8; 3]>,
}

impl NodeStyle {
    /// 用 `other` 中已指定的字段覆盖当前样式。
    pub(super) fn merge(&mut self, other: NodeStyle) {
        if other.fill.is_some() {
            self.fill = other.fill;
        }
        if other.stroke.is_some() {
            self.stroke = other.stroke;
        }
        self.stroke_width = other.stroke_width.or(self.stroke_width);
        if other.color.is_some() {
            self.color = other.color;
        }
    }

    /// 是否没有任何自定义样式。
    pub fn is_empty(&self) -> bool {
        self.fill.is_none()
            && self.stroke.is_none()
            && self.stroke_width.is_none()
            && self.color.is_none()
    }
}

/// 流程图的一个节点。
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// 源码中写的节点名。
    pub id: String,
    /// 显示的文字，`\n` 表示换行。
    pub label: String,
    /// 形状。
    pub shape: Shape,
    /// 来自 `classDef` / `class` / `style` / `:::类名` 的颜色覆盖。
    pub style: NodeStyle,
}

/// 连线的线型样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// `---`。
    Solid,
    /// `-.-`。
    Dotted,
    /// `===`。
    Thick,
    /// `~~~`：不绘制，只影响布局。
    Hidden,
}

/// 连线端点的线头形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head {
    /// 没有线头。
    None,
    /// 实心三角箭头。
    Arrow,
    /// `o`：圆圈。
    Circle,
    /// `x`：叉。
    Cross,
}

/// `linkStyle` 可覆盖的线条样式。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EdgeStyle {
    /// 连线与箭头的 RGB 颜色。
    pub stroke: Option<[u8; 3]>,
    /// 连线宽度，单位为逻辑像素。
    pub stroke_width: Option<f32>,
}

impl EdgeStyle {
    fn merge(&mut self, other: Self) {
        self.stroke = other.stroke.or(self.stroke);
        self.stroke_width = other.stroke_width.or(self.stroke_width);
    }
}

/// 流程图的一条连线。
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// 合并默认和指定序号后的样式。
    pub style: EdgeStyle,
    /// 起点在 [`Flow::nodes`] 中的序号。
    pub from: usize,
    /// 终点在 [`Flow::nodes`] 中的序号。
    pub to: usize,
    /// 连线上的文字，可以为空。
    pub label: String,
    /// 线型样式。
    pub line: Line,
    /// 终点的线头。
    pub head: Head,
    /// 起点的线头。
    pub tail: Head,
    /// 连线至少跨越的层数：连字符每多一个增加一层（`--->` 为 2，`-->` 为 1）。
    pub span: usize,
}

/// `subgraph` 声明的一组节点及其外框。
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// 可作为连线端点的子图标识。命名空间等只有标题。
    pub id: Option<String>,
    /// 局部方向，未指定时继承外层方向。
    pub dir: Option<Dir>,
    /// 外框上的标题。
    pub title: String,
    /// 直接或间接属于该框的节点（[`Flow::nodes`] 的序号）。
    pub members: Vec<usize>,
}

/// 按节点与连线排布的流程图，状态图也排成这种结构。
#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    /// YAML frontmatter 指定的标题。
    pub title: Option<String>,
    /// 绘制方向。
    pub dir: Dir,
    /// 节点，按第一次出现的先后排列。
    pub nodes: Vec<Node>,
    /// 连线，按源码中出现的先后排列。
    pub edges: Vec<Edge>,
    /// `subgraph` 的外框。
    pub groups: Vec<Group>,
}

/// 时序图的参与者。
#[derive(Debug, Clone, PartialEq)]
pub struct Actor {
    /// 源码中写的参与者名。
    pub id: String,
    /// 显示的名字（`participant A as 张三`）。
    pub label: String,
    /// 由 `actor` 声明：绘制成人形图案，而不是方框。
    pub person: bool,
}

/// 时序图消息线端点的箭头样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    /// `->>`：实心箭头。
    Filled,
    /// `->`：没有箭头。
    Plain,
    /// `-x`：叉形。
    Cross,
    /// `-)`：开口箭头，用于异步消息。
    Open,
}

/// 注释相对参与者的位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `left of`。
    Left,
    /// `right of`。
    Right,
    /// `over`：覆盖在一个参与者或两个参与者之间。
    Over,
}

/// 时序图中按从上往下顺序排列的事件。
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// 消息：发送方与接收方（[`Sequence::actors`] 的序号）、文字、线型、箭头，以及 `+`、`-`
    /// 标记的激活状态变化。
    Message {
        /// 发送方在 [`Sequence::actors`] 中的序号。
        from: usize,
        /// 接收方在 [`Sequence::actors`] 中的序号。
        to: usize,
        /// 消息的文字。
        text: String,
        /// 是否为虚线（`-->>`，通常表示回复）。
        dotted: bool,
        /// 箭头样式。
        arrow: Arrow,
        /// 是否两端都有箭头（`<<->>`）。
        both: bool,
        /// 激活状态变化：`+` 为 `Some(true)`（激活接收方），`-` 为 `Some(false)`
        /// （取消激活发送方）。
        activate: Option<bool>,
    },
    /// 注释：位置、关联的参与者、文字。
    Note {
        /// 注释位于参与者的哪一侧。
        side: Side,
        /// 关联的两个参与者（[`Sequence::actors`] 的序号），`over` 只写一个时两项相同。
        actors: (usize, usize),
        /// 注释的文字。
        text: String,
    },
    /// 分组框的开始：关键字（`loop`、`alt` 等）和框上的说明。
    Begin(String, String),
    /// 分组框内相邻两段之间的分隔：关键字（`else`、`and`、`option`）和下一段的说明。
    Divide(String),
    /// 分组框的结束关键字 `end`。
    End,
    /// 单独激活或取消激活参与者：序号，`true` 为 `activate`。
    Activate(usize, bool),
}

/// 时序图。
#[derive(Debug, Clone, PartialEq)]
pub struct Sequence {
    /// 参与者，按从左到右的顺序排列。
    pub actors: Vec<Actor>,
    /// 事件，按从上到下的顺序排列。
    pub events: Vec<Event>,
    /// 是否为消息显示序号（`autonumber`）。
    pub numbered: bool,
    /// 图的标题，源码没有给出时为 `None`。
    pub title: Option<String>,
}

/// 饼图的结构。
#[derive(Debug, Clone, PartialEq)]
pub struct Pie {
    /// 图的标题，源码没有给出时为 `None`。
    pub title: Option<String>,
    /// 各扇区的名字和数值，单位为源码中数值本身的单位。
    pub slices: Vec<(String, f64)>,
    /// 是否在图例中同时显示数值（`showData`）。
    pub show_data: bool,
}

/// 解析一段 mermaid 源码，源码中第一个非空、非注释的行决定图的种类。
///
/// 无法识别或超出上限的图返回 `None`；如需区分失败原因请使用 [`parse_detailed`]。
pub fn parse(source: &str) -> Option<Diagram> {
    match parse_detailed(source) {
        Ok(diagram) => Some(diagram),
        Err(ParseError::Unsupported(kind)) => Some(Diagram::Unsupported(kind)),
        Err(_) => None,
    }
}

/// 解析一段 mermaid 源码，失败时返回具体原因分类 [`ParseError`]。
///
/// # Errors
///
/// 当源码为空、图种未知、暂不支持绘制、超出规模上限或语法不完整时返回对应的 [`ParseError`]。
pub fn parse_detailed(source: &str) -> Result<Diagram, ParseError> {
    // 保留行首空白：思维导图按缩进确定层级，其余种类的图使用去掉首尾空白的行。
    let raw: Vec<&str> = source
        .lines()
        .map(strip_comment)
        .filter(|l| !l.trim().is_empty())
        .collect();
    // 开头的 `---` 之间是 front matter，可设置图的标题，内容不参与后续解析。
    let mut at = 0;
    let mut title = None;
    if raw.first().ok_or(ParseError::Empty)?.trim() == "---" {
        at = 1;
        while let Some(line) = raw.get(at).map(|l| l.trim()) {
            at += 1;
            if line == "---" {
                break;
            }
            if let Some(t) = line.strip_prefix("title:") {
                let t = label(t);
                if !t.is_empty() {
                    title = Some(t);
                }
            }
        }
    }
    let first = raw.get(at).ok_or(ParseError::Empty)?.trim();
    let raw = &raw[at + 1..];
    let rest: Vec<&str> = raw.iter().map(|l| l.trim()).collect();
    let (kind, args) = first.split_once(char::is_whitespace).unwrap_or((first, ""));
    match kind {
        "gitGraph" | "gitGraph:" => {
            let mut g = git::parse(args, &rest)?;
            g.title = title;
            Ok(Diagram::Git(g))
        }
        "architecture" | "architecture-beta" => {
            let mut graph = architecture::parse(args, &rest)?;
            graph.title = title;
            Ok(Diagram::Architecture(graph))
        }
        "graph" | "flowchart" | "flowchart-elk" => {
            let (dir, inline) = args.split_once(';').unwrap_or((args, ""));
            let mut f = flow::parse(direction(dir), inline, &rest)?;
            f.title = title;
            Ok(Diagram::Flow(f))
        }
        "stateDiagram" | "stateDiagram-v2" => {
            let mut f = state::parse(&rest)?;
            f.title = title;
            Ok(Diagram::Flow(f))
        }
        "sequenceDiagram" => {
            let mut seq = sequence::parse(&rest)?;
            seq.title = seq.title.or(title);
            Ok(Diagram::Sequence(seq))
        }
        "pie" => {
            let mut pie = pie::parse(args, &rest)?;
            pie.title = pie.title.or(title);
            Ok(Diagram::Pie(pie))
        }
        "classDiagram" | "classDiagram-v2" => {
            let mut c = class::parse(&rest)?;
            c.title = title;
            Ok(Diagram::Class(c))
        }
        "erDiagram" => {
            let mut e = er::parse(&rest)?;
            e.title = title;
            Ok(Diagram::Er(e))
        }
        "mindmap" => {
            let mut m = mindmap::parse(raw)?;
            m.title = title;
            Ok(Diagram::Mindmap(m))
        }
        "gantt" => {
            let mut gantt = gantt::parse(&rest)?;
            gantt.title = gantt.title.or(title);
            Ok(Diagram::Gantt(gantt))
        }
        "sankey-beta" | "sankey" => {
            let mut sk = sankey::parse(&rest)?;
            sk.title = title;
            Ok(Diagram::Sankey(sk))
        }
        "xychart-beta" | "xychart" => {
            let mut xy = xychart::parse(args, &rest)?;
            xy.title = xy.title.or(title);
            Ok(Diagram::XyChart(xy))
        }
        "quadrantChart" => {
            let mut q = quadrant::parse(&rest)?;
            q.title = q.title.or(title);
            Ok(Diagram::Quadrant(q))
        }
        "timeline" => {
            let mut tl = timeline::parse(&rest)?;
            tl.title = tl.title.or(title);
            Ok(Diagram::Timeline(tl))
        }
        "kanban" => {
            let mut kb = kanban::parse(raw)?;
            kb.title = title;
            Ok(Diagram::Kanban(kb))
        }
        "radar-beta" | "radar" => {
            let mut r = radar::parse(&rest)?;
            r.title = r.title.or(title);
            Ok(Diagram::Radar(r))
        }
        "packet-beta" | "packet" => {
            let mut pkt = packet::parse(&rest)?;
            pkt.title = pkt.title.or(title);
            Ok(Diagram::Packet(pkt))
        }
        "C4Context" => Ok(Diagram::Context(c4::parse(&rest, title)?)),
        "journey" | "requirementDiagram" | "block-beta" => {
            Err(ParseError::Unsupported(kind.to_owned()))
        }
        _ => Err(ParseError::UnknownKind(kind.to_owned())),
    }
}

/// 返回去掉开头 `%%` 注释后的行内容。
fn strip_comment(line: &str) -> &str {
    if line.trim_start().starts_with("%%") {
        ""
    } else {
        line
    }
}

/// 返回去掉首尾一对双引号或单引号后的字符串。
fn unquote(s: &str) -> &str {
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(s)
}

/// 从 `start` 开始找未转义的引号或 `$$`。`\$$$` 中的后两个美元符号仍可结束公式。
fn marker(text: &str, start: usize, mark: &str) -> Option<usize> {
    text[start..]
        .match_indices(&mark[..1])
        .map(|(i, _)| start + i)
        .find(|&i| text[i..].starts_with(mark) && !super::mark::escaped(text, i))
}

/// 双引号或 `$$` 在 `at` 处成对出现时，返回结束标记之后的字节偏移。
fn span_end(text: &str, at: usize) -> Option<usize> {
    let mark = match text.as_bytes()[at] {
        b'"' => "\"",
        b'$' if text[at..].starts_with("$$") => "$$",
        _ => return None,
    };
    if super::mark::escaped(text, at) {
        return None;
    }
    marker(text, at + mark.len(), mark).map(|i| i + mark.len())
}

/// 未加引号的公式不能跨过标签边界。`\sqrt[3]{x}` 中成对的括号属于公式，
/// `A[$$x] --> B[$$y$$]` 中的第一个 `]` 则结束 A 的标签。
fn graph_span_end(text: &str, at: usize) -> Option<usize> {
    let end = span_end(text, at)?;
    if text.as_bytes()[at] == b'"' {
        return Some(end);
    }
    let tex = &text[at + 2..end - 2];
    let mut depth = 0_usize;
    for (i, ch) in tex.match_indices(['(', ')', '[', ']', '{', '}', '|', '>']) {
        if super::mark::escaped(tex, i) {
            continue;
        }
        match ch {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.checked_sub(1)?,
            // 两条连线之间也可能没有节点括号，如 `A -->|$$x| B -->|$$y$$| C`。
            "|" | ">" if depth == 0 && (ch == "|" || tex[..i].ends_with(['-', '='])) => {
                let node = tex[i + 1..].trim_start();
                let n = flow::id_end(node);
                let rest = node[n..].trim_start();
                if n > 0 && (rest.starts_with(';') || edge_body_len(rest).is_some()) {
                    return None;
                }
            }
            _ => {}
        }
    }
    // 边上的单个竖线也可能是公式符号；后面还出现未闭合的节点括号才是跨标签。
    if depth > 0
        && ["|", "--", "==", ".-"]
            .into_iter()
            .any(|mark| tex.contains(mark))
    {
        return None;
    }
    Some(end)
}

/// 依次给出标签中的文字和公式。缺失右侧 `$$` 时保留余下的原文，避免把 `\neq` 转成换行。
fn label_parts(text: &str, mut visit: impl FnMut(&str, bool)) {
    let mut start = 0;
    while let Some(at) = marker(text, start, "$$") {
        if at > start {
            visit(&text[start..at], false);
        }
        let end = marker(text, at + 2, "$$").map_or(text.len(), |i| i + 2);
        visit(&text[at..end], true);
        start = end;
    }
    if start < text.len() {
        visit(&text[start..], false);
    }
}

/// 节点和边标签的结束标记。跳过引号和公式中的同名标记。
fn label_end(text: &str, close: &str) -> Option<usize> {
    let mut i = text.len() - text.trim_start().len();
    if text[i..].starts_with('"') {
        i = span_end(text, i)?;
    }
    while i < text.len() {
        if text.as_bytes()[i] == b'$'
            && let Some(end) = graph_span_end(text, i)
        {
            i = end;
        } else if text.as_bytes()[i..].starts_with(close.as_bytes()) {
            return Some(i);
        } else {
            i += 1;
        }
    }
    None
}

fn edge_body_len(s: &str) -> Option<usize> {
    let len = s
        .find(|c: char| !matches!(c, '-' | '=' | '.' | '~'))
        .unwrap_or(s.len());
    (len >= 2).then_some(len)
}

/// 将图内的成对 `$$` 交给正文公式排版。未闭合的标记保留原样。
pub fn label_inline(text: &str) -> super::Inline {
    use super::{Inline, Run, Style};
    let mut inline = Inline::default();
    label_parts(text, |part, math| {
        let tex = math
            .then(|| part.strip_prefix("$$")?.strip_suffix("$$"))
            .flatten()
            .filter(|s| !s.trim().is_empty());
        inline.text.push_str(tex.unwrap_or(part));
        inline.runs.push(Run {
            end: inline.text.len(),
            style: Style {
                flags: if tex.is_some() { Style::MATH } else { 0 },
                ..Style::default()
            },
        });
    });
    inline
}

/// 返回节点或连线上的显示文字：去掉引号和 Markdown 字符串的反引号，把 `<br>` 与实体转成文字。
fn label(raw: &str) -> String {
    let s = unquote(raw.trim());
    let s = s
        .strip_prefix('`')
        .and_then(|s| s.strip_suffix('`'))
        .unwrap_or(s);
    let markdown = s.len() != unquote(raw.trim()).len();
    let mut result = String::new();
    label_parts(s, |s, math| {
        if math {
            result.push_str(s);
            return;
        }
        let mut out = super::html::decode_entities(s)
            .replace("<br/>", "\n")
            .replace("<br />", "\n")
            .replace("<br>", "\n")
            .replace("\\n", "\n");
        for (entity, c) in [
            ("#quot;", "\""),
            ("#amp;", "&"),
            ("#lt;", "<"),
            ("#gt;", ">"),
        ] {
            out = out.replace(entity, c);
        }
        // 去掉了首尾反引号的 Markdown 字符串里，粗体和斜体记号不参与显示。
        if markdown {
            out = out.replace("**", "").replace('*', "");
        }
        result.push_str(&out);
    });
    result.trim().to_owned()
}

fn direction(s: &str) -> Dir {
    match s.split_whitespace().next().unwrap_or("") {
        "LR" => Dir::Right,
        "RL" => Dir::Left,
        "BT" => Dir::Up,
        _ => Dir::Down,
    }
}

/// 剥离行首关键字 `kw`（其后须为空白或行尾），返回剩余的去空白切片。
fn strip_kw<'a>(line: &'a str, kw: &str) -> Option<&'a str> {
    let rest = line.trim().strip_prefix(kw)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// 一张图允许的最大连线数（条），超过时不绘制，按代码块显示原文。
///
/// 依据 mermaid 的 `maxEdges` 默认值。`A & B --> C & D` 会生成两组节点数之积条连线，
/// 数百个节点即可产生数万条，而排版在界面线程上进行。
const MAX_EDGES: usize = 500;
/// 一张图允许的最大节点数（个），包括实体、类、参与者、扇区、任务、分支、数据点等。
const MAX_NODES: usize = 500;
/// 一张图允许的最大事件/记录数（条），包括消息、提交、卡片、时间轴事件与序列点总数等。
const MAX_EVENTS: usize = 500;

#[cfg(test)]
mod tests;
