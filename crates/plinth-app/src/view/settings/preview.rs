//! 写作设置的按需预览。只投影示例缓冲区，不读取或改动编辑器中的文档。

mod actions;
mod diff;
mod document;
mod files;
mod line_numbers;
mod motion;
mod window;
mod workspace;
use super::*;
use crate::app::settings::preview::{Moment, Scene, Stroke};
use plinth_render::{Faux, FillRule, Path, StrokeStyle};

pub(super) fn draw_trigger(
    app: &App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    group: Option<Rect>,
    clip: Rect,
) {
    let Some(rect) = row.preview else {
        return;
    };
    let setting = row.setting;
    let p = &app.palette;
    let active = app
        .settings
        .preview
        .as_ref()
        .is_some_and(|s| s.setting == setting);
    let focused = app.settings.preview_focus && app.settings.selected == setting;
    let (cx, cy) = center(row.row);
    let in_group = group.is_some_and(|r| r.contains(cx, cy));
    if !active && !focused && !in_group {
        return;
    }
    let hover = &app.settings.preview_hover;
    let hot = active || focused || (in_group && hover.target == Some(setting));
    let fade = if active || focused {
        1.0
    } else {
        hover.fade.map_or(1.0, |c| c.progress())
    };
    let color = if hot {
        p.accent
    } else {
        p.text_muted.alpha(0.75)
    };
    let ink = color.alpha(color.a * fade);
    if focused {
        frame.stroke_rounded(rect, 6.0, StrokeStyle::new(1.0), p.accent, clip);
    }
    let (x, y) = (rect.x + 12.0, center(rect).1);
    frame.stroke_rounded(
        Rect::new(x - 6.0, y - 6.0, 12.0, 12.0),
        6.0,
        StrokeStyle::new(1.1),
        ink,
        clip,
    );
    let mut triangle = Path::new();
    triangle
        .move_to(x - 1.5, y - 2.9)
        .line_to(x + 3.0, y)
        .line_to(x - 1.5, y + 2.9)
        .close();
    frame.fill_path(&triangle, FillRule::NonZero, ink, clip);
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    app.sync_slider_preview();
    let Some(d) = &app.settings.preview else {
        return;
    };
    let Some(mut card) = layout.preview(d.setting) else {
        return;
    };
    let moment = d.moment(app.animations_on());
    if let Scene::Markdown(page) = &d.scene
        && let Some(layout) = document::prepare(app, frame, page, card)
        && let Some(preview) = &mut app.settings.preview
        && let Scene::Markdown(page) = &mut preview.scene
    {
        page.layout = Some(layout);
    }
    let Some(d) = app.settings.preview.as_ref() else {
        return;
    };
    let (opacity, offset) = match d.transition {
        Some((true, clock)) => {
            let t = clock.progress();
            (t, 3.0 * (1.0 - t))
        }
        Some((false, clock)) => (1.0 - clock.progress(), 0.0),
        None => (1.0, 0.0),
    };
    if let Some(row) = layout.row(d.setting) {
        card.y += if card.y < row.row.y { offset } else { -offset };
    }
    frame.with_opacity(opacity, |frame| {
        draw_panel(app, frame, layout, card, d, moment)
    });
}

