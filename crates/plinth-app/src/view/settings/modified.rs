//! Modified preferences use the same section headings and row hit targets as search.
use super::*;

pub(super) fn actions(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    nav: &SettingsNavStyle,
) {
    let state = &app.settings.modified;
    let count = if state.active {
        layout
            .rows
            .iter()
            .map(|row| {
                if app.modified_scopes(row.setting) == (true, true) {
                    2
                } else {
                    1
                }
            })
            .sum::<usize>()
    } else {
        0
    };
    for &(part, rect) in &layout.reset_actions {
        let label = match part {
            SettingsPart::Modified if state.previewing() => {
                t!("settings-modified-cancel").to_owned()
            }
            SettingsPart::Modified if state.active => {
                format!("{}  {count}", t!("settings-modified-filter"))
            }
            SettingsPart::Modified => t!("settings-modified-filter").to_owned(),
            SettingsPart::AllCategories => t!("settings-modified-all").to_owned(),
            SettingsPart::UndoReset => t!(
                "settings-modified-undo",
                item = state.undo_label().unwrap_or_default()
            ),
            SettingsPart::ConfirmReset => t!("settings-modified-confirm", count = count),
            _ => continue,
        };
        if state.active && part == SettingsPart::Modified || part == SettingsPart::ConfirmReset {
            frame.rounded(rect, nav.active, RADIUS_ROW);
        } else if widgets::hovered_rect(app, rect, layout.nav, None) {
            frame.rounded(rect, nav.hover, RADIUS_ROW);
        }
        let text = truncate_end(frame, &label, app.fonts.ui_small, (rect.w - 12.).max(0.));
        let color = if part == SettingsPart::Modified {
            widgets::title_color(nav.palette)
        } else {
            nav.palette.accent
        };
        ui_text_small(frame, app, rect.x + 6., rect, &text, color, layout.nav);
    }
}

pub(super) fn row(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let s = row.setting;
    let r = row.text;
    let line = Rect::new(r.x, r.y + 4., r.w, 28.);
    let value = app.modified_value(s);
    let value = truncate_end(frame, &value, app.fonts.ui_small, (r.w * 0.42).max(0.));
    let value_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &value);
    let title = widgets::truncate_medium_end(
        frame,
        s.label(),
        app.fonts.ui,
        (r.w - value_w - 12.).max(0.),
    );
    widgets::ui_text_medium(frame, app, r.x, line, &title, widgets::title_color(p), clip);
    ui_text_small(
        frame,
        app,
        r.right() - value_w,
        line,
        &value,
        p.text_muted,
        clip,
    );
    let (user, project) = app.modified_scopes(s);
    for workspace in [false, true] {
        if !(if workspace { project } else { user }) {
            continue;
        }
        let y = r.y + 31. + if workspace && user { 26. } else { 0. };
        let line = Rect::new(r.x, y, r.w, 26.);
        let source = app.reset_source(s, workspace);
        let button = app.reset_rect(row, workspace);
        let room = button.map_or(r.w, |b| b.x - r.x - 4.);
        let source = truncate_end(frame, &source, app.fonts.ui_small, room.max(0.));
        ui_text_small(frame, app, r.x, line, &source, p.text_muted, clip);
        if let Some(rect) = button {
            widgets::reset_link(app, frame, rect, t!("settings-modified-reset"), true, clip);
        }
    }
}
