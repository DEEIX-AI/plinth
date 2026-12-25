//! 界面文本的基线对齐、绘制、截断与横向渐隐辅助函数。

use super::*;

/// 返回文本在 `rect` 内垂直居中时的基线 y 坐标（逻辑像素，取整）。
pub(in crate::view) fn baseline_in(rect: Rect, ascent: f32, descent: f32) -> f32 {
    (rect.y + (rect.h - (ascent + descent)) / 2.0 + ascent).round()
}

/// 返回字号为 `size` 的界面文本的视觉中心在基线上方的高度（逻辑像素）。
///
/// 视觉中心取小写字母中心与大写字母中心的中点，即（x 高度 + 大写高度）÷ 4。按字体的升降部
/// 高度居中时，界面字体的下沿比上沿短，小写字母比行的中心低约 1 像素，与按几何中心放置的
/// 关闭按钮、行底色不对齐；按视觉中心居中后，文字、图标和按钮的垂直位置一致。
pub(in crate::view) fn optical_center(app: &App, size: f32) -> f32 {
    let k = size / app.fonts.ui;
    (app.metrics.ui.x_height + app.metrics.ui.cap_height) * k / 4.0
}

/// 返回字号为 `size` 的界面文本在 `row` 内垂直居中时的基线 y 坐标（逻辑像素，取整）。
pub(in crate::view) fn ui_baseline(app: &App, row: Rect, size: f32) -> f32 {
    (row.y + row.h / 2.0 + optical_center(app, size)).round()
}

/// 返回与 `row` 内字号为 `size` 的界面文本对齐的图标中心 y 坐标（逻辑像素）：文本的视觉中心，
/// 与行的垂直中心只差基线取整的不到半个像素。
///
/// 结果取整到 0.5 逻辑像素：缩放倍数为 2 时，结果落在整数物理像素上，线条边缘清晰。
pub(in crate::view) fn icon_center_y(app: &App, row: Rect, size: f32) -> f32 {
    let center = ui_baseline(app, row, size) - optical_center(app, size);
    (center * 2.0).round() / 2.0
}

/// 返回与 `row` 内界面文本 `text` 对齐的图标中心 y 坐标（逻辑像素）：含全角字符时对齐汉字的
/// 视觉中心，即大写字母高度的一半；否则与 [`icon_center_y`] 相同。
pub(in crate::view) fn text_icon_center_y(app: &App, row: Rect, size: f32, text: &str) -> f32 {
    let wide = |c: char| plinth_core::text::char_cells(c, 0, 1) > 1;
    if !text.chars().any(wide) {
        return icon_center_y(app, row, size);
    }
    let k = size / app.fonts.ui;
    let center = ui_baseline(app, row, size) - app.metrics.ui.cap_height * k / 2.0;
    (center * 2.0).round() / 2.0
}

/// 在 `row` 内垂直居中绘制一段字号为 `size` 的界面文本，返回文本末尾的 x 坐标。
///
/// `(x, row)` 为文本起点的 x 和所在的行；超出 `clip` 的部分不绘制。
pub(in crate::view) fn label(
    frame: &mut Frame<'_>,
    app: &App,
    size: f32,
    (x, row): (f32, Rect),
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    let baseline = ui_baseline(app, row, size);
    frame.text(FontKind::Ui, size, x, baseline, text, color, clip)
}

/// Text slice paired with ascending character indices to highlight.
#[derive(Clone, Copy)]
pub(in crate::view) struct MarkedText<'a> {
    pub text: &'a str,
    pub marked: &'a [usize],
}

