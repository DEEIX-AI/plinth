//! 编辑器右上角的性能面板。仅读取已提交帧，不接管鼠标事件。

use super::*;
use crate::frame_log::{
    FramePhase,
    monitor::{HISTORY, Monitor},
};
use web_time::Duration;

const WEIGHT: Faux = Faux {
    bold: false,
    italic: false,
    weight: Some(600),
};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(monitor) = &app.frame.monitor else {
        return;
    };
    let Some(rect) = app.performance_bounds() else {
        return;
    };
    if !frame.intersects_damage(rect) {
        return;
    }

    // 圆角边缘混有正在滚动的正文，只缓存完全不透明的内层。
    let inner = rect.inset(6.0, 6.0);
    let key = (
        app.theme.rev,
        app.font_rev,
        plinth_i18n::locale_rev(),
        monitor.revision,
    );
    let cache = &mut app.frame.panel_cache;
    let p = &app.palette;
    let border = rect.inset(1.0, 1.0);
    frame.rect_except(rect, p.popup_border, 13.0, frame.covered(border, 12.0));
    if cache.restore(frame, inner, &key, Color::hex(0).alpha(0.0)) {
        frame.rect_except(
            border,
            p.popup_bg.alpha(1.0),
            12.0,
            frame.covered(inner, 0.0),
        );
        return;
    }
    frame.rect_clipped(border, p.popup_bg.alpha(1.0), 12.0, rect);
    let area = rect.inset(14.0, 0.0);
    let (fps, gap) = monitor.pacing();
    header(frame, app, monitor, area, fps);
    history(
        frame,
        app,
        monitor,
        Rect::new(area.x, area.y + 46.0, area.w, 34.0),
    );
    percentiles(frame, app, monitor, area, gap);
    details(frame, app, monitor, area);

    // 光标局部刷新可能只画到面板的一条边，不能用它覆盖完整快照。
    let damage = frame.damage_rect();
    if damage.x <= inner.x
        && damage.y <= inner.y
        && damage.right() >= inner.right()
        && damage.bottom() >= inner.bottom()
    {
        app.frame.panel_cache.capture(frame, inner, key);
    }
}

fn header(frame: &mut Frame<'_>, app: &App, monitor: &Monitor, area: Rect, fps: Option<f32>) {
    let p = &app.palette;
    let row = |y, h| Rect::new(area.x, area.y + y, area.w, h);
    let headline = row(8.0, 32.0);
    let rate = fps.map_or_else(|| "—".to_owned(), |n| format!("{n:.1}"));
    let end = frame.text_faux(
        FontKind::Ui,
        WEIGHT,
        25.0,
        area.x,
        ui_baseline(app, headline, 25.0),
        &rate,
        p.text,
        headline,
    );
    label(
        frame,
        app,
        11.0,
        (end + 5.0, row(19.0, 19.0)),
        "FPS",
        p.text_muted,
        headline,
    );

    let (state, tone) = if !monitor.active() {
        (t!("performance-idle"), p.text_muted)
    } else if monitor.samples().back().is_some_and(|s| s.scrolling) {
        (t!("performance-scroll"), p.accent)
    } else if monitor.typing() {
        (t!("performance-typing"), p.accent)
    } else {
        (t!("performance-active"), p.accent)
    };
    let stamp = match monitor.samples().back() {
        Some(s) => format!("{state} · {:.0} Hz", 1.0 / s.budget.as_secs_f32()),
        None => state.to_owned(),
    };
    let w = frame.measure(FontKind::Ui, 11.0, &stamp) + 29.0;
    let badge = Rect::new(area.right() - w, area.y + 14.0, w, 21.0);
    frame.rect_clipped(badge, tone.alpha(0.11), 10.5, badge);
    let dot = Rect::new(badge.x + 8.0, badge.y + 8.0, 5.0, 5.0);
    frame.rect_clipped(dot, tone, 2.5, badge);
    label(
        frame,
        app,
        11.0,
        (badge.x + 19.0, badge),
        &stamp,
        tone,
        badge,
    );
}

/// 横线为一个刷新周期。橙色标出提交间隔过长、但本帧渲染没有超时的情况。
fn history(frame: &mut Frame<'_>, app: &App, monitor: &Monitor, chart: Rect) {
    let p = &app.palette;
    let line = |offset| Rect::new(chart.x, chart.bottom() - offset, chart.w, 1.0);
    let unit = 23.0;
    frame.rect(line(unit), p.separator);
    frame.rect(line(0.0), p.separator);
    let stride = chart.w / HISTORY as f32;
    for (i, sample) in monitor.samples().iter().rev().enumerate() {
        let ratio = sample.render.as_secs_f32() / sample.budget.as_secs_f32();
        let h = (ratio * unit).clamp(2.0, chart.h);
        let x = chart.right() - stride * (i + 1) as f32;
        let color = if sample.render > sample.budget {
            p.error
        } else if sample.long_gap {
            p.warning
        } else {
            p.accent.mix(p.popup_bg, 0.55 + ratio * 0.45)
        };
        frame.rect(Rect::new(x, chart.bottom() - h, stride - 1.0, h), color);
    }
}

