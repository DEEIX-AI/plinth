//! External changes use the current palette and the same line colors as Diff.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::super::*;
    use crate::app::review::{Action, ReviewState, Style};
    use plinth_config::review::ChangeKind;
    use plinth_i18n::t;

    pub(in crate::view) const HUNK_KEYS: [&str; 2] = if cfg!(target_os = "macos") {
        ["⌃⌥⌫", "⌃⌥↩"]
    } else {
        ["Ctrl+Alt+⌫", "Ctrl+Alt+↵"]
    };

    pub(in crate::view) fn tooltip(app: &App, action: Action) -> Option<(Rect, String)> {
        let state = &app.history.changes;
        if let Action::Open(i) = action {
            let file = state.snapshot.report.changes.get(i)?;
            let row = state.sidebar.iter().find(|c| c.action == Some(action))?;
            let path = match &file.kind {
                ChangeKind::Renamed { from } => format!("{from} → {}", file.path),
                _ => file.path.clone(),
            };
            return Some((row.clip, path));
        }
        let arrows = if cfg!(target_os = "macos") {
            "⌃⌥"
        } else {
            "Ctrl+Alt+"
        };
        let title = match action {
            Action::ToggleInline if state.inline.hidden => t!("workspace-review-show").to_owned(),
            Action::ToggleInline => t!("workspace-review-hide").to_owned(),
            Action::PrevHunk => format!("{}  {arrows}↑", t!("workspace-tip-previous-change")),
            Action::NextHunk => format!("{}  {arrows}↓", t!("workspace-tip-next-change")),
            Action::RestoreHunk => {
                format!("{}  {}", t!("workspace-review-revert-here"), HUNK_KEYS[0])
            }
            Action::KeepHunk => format!("{}  {}", t!("workspace-review-keep-here"), HUNK_KEYS[1]),
            _ => return None,
        };
        let rect = state.inline.hits.iter().find(|(_, a)| *a == action)?.0;
        Some((rect, title))
    }

    pub(in crate::view) fn draw_panel(app: &App, frame: &mut Frame<'_>) {
        let state = &app.history.changes;
        draw(app, frame, state, true);
        if let Some(thumb) = state.thumb() {
            frame.rect_clipped(thumb, app.palette.text_dim.alpha(0.55), 1.0, state.panel);
        }
    }

    pub(in crate::view) fn draw_bar(app: &App, frame: &mut Frame<'_>) {
        let state = &app.history.changes;
        if state.bar.h > 0.0 {
            let bar = state.bar;
            frame.rect_clipped(
                Rect::new(bar.x, bar.bottom() - 1.0, bar.w, 1.0),
                app.palette.chrome_border(),
                0.0,
                bar,
            );
            draw(app, frame, state, false);
        }
    }

    fn compact_count(n: usize) -> String {
        if n < 1000 {
            n.to_string()
        } else {
            format!("{:.1}k", n as f64 / 1000.0)
        }
    }

    fn draw(app: &App, frame: &mut Frame<'_>, state: &ReviewState, sidebar: bool) {
        let p = &app.palette;
        let size = app.fonts.ui_small;
        let controls = if sidebar {
            &state.sidebar
        } else {
            &state.buttons
        };
        for c in controls {
            let (rect, clip) = (c.rect, c.clip);
            if clip.h <= 0.0 || clip.w <= 0.0 {
                continue;
            }
            let hover = c.action.is_some_and(|a| {
                app.pointer.hover == Hover::Preview(crate::app::PreviewHover::Review(a))
            });
            let disabled = c.action.is_none() && matches!(c.style, Style::Button);
            let selected = matches!(
                c.style,
                Style::Item(true)
                    | Style::Folder { selected: true, .. }
                    | Style::Selected
                    | Style::Primary
            );
            let button = matches!(
                c.style,
                Style::Primary | Style::Button | Style::Selected | Style::Warning
            );
            let primary = sidebar && matches!(c.style, Style::Primary);
            let mut color = if disabled {
                p.text_dim
            } else if primary {
                p.text_on_accent
            } else if selected {
                p.accent
            } else if matches!(c.style, Style::Warning) {
                p.git_deleted
            } else if matches!(c.style, Style::External | Style::Muted | Style::Heading(_)) {
                p.text_muted
            } else {
                p.text
            };
            if hover || selected || button {
                let fill = if primary {
                    if hover {
                        p.accent_fill.mix(p.text_on_accent, 0.88)
                    } else {
                        p.accent_fill
                    }
                } else if selected {
                    p.accent.alpha(if hover { 0.22 } else { 0.12 })
                } else {
                    p.text.alpha(if hover { 0.105 } else { 0.055 })
                };
                let radius = if sidebar && button { rect.h * 0.5 } else { 6.0 };
                frame.rect_clipped(rect, fill, radius, clip);
            }
            let baseline = text::ui_baseline(app, rect, size);
            let mut x = rect.x + 5.0;
            let mut right = rect.right() - 5.0;
            let cy = rect.y + rect.h * 0.5;
            match c.style {
                Style::Heading(folded) | Style::Chevron(folded) => {
                    let dir = if folded {
                        icons::Direction::Right
                    } else {
                        icons::Direction::Down
                    };
                    icons::chevron(frame, (rect.x + 10.0, cy), 6.0, dir, p.text_muted, clip);
                    x += 16.0;
                }
                Style::External => {
                    icons::download(frame, (x + 7.0, cy), color, clip);
                    x += 19.0;
                }
                Style::Folder { open, .. } => {
                    icons::folder(
                        frame,
                        (rect.x + 1.0, (cy - 6.0).round()),
                        open,
                        p.accent,
                        clip,
                    );
                    x += 17.0;
                }
                Style::Item(_) => {
                    let mut icon = p.text_muted;
                    if let Some(Action::Open(i)) = c.action
                        && let Some(change) = state.snapshot.report.changes.get(i)
                    {
                        match change.kind {
                            ChangeKind::Added => {
                                icon = p.git_added;
                                color = icon;
                            }
                            ChangeKind::Deleted => {
                                icon = p.git_deleted;
                                color = icon;
                            }
                            ChangeKind::Renamed { .. } => icon = p.accent,
                            ChangeKind::Modified => {}
                        }
                    }
                    icons::document(frame, (x, cy - 6.5), (10.5, 13.0), icon, clip);
                    x += 16.0;
                }
                _ => {}
            }
            if let Some(stats) = c.stats {
                let small = (size - 1.0).max(9.0);
                let y = text::ui_baseline(app, rect, small);
                if stats.partial {
                    right -= frame.measure(FontKind::Ui, small, "…");
                    frame.text(FontKind::Ui, small, right, y, "…", p.text_dim, clip);
                }
                for (count, sign, tint) in [
                    (stats.deleted, "−", p.git_deleted),
                    (stats.added, "+", p.git_added),
                ] {
                    if count == 0 {
                        continue;
                    }
                    let part = format!("{sign}{}", compact_count(count));
                    right -= frame.measure(FontKind::Ui, small, &part);
                    frame.text(FontKind::Ui, small, right, y, &part, tint, clip);
                    right -= 6.0;
                }
            }
            let label = ellipsize(frame, &c.label, size, (right - x).max(0.0));
            if button {
                x = (rect.x + (rect.w - frame.measure(FontKind::Ui, size, &label)) * 0.5).max(x);
            }
            frame.text(FontKind::Ui, size, x, baseline, &label, color, clip);
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use crate::app::App;
    use crate::app::review::Action;
    use plinth_render::{Frame, Rect};

    pub(in crate::view) fn tooltip(_app: &App, _action: Action) -> Option<(Rect, String)> {
        None
    }
    pub(in crate::view) fn draw_panel(_app: &App, _frame: &mut Frame<'_>) {}
    pub(in crate::view) fn draw_bar(_app: &App, _frame: &mut Frame<'_>) {}
}

pub(super) use imp::*;