fn draw_panel(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    card: Rect,
    d: &crate::app::settings::preview::WritingPreview,
    moment: Moment,
) {
    let p = &app.palette;
    let radius = p.popup_radius;
    super::super::draw_card_frame(frame, p, card, radius);
    frame.rounded(card, p.popup_bg, radius);
    if let Some(row) = layout.row(d.setting)
        && let Some(trigger) = row.preview
        && (card.y >= row.row.bottom() || card.bottom() <= row.row.y)
    {
        let x = center(trigger)
            .0
            .max(card.x + 16.0)
            .min(card.right() - 16.0);
        let (y, dir) = if card.y >= row.row.bottom() {
            (card.y, -1.0)
        } else {
            (card.bottom(), 1.0)
        };
        let mut tip = Path::new();
        tip.move_to(x - 8.0, y - dir)
            .line_to(x, y + dir * 7.0)
            .line_to(x + 8.0, y - dir)
            .close();
        frame.fill_path(&tip, FillRule::NonZero, p.popup_bg, layout.card);
        for side in [-1.0, 1.0] {
            frame.line(
                (x + side * 7.0, y + dir * 0.5),
                (x, y + dir * 7.5),
                1.0,
                p.popup_border,
                layout.card,
            );
        }
    }
    match &d.scene {
        Scene::Motion(effect) => motion::draw(app, frame, card, *effect, &moment),
        Scene::Workspace(sample) => workspace::draw(app, frame, card, sample, &moment),
        Scene::Clipboard(sample) => actions::clipboard(app, frame, card, sample, &moment),
        Scene::Files(sample) => files::draw(app, frame, card, sample, &moment),
        Scene::Diff(sample) => diff::draw(app, frame, card, sample, &moment),
        Scene::LineNumbers => line_numbers::draw(app, frame, card, &moment),
        Scene::Bullets(second) => document::bullets(app, frame, card, second, &moment),
        Scene::Link => actions::link(app, frame, card, &moment),
        Scene::Typing { keys, comparison } => {
            if let Some(pair) = comparison
                && !app.animations_on()
            {
                comparison_rows(app, frame, card, pair, keys, &moment);
            } else {
                draw_input(app, frame, card, d.setting, keys, &moment);
            }
        }
        Scene::Toolbar => document::selection(app, frame, card, &moment),
        Scene::Task => document::tasks(app, frame, card, &moment),
        Scene::HeadingFold => document::heading_fold(app, frame, card, &moment),
        Scene::HeadingDrag => document::heading_drag(app, frame, card, &moment),
        Scene::Markdown(page) => {
            let scale = page.fit_scale(card.h, app.fonts.ui);
            frame.within_scaled(card, scale, |frame, area| {
                // 保持示例排版时的列宽，缩小时让整列在浮层内居中。
                let centered = area.inset((area.w - card.w) / 2.0, 0.0);
                document::markdown(app, frame, centered, page, &moment);
            });
        }
        Scene::Focus { paragraph } => {
            draw_prose(app, frame, card, &moment, false, Some(*paragraph))
        }
        Scene::Typewriter => {
            let focus = app
                .switch_on(Setting::MarkdownTypewriterSyncFocus)
                .then(|| app.config.markdown_focus_mode() != plinth_config::FocusMode::Sentence);
            draw_prose(app, frame, card, &moment, true, focus);
        }
    }
}

fn comparison_rows(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    pair: &crate::app::settings::preview::InputComparison,
    keys: &[Stroke],
    moment: &Moment,
) {
    let tab = keys[1].key == "Tab";
    let before = if tab {
        t!("settings-demo-before-tab")
    } else {
        t!("settings-demo-input")
    };
    let after = if tab {
        t!("settings-demo-after-tab")
    } else {
        t!("settings-demo-result")
    };
    let area = card.inset(14., 7.);
    let h = area.h * 0.5;
    let label_size = app.fonts.ui_small;
    let width = frame
        .measure(FontKind::Ui, label_size, before)
        .max(frame.measure(FontKind::Ui, label_size, after))
        + 12.;
    let result = &keys[pair.result_index];
    for (y, caption, raw) in [(area.y, before, true), (area.y + h, after, false)] {
        let row = Rect::new(area.x, y, area.w, h);
        label(
            frame,
            app,
            label_size,
            (row.x, row),
            caption,
            app.palette.text_muted,
            row,
        );
        let text = if raw {
            pair.input.as_str()
        } else {
            &result.text
        };
        let clip = Rect::new(row.x + width, y, (row.w - width).max(1.), h);
        let size = app.fonts.ui + 1.;
        let size = size
            * ((clip.w - 8.).max(1.) / frame.measure(FontKind::Body, size, text).max(1.)).min(1.);
        if raw && !tab {
            let metrics = frame.metrics(FontKind::Body, size);
            let baseline = baseline_in(clip, metrics.ascent, metrics.descent);
            frame.text(
                FontKind::Body,
                size,
                clip.x + 4.,
                baseline,
                text,
                app.palette.text_muted,
                clip,
            );
        } else {
            let stroke = if raw { &keys[0] } else { result };
            let x = typing_line(app, frame, stroke, clip, size, moment);
            if tab || stroke.caret < text.chars().count() {
                caret(app, frame, x, center(clip).1, size + 3., clip);
            }
        }
    }
}

