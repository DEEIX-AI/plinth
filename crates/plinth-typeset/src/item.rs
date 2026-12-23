//! 排版块内的绘制项目。

use super::*;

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
        /// 链接的地址。
        url: Arc<str>,
        /// 悬停时在行内绘制的下划线。
        underline: Option<(Rect, Color)>,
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
