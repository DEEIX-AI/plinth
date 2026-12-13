//! 状态栏绘制。
//!
//! 写作模式下采用右下角离边悬浮的极细微胶囊（Plinth 风格）：全圆角、1 px 极细轮廓线、
//! 更轻小的排印字号，并以小图标承载可配置的创建/编辑日期及字数/行数/阅读时长。
//! 传统多标签与单行工作台模式下保留完整底栏、路径面包屑及只读/设置按钮。

use plinth_core::Lines;
use plinth_i18n::t;

use super::*;
use crate::app::{StatusEntry, StatusItem, StatusKey, StatusMotion, StatusRow, indent_label};
use crate::icons::{Direction, LucideIcon};

/// 路径中相邻两段文字之间的距离（逻辑像素），箭头绘制在正中。
const CRUMB_GAP: f32 = 22.0;

/// 传统底栏右侧相邻两项之间的距离（逻辑像素）。
const STATUS_GAP: f32 = 15.0;

/// 写作模式右下角微胶囊相邻两项之间的距离（逻辑像素）。
const WRITING_STATUS_GAP: f32 = 11.0;

/// 写作模式右下角悬浮微胶囊高度、左右内边距与距窗口右/底边留白（逻辑像素）。
const PILL_H: f32 = 20.0;
const PILL_PAD_X: f32 = 11.0;
const PILL_MARGIN_R: f32 = 10.0;
const PILL_MARGIN_B: f32 = 4.0;

/// 创建/编辑日期前缀小图标所占宽度（逻辑像素）：10 px 图标 + 3.5 px 间距。
pub(in crate::view) const DATE_ICON_W: f32 = 13.5;

/// 路径中一段的底色在文字两侧各超出的宽度（逻辑像素）。
///
/// 箭头半宽约 2.4 逻辑像素（`6.5 / 4 + 1.5 / 2`：箭头尺寸 6.5 的四分之一加半个笔宽），因此
/// 底色与相邻箭头之间还留有约 3.6 逻辑像素的间隙（`CRUMB_GAP / 2 - CRUMB_PAD - 2.4`）。
const CRUMB_PAD: f32 = 5.0;

/// 写作模式状态栏微排印字号（逻辑像素）：比正文辅助文字轻一档，兼顾易读与克制感。
pub(in crate::view) fn writing_status_font_size(app: &App) -> f32 {
    (app.fonts.ui_small - 1.0).max(10.0)
}

/// 在 `pill` 区域绘制 Plinth 风格的悬浮微胶囊（全圆角 + 1 px 极细轮廓线）。
pub(in crate::view) fn draw_status_pill(
    frame: &mut Frame<'_>,
    p: &Palette,
    pill: Rect,
    clip: Rect,
) {
    let r = (pill.h / 2.0).min(pill.w / 2.0);
    let draw_clip = pill.intersect(clip);
    if draw_clip.w <= 0.0 || draw_clip.h <= 0.0 {
        return;
    }
    frame.rect_clipped(pill, p.secondary_bg(), r, draw_clip);
    let outline = icons::rounded_outline(
        pill.x + 0.5,
        pill.y + 0.5,
        (pill.w - 1.0).max(0.0),
        (pill.h - 1.0).max(0.0),
        (r - 0.5).max(0.5),
    );
    frame.stroke(&outline, 1.0, p.chrome_border(), draw_clip);
}

/// 文档组的项，按从左到右的顺序。
const DOCUMENT: &[StatusKey] = &[
    StatusKey::WorkspaceInfo,
    StatusKey::SaveState,
    StatusKey::CreatedDate,
    StatusKey::ModifiedDate,
    StatusKey::Words,
    StatusKey::Lines,
    StatusKey::ReadTime,
    StatusKey::Backlinks,
    StatusKey::Zoom,
    StatusKey::Position,
    StatusKey::LineEnding,
    StatusKey::Encoding,
    StatusKey::Indent,
    StatusKey::Language,
];

/// 图片预览组的项，按从左到右的顺序。
const PICTURE: &[StatusKey] = &[
    StatusKey::PictureMissing,
    StatusKey::PictureSize,
    StatusKey::PictureFile,
    StatusKey::PictureFormat,
];

/// PDF 预览组的项。
const PDF: &[StatusKey] = &[StatusKey::PdfPage];

/// 更新按钮中图标所占的宽度（逻辑像素）：直径 11 的图标，加上与文字之间的间距。
const UPDATE_ICON: f32 = 16.0;

/// 更新失败时按钮的底色：出错色的不透明度，悬停时为第二个值。
///
/// 取 0.18：与搜索面板中将被替换的文字的底色相同，红字在上面清楚可读。
const UPDATE_ERROR_TINT: (f32, f32) = (0.18, 0.27);

/// 分支图标的线条超出内容左边的最大距离（逻辑像素，经验值），裁剪时为其留出余量。
const ICON_OVERHANG: f32 = 2.0;