fn caret(app: &App, frame: &mut Frame<'_>, x: f32, cy: f32, h: f32, clip: Rect) {
    frame.rect_clipped(
        Rect::new(x.round(), (cy - h / 2.0).round(), 1.5, h),
        app.palette.accent,
        0.75,
        clip,
    );
}

fn input_well(app: &App, frame: &mut Frame<'_>, card: Rect) -> Rect {
    let p = &app.palette;
    let cy = center(card).1;
    let well = Rect::new(card.x + 18.0, cy - 20.0, (card.w - 98.0).max(0.0), 40.0);
    let border = widgets::card_border(p);
    let bg = super::super::controls::over(p.editor_bg, p.text.alpha(0.025));
    frame.rounded(well, bg, 8.0);
    frame.stroke_rounded(well, 8.0, StrokeStyle::new(1.0), border, card);
    well.inset(9.0, 1.0)
}

fn press_depth(age: u64) -> f32 {
    (1.0 - age as f32 / 205.0).max(0.0).powi(2)
}

/// 输入区和按键槽位置固定，循环淡出时只淡出文字和按键，避免外框闪烁。
fn draw_input(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    setting: Setting,
    keys: &[Stroke],
    m: &Moment,
) {
    let stroke = &keys[m.index];
    let cy = center(card).1;
    let clip = input_well(app, frame, card);
    frame.with_opacity(m.opacity, |frame| {
        let size = app.fonts.ui + 2.0;
        let markup = matches!(
            setting,
            Setting::MarkdownAutoPair
                | Setting::MarkdownTabEscape
                | Setting::CjkShortcuts
                | Setting::NewDocDefaultH1
                | Setting::HeadingShortcutsTypora
                | Setting::AutoSpaceCjk
        );
        let end = if markup {
            text_line(app, frame, stroke, clip, size, m)
        } else {
            typing_line(app, frame, stroke, clip, size, m)
        };
        // 跳过已有闭合符时，不应把其后的正文宽度也计入滑动距离。
        let x = if m.index > 0 && keys[m.index - 1].text == stroke.text {
            let byte = |caret| {
                stroke
                    .text
                    .char_indices()
                    .nth(caret)
                    .map_or(stroke.text.len(), |(i, _)| i)
            };
            let from = byte(keys[m.index - 1].caret);
            let through = byte(stroke.caret);
            let font = if markup {
                FontKind::Mono
            } else {
                FontKind::Body
            };
            let w = frame.measure(font, size, &stroke.text[from..through]);
            end - w * (1.0 - m.glide())
        } else {
            end
        };
        caret(
            app,
            frame,
            x,
            cy,
            size + if stroke.text.starts_with('#') {
                8.0
            } else {
                4.0
            },
            clip,
        );
        // 起始停顿时预示马上要按下的键。
        let key = if m.index == 0 {
            &keys[1].key
        } else {
            &stroke.key
        };
        let press = if m.index == 0 {
            0.0
        } else {
            press_depth(m.age)
        };
        draw_keycap(app, frame, key, press, card);
    });
}

