//! 排版块内的绘制项目。

use super::*;

/// Built-in non-document interactive action emitted by layout.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PreviewAction {
    /// Open the callout kind picker for the callout starting at this block-relative byte offset.
    CalloutKind(usize),
    /// Toggle a collapsible `<details>` block or tall diagram by its stable layout hash.
    ToggleDetails(u64),
    /// Open or disambiguate an embedded `![[note]]` card.
    OpenNoteEmbed(Arc<str>),
    /// Open the backing `.base` file for an embedded Base view.
    BaseOpen(Arc<str>),
    /// Let the user choose the workspace for a standalone note.
    BaseOpenWorkspace,
    /// Switch the active view tab on an embedded Base block.
    BaseSwitchView {
        /// Identifier of the embedded Base block.
        embed_key: Arc<str>,
        /// Target view index within the Base definition.
        view_idx: usize,
    },
    /// Open a note row/card listed inside an embedded Base.
    BaseOpenNote(Arc<str>),
    /// Toggle a boolean property checkbox inside an embedded Base.
    BaseToggleCheck {
        /// Workspace-relative note path.
        rel_path: Arc<str>,
        /// Frontmatter property key to update.
        property: Arc<str>,
        /// Serialized next boolean value (`"true"` or `"false"`).
        next_value: Arc<str>,
    },
}