/// 按给定字号 `size` 测量一组状态项并同步进 [`StatusMotion`]。
fn sync_group(
    frame: &mut Frame<'_>,
    motion: &mut StatusMotion,
    animate: bool,
    group: &[StatusKey],
    entries: Vec<(StatusKey, String, Option<StatusItem>)>,
    size: f32,
) -> Vec<StatusRow> {
    // 占用宽度按最宽的数字计算每一位数字：光标移动时位数不变，宽度也不变。
    let widest = ('0'..='9')
        .map(|digit| {
            (
                frame.measure(FontKind::Ui, size, digit.encode_utf8(&mut [0; 4])),
                digit,
            )
        })
        .fold((0.0, '0'), |a, b| if b.0 > a.0 { b } else { a })
        .1;
    let entries = entries
        .into_iter()
        .map(|(key, text, item)| {
            let extra = match key {
                StatusKey::Update => UPDATE_ICON,
                StatusKey::CreatedDate | StatusKey::ModifiedDate => DATE_ICON_W,
                _ => 0.0,
            };
            // 下载的百分比按「100%」计宽：从个位数涨到 100 时按钮不变宽。
            let stable: String = if key == StatusKey::Update && text.ends_with('%') {
                format!("{widest}{widest}{widest}%")
            } else {
                text.chars()
                    .map(|c| if c.is_ascii_digit() { widest } else { c })
                    .collect()
            };
            StatusEntry {
                key,
                content: frame.measure(FontKind::Ui, size, &text) + extra,
                width: frame.measure(FontKind::Ui, size, &stable) + extra,
                text,
                item,
            }
        })
        .collect();
    motion.sync(group, entries, animate)
}

/// 绘制已同步的一组状态栏项（从 `right` 起向左排版）并收集可点击命中区域。
#[allow(clippy::too_many_arguments)]
fn draw_synced_group(
    frame: &mut Frame<'_>,
    app: &App,
    rows: &[StatusRow],
    size: f32,
    gap: f32,
    opacity: f32,
    bar: Rect,
    right: &mut f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    let p = &app.palette;
    for row in rows.iter().rev() {
        let w = row.width;
        *right -= w;
        let pad_y = if bar.h <= PILL_H + 0.5 { 2.0 } else { 4.0 };
        let pill = Rect::new(
            *right - CRUMB_PAD,
            bar.y + pad_y,
            w + 2.0 * CRUMB_PAD,
            (bar.h - pad_y * 2.0).max(0.0),
        );
        // 更新按钮一直铺着底色，出现、消失时随宽度伸缩、随文字淡入淡出；图标在左端。
        if row.key == StatusKey::Update
            && let Some(button) = update_button(app)
        {
            let hovered =
                row.item.is_some() && app.pointer.hover == Hover::Status(StatusItem::Update);
            let (fill, ink) = button.colors(p, hovered);
            let alpha = row.alpha.max(row.previous.as_ref().map_or(0.0, |f| f.2)) * opacity;
            frame.rect_clipped(pill, fill.alpha(fill.a * alpha), RADIUS_ROW, bar);
            let clip = bar.intersect(pill);
            let center = (*right + UPDATE_ICON / 2.0 - 2.5, bar.y + bar.h / 2.0);
            button.draw_icon(frame, center, ink.alpha(ink.a * row.alpha * opacity), clip);
            if let Some(item) = row.item.filter(|_| opacity >= 1.0) {
                hits.push((pill, item));
            }
        } else if let Some(item) = row.item.filter(|_| opacity >= 1.0) {
            // 可点击项与路径各段的样式相同：悬停时铺按钮底色，菜单打开时显示为按下状态。
            draw_button(
                frame,
                p,
                pill,
                bar,
                app.pointer.hover == Hover::Status(item),
                app.overlays.menu_button == Some(MenuButton::Status(item)),
            );
            hits.push((pill, item));
        }
        // 内容靠右对齐（更新按钮除外，见下）。宽度过渡途中内容可能宽于占用宽度，超出部分不绘制，
        // 以免与左侧的项重叠。裁剪范围向左多留 `ICON_OVERHANG`：图标线条略超出内容的左边。
        let clip = bar.intersect(Rect::new(
            *right - ICON_OVERHANG,
            bar.y,
            w + ICON_OVERHANG,
            bar.h,
        ));
        let start = |content: f32| {
            if row.key == StatusKey::Update {
                *right
            } else {
                *right + w - content
            }
        };
        if let Some((text, content, alpha)) = &row.previous {
            let x = start(*content);
            draw_content(
                frame,
                app,
                x,
                size,
                bar,
                clip,
                text,
                row.key,
                alpha * opacity,
            );
        }
        let (text, content) = &row.text;
        let x = start(*content);
        draw_content(
            frame,
            app,
            x,
            size,
            bar,
            clip,
            text,
            row.key,
            row.alpha * opacity,
        );
        *right -= gap * row.share;
    }
}

/// 从 `right` 起向左绘制状态栏右侧的一组项，并把可点击项的命中区域追加到 `hits`。
#[allow(clippy::too_many_arguments)]
fn draw_group(
    frame: &mut Frame<'_>,
    app: &App,
    motion: &mut StatusMotion,
    animate: bool,
    group: &[StatusKey],
    entries: Vec<(StatusKey, String, Option<StatusItem>)>,
    opacity: f32,
    bar: Rect,
    right: &mut f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    let size = app.fonts.ui_small;
    let rows = sync_group(frame, motion, animate, group, entries, size);
    draw_synced_group(
        frame, app, &rows, size, STATUS_GAP, opacity, bar, right, hits,
    );
}