/// 中文标点与英文拼写采用正文的字形和字距。补齐的闭合符单独着色，插入点留在两符之间。
fn typing_line(
    app: &App,
    frame: &mut Frame<'_>,
    key: &Stroke,
    clip: Rect,
    size: f32,
    m: &Moment,
) -> f32 {
    let text = key.text.as_str();
    let at = text
        .char_indices()
        .nth(key.caret)
        .map_or(text.len(), |(byte, _)| byte);
    let font = FontKind::Body;
    let p = &app.palette;
    let metrics = frame.metrics(font, size);
    let baseline = baseline_in(clip, metrics.ascent, metrics.descent);
    let left = clip.x + 4.0;
    let x_at = |frame: &mut Frame<'_>, byte| left + frame.measure(font, size, &text[..byte]);
    if let Some(range) = &key.changed {
        let x = x_at(frame, range.start);
        let right = x_at(frame, range.end);
        frame.rect_clipped(
            Rect::new(x - 1.5, center(clip).1 - 10.0, right - x + 3.0, 20.0),
            p.accent.alpha(0.18 * (1.0 - m.glide())),
            3.0,
            clip,
        );
    }
    let x = frame.text(font, size, left, baseline, &text[..at], p.text, clip);
    if at < text.len() {
        frame.text(font, size, x, baseline, &text[at..], p.accent, clip);
    }
    if let Some(range) = &key.misspelling {
        let mut left = x_at(frame, range.start);
        let end = x_at(frame, range.end);
        let right = left + (end - left) * m.glide();
        while left < right {
            frame.rect_clipped(
                Rect::new(left, baseline + 2.5, 3.0_f32.min(right - left), 1.5),
                p.error.alpha(0.85),
                0.75,
                clip,
            );
            left += 5.0;
        }
    }
    x
}

/// 示例仅使用三种标记。正文按字重整段塑形，语法标记与光标共用同一套测量。
fn text_line(
    app: &App,
    frame: &mut Frame<'_>,
    key: &Stroke,
    clip: Rect,
    size: f32,
    m: &Moment,
) -> f32 {
    let p = &app.palette;
    let text = &key.text;
    let caret_byte = text
        .char_indices()
        .nth(key.caret)
        .map_or(text.len(), |(i, _)| i);
    let (prefix, size) = if text.starts_with("# ") {
        ("# ", size + 3.0)
    } else if text.starts_with("## ") {
        ("## ", size + 2.0)
    } else {
        ("", size)
    };
    let heading = !prefix.is_empty();
    let body = if heading {
        FontKind::Heading
    } else if text.is_ascii() {
        FontKind::Mono
    } else {
        FontKind::Body
    };
    let metrics = frame.metrics(body, size);
    let baseline = baseline_in(clip, metrics.ascent, metrics.descent);
    let mut x = clip.x + 4.0;
    let mut cursor = x;
    let mut offset = 0;
    let mut face = Faux {
        bold: heading,
        ..Default::default()
    };
    while offset < text.len() {
        if offset == caret_byte {
            cursor = x;
        }
        let rest = &text[offset..];
        if rest.starts_with('*') {
            let double = rest.starts_with("**") && caret_byte != offset + 1;
            let len = if double { 2 } else { 1 };
            let closing = face.bold || face.italic;
            let ink = if closing && (offset == caret_byte || key.key == "Tab" && m.age < 550) {
                p.accent
            } else {
                p.text_muted
            };
            x = frame.text(FontKind::Mono, size, x, baseline, &rest[..len], ink, clip);
            if double {
                face.bold = !face.bold;
            } else {
                face.italic = !face.italic;
            }
            offset += len;
        } else if heading && offset == 0 {
            x = frame.text(FontKind::Mono, size, x, baseline, prefix, p.accent, clip);
            offset += prefix.len();
        } else if !heading && !text.is_ascii() && rest.starts_with(' ') {
            // 自动添加的间距短暂亮起，不把空格画成正文字符。
            let w = frame.measure(body, size, " ").max(6.0);
            if m.age < 300 && matches!(key.key.as_str(), "P" | "写") && rest.chars().count() == 2 {
                frame.rect_clipped(
                    Rect::new(x, center(clip).1 - 9.0, w, 18.0),
                    p.accent.alpha(0.3 * (1.0 - m.age as f32 / 300.0)),
                    2.0,
                    clip,
                );
            }
            x += w;
            offset += 1;
        } else {
            let len = rest
                .find(|c| c == '*' || (c == ' ' && !heading && !text.is_ascii()))
                .unwrap_or(rest.len());
            x = frame.text_faux(body, face, size, x, baseline, &rest[..len], p.text, clip);
            offset += len;
        }
    }
    if caret_byte == text.len() { x } else { cursor }
}

