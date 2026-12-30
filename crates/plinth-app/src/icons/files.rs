//! 文件和目录的图标：按扩展名区分的文件图标（有的画成字母）、目录、新建文件、文档。

use std::rc::Rc;

use plinth_preview::image::Pixels;

use super::*;

/// 视图仅处理绘制形式，不需要知道位图来自平台还是图标包。
pub(crate) enum FileIcon {
    Glyph(FileGlyph, Color),
    Folder { expanded: bool, color: Color },
    Bitmap(Rc<Pixels>),
}

/// 按逻辑中心绘制。内置图形沿用既有笔画位置，位图起点对齐设备像素。
pub(crate) fn draw_resolved_icon(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    icon: FileIcon,
    clip: Rect,
) {
    match icon {
        FileIcon::Bitmap(icon) => {
            let scale = frame.scale();
            let origin = |center: f32| ((center - 8.0) * scale).round() / scale;
            let rect = Rect::new(origin(cx), origin(cy), 16.0, 16.0);
            frame.pixels_scaled(rect, icon.width, icon.height, &icon.rgba, clip);
        }
        FileIcon::Folder { expanded, color } => {
            folder(
                frame,
                (cx - FOLDER_WIDTH * 0.5, (cy - 6.0).round()),
                expanded,
                color,
                clip,
            );
        }
        FileIcon::Glyph(glyph, color) => {
            file(frame, (cx - FILE_WIDTH * 0.5, cy - 7.5), glyph, color, clip);
        }
    }
}

/// 文件图标纸面上的记号，表示文件的大类；具体语言靠颜色区分。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileGlyph {
    /// 源代码：一对尖括号。
    Code,
    /// 文档和日志：一张折角的纸，纸上几行字。
    Text,
    /// 配置和数据：「键 值」两行。
    Data,
    /// 脚本：提示符 >_。
    Shell,
    /// 图片：山和太阳。
    Image,
    /// 压缩包：拉链。
    Archive,
    /// 音频：音符。
    Audio,
    /// 视频：圆角框里一个播放用的三角形。
    Video,
    /// 字体：一个 A。
    Font,
    /// 程序、库这些二进制文件：一张折角的纸，纸上两行点。
    Binary,
    /// 锁文件、证书、密钥：一把锁。
    Lock,
    /// JSON：一对花括号 { }。
    Json,
    /// 配置（TOML、YAML、INI、.editorconfig、各种 rc）：一个齿轮，按格式配色。
    Config,
    /// Markdown：井号，呼应标题语法。
    Markdown,
    /// Docker（Dockerfile、compose、.dockerignore）：叠起来的集装箱。
    Docker,
    /// Git（.gitignore、.gitattributes、.gitmodules）：分支图。
    Git,
    /// 许可证：一枚带两条飘带的徽章。
    License,
    /// README：一个 i（说明）。
    Info,
    /// 环境变量、密钥配置（.env）：一把钥匙。
    Key,
    /// 包的清单（package.json、Cargo.toml、go.mod、pyproject.toml）：一个立方体的包裹。
    Package,
    /// 表格（csv、xlsx）：带格线的框。
    Table,
    /// 数据库和 SQL：一个圆柱。
    Database,
    /// 编程语言的缩写，用线条画的两三个字母（TS、ETS、JS、PY、GO、RS、C、C++、C#、KT、RB、SW），
    /// 扫描一列文件时可直接分辨语言；没有缩写的语言画 `Code`。
    Letters(&'static str),
    /// Java：一杯冒着热气的咖啡。
    Java,
    /// 未识别的类型：空白的纸。
    Plain,
}