/// 在 `x` 处以字号 `size` 绘制 `key` 一项的内容，不透明度为 `alpha`，超出 `clip` 的部分不绘制。
#[allow(clippy::too_many_arguments)]
fn draw_content(
    frame: &mut Frame<'_>,
    app: &App,
    x: f32,
    size: f32,
    bar: Rect,
    clip: Rect,
    text: &str,
    key: StatusKey,
    alpha: f32,
) {
    if alpha <= 0.0 {
        return;
    }
    let p = &app.palette;
    let fade = |c: Color| c.alpha(c.a * alpha);
    let hovered = app.pointer.hover == Hover::Status(StatusItem::Update);
    let ink = match update_button(app).filter(|_| key == StatusKey::Update) {
        Some(button) => button.colors(p, hovered).1,
        None => p.text_muted,
    };
    let icon_w = match key {
        StatusKey::Update => UPDATE_ICON,
        StatusKey::CreatedDate => {
            let cy = text_icon_center_y(app, bar, size, text);
            icons::lucide(
                frame,
                LucideIcon::Calendar,
                (x + 5.0, cy),
                10.0,
                fade(p.text_dim),
                clip,
            );
            DATE_ICON_W
        }
        StatusKey::ModifiedDate => {
            let cy = text_icon_center_y(app, bar, size, text);
            icons::lucide(
                frame,
                LucideIcon::Pencil,
                (x + 5.0, cy),
                10.0,
                fade(p.text_dim),
                clip,
            );
            DATE_ICON_W
        }
        _ => 0.0,
    };
    label(frame, app, size, (x + icon_w, bar), text, fade(ink), clip);
}

/// 状态栏上的更新按钮：按钮上写着点了会做什么，版本号、进度的细节和失败的原因在悬停提示里。
struct UpdateButton {
    /// 按钮左端的图标。
    icon: UpdateIcon,
    /// 按钮上的文字。
    label: String,
}

/// 更新按钮的图标，表示更新进行到哪一步。
#[derive(Clone, Copy, PartialEq, Eq)]
enum UpdateIcon {
    /// 找到了新版本，点了下载安装（macOS 上打开 Sparkle 的更新窗口）。
    Download,
    /// 正在下载，已下载的百分比。
    Progress(u8),
    /// 已经装好（Windows 上为已下载），点了重新启动。
    Restart,
    /// 下载或安装失败，点了重试。
    Retry,
}

impl UpdateButton {
    /// 返回按钮的底色和文字、图标的颜色；`hovered` 为鼠标是否在按钮上。
    ///
    /// 平时铺淡强调色，不和代码抢注意力；只有「重新启动」铺满强调色：更新要等这一步才完成。
    /// 「更新」悬停时也铺满，表示可以点；失败时铺淡的出错色（[`UPDATE_ERROR_TINT`]）。
    fn colors(&self, p: &Palette, hovered: bool) -> (Color, Color) {
        match self.icon {
            UpdateIcon::Restart => (p.accent_fill, p.text_on_accent),
            UpdateIcon::Download if hovered => (p.accent_fill, p.text_on_accent),
            UpdateIcon::Retry => {
                let (rest, hover) = UPDATE_ERROR_TINT;
                (p.error.alpha(if hovered { hover } else { rest }), p.error)
            }
            UpdateIcon::Download | UpdateIcon::Progress(_) => (p.selected, p.accent),
        }
    }

    /// 以 `center` 为中心、用 `color` 绘制按钮的图标。
    fn draw_icon(&self, frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
        match self.icon {
            UpdateIcon::Download => icons::download(frame, center, color, clip),
            UpdateIcon::Progress(percent) => {
                let track = color.alpha(color.a * 0.3);
                let fraction = f32::from(percent) / 100.0;
                icons::progress_ring(frame, center, fraction, color, track, clip);
            }
            UpdateIcon::Restart => icons::refresh(frame, center, color, clip),
            UpdateIcon::Retry => icons::warning(frame, center, color, clip),
        }
    }
}

/// 返回状态栏上的更新按钮；后台检查没有找到新版本时为 `None`。
///
/// macOS 上下载、安装和重新启动都在 Sparkle 的窗口里进行，按钮一直是「更新」。
fn update_button(app: &App) -> Option<UpdateButton> {
    use crate::plinth::UpdateState;
    app.link.shared.update.borrow().as_ref()?;
    let (icon, label) = match &*app.link.shared.update_state.borrow() {
        UpdateState::Downloading(_, percent) => {
            (UpdateIcon::Progress(*percent), format!("{percent}%"))
        }
        UpdateState::Ready(_) => (
            UpdateIcon::Restart,
            t!("workspace-status-update-restart").to_owned(),
        ),
        UpdateState::InstallFailed(_) => (
            UpdateIcon::Retry,
            t!("workspace-status-update-retry").to_owned(),
        ),
        _ => (
            UpdateIcon::Download,
            t!("workspace-status-update").to_owned(),
        ),
    };
    Some(UpdateButton { icon, label })
}