/// 与 [`label`] 相同，但把 `marked.marked` 中的字符（字符下标，升序）用强调色绘制。
///
/// 用于在快速打开和命令面板中标出查询命中的字符。文本按是否命中分成若干段依次绘制；界面
/// 字体不做字距调整，段与段之间没有可见间隙。
pub(in crate::view) fn marked_label(
    frame: &mut Frame<'_>,
    app: &App,
    size: f32,
    (x, row): (f32, Rect),
    marked: MarkedText<'_>,
    color: Color,
    clip: Rect,
) -> f32 {
    let MarkedText { text, marked } = marked;
    let accent = app.palette.accent;
    let (mut x, mut start, mut on) = (x, 0, false);
    for (i, (at, _)) in text.char_indices().enumerate() {
        let hit = marked.binary_search(&i).is_ok();
        if hit != on {
            if at > start {
                let c = if on { accent } else { color };
                x = label(frame, app, size, (x, row), &text[start..at], c, clip);
            }
            (start, on) = (at, hit);
        }
    }
    let c = if on { accent } else { color };
    label(frame, app, size, (x, row), &text[start..], c, clip)
}

/// 在 `rect` 内垂直居中绘制一段字号为 `size`、没有小写字母的界面文本，返回文本末尾的 x 坐标。
///
/// 用于独自放在小框里的快捷键（⌘⇧F）、项目首字母、数字：按大写字母的高度居中（数字与大写字母
/// 等高）。[`label`] 的视觉中心计入了小写字母的中心，此类文本按其居中会偏高约半个像素。
/// 在一行内与普通文字并列的文本（状态栏、查找条的计数）仍用 [`label`]，与普通文字共用基线。
///
/// 含中日韩文字的文本（「双击」、姓名首字）按 [`label`] 的视觉中心居中：这些字的中心低于大写
/// 字母的中心，按大写字母高度居中会偏低约 1 像素。
pub(in crate::view) fn caps_label(
    frame: &mut Frame<'_>,
    app: &App,
    size: f32,
    (x, rect): (f32, Rect),
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    // U+2E80 起是中日韩部首、假名、表意文字和谚文；快捷键符号（⌘、⇧、→）都在它之前。
    let baseline = if text.chars().any(|c| c >= '\u{2E80}') {
        ui_baseline(app, rect, size)
    } else {
        let cap = app.metrics.ui.cap_height * size / app.fonts.ui;
        (rect.y + rect.h / 2.0 + cap / 2.0).round()
    };
    frame.text(FontKind::Ui, size, x, baseline, text, color, clip)
}

/// 在 `row` 内按正文字号垂直居中绘制一段界面文本，返回文本末尾的 x 坐标。
pub(in crate::view) fn ui_text(
    frame: &mut Frame<'_>,
    app: &App,
    x: f32,
    row: Rect,
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    label(frame, app, app.fonts.ui, (x, row), text, color, clip)
}

/// 与 [`ui_text`] 相同，文字倾斜；用于预览标签的名称。
pub(in crate::view) fn ui_text_italic(
    frame: &mut Frame<'_>,
    app: &App,
    x: f32,
    row: Rect,
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    let size = app.fonts.ui;
    let baseline = ui_baseline(app, row, size);
    let italic = Faux {
        italic: true,
        ..Faux::default()
    };
    frame.text_faux(FontKind::Ui, italic, size, x, baseline, text, color, clip)
}

/// 在 `row` 内按小字号垂直居中绘制一段界面文本，返回文本末尾的 x 坐标。
pub(in crate::view) fn ui_text_small(
    frame: &mut Frame<'_>,
    app: &App,
    x: f32,
    row: Rect,
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    label(frame, app, app.fonts.ui_small, (x, row), text, color, clip)
}

/// 把字号为 `size` 的界面文本截短到 `max`（逻辑像素）以内，超出时从末尾截断并接上「…」。
///
/// 保留开头部分，「…」前不留空白。项目名、分支名、提交说明按开头辨认，保留开头即可识别条目。
pub(in crate::view) fn truncate_end<'a>(
    frame: &mut Frame<'_>,
    text: &'a str,
    size: f32,
    max: f32,
) -> Cow<'a, str> {
    fit(frame, text, size, max, false)
}