impl FileGlyph {
    /// 全部记号（包括 `file_kind` 用到的每一个缩写）：目录菜单按它预先画好每种图标，漏掉的记号
    /// 在菜单里没有图标。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    pub const ALL: [FileGlyph; 36] = [
        FileGlyph::Code,
        FileGlyph::Text,
        FileGlyph::Data,
        FileGlyph::Shell,
        FileGlyph::Image,
        FileGlyph::Archive,
        FileGlyph::Audio,
        FileGlyph::Video,
        FileGlyph::Font,
        FileGlyph::Binary,
        FileGlyph::Lock,
        FileGlyph::Json,
        FileGlyph::Config,
        FileGlyph::Markdown,
        FileGlyph::Docker,
        FileGlyph::Git,
        FileGlyph::License,
        FileGlyph::Info,
        FileGlyph::Key,
        FileGlyph::Package,
        FileGlyph::Table,
        FileGlyph::Database,
        FileGlyph::Letters("TS"),
        FileGlyph::Letters("ETS"),
        FileGlyph::Letters("JS"),
        FileGlyph::Letters("PY"),
        FileGlyph::Letters("GO"),
        FileGlyph::Letters("RS"),
        FileGlyph::Letters("C"),
        FileGlyph::Letters("C++"),
        FileGlyph::Letters("C#"),
        FileGlyph::Letters("KT"),
        FileGlyph::Letters("RB"),
        FileGlyph::Letters("SW"),
        FileGlyph::Java,
        FileGlyph::Plain,
    ];
}

/// 绘制目录图标，15×12 槽位。
pub fn folder(frame: &mut Frame<'_>, (x, y): (f32, f32), open: bool, color: Color, clip: Rect) {
    let icon = if open {
        cpui_icons::IconName::FolderOpen
    } else {
        cpui_icons::IconName::Folder
    };
    native::draw(
        frame,
        icon,
        (x + FOLDER_WIDTH / 2.0, y + 6.0),
        18.0,
        color,
        clip,
    );
}

pub fn cloud_outline(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    ui(frame, UiIcon::Cloud, center, 14.0, color, clip);
}

/// 绘制一组目录的图标，左上角在 `(x, y)`。
pub fn folders(frame: &mut Frame<'_>, (x, y): (f32, f32), color: Color, clip: Rect) {
    ui(
        frame,
        UiIcon::Folders,
        (x + FOLDER_WIDTH / 2.0, y + 6.0),
        18.0,
        color,
        clip,
    );
}

/// 绘制符号链接的角标，以 `(cx, cy)` 为中心：底色 `bg` 的圆片上一个指向右上的箭头。
pub fn link_badge(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    bg: Color,
    color: Color,
    clip: Rect,
) {
    let r = 4.5;
    frame.rect_clipped(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), bg, r, clip);
    let (a, head) = (2.0, 2.75);
    let shapes = [
        Stroke::Line(cx - a, cy + a, cx + a, cy - a),
        Stroke::Line(cx + a, cy - a, cx + a - head, cy - a),
        Stroke::Line(cx + a, cy - a, cx + a, cy - a + head),
    ];
    frame.stroke(&shapes, STROKE, color, clip);
}

/// 绘制「新建文件」图标，占 12×15 的位置（左上角 `(x, y)`）：和文件树工具栏的 [`add_file`] 是
/// 同一个图标，居中放在这块位置。
///
/// 开始页、空编辑区用它，与工具栏上的「新建文件」保持一致。
pub fn new_file(frame: &mut Frame<'_>, (x, y): (f32, f32), color: Color, clip: Rect) {
    add_file(frame, (x + 6.0, y + 7.5), color, clip);
}

/// 绘制描边的文档图标，大小为 `w`×`h`：右上角折起，其余三个角是小圆角。
///
/// 用于无法预览的文件的占位页。
pub fn document(
    frame: &mut Frame<'_>,
    (x, y): (f32, f32),
    (w, h): (f32, f32),
    color: Color,
    clip: Rect,
) {
    let (r, fold) = (3.0, w * 0.3);
    let (right, bottom) = (x + w, y + h);
    let outline = [
        Stroke::Arc(x + r, y + r, r, -PI, -FRAC_PI_2),
        Stroke::Line(x + r, y, right - fold, y),
        Stroke::Line(right - fold, y, right, y + fold),
        Stroke::Line(right, y + fold, right, bottom - r),
        Stroke::Arc(right - r, bottom - r, r, 0.0, FRAC_PI_2),
        Stroke::Line(right - r, bottom, x + r, bottom),
        Stroke::Arc(x + r, bottom - r, r, FRAC_PI_2, PI),
        Stroke::Line(x, bottom - r, x, y + r),
        // 折角
        Stroke::Line(right - fold, y, right - fold, y + fold - r),
        Stroke::Arc(right - fold + r, y + fold - r, r, FRAC_PI_2, PI),
        Stroke::Line(right - fold + r, y + fold, right, y + fold),
    ];
    frame.stroke(&outline, STROKE, color, clip);
}