/// 找到新版本 `version` 时的说明：不由应用自己更新的安装写明从哪里取得。
fn found_text(version: &str) -> String {
    #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
    {
        use crate::updates::Delivery;
        match crate::updates::delivery() {
            Some(Delivery::Download) => {
                return t!("settings-updates-found-download", version = version);
            }
            Some(Delivery::Pacman) => {
                return t!("settings-updates-found-pacman", version = version);
            }
            Some(Delivery::Scoop) => {
                return t!("settings-updates-found-scoop", version = version);
            }
            _ => {}
        }
    }
    t!("settings-updates-found", version = version)
}

/// 「关于」页「更新」一行下方的状态文字和颜色；也是状态栏更新按钮的悬停提示（见
/// [`update_tooltip`]）。
pub(in crate::view) fn update_status(app: &App) -> (String, Color) {
    use crate::plinth::UpdateState;
    let p = &{ app.palette };
    match &*app.link.shared.update_state.borrow() {
        UpdateState::Off => (t!("settings-updates-off").to_owned(), p.text_muted),
        UpdateState::Idle => (t!("settings-updates-idle").to_owned(), p.text_muted),
        UpdateState::Checking => (t!("settings-updates-checking").to_owned(), p.text_muted),
        UpdateState::Latest => (t!("settings-updates-latest").to_owned(), p.text_muted),
        UpdateState::Found(version) => (found_text(version), p.accent),
        UpdateState::Failed(None) => (t!("settings-updates-failed").to_owned(), p.text_muted),
        UpdateState::Failed(Some(failure)) => (
            t!(
                "settings-updates-failed-because",
                reason = failure.message()
            ),
            p.text_muted,
        ),
        UpdateState::Downloading(version, percent) => (
            t!(
                "settings-updates-downloading",
                version = version.as_str(),
                percent = *percent
            ),
            p.text_muted,
        ),
        UpdateState::Ready(version) => (
            t!("settings-updates-ready", version = version.as_str()),
            p.accent,
        ),
        UpdateState::InstallFailed(error) => (
            t!("settings-updates-install-failed", error = error.as_str()),
            p.error,
        ),
    }
}

/// 返回更新按钮的悬停提示：与「关于」页的更新状态相同，写明版本号、进度或失败的原因。
///
/// 找到新版本后再次检查失败时，按钮仍是「更新」，提示仍写找到的版本。
pub(in crate::view) fn update_tooltip(app: &App) -> Option<String> {
    use crate::plinth::UpdateState;
    let version = app.link.shared.update.borrow().clone()?;
    let tip = match &*app.link.shared.update_state.borrow() {
        UpdateState::Downloading(..) | UpdateState::Ready(_) | UpdateState::InstallFailed(_) => {
            return Some(update_status(app).0);
        }
        _ => t!("settings-updates-found", version = version.as_str()),
    };
    Some(tip)
}

/// 格式化字数（有选区时包含选中字数）。
fn word_count_label(total: usize, selected: usize, unit: plinth_config::WordCountUnit) -> String {
    match (unit, selected) {
        (plinth_config::WordCountUnit::Words, 0) => t!("workspace-status-words", count = total),
        (plinth_config::WordCountUnit::Words, n) => t!(
            "workspace-status-words-selected",
            selected = n,
            count = total
        ),
        (
            plinth_config::WordCountUnit::Characters
            | plinth_config::WordCountUnit::CharactersWithSpaces,
            0,
        ) => t!("workspace-status-chars", count = total),
        (
            plinth_config::WordCountUnit::Characters
            | plinth_config::WordCountUnit::CharactersWithSpaces,
            n,
        ) => t!(
            "workspace-status-chars-selected",
            selected = n,
            count = total
        ),
    }
}

/// 生成 Markdown 文档直接显示在状态栏上的字数、行数与预计阅读时间条目。
fn markdown_stats_entries(
    doc: &plinth_editor::Document,
    total: usize,
    selected: usize,
    read_words: usize,
    unit: plinth_config::WordCountUnit,
) -> [(StatusKey, String, Option<StatusItem>); 3] {
    let lines = doc.text().line_count();
    let minutes = crate::app::status::words::reading_minutes(read_words);
    [
        (
            StatusKey::Words,
            word_count_label(total, selected, unit),
            Some(StatusItem::Words),
        ),
        (
            StatusKey::Lines,
            t!("workspace-status-lines", count = lines),
            None,
        ),
        (
            StatusKey::ReadTime,
            t!("workspace-status-read-time", minutes = minutes),
            None,
        ),
    ]
}