/// 要画的一项。
///
/// 文字、宽度用 `Arc` 存，排版缓存（[`Memo`]）里取出来挪个位置就能用，
/// 不用再分配。坐标都是逻辑像素，相对顶层块的左上角。
#[derive(Clone)]
pub enum Item {
    /// 一段文字。
    Text {
        /// 相对顶层块左上角的横坐标。
        x: f32,
        /// 基线相对顶层块左上角的纵坐标。
        baseline: f32,
        /// 文字内容。
        text: Arc<str>,
        /// 字体。
        font: FontKind,
        /// 模拟的粗体与斜体。
        faux: Faux,
        /// 字号（逻辑像素）。
        size: f32,
        /// 颜色。
        color: Color,
        /// 能选中时在块文字里的位置；列表记号这类不算文字的为 `None`。
        span: Option<Span>,
    },
    /// 圆角半径为 `radius`（逻辑像素）的底色。
    Fill {
        /// 范围。
        rect: Rect,
        /// 颜色。
        color: Color,
        /// 圆角半径。
        radius: f32,
    },
    /// 四个角半径各不相同的底色，`radii` 依次是左上、右上、右下、左下（逻辑像素）。
    Corners {
        /// 范围。
        rect: Rect,
        /// 颜色。
        color: Color,
        /// 四个角的半径。
        radii: [f32; 4],
    },
    /// 一张图片。
    Image {
        /// 范围。
        rect: Rect,
        /// 图片对应的本地文件。
        path: PathBuf,
        /// 图片在块文字中的字符序号及其在原文中的位置（相对顶层块）。
        ///
        /// 图片在块文字中不占字符。没有原文位置的封面和抽屉预览不参与编辑。
        at: Option<(usize, u32)>,
        /// 图片原文的字节长度，和起点一起确定图片两侧的插入位置。
        source_len: u32,
    },
    /// A non-text remote image placeholder. Its action is never a document URL.
    RemoteImage {
        /// Bounds within the block.
        rect: Rect,
        /// Loading status or available interaction.
        state: RemoteImage,
        /// Author-provided alternative text.
        alt: Arc<str>,
    },
    /// 预览属性控件的排版命中区。
    Control {
        /// 块内位置。
        rect: Rect,
        /// 本地控件句柄。
        handle: plinth_markdown::properties::control::PropertyControl,
    },
    /// 链接能点的范围与可选的悬停下划线。
    Link {
        /// 范围。
        rect: Rect,
        /// 强类型链接目标。
        target: plinth_markdown::note_links::LinkTarget,
        /// 悬停时在行内绘制的下划线。
        underline: Option<(Rect, Color)>,
    },
    /// 内置预览交互控件（与正文文档链接分离）。
    Action {
        /// 命中范围。
        rect: Rect,
        /// 交互动作。
        action: PreviewAction,
    },
    /// 点击时光标移到原文 `at` 处的范围，不画：单独成行的公式中没有可定位的文字。
    ///
    /// `at` 同 [`Item::Image`] 的 `at`：块文字中的字符序号和原文中的位置（相对顶层块）。
    Spot {
        /// 范围。
        rect: Rect,
        /// 块文字中的字符序号和原文中的位置。
        at: (usize, u32),
    },
    /// 任务列表的勾选框：`source` 是 `[ ]` 在原文中的位置（相对顶层块的开头），点击时切换。
    Check {
        /// 范围。
        rect: Rect,
        /// 是否已勾选。
        checked: bool,
        /// `[ ]` 在原文中的位置。
        source: u32,
    },
    /// 带源码归属的列表记号（无序项目符号或有序编号），`source` 为该列表项相对顶层块起点的字节偏移。
    Marker {
        /// 所属列表项在原文中的起点（相对顶层块）。
        source: u32,
        /// 实际绘制项（`Text` / `Fill` / `Path` / `Polygon`）。
        inner: Box<Item>,
    },
    /// 代码块的范围和内容：鼠标悬停时右上角显示语言徽标和复制按钮。
    ///
    /// `diagram` 为真时表示 mermaid 图的范围和源码，复制按钮左侧另显示全屏按钮。
    Code {
        /// 范围。
        rect: Rect,
        /// 代码或图的源码。
        text: Arc<str>,
        /// 代码块声明的语言标识；未声明时为空。
        lang: Arc<str>,
        /// 围栏代码块开围栏在原文中的起点（相对顶层块）；非围栏或内嵌预览为 `None`。
        fence: Option<u32>,
        /// 是否为 mermaid 图。
        diagram: bool,
        /// 是否处于实时编辑态（展开了围栏源码，隐藏右上角静态语言标签）。
        editing: bool,
        /// 右上角静态语言标签的宽度（未显示时为 0），用于将悬停复制按钮排在标签左侧。
        label_width: f32,
        /// 顶部围栏槽位中心相对 `rect.y` 的纵向偏移，用于与语言标签和开围栏行对齐复制按钮。
        slot_cy: f32,
    },
    /// 表格的范围和单元格。
    ///
    /// `cols`、`rows` 是各列宽度和各行高度（从 `rect` 的左上角起），点击单元格时只在该单元格内
    /// 查找文字。可编辑的预览中光标位于该表格时，`align` 是光标所在列的对齐方式，
    /// 表格上方绘制工具栏。
    Table {
        /// 表头在顶层块内的原文锚点。一个列表或引用可以包含多张表。
        source: u32,
        /// 范围。
        rect: Rect,
        /// 光标所在列的对齐方式。
        align: Option<Align>,
        /// 各列的对齐方式。
        aligns: Arc<[Align]>,
        /// 各列的宽度。
        cols: Arc<[f32]>,
        /// 各行的高度。
        rows: Arc<[f32]>,
    },
    /// 一组线（公式的根号、括号，图的边框、连线），`rect` 是外框。
    Path {
        /// 外框。
        rect: Rect,
        /// 各段线。
        strokes: Arc<[Stroke]>,
        /// 线宽（逻辑像素）。
        width: f32,
        /// 颜色。
        color: Color,
    },
    /// 填色的凸多边形（图里的菱形、箭头）。
    Polygon {
        /// 外框。
        rect: Rect,
        /// 各顶点。
        points: Arc<[(f32, f32)]>,
        /// 颜色。
        color: Color,
    },
}

impl Item {
    /// 若该项为带源码归属的包装项（如 [`Item::Marker`]），解包返回底层绘制项。
    pub fn unwrapped(&self) -> &Item {
        match self {
            Item::Marker { inner, .. } => inner.unwrapped(),
            other => other,
        }
    }