/// 绘制文件图标，占 12×15 的位置：主流类型采用 CPUI 图标，代码语言缩写
/// （`FileGlyph::Letters`）保留高辨识度线条字形。
pub fn file(frame: &mut Frame<'_>, (x, y): (f32, f32), glyph: FileGlyph, color: Color, clip: Rect) {
    // 记号居中在 12×15 这块位置里。
    let (cx, cy) = (x + FILE_WIDTH / 2.0, y + 7.5);
    use cpui_icons::IconName;
    let (icon, side) = match glyph {
        FileGlyph::Letters(text) => {
            frame.stroke(monogram(text, (cx, cy)).as_slice(), STROKE, color, clip);
            return;
        }
        FileGlyph::Code => (IconName::FileCode, 16.0),
        FileGlyph::Text => (IconName::FileText, 16.0),
        FileGlyph::Plain => (IconName::File, 16.0),
        FileGlyph::Markdown => (IconName::FileText, 16.0),
        FileGlyph::Data => (IconName::FileData, 16.0),
        FileGlyph::Shell => (IconName::FileShell, 16.0),
        FileGlyph::Image => (IconName::FileImage, 16.0),
        FileGlyph::Archive => (IconName::FileArchive, 16.0),
        FileGlyph::Audio => (IconName::FileAudio, 16.0),
        FileGlyph::Video => (IconName::FileVideo, 16.0),
        FileGlyph::Font => (IconName::FileFont, 16.0),
        FileGlyph::Binary => (IconName::FileBinary, 16.0),
        FileGlyph::Lock => (IconName::FileLock, 16.0),
        FileGlyph::Json => (IconName::FileJson, 16.0),
        FileGlyph::Config => (IconName::FileConfig, 16.0),
        FileGlyph::Docker => (IconName::FileDocker, 16.0),
        FileGlyph::Git => (IconName::FileGit, 16.0),
        FileGlyph::License => (IconName::FileLicense, 16.0),
        FileGlyph::Info => (IconName::FileInfo, 16.0),
        FileGlyph::Key => (IconName::FileKey, 16.0),
        FileGlyph::Package => (IconName::FilePackage, 16.0),
        FileGlyph::Table => (IconName::Table, 14.5),
        FileGlyph::Database => (IconName::Database, 14.5),
        FileGlyph::Java => (IconName::Coffee, 14.5),
    };
    native::draw(frame, icon, (cx, cy), side, color, clip);
}