fn draw_keycap(app: &App, frame: &mut Frame<'_>, key: &str, press: f32, card: Rect) {
    let p = &app.palette;
    let size = if key.len() == 1 {
        app.fonts.ui + 1.0
    } else {
        app.fonts.ui_small
    };
    let label_w = frame.measure(FontKind::Ui, size, key);
    let w = (label_w + 16.0).clamp(33.0, 60.0);
    let x = (card.right() - 47.0 - w / 2.0).round();
    let y = center(card).1 - 16.0;
    let base = Rect::new(x, y, w, 33.0);
    let top = Rect::new(x, y + press * 2.5, w, 30.0);
    let edge = widgets::card_border(p);
    frame.rounded(
        base,
        super::super::controls::over(p.popup_bg, p.text.alpha(0.095)),
        7.0,
    );
    frame.stroke_rounded(base, 7.0, StrokeStyle::new(1.0), edge, card);
    frame.rounded(top, widgets::card_bg(p), 7.0);
    frame.rounded(top, p.accent.alpha(0.14 * press), 7.0);
    frame.stroke_rounded(top, 7.0, StrokeStyle::new(1.0), edge, card);
    frame.stroke_rounded(
        top,
        7.0,
        StrokeStyle::new(1.0),
        p.accent.alpha(press * 0.65),
        card,
    );
    label(
        frame,
        app,
        size,
        (x + (w - label_w) / 2.0, top),
        key,
        if press > 0.3 { p.accent } else { p.text },
        top,
    );
}

/// 聚焦时纸面静止，打字机模式则让文字经过视口中线。
fn draw_prose(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    m: &Moment,
    scrolling: bool,
    focus: Option<bool>,
) {
    use plinth_richtext::session::{ScrollFollow, follow_caret_scroll};
    let lines = [
        t!("settings-demo-line-1"),
        t!("settings-demo-line-2"),
        t!("settings-demo-line-3"),
        t!("settings-demo-line-4"),
        t!("settings-demo-line-5"),
        t!("settings-demo-line-6"),
        t!("settings-demo-line-7"),
        t!("settings-demo-line-8"),
    ];
    let p = &app.palette;
    let clip = card.inset(20.0, 12.0);
    let h = if !scrolling {
        (clip.h - 10.0) / 4.0
    } else {
        clip.h / 5.0
    };
    let size = app.fonts.ui + 1.5;
    let metrics = frame.metrics(FontKind::Body, size);
    let active = if !scrolling { m.index } else { m.index + 2 };
    let mut scroll = 0.0;
    if scrolling {
        for line in 2..=active {
            match follow_caret_scroll(line as f32 * h, h, scroll, clip.h, true, true) {
                Some(ScrollFollow::Glide(to)) if line == active => {
                    scroll += (to - scroll) * m.glide()
                }
                Some(ScrollFollow::Jump(to) | ScrollFollow::Glide(to)) => scroll = to,
                None => {}
            }
        }
    }
    for (i, line) in lines
        .iter()
        .take(if scrolling { lines.len() } else { 4 })
        .enumerate()
    {
        let gap = if !scrolling && i >= 2 { 10.0 } else { 0.0 };
        let row = Rect::new(
            clip.x + 4.0,
            clip.y + i as f32 * h + gap - scroll,
            clip.w - 8.0,
            h,
        );
        if row.intersect(clip).h <= 0.0 {
            continue;
        }
        let alpha = if let Some(paragraph) = focus {
            let opacity = |n| {
                if i == n || paragraph && i / 2 == n / 2 {
                    1.0
                } else {
                    0.32
                }
            };
            let prev = opacity(if m.index == 0 { active } else { active - 1 });
            prev + (opacity(active) - prev) * m.glide()
        } else {
            1.0
        };
        let edge = if scrolling {
            let distance = (center(row).1 - center(clip).1).abs() / h;
            (1.0 - (distance - 1.0).max(0.0) * 0.64).max(0.0)
        } else {
            1.0
        };
        let end = frame.text(
            FontKind::Body,
            size,
            row.x,
            baseline_in(row, metrics.ascent, metrics.descent),
            line,
            p.text.alpha(alpha * edge * m.opacity),
            clip,
        );
        if i == active {
            frame.with_opacity(m.opacity, |frame| {
                caret(app, frame, end, center(row).1, size + 3.0, clip)
            });
        }
    }
}