/// 把字号为 `size` 的界面文本截短到 `max`（逻辑像素）以内，超出时从中间截断，保留开头和
/// 结尾（例如文件扩展名）。
pub(in crate::view) fn ellipsize<'a>(
    frame: &mut Frame<'_>,
    text: &'a str,
    size: f32,
    max: f32,
) -> Cow<'a, str> {
    fit(frame, text, size, max, true)
}

/// 把最近目录的上级目录 `parent` 截短到 `max`（逻辑像素）宽以内，字号为 `size`。
///
/// 另有同名目录时从开头逐级截去，至少保留区分各同名目录的末尾一段（见 [`Parent::keep`]），
/// 写成 `…/a/src`；这一段也放不下时截去它的末尾。其余情况从中间截短。
pub(in crate::view) fn fit_parent<'a>(
    frame: &mut Frame<'_>,
    parent: &'a Parent,
    size: f32,
    max: f32,
) -> Cow<'a, str> {
    let text = parent.text.as_str();
    if frame.measure(FontKind::Ui, size, text) <= max {
        return Cow::Borrowed(text);
    }
    let Some(keep) = parent.keep.filter(|&keep| keep > 0) else {
        return ellipsize(frame, text, size, max);
    };
    let cuts = text.match_indices(['/', '\\']).map(|(i, _)| i);
    for cut in cuts.take_while(|&cut| cut < keep) {
        let short = format!("…{}", &text[cut..]);
        if frame.measure(FontKind::Ui, size, &short) <= max {
            return Cow::Owned(short);
        }
    }
    let short = format!("…{}", &text[keep - 1..]);
    Cow::Owned(truncate_end(frame, &short, size, max).into_owned())
}

/// 把路径 `path` 截短到 `max`（逻辑像素）宽以内，返回截短后的文本。
///
/// 先截短目录部分（从中间截），文件名保持完整；文件名本身放不下时对整个路径从中间截短。
pub(in crate::view) fn shorten_path<'a>(
    frame: &mut Frame<'_>,
    path: &'a str,
    size: f32,
    max: f32,
) -> Cow<'a, str> {
    if frame.measure(FontKind::Ui, size, path) <= max {
        return Cow::Borrowed(path);
    }
    let Some(slash) = path.rfind('/') else {
        return ellipsize(frame, path, size, max);
    };
    let (dir, file) = path.split_at(slash + 1);
    let room = max - frame.measure(FontKind::Ui, size, file);
    // 目录部分至少需要显示开头两个字和「…」；可用宽度更小时无法辨认目录，改为截短整个路径。
    if room < frame.measure(FontKind::Ui, size, "/…") * 2.0 {
        return ellipsize(frame, path, size, max);
    }
    Cow::Owned(format!("{}{file}", ellipsize(frame, dir, size, room)))
}

pub(in crate::view) fn fit<'a>(
    frame: &mut Frame<'_>,
    text: &'a str,
    size: f32,
    max: f32,
    middle: bool,
) -> Cow<'a, str> {
    crate::layout::fit_text(text, max, middle, |s| frame.measure(FontKind::Ui, size, s))
}

/// 绘制横向渐隐：从 `rect` 一端的 `color` 渐变到另一端的透明。
///
/// `opaque_left` 为真时左端不透明、右端透明，否则相反。逐列绘制 1 逻辑像素宽的竖条，不透明度
/// 按平方曲线变化，中段变化更快。
pub(in crate::view) fn fade(frame: &mut Frame<'_>, rect: Rect, color: Color, opaque_left: bool) {
    let steps = rect.w.round().max(1.0) as usize;

    for i in 0..steps {
        let t = (i as f32 + 0.5) / steps as f32;
        let a = if opaque_left { 1.0 - t } else { t };
        let strip = Rect::new(rect.x + i as f32, rect.y, 1.0, rect.h);
        frame.rect(strip, color.alpha(color.a * a * a));
    }
}