/// 用线条画的编程语言缩写（`FileGlyph::Letters`），整体居中在 `(cx, cy)`。
///
/// 每个字母在 4×6 的格子里（左上角为原点）用折线画，字母间隔 1.5，整体再放大到约 11 像素宽；
/// 「+」「#」窄一些、矮一些，跟在字母后面。没有字体的粗体可用、界面字体在这个字号下又太细，
/// 所以自己画，笔宽与其他图标相同。
fn monogram(text: &str, (cx, cy): (f32, f32)) -> Strokes<MONOGRAM_STROKES> {
    /// 一个字的折线（每条是一串点）。
    type Paths = &'static [&'static [(f32, f32)]];
    // 一个字的折线和它占的宽度。
    fn glyph(ch: char) -> (Paths, f32) {
        let paths: Paths = match ch {
            'T' => &[&[(0.0, 0.0), (4.0, 0.0)], &[(2.0, 0.0), (2.0, 6.0)]],
            'S' => &[&[
                (4.0, 0.9),
                (3.1, 0.0),
                (0.9, 0.0),
                (0.0, 0.9),
                (0.0, 2.1),
                (0.9, 3.0),
                (3.1, 3.0),
                (4.0, 3.9),
                (4.0, 5.1),
                (3.1, 6.0),
                (0.9, 6.0),
                (0.0, 5.1),
            ]],
            'J' => &[&[(4.0, 0.0), (4.0, 4.8), (2.8, 6.0), (1.2, 6.0), (0.0, 4.8)]],
            'P' => &[&[
                (0.0, 6.0),
                (0.0, 0.0),
                (3.0, 0.0),
                (4.0, 1.0),
                (4.0, 2.0),
                (3.0, 3.0),
                (0.0, 3.0),
            ]],
            'Y' => &[
                &[(0.0, 0.0), (2.0, 3.0), (4.0, 0.0)],
                &[(2.0, 3.0), (2.0, 6.0)],
            ],
            'G' => &[&[
                (4.0, 1.0),
                (3.0, 0.0),
                (1.0, 0.0),
                (0.0, 1.0),
                (0.0, 5.0),
                (1.0, 6.0),
                (3.0, 6.0),
                (4.0, 5.0),
                (4.0, 3.0),
                (2.25, 3.0),
            ]],
            'O' => &[&[
                (1.0, 0.0),
                (3.0, 0.0),
                (4.0, 1.0),
                (4.0, 5.0),
                (3.0, 6.0),
                (1.0, 6.0),
                (0.0, 5.0),
                (0.0, 1.0),
                (1.0, 0.0),
            ]],
            'R' => &[
                &[
                    (0.0, 6.0),
                    (0.0, 0.0),
                    (3.0, 0.0),
                    (4.0, 1.0),
                    (4.0, 2.0),
                    (3.0, 3.0),
                    (0.0, 3.0),
                ],
                &[(2.0, 3.0), (4.0, 6.0)],
            ],
            'C' => &[&[
                (4.0, 1.0),
                (3.0, 0.0),
                (1.0, 0.0),
                (0.0, 1.0),
                (0.0, 5.0),
                (1.0, 6.0),
                (3.0, 6.0),
                (4.0, 5.0),
            ]],
            'K' => &[
                &[(0.0, 0.0), (0.0, 6.0)],
                &[(4.0, 0.0), (0.0, 4.0)],
                &[(1.5, 2.5), (4.0, 6.0)],
            ],
            'B' => &[
                &[
                    (0.0, 3.0),
                    (0.0, 0.0),
                    (2.8, 0.0),
                    (3.7, 0.9),
                    (3.7, 2.1),
                    (2.8, 3.0),
                    (0.0, 3.0),
                ],
                &[
                    (0.0, 3.0),
                    (0.0, 6.0),
                    (3.1, 6.0),
                    (4.0, 5.1),
                    (4.0, 3.9),
                    (3.1, 3.0),
                ],
            ],
            'W' => &[&[(0.0, 0.0), (1.0, 6.0), (2.0, 2.5), (3.0, 6.0), (4.0, 0.0)]],
            'E' => &[
                &[(4.0, 0.0), (0.0, 0.0), (0.0, 6.0), (4.0, 6.0)],
                &[(0.0, 3.0), (3.0, 3.0)],
            ],
            '+' => &[&[(0.0, 3.0), (2.5, 3.0)], &[(1.25, 1.75), (1.25, 4.25)]],
            '#' => &[
                &[(1.0, 1.25), (0.6, 5.25)],
                &[(2.4, 1.25), (2.0, 5.25)],
                &[(0.0, 2.5), (3.0, 2.5)],
                &[(0.0, 4.0), (3.0, 4.0)],
            ],
            _ => &[],
        };
        let width = match ch {
            '+' => 2.5,
            '#' => 3.0,
            _ => 4.0,
        };
        (paths, width)
    }

    const GAP: f32 = 1.5;
    let count = text.chars().count();
    let width: f32 =
        text.chars().map(|c| glyph(c).1).sum::<f32>() + GAP * count.saturating_sub(1) as f32;
    // 两个字母时放大到约 11 像素宽；三个（C++、ETS）时宽度一样，字小一点。
    let scale = (11.0 / width).min(1.3);
    let (left, top) = (cx - width * scale / 2.0, cy - 3.0 * scale);
    let mut x = 0.0;
    let mut out = Strokes::new();
    for (paths, w) in text.chars().map(glyph) {
        for path in paths {
            for pair in path.windows(2) {
                let p = |(px, py): (f32, f32)| (left + (x + px) * scale, top + py * scale);
                let (a, b) = (p(pair[0]), p(pair[1]));
                out.push(Stroke::Line(a.0, a.1, b.0, b.1));
            }
        }
        x += w + GAP;
    }
    out
}

/// [`monogram`] 最多的笔画数：「RB」的 18 笔，留些余量。
const MONOGRAM_STROKES: usize = 24;