/// 格式化光标位置或选中字符信息。
fn format_position(doc: &plinth_editor::Document) -> String {
    let (line, col) = doc.text().pos_to_line_col(doc.selection.head);
    let selected = doc.selection.to() - doc.selection.from();
    let extra = doc.extra_selections();
    if extra.is_empty() {
        match selected {
            0 => format!("{}:{}", line + 1, col + 1),
            n => t!(
                "workspace-status-position-selected",
                position = format!("{}:{}", line + 1, col + 1),
                count = n
            ),
        }
    } else {
        // 多光标：显示选区个数和一共选中的字符数。
        let count = extra.len() + 1;
        match selected + doc.extra_selected_chars() {
            0 => t!("workspace-status-selections", count = count),
            n => t!(
                "workspace-status-selections-chars",
                count = count,
                chars = n
            ),
        }
    }
}

/// 返回文档当前的保存 / 编辑状态文案。
fn document_save_state(app: &App, doc: &plinth_editor::Document) -> Option<String> {
    if app.saving(doc.id) {
        Some(t!("workspace-status-saving").to_owned())
    } else if doc.is_dirty() {
        let label = if app.effective_auto_save() == plinth_config::AutoSave::Off {
            t!("workspace-status-unsaved")
        } else {
            t!("workspace-status-editing")
        };
        Some(label.to_owned())
    } else if app.saved_notice_visible(doc.id) {
        Some(t!("workspace-status-saved").to_owned())
    } else {
        None
    }
}

/// 写作工作区模式下的状态栏右侧文档 / 工作区条目。
fn writing_status_entries(
    app: &App,
    active_doc: Option<&plinth_editor::Document>,
    created_date: Option<String>,
    modified_date: Option<String>,
) -> Vec<(StatusKey, String, Option<StatusItem>)> {
    let Some(doc) = active_doc.filter(|d| d.edits_text() && !d.is_pending()) else {
        if app.library_shown() {
            let cards = &app.library.cards;
            let folders = cards
                .iter()
                .filter(|card| {
                    matches!(
                        card.content,
                        crate::app::workspace::library::CardContent::Folder(_)
                    )
                })
                .count();
            let notes = cards.len() - folders;
            let label = match (folders, notes) {
                (f, n) if f > 0 && n > 0 => format!(
                    "{} · {}",
                    t!("workspace-status-library-folders", count = f),
                    t!("workspace-status-library-notes", count = n),
                ),
                (_, n) if n > 0 => t!("workspace-status-library-notes", count = n),
                (f, _) if f > 0 => t!("workspace-status-library-folders", count = f),
                _ => t!("workspace-breadcrumb-empty").to_owned(),
            };
            return vec![(StatusKey::WorkspaceInfo, label, None)];
        }
        if active_doc.is_none() {
            return vec![(
                StatusKey::WorkspaceInfo,
                t!("workspace-status-no-document").to_owned(),
                None,
            )];
        }
        return Vec::new();
    };

    let mut items = Vec::new();
    if let Some(state) = document_save_state(app, doc) {
        items.push((StatusKey::SaveState, state, None));
    }
    if doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown) {
        if app.status_bar_show_created()
            && let Some(date) = created_date
        {
            items.push((StatusKey::CreatedDate, date, None));
        }
        if app.status_bar_show_modified()
            && let Some(date) = modified_date
        {
            items.push((StatusKey::ModifiedDate, date, None));
        }
        if let Some((total, selected)) = app.word_count() {
            let read_words = app.read_word_count().unwrap_or(total);
            let [words, lines, read_time] =
                markdown_stats_entries(doc, total, selected, read_words, app.word_count_unit());
            if app.status_bar_show_words() {
                items.push(words);
            }
            if app.status_bar_show_lines() {
                items.push(lines);
            }
            if app.status_bar_show_read_time() {
                items.push(read_time);
            }
        }
        if let Some(count) = app.active_backlink_count().filter(|&n| n > 0) {
            items.push((
                StatusKey::Backlinks,
                t!("workspace-status-backlinks", count = count),
                Some(StatusItem::Backlinks),
            ));
        }
        let zoom = app.config.ui_zoom.unwrap_or(100);
        if zoom != 100 {
            items.push((StatusKey::Zoom, format!("{zoom}%"), Some(StatusItem::Zoom)));
        }
        return items;
    }

    let clickable = |item| doc.title.is_none().then_some(item);
    items.push((StatusKey::Position, format_position(doc), None));
    items.push((
        StatusKey::Encoding,
        doc.encoding.label().to_owned(),
        clickable(StatusItem::Encoding),
    ));
    items.push((
        StatusKey::Language,
        doc.highlighter.language().name.to_owned(),
        clickable(StatusItem::Language),
    ));
    items
}