fn percentiles(
    frame: &mut Frame<'_>,
    app: &App,
    monitor: &Monitor,
    area: Rect,
    gap: Option<Duration>,
) {
    let p = &app.palette;
    let cells = [
        (t!("performance-interval"), gap),
        (t!("performance-frame"), monitor.render_p95()),
        (t!("performance-input"), monitor.input_p95()),
    ];
    let stride = (area.w + 10.0) / 3.0;
    for (i, (title, time)) in cells.into_iter().enumerate() {
        let x = area.x + i as f32 * stride;
        let caption = Rect::new(x, area.y + 87.0, stride - 4.0, 17.0);
        let value = Rect::new(x, area.y + 103.0, stride - 4.0, 23.0);
        label(frame, app, 11.0, (x, caption), title, p.text_muted, caption);
        let number = time.map_or_else(|| "—".to_owned(), millis);
        let next = frame.text_faux(
            FontKind::Ui,
            WEIGHT,
            16.0,
            x,
            ui_baseline(app, value, 16.0),
            &number,
            p.text,
            value,
        );
        if time.is_some() {
            label(
                frame,
                app,
                10.5,
                (
                    next + 3.0,
                    Rect {
                        y: area.y + 106.0,
                        h: 20.0,
                        ..value
                    },
                ),
                "ms",
                p.text_muted,
                value,
            );
        }
    }
}

fn details(frame: &mut Frame<'_>, app: &App, monitor: &Monitor, area: Rect) {
    let p = &app.palette;
    let row = |y, h| Rect::new(area.x, area.y + y, area.w, h);
    frame.rect(row(133.0, 1.0), p.separator);
    let mut field = |line: Rect, title: &str, value: &str, color| {
        let x = line.right() - frame.measure(FontKind::Ui, 11.5, value);
        let free = (x - line.x - 3.0).max(0.0);
        label(
            frame,
            app,
            11.5,
            (line.x, line),
            title,
            p.text_muted,
            Rect { w: free, ..line },
        );
        label(frame, app, 11.5, (x, line), value, color, line);
    };
    let half = |y, col| {
        Rect::new(
            area.x + col * (area.w + 18.0) / 2.0,
            area.y + y,
            (area.w - 18.0) / 2.0,
            20.0,
        )
    };
    let gaps = if monitor.scroll_intervals > 0 {
        format!("{}/{}", monitor.long_gaps, monitor.scroll_intervals)
    } else {
        "—".to_owned()
    };
    let reuse = if monitor.scroll_frames > 0 {
        format!(
            "{:.0}%",
            100.0 * monitor.reused as f64 / monitor.scroll_frames as f64
        )
    } else {
        "—".to_owned()
    };
    field(
        half(140.0, 0.0),
        t!("performance-gaps"),
        &gaps,
        if monitor.long_gaps > 0 {
            p.warning
        } else {
            p.text
        },
    );
    field(half(140.0, 1.0), t!("performance-reuse"), &reuse, p.text);
    field(
        half(162.0, 0.0),
        t!("performance-slow"),
        &monitor.slow.to_string(),
        if monitor.slow > 0 { p.error } else { p.text },
    );
    let skipped = format!("{} ({:.1}%)", monitor.skipped, monitor.skipped_percent());
    field(
        half(162.0, 1.0),
        t!("performance-skipped"),
        &skipped,
        p.text,
    );
    let input = monitor.input().map(|d| format!("{} ms", millis(d)));
    field(
        row(184.0, 20.0),
        t!("performance-last-input"),
        input.as_deref().unwrap_or("—"),
        p.text,
    );
    let slow = monitor.last_slow.map(|phases| {
        let stage = match phases.dominant() {
            FramePhase::Parse => t!("performance-parse"),
            FramePhase::Layout => t!("performance-layout"),
            FramePhase::Draw => t!("performance-draw"),
            FramePhase::Present => t!("performance-present"),
        };
        format!("{stage} · {} ms", millis(phases.total))
    });
    field(
        row(206.0, 20.0),
        t!("performance-last-slow"),
        slow.as_deref().unwrap_or("—"),
        p.text,
    );
}

fn millis(d: Duration) -> String {
    let ms = d.as_secs_f64() * 1000.0;
    if ms >= 100.0 {
        format!("{ms:.0}")
    } else {
        format!("{ms:.2}")
    }
}
