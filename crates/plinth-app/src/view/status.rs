//! 状态栏绘制。
//!
//! 写作模式下采用右下角离边悬浮的极细微胶囊（Plinth 风格）：全圆角、1 px 极细轮廓线、
//! 更轻小的排印字号，并以小图标承载可配置的创建/编辑日期及字数/行数/阅读时长。
//! 传统多标签与单行工作台模式下保留完整底栏、路径面包屑及只读/设置按钮。

use plinth_core::Lines;
use plinth_i18n::t;

#[cfg(test)]
mod tests;
mod writing;

use super::*;
use crate::app::{
    StatusEntry, StatusItem, StatusKey, StatusMotion, StatusRow, WindowUpdate, indent_label,
};
use crate::icons::{Direction, UiIcon};

/// 路径中相邻两段文字之间的距离（逻辑像素），箭头绘制在正中。
const CRUMB_GAP: f32 = 22.0;

/// 传统底栏右侧相邻两项之间的距离（逻辑像素）。
const STATUS_GAP: f32 = 15.0;

/// 写作模式状态栏右侧的入口项与传统多标签间隙（保留兼容）。
#[allow(dead_code, reason = "retained for cross-platform or future callers")]
const WRITING_STATUS_GAP: f32 = 11.0;

/// 写作模式悬浮微胶囊高度与内边距（逻辑像素）。
const PILL_H: f32 = 26.0;
const PILL_PAD_X: f32 = 13.0;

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

/// 按给定不透明度 `alpha` 在 `pill` 区域绘制悬浮微胶囊（柔和阴影 + 全圆角 + 1 px 极细轮廓线）。
pub(in crate::view) fn draw_status_pill_alpha(
    frame: &mut Frame<'_>,
    p: &Palette,
    pill: Rect,
    alpha: f32,
    clip: Rect,
) {
    let r = (pill.h / 2.0).min(pill.w / 2.0);
    let draw_clip = pill.intersect(clip);
    if draw_clip.w <= 0.0 || draw_clip.h <= 0.0 {
        return;
    }
    let covered = frame.covered(pill, r);
    let mut shadow = p.shadow_spec(ShadowLevel::Subtle);
    shadow.color = p.floating_pill_shadow(alpha);
    frame.within(clip, |frame| {
        paint_shadow(frame, pill, r, shadow, Some(covered));
    });
    let bg = p.popup_bg.alpha(0.96 * alpha);
    let border = p.floating_pill_border();
    frame.rect_clipped(pill, bg, r, draw_clip);
    let outline = icons::rounded_outline(
        pill.x + 0.5,
        pill.y + 0.5,
        (pill.w - 1.0).max(0.0),
        (pill.h - 1.0).max(0.0),
        (r - 0.5).max(0.5),
    );
    frame.stroke(&outline, 1.0, border.alpha(border.a * alpha), draw_clip);
}

/// 在 `pill` 区域绘制 Plinth 风格的悬浮微胶囊（全圆角 + 1 px 极细轮廓线）。
#[allow(dead_code, reason = "retained for cross-platform or future callers")]
pub(in crate::view) fn draw_status_pill(
    frame: &mut Frame<'_>,
    p: &Palette,
    pill: Rect,
    clip: Rect,
) {
    draw_status_pill_alpha(frame, p, pill, 1.0, clip);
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

/// 状态栏右侧排版的公共度量与裁剪框。
#[derive(Clone, Copy)]
struct StatusStrip {
    bar: Rect,
    size: f32,
    gap: f32,
    opacity: f32,
}

struct StatusGroup<'a> {
    keys: &'a [StatusKey],
    entries: Vec<(StatusKey, String, Option<StatusItem>)>,
    animate: bool,
}

struct StatusContentRun<'a> {
    x: f32,
    clip: Rect,
    text: &'a str,
    key: StatusKey,
    alpha: f32,
    hovered: bool,
}