/// 传统多标签模式下的状态栏右侧文档条目。
fn legacy_status_entries(
    app: &App,
    doc: &plinth_editor::Document,
) -> Vec<(StatusKey, String, Option<StatusItem>)> {
    let language = doc.highlighter.language();
    let indent = indent_label(doc.indent(), doc.tab_width(app.editor.tab_width));
    // 仅供查看的标签（格式化输出）没有可修改的缩进、行尾和编码。
    let clickable = |item| doc.title.is_none().then_some(item);

    let mut items = Vec::new();
    if let Some(state) = document_save_state(app, doc) {
        items.push((StatusKey::SaveState, state, None));
    }
    if let Some((total, selected)) = app.word_count() {
        let read_words = app.read_word_count().unwrap_or(total);
        items.extend(markdown_stats_entries(
            doc,
            total,
            selected,
            read_words,
            app.word_count_unit(),
        ));
    }
    items.extend([
        (StatusKey::Position, format_position(doc), None),
        (
            StatusKey::LineEnding,
            doc.line_ending.label().to_owned(),
            clickable(StatusItem::LineEnding),
        ),
        (
            StatusKey::Encoding,
            doc.encoding.label().to_owned(),
            clickable(StatusItem::Encoding),
        ),
        (StatusKey::Indent, indent, clickable(StatusItem::Indent)),
        (
            StatusKey::Language,
            language.name.to_owned(),
            clickable(StatusItem::Language),
        ),
    ]);
    items
}

/// 收集图片/SVG 预览状态项。
fn picture_status_entries(
    active_doc: Option<&plinth_editor::Document>,
) -> Vec<(StatusKey, String, Option<StatusItem>)> {
    let mut items = Vec::new();
    if let Some(picture) = active_doc.and_then(|d| d.picture()) {
        if !picture.missing().is_empty() {
            let features = picture.missing().join(t!("workspace-list-separator"));
            let text = t!("workspace-status-not-shown", features = features);
            items.push((StatusKey::PictureMissing, text, None));
        }
        let size = format!("{} × {}", picture.width, picture.height);
        items.push((StatusKey::PictureSize, size, None));
        let file = plinth_preview::image::size_label(picture.file_size);
        items.push((StatusKey::PictureFile, file, None));
        items.push((StatusKey::PictureFormat, picture.format.to_owned(), None));
    }
    items
}

/// 收集 PDF 预览状态项。
fn pdf_status_entries(app: &App) -> Vec<(StatusKey, String, Option<StatusItem>)> {
    let mut items = Vec::new();
    if !app.library_shown()
        && let Some((page, total)) = app.preview.pdf.page
    {
        let text = t!("preview-pdf-page", page = page + 1, total = total);
        items.push((StatusKey::PdfPage, text, None));
    }
    items
}

/// 测量一组已同步状态行与状态徽标从右向左排版时的总有效内容宽度。
fn measure_dock_extent(groups: &[&[StatusRow]], chips: &[(f32, &str, bool)], gap: f32) -> f32 {
    let mut offset = 0.0;
    let mut max_extent = 0.0;
    for rows in groups {
        for row in rows.iter().rev() {
            offset += row.width;
            if row.width > 0.0 {
                max_extent = offset;
            }
            offset += gap * row.share;
        }
    }
    for &(w, _, _) in chips {
        offset += w;
        if w > 0.0 {
            max_extent = offset;
        }
        offset += gap;
    }
    max_extent
}