    /// 返回该绘制项关联的原文相对字节偏移（正文片段、勾选框、列表记号、图片或定位点）。
    pub fn source_offset(&self) -> Option<usize> {
        match self {
            Item::Text {
                span: Some(span), ..
            } => span.source.map(|s| s as usize),
            Item::Check { source, .. } | Item::Marker { source, .. } => Some(*source as usize),
            Item::Spot {
                at: (_, source), ..
            } => Some(*source as usize),
            Item::Image {
                at: Some((_, source)),
                ..
            } => Some(*source as usize),
            _ => None,
        }
    }

    /// Scales an item's coordinates, geometry, and text size uniformly from the origin by `factor`.
    pub fn scaled(&self, factor: f32) -> Item {
        let sr = |r: Rect| Rect::new(r.x * factor, r.y * factor, r.w * factor, r.h * factor);
        match self {
            Item::Text {
                x,
                baseline,
                text,
                font,
                faux,
                size,
                color,
                span,
            } => Item::Text {
                x: x * factor,
                baseline: baseline * factor,
                text: Arc::clone(text),
                font: *font,
                faux: *faux,
                size: size * factor,
                color: *color,
                span: span.as_ref().map(|s| s.scaled(factor)),
            },
            Item::Fill {
                rect,
                color,
                radius,
            } => Item::Fill {
                rect: sr(*rect),
                color: *color,
                radius: radius * factor,
            },
            Item::Corners { rect, color, radii } => Item::Corners {
                rect: sr(*rect),
                color: *color,
                radii: radii.map(|r| r * factor),
            },
            Item::Image {
                rect,
                path,
                at,
                source_len,
            } => Item::Image {
                rect: sr(*rect),
                path: path.clone(),
                at: *at,
                source_len: *source_len,
            },
            Item::RemoteImage { rect, state, alt } => Item::RemoteImage {
                rect: sr(*rect),
                state: state.clone(),
                alt: Arc::clone(alt),
            },
            Item::Control { rect, handle } => Item::Control {
                rect: sr(*rect),
                handle: handle.clone(),
            },
            Item::Link {
                rect,
                target,
                underline,
            } => Item::Link {
                rect: sr(*rect),
                target: target.clone(),
                underline: underline.map(|(r, c)| (sr(r), c)),
            },
            Item::Action { rect, action } => Item::Action {
                rect: sr(*rect),
                action: action.clone(),
            },
            Item::Spot { rect, at } => Item::Spot {
                rect: sr(*rect),
                at: *at,
            },
            Item::Check {
                rect,
                checked,
                source,
            } => Item::Check {
                rect: sr(*rect),
                checked: *checked,
                source: *source,
            },
            Item::Marker { source, inner } => Item::Marker {
                source: *source,
                inner: Box::new(inner.scaled(factor)),
            },
            Item::Code {
                rect,
                text,
                lang,
                fence,
                diagram,
                editing,
                label_width,
                slot_cy,
            } => Item::Code {
                rect: sr(*rect),
                text: Arc::clone(text),
                lang: Arc::clone(lang),
                fence: *fence,
                diagram: *diagram,
                editing: *editing,
                label_width: label_width * factor,
                slot_cy: slot_cy * factor,
            },
            Item::Table {
                source,
                rect,
                align,
                aligns,
                cols,
                rows,
            } => Item::Table {
                source: *source,
                rect: sr(*rect),
                align: *align,
                aligns: Arc::clone(aligns),
                cols: cols.iter().map(|w| w * factor).collect::<Vec<_>>().into(),
                rows: rows.iter().map(|h| h * factor).collect::<Vec<_>>().into(),
            },
            Item::Path {
                rect,
                strokes,
                width,
                color,
            } => Item::Path {
                rect: sr(*rect),
                strokes: strokes
                    .iter()
                    .map(|&s| scale_stroke(s, factor))
                    .collect::<Vec<_>>()
                    .into(),
                width: (width * factor).max(width.min(1.0)),
                color: *color,
            },
            Item::Polygon {
                rect,
                points,
                color,
            } => Item::Polygon {
                rect: sr(*rect),
                points: points
                    .iter()
                    .map(|&(px, py)| (px * factor, py * factor))
                    .collect::<Vec<_>>()
                    .into(),
                color: *color,
            },
        }
    }
}