impl StatusStrip {
    /// 绘制已同步的一组状态栏项（从 `right` 起向左排版）并收集可点击命中区域。
    fn draw_synced_group(
        self,
        frame: &mut Frame<'_>,
        app: &App,
        rows: &[StatusRow],
        right: &mut f32,
        hits: &mut plinth_cpui::HitMap<crate::app::hits::StatusHit>,
    ) {
        let StatusStrip {
            bar,
            size: _,
            gap,
            opacity,
        } = self;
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
            let pill_hovered = row.item.is_some() && app.shell_hovered(pill, bar);
            if row.key == StatusKey::Update
                && let Some(button) = update_button(app)
            {
                let (fill, ink) = button.colors(p, pill_hovered);
                let alpha = row.alpha.max(row.previous.as_ref().map_or(0.0, |f| f.2)) * opacity;
                frame.rect_clipped(pill, fill.alpha(fill.a * alpha), RADIUS_ROW, bar);
                let clip = bar.intersect(pill);
                let center = (*right + UPDATE_ICON / 2.0 - 2.5, bar.y + bar.h / 2.0);
                button.draw_icon(frame, center, ink.alpha(ink.a * row.alpha * opacity), clip);
                if let Some(item) = row.item.filter(|_| opacity >= 1.0) {
                    hits.push(pill, crate::app::hits::StatusHit::Item(item));
                }
            } else if let Some(item) = row.item.filter(|_| opacity >= 1.0) {
                // 可点击项与路径各段的样式相同：悬停时铺按钮底色，菜单打开时显示为按下状态。
                draw_button(
                    frame,
                    p,
                    pill,
                    bar,
                    ButtonState {
                        hovered: pill_hovered,
                        active: app.overlays.menu_button == Some(MenuButton::Status(item)),
                    },
                );
                hits.push(pill, crate::app::hits::StatusHit::Item(item));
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
                self.draw_content(
                    frame,
                    app,
                    StatusContentRun {
                        x: start(*content),
                        clip,
                        text,
                        key: row.key,
                        alpha: alpha * opacity,
                        hovered: pill_hovered,
                    },
                );
            }
            let (text, content) = &row.text;
            self.draw_content(
                frame,
                app,
                StatusContentRun {
                    x: start(*content),
                    clip,
                    text,
                    key: row.key,
                    alpha: row.alpha * opacity,
                    hovered: pill_hovered,
                },
            );
            *right -= gap * row.share;
        }
    }

    /// 从 `right` 起向左绘制状态栏右侧的一组项，并把可点击项的命中区域追加到 `hits`。
    fn draw_group(
        self,
        frame: &mut Frame<'_>,
        app: &App,
        motion: &mut StatusMotion,
        group: StatusGroup<'_>,
        right: &mut f32,
        hits: &mut plinth_cpui::HitMap<crate::app::hits::StatusHit>,
    ) {
        let rows = sync_group(
            frame,
            motion,
            group.animate,
            group.keys,
            group.entries,
            self.size,
        );
        self.draw_synced_group(frame, app, &rows, right, hits);
    }

    /// 在 `x` 处以字号 `size` 绘制 `key` 一项的内容，不透明度为 `alpha`，超出 `clip` 的部分不绘制。
    fn draw_content(self, frame: &mut Frame<'_>, app: &App, run: StatusContentRun<'_>) {
        let StatusStrip { bar, size, .. } = self;
        let StatusContentRun {
            x,
            clip,
            text,
            key,
            alpha,
            hovered,
        } = run;
        if alpha <= 0.0 {
            return;
        }
        let p = &app.palette;
        let fade = |c: Color| c.alpha(c.a * alpha);
        let ink = match (key == StatusKey::Update)
            .then(|| update_button(app))
            .flatten()
        {
            Some(button) => button.colors(p, hovered).1,
            None => p.text_muted,
        };
        let icon_w = match key {
            StatusKey::Update => UPDATE_ICON,
            StatusKey::CreatedDate => {
                let cy = text_icon_center_y(app, bar, size, text);
                icons::ui(
                    frame,
                    UiIcon::Calendar,
                    (x + 5.0, cy),
                    10.0,
                    fade(p.text_dim),
                    clip,
                );
                DATE_ICON_W
            }
            StatusKey::ModifiedDate => {
                let cy = text_icon_center_y(app, bar, size, text);
                icons::ui(
                    frame,
                    UiIcon::Pencil,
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
}

/// 状态栏上的更新按钮：按钮上写着点了会做什么，版本号、进度的细节和失败的原因在悬停提示里。
struct UpdateButton {
    /// 按钮左端的图标。
    icon: WindowUpdate,
    /// 按钮上的文字。
    label: String,
}

impl UpdateButton {
    /// 返回按钮的底色和文字、图标的颜色；`hovered` 为鼠标是否在按钮上。
    ///
    /// 就绪时保留普通更新入口的配色，失败时用淡的出错色。
    fn colors(&self, p: &Palette, hovered: bool) -> (Color, Color) {
        match self.icon {
            WindowUpdate::Restart | WindowUpdate::Download if hovered => {
                (p.accent_fill, p.text_on_accent)
            }
            WindowUpdate::Retry => {
                let (rest, hover) = UPDATE_ERROR_TINT;
                (p.error.alpha(if hovered { hover } else { rest }), p.error)
            }
            _ => (p.selected, p.accent),
        }
    }

    /// 以 `center` 为中心、用 `color` 绘制按钮的图标。
    fn draw_icon(&self, frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
        match self.icon {
            WindowUpdate::Download => icons::download(frame, center, color, clip),
            WindowUpdate::Verifying | WindowUpdate::Progress(_) => {
                let percent = match self.icon {
                    WindowUpdate::Progress(p) => p,
                    _ => 100,
                };
                let track = color.alpha(color.a * 0.3);
                let fraction = f32::from(percent) / 100.0;
                icons::progress_ring(frame, center, fraction, color, track, clip);
            }
            WindowUpdate::Restart | WindowUpdate::Restarting => {
                icons::refresh(frame, center, color, clip)
            }
            WindowUpdate::Retry => icons::warning(frame, center, color, clip),
        }
    }
}

/// 后台准备阶段不占用状态栏，手动更新保留原有的进度和重试入口。
fn update_button(app: &App) -> Option<UpdateButton> {
    app.window_update().map(update_button_for)
}

fn update_button_for(icon: WindowUpdate) -> UpdateButton {
    let label = match icon {
        WindowUpdate::Progress(percent) => format!("{percent}%"),
        _ => icon.title().to_owned(),
    };
    UpdateButton { icon, label }
}

pub(in crate::view) fn draw_update_entry(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    update: WindowUpdate,
) {
    let button = update_button_for(update);
    let hovered = update.enabled() && app.shell_hovered(rect, rect);
    let p = &app.palette;
    let color = if update == WindowUpdate::Retry {
        p.error
    } else {
        p.accent
    };
    frame.rounded(rect, color.alpha(if hovered { 0.17 } else { 0.09 }), 6.0);
    let show_label = rect.w > 26.0;
    let icon_x = rect.x + if show_label { 13.0 } else { rect.w / 2.0 };
    button.draw_icon(frame, (icon_x, rect.y + rect.h / 2.0), color, rect);
    if show_label {
        ui_text_small(frame, app, rect.x + 24.0, rect, &button.label, color, rect);
    }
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

/// 「通用」页「更新」一行下方的状态文字和颜色；也是状态栏更新按钮的悬停提示（见
/// [`update_tooltip`]）。
pub(in crate::view) fn update_status(app: &App) -> (String, Color) {
    use crate::plinth::UpdateState;
    let p = &app.palette.clone();
    match &*app.link.shared.update_state.borrow() {
        UpdateState::Off => (t!("settings-updates-off").to_owned(), p.text_muted),
        UpdateState::Idle => (t!("settings-updates-idle").to_owned(), p.text_muted),
        UpdateState::Checking => (t!("settings-updates-checking").to_owned(), p.text_muted),
        UpdateState::Latest => (t!("settings-updates-latest").to_owned(), p.text_muted),
        UpdateState::Found(version) => (found_text(version), p.accent),
        UpdateState::Failed { reason: None, .. } => {
            (t!("settings-updates-failed").to_owned(), p.text_muted)
        }
        UpdateState::Failed {
            reason: Some(failure),
            ..
        } => (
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
        UpdateState::Verifying(version) => (
            t!("settings-updates-verifying", version = version.as_str()),
            p.text_muted,
        ),
        UpdateState::Ready(version) => (
            t!("settings-updates-ready", version = version.as_str()),
            p.accent,
        ),
        UpdateState::PrepareFailed(error) => {
            use crate::plinth::PackageError;
            let text = match error {
                PackageError::Download(Some(reason)) => {
                    t!(
                        "settings-updates-download-because",
                        reason = reason.message()
                    )
                }
                PackageError::Download(None) => t!("settings-updates-download-failed").to_owned(),
                PackageError::Size => t!("settings-updates-package-size").to_owned(),
                PackageError::Signature => t!("settings-updates-package-signature").to_owned(),
                PackageError::Installation => {
                    t!("settings-updates-package-installation").to_owned()
                }
                PackageError::Storage => t!("settings-updates-package-storage").to_owned(),
            };
            (text, p.error)
        }
    }
}

/// 返回更新按钮的悬停提示：与「通用」页的更新状态相同，写明版本号、进度或失败的原因。
///
/// 再次检查时，在结果返回前仍保留上一次找到的版本信息。
pub(in crate::view) fn update_tooltip(app: &App) -> Option<String> {
    use crate::plinth::UpdateState;
    let version = app.link.shared.update.borrow().clone()?;
    let tip = match &*app.link.shared.update_state.borrow() {
        UpdateState::Ready(ready) if *ready != version => return None,
        UpdateState::Ready(_) if app.link.shared.restart_after_update.get() => {
            t!("workspace-update-restarting").to_owned()
        }
        UpdateState::Ready(ready) => t!(
            "workspace-update-restart-tip",
            version = ready.trim_start_matches('v')
        ),
        UpdateState::Downloading(..)
        | UpdateState::Verifying(_)
        | UpdateState::PrepareFailed(_) => {
            return Some(update_status(app).0);
        }
        _ => found_text(&version),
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

fn pending_save_state(app: &App, doc: &plinth_editor::Document) -> Option<String> {
    if app.saving(doc.id) {
        Some(t!("workspace-status-saving").to_owned())
    } else if doc.is_dirty() {
        let label = if app.auto_save_enabled_for(doc) {
            t!("workspace-status-editing")
        } else {
            t!("workspace-status-unsaved")
        };
        Some(label.to_owned())
    } else {
        None
    }
}

fn document_save_state(app: &App, doc: &plinth_editor::Document) -> Option<String> {
    pending_save_state(app, doc).or_else(|| {
        app.saved_notice_visible(doc.id)
            .then(|| t!("workspace-status-saved").to_owned())
    })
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
    if let Some((page, total)) = app.preview.pdf.page {
        let text = t!("preview-pdf-page", page = page + 1, total = total);
        items.push((StatusKey::PdfPage, text, None));
    }
    items
}

/// 绘制状态栏，并更新路径段和右侧可点击项的命中区域（`StatusState::crumb_hits`、`StatusState::hits`）。
pub(super) fn draw_status(app: &mut App, frame: &mut Frame<'_>) {
    let p = &app.palette.clone();
    let bar = app.layout.status;
    if !app.status_bar_shown() {
        app.hits.status.clear();
        return;
    }

    if app.writing_workspace() {
        writing::draw_writing_bar(app, frame, p);
        return;
    }

    frame.rect(bar, p.status_bar_bg);
    frame.rect(Rect::new(bar.x, bar.y, bar.w, 1.0), p.chrome_border());
    // 绘制各组时同时读取 `app`，因此过渡状态先移出，绘制结束后恢复。
    let animate = app.animate_status();
    let mut motion = std::mem::take(&mut app.status.motion);

    let doc = app.editor.active();
    let active_doc = doc;
    let shown = active_doc.filter(|d| !d.is_pending() && d.shows_text());

    let mut right = bar.right() - 14.0;
    let mut status_hits = plinth_cpui::HitMap::new();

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
        let hovered = app.shell_hovered(pill, bar);
        draw_button(
            frame,
            p,
            pill,
            bar,
            ButtonState {
                hovered,
                active: app.settings.open,
            },
        );
        let center = (slot + icons::SIDEBAR_WIDTH / 2.0, bar.y + bar.h / 2.0);
        let color = if app.settings.open || hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::with_emphasized(app.settings.open, || {
            icons::gear(frame, center, color, bar);
        });
        status_hits.push(pill, crate::app::hits::StatusHit::Item(item));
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
        let hovered = app.shell_hovered(pill, bar);
        let pressed = app.overlays.menu_button == Some(MenuButton::Status(item));
        draw_button(
            frame,
            p,
            pill,
            bar,
            ButtonState {
                hovered: hovered || locked,
                active: pressed,
            },
        );
        let center = (slot + icons::SIDEBAR_WIDTH / 2.0, bar.y + bar.h / 2.0);
        let color = if locked || hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::with_emphasized(locked, || {
            icons::status_lock(frame, center, !locked, color, bar);
        });
        status_hits.push(pill, crate::app::hits::StatusHit::Item(item));
    }

    if let Some(failed) = app.terminal_unseen_state() {
        let item = StatusItem::Terminal;
        let slot = right - icons::SIDEBAR_WIDTH;
        right -= icons::SIDEBAR_WIDTH + STATUS_GAP;
        let pill = Rect::new(
            slot - CRUMB_PAD,
            bar.y + 4.0,
            icons::SIDEBAR_WIDTH + 2.0 * CRUMB_PAD,
            bar.h - 8.0,
        );
        let hovered = app.shell_hovered(pill, bar);
        draw_button(
            frame,
            p,
            pill,
            bar,
            ButtonState {
                hovered,
                active: false,
            },
        );
        let center = (slot + icons::SIDEBAR_WIDTH / 2.0, bar.y + bar.h / 2.0);
        let color = if failed { p.error } else { p.accent };
        icons::terminal(frame, center, color, bar);
        let dot = Rect::new(pill.right() - 5.5, pill.y + 2.0, 4.5, 4.5);
        frame.rect_clipped(dot, color, 2.25, bar);
        status_hits.push(pill, crate::app::hits::StatusHit::Item(item));
    }

    // 后台检查更新找到了新版本：在右侧控件组左边放一个更新按钮（见 [`update_button`]）。
    let strip = StatusStrip {
        bar,
        size: app.fonts.ui_small,
        gap: STATUS_GAP,
        opacity: 1.0,
    };
    let mut items = Vec::new();
    if let Some(button) = update_button(app) {
        items.push((StatusKey::Update, button.label, Some(StatusItem::Update)));
    }
    strip.draw_group(
        frame,
        app,
        &mut motion,
        StatusGroup {
            keys: &[StatusKey::Update],
            entries: items,
            animate,
        },
        &mut right,
        &mut status_hits,
    );

    // 图片、SVG 预览：依次显示图片大小（像素）、文件大小、格式，以及 SVG 中未能绘制的特性。
    // 切换源代码与预览的按钮在标签栏右端（`Layout::preview`）。
    strip.draw_group(
        frame,
        app,
        &mut motion,
        StatusGroup {
            keys: PICTURE,
            entries: picture_status_entries(active_doc),
            animate,
        },
        &mut right,
        &mut status_hits,
    );

    // PDF 预览：视口中线所在的页和总页数。
    strip.draw_group(
        frame,
        app,
        &mut motion,
        StatusGroup {
            keys: PDF,
            entries: pdf_status_entries(app),
            animate,
        },
        &mut right,
        &mut status_hits,
    );

    let items = if let Some(doc) = shown {
        legacy_status_entries(app, doc)
    } else {
        Vec::new()
    };
    strip.draw_group(
        frame,
        app,
        &mut motion,
        StatusGroup {
            keys: DOCUMENT,
            entries: items,
            animate,
        },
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
                icons::with_emphasized(true, || {
                    icons::lock(frame, (chip.x + 13.0, cy), p.text_muted, bar);
                });
            }

            let x = chip.x + 8.0 + icon_w;
            ui_text_small(frame, app, x, chip, text, p.text_muted, bar);
            right = chip.x - 10.0;
        }
    }

    let left = Rect::new(bar.x, bar.y, (right - 16.0 - bar.x).max(0.0), bar.h);
    let mut x = bar.x + 14.0;
    if doc.is_some() {
        let key_path = app.key_path();
        let (crumb_x, crumb_hits) =
            draw_crumbs(app, frame, left, left.w / 2.0, key_path.as_deref());
        x = crumb_x + 24.0;
        app.hits.crumbs = crumb_hits;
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

/// Draw the current path in its own row and return the ending x coordinate and hit targets.
pub(super) fn draw_crumbs(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    path_width: f32,
    key_path: Option<&str>,
) -> (f32, plinth_cpui::HitMap<usize>) {
    let p = &app.palette;
    let mut x = bar.x + 14.0;
    let mut hits = plinth_cpui::HitMap::new();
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
                    ButtonState {
                        hovered: app.shell_hovered(pill, bar),
                        active: app.overlays.menu_button == Some(MenuButton::Crumb(i)),
                    },
                );
                hits.push(pill, i);
            }
        }

        let color = if i + 1 == crumbs.len() {
            p.text
        } else {
            p.text_muted
        };
        x = ui_text_small(frame, app, x, bar, &name, color, bar);
    }

    if let Some(path) = key_path {
        let arrow = (
            x + CRUMB_GAP / 2.0,
            icon_center_y(app, bar, app.fonts.ui_small),
        );
        icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, bar);
        x += CRUMB_GAP;
        let room = (bar.right() - x).max(0.0);
        let path = ellipsize(frame, path, app.fonts.ui_small, room);
        x = ui_text_small(frame, app, x, bar, &path, p.text_muted, bar);
    }
    (x, hits)
}