/// 绘制写作模式状态栏：无全局底条与通栏分割线，仅在右下角渲染贴边微胶囊浮岛。
fn draw_writing_status(app: &mut App, frame: &mut Frame<'_>, p: &Palette, bar: Rect) {
    // 无缝融合编辑区底色，移除生硬的整条底栏背景与通栏顶线。
    frame.rect(bar, p.editor_bg);

    let active_path = (!app.library_shown())
        .then(|| app.editor.active())
        .flatten()
        .filter(|d| !d.is_pending())
        .and_then(|d| d.path.as_deref())
        .map(std::path::Path::to_path_buf);
    let (created_date, modified_date) = app.active_file_dates(active_path.as_deref());
    if active_path
        .as_deref()
        .is_some_and(plinth_preview::markdown::is_markdown)
        && app.library_root().is_some()
    {
        app.ensure_note_links();
    }

    let animate = app.animate_status();
    let mut motion = std::mem::take(&mut app.status.motion);
    let size = writing_status_font_size(app);
    let active_doc = (!app.library_shown())
        .then(|| app.editor.active())
        .flatten();
    let shown = active_doc.filter(|d| !d.is_pending() && d.edits_text());

    let update_entries = update_button(app)
        .map(|button| vec![(StatusKey::Update, button.label, Some(StatusItem::Update))])
        .unwrap_or_default();
    let update_rows = sync_group(
        frame,
        &mut motion,
        animate,
        &[StatusKey::Update],
        update_entries,
        size,
    );
    let picture_rows = sync_group(
        frame,
        &mut motion,
        animate,
        PICTURE,
        picture_status_entries(active_doc),
        size,
    );
    let pdf_rows = sync_group(
        frame,
        &mut motion,
        animate,
        PDF,
        pdf_status_entries(app),
        size,
    );
    let doc_entries = writing_status_entries(app, active_doc, created_date, modified_date);
    let doc_rows = sync_group(frame, &mut motion, animate, DOCUMENT, doc_entries, size);

    let mut chips: Vec<(f32, &'static str, bool)> = Vec::new();
    if let Some(d) = shown {
        for (active, text, locked) in [
            (d.readonly, t!("workspace-status-readonly"), true),
            (d.is_large(), t!("workspace-status-large-file"), false),
        ] {
            if active {
                let icon_w = if locked { 12.0 } else { 0.0 };
                let w = frame.measure(FontKind::Ui, size, text) + icon_w + 12.0;
                chips.push((w, text, locked));
            }
        }
    }

    let extent = measure_dock_extent(
        &[&update_rows, &picture_rows, &pdf_rows, &doc_rows],
        &chips,
        WRITING_STATUS_GAP,
    );

    let mut status_hits = Vec::new();
    let dock_left = if extent > 0.0 {
        let pill_h = PILL_H.min(bar.h);
        let pill_w = (extent + PILL_PAD_X * 2.0).min((bar.w - PILL_MARGIN_R * 2.0).max(0.0));
        let pill = Rect::new(
            bar.right() - PILL_MARGIN_R - pill_w,
            bar.bottom() - PILL_MARGIN_B.min((bar.h - pill_h) / 2.0).max(0.0) - pill_h,
            pill_w,
            pill_h,
        );
        draw_status_pill(frame, p, pill, bar);

        let mut right = pill.right() - PILL_PAD_X;
        let pill_clip = pill.intersect(bar);
        for rows in [&update_rows, &picture_rows, &pdf_rows, &doc_rows] {
            draw_synced_group(
                frame,
                app,
                rows,
                size,
                WRITING_STATUS_GAP,
                1.0,
                pill,
                &mut right,
                &mut status_hits,
            );
        }
        for (w, text, locked) in chips {
            let chip = Rect::new(right - w, pill.y + 2.0, w, (pill.h - 4.0).max(12.0));
            frame.rect_clipped(chip, p.sidebar_selected(), chip.h / 2.0, pill_clip);
            let icon_w = if locked {
                let cy = icon_center_y(app, chip, size);
                icons::lock(frame, (chip.x + 10.0, cy), p.text_muted, pill_clip);
                12.0
            } else {
                0.0
            };
            label(
                frame,
                app,
                size,
                (chip.x + 6.0 + icon_w, chip),
                text,
                p.text_muted,
                pill_clip,
            );
            right = chip.x - WRITING_STATUS_GAP;
        }
        pill.x
    } else {
        bar.right()
    };

    let left_clip = Rect::new(bar.x, bar.y, (dock_left - 16.0 - bar.x).max(0.0), bar.h);
    let room = left_clip.right() - (bar.x + 14.0);
    if let Some(message) = app.status.message.as_deref()
        && room > 60.0
    {
        let message = ellipsize(frame, message, size, room);
        label(
            frame,
            app,
            size,
            (bar.x + 14.0, bar),
            &message,
            p.status_message,
            left_clip,
        );
    }

    app.status.motion = motion;
    app.hits.status = status_hits;
}

/// 绘制状态栏，并更新路径段和右侧可点击项的命中区域（`StatusState::crumb_hits`、`StatusState::hits`）。
pub(super) fn draw_status(app: &mut App, frame: &mut Frame<'_>) {
    let p = &{ app.palette };
    let bar = app.layout.status;
    if !app.status_bar_shown() {
        return;
    }

    if app.writing_workspace() {
        draw_writing_status(app, frame, p, bar);
        return;
    }

    frame.rect(bar, p.status_bar_bg);
    frame.rect(Rect::new(bar.x, bar.y, bar.w, 1.0), p.chrome_border());
    // 绘制各组时同时读取 `app`，因此过渡状态先移出，绘制结束后恢复。
    let animate = app.animate_status();
    let mut motion = std::mem::take(&mut app.status.motion);

    let doc = app.editor.active();
    let active_doc = (!app.library_shown()).then_some(doc).flatten();
    let shown = active_doc.filter(|d| !d.is_pending() && d.shows_text());

    let mut right = bar.right() - 14.0;
    let mut status_hits = Vec::new();

    {
        let item = StatusItem::Settings;
        let slot = right - icons::SIDEBAR_WIDTH;
        right -= icons::SIDEBAR_WIDTH + STATUS_GAP;
        let pill = Rect::new(
            slot - CRUMB_PAD,
            bar.y + 4.0,
            icons::SIDEBAR_WIDTH + 2.0 * CRUMB_PAD,
            bar.h - 8.0,
        );
        let hovered = app.pointer.hover == Hover::Status(item);
        draw_button(frame, p, pill, bar, hovered, false);
        let center = (slot + icons::SIDEBAR_WIDTH / 2.0, bar.y + bar.h / 2.0);
        let color = if hovered { p.text } else { p.text_muted };
        icons::gear(frame, center, color, bar);
        status_hits.push((pill, item));
    }

    if let Some(doc) = shown.filter(|doc| doc.can_lock()) {
        let item = StatusItem::ReadOnly;
        let slot = right - icons::SIDEBAR_WIDTH;
        right -= icons::SIDEBAR_WIDTH + STATUS_GAP;
        let pill = Rect::new(
            slot - CRUMB_PAD,
            bar.y + 4.0,
            icons::SIDEBAR_WIDTH + 2.0 * CRUMB_PAD,
            bar.h - 8.0,
        );
        let locked = doc.readonly_reason().is_some();
        let hovered = app.pointer.hover == Hover::Status(item);
        let pressed = app.overlays.menu_button == Some(MenuButton::Status(item));
        draw_button(frame, p, pill, bar, hovered || locked, pressed);
        let center = (slot + icons::SIDEBAR_WIDTH / 2.0, bar.y + bar.h / 2.0);
        let color = if locked || hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::status_lock(frame, center, !locked, color, bar);
        status_hits.push((pill, item));
    }

    // 后台检查更新找到了新版本：在右侧控件组左边放一个更新按钮（见 [`update_button`]）。
    let mut items = Vec::new();
    if let Some(button) = update_button(app) {
        items.push((StatusKey::Update, button.label, Some(StatusItem::Update)));
    }
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        &[StatusKey::Update],
        items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    // 图片、SVG 预览：依次显示图片大小（像素）、文件大小、格式，以及 SVG 中未能绘制的特性。
    // 切换源代码与预览的按钮在标签栏右端（`Layout::preview`）。
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        PICTURE,
        picture_status_entries(active_doc),
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    // PDF 预览：视口中线所在的页和总页数。
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        PDF,
        pdf_status_entries(app),
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    let items = if let Some(doc) = shown {
        legacy_status_entries(app, doc)
    } else {
        Vec::new()
    };
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        DOCUMENT,
        items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    if let Some(doc) = shown {
        // 只读和大文件是需要留意的状态，用带底色的小胶囊排在右侧一组的最左边。
        let flags = [
            (doc.readonly, t!("workspace-status-readonly"), true),
            (doc.is_large(), t!("workspace-status-large-file"), false),
        ];

        for (_, text, locked) in flags.into_iter().filter(|(on, ..)| *on) {
            let icon_w = if locked { 13.0 } else { 0.0 };
            let w = frame.measure(FontKind::Ui, app.fonts.ui_small, text) + icon_w + 16.0;
            let chip = Rect::new(right + 8.0 - w, bar.y + 4.0, w, bar.h - 8.0);
            frame.rounded(chip, p.sidebar_selected(), chip.h / 2.0);

            if locked {
                let cy = icon_center_y(app, chip, app.fonts.ui_small);
                icons::lock(frame, (chip.x + 13.0, cy), p.text_muted, bar);
            }

            let x = chip.x + 8.0 + icon_w;
            ui_text_small(frame, app, x, chip, text, p.text_muted, bar);
            right = chip.x - 10.0;
        }
    }

    let left = Rect::new(bar.x, bar.y, (right - 16.0 - bar.x).max(0.0), bar.h);
    let mut x = bar.x + 14.0;
    if doc.is_some() {
        x = draw_crumbs(app, frame, left, left.w / 2.0) + 24.0;
    }

    // 消息放不下时从中间截短；可用宽度不超过 60 逻辑像素时不显示。
    let room = left.right() - x;

    if let Some(message) = app.status.message.as_deref()
        && room > 60.0
    {
        let message = ellipsize(frame, message, app.fonts.ui_small, room);
        ui_text_small(frame, app, x, bar, &message, p.status_message, left);
    }

    app.status.motion = motion;
    app.hits.status = status_hits;
}

/// Draw the current path in its own row and register its clickable segments.
pub(super) fn draw_crumbs(app: &mut App, frame: &mut Frame<'_>, bar: Rect, path_width: f32) -> f32 {
    let p = &{ app.palette };
    let mut x = bar.x + 14.0;
    let mut hits = Vec::new();
    let crumbs = app.crumbs();
    for (i, crumb) in crumbs.iter().enumerate() {
        let name = if crumbs.len() == 1 && crumb.path.is_some() {
            shorten_path(frame, &crumb.name, app.fonts.ui_small, path_width)
        } else {
            Cow::Borrowed(crumb.name.as_str())
        };
        if i > 0 {
            let arrow = (
                x + CRUMB_GAP / 2.0,
                icon_center_y(app, bar, app.fonts.ui_small),
            );
            icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, bar);
            x += CRUMB_GAP;
        }

        if crumb.path.is_some() {
            let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &name);
            let pill = Rect::new(x - CRUMB_PAD, bar.y + 4.0, w + 2.0 * CRUMB_PAD, bar.h - 8.0)
                .intersect(bar);
            if pill.w > 0.0 && pill.h > 0.0 {
                draw_button(
                    frame,
                    p,
                    pill,
                    bar,
                    app.pointer.hover == Hover::Crumb(i),
                    app.overlays.menu_button == Some(MenuButton::Crumb(i)),
                );
                hits.push((pill, i));
            }
        }

        let color = if i + 1 == crumbs.len() {
            p.text
        } else {
            p.text_muted
        };
        x = ui_text_small(frame, app, x, bar, &name, color, bar);
    }

    if let Some(path) = app.key_path() {
        let arrow = (
            x + CRUMB_GAP / 2.0,
            icon_center_y(app, bar, app.fonts.ui_small),
        );
        icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, bar);
        x += CRUMB_GAP;
        let room = (bar.right() - x).max(0.0);
        let path = ellipsize(frame, &path, app.fonts.ui_small, room);
        x = ui_text_small(frame, app, x, bar, &path, p.text_muted, bar);
    }
    app.hits.crumbs = hits;
    x
}
