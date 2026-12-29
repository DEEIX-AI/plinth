use super::*;
use crate::app::workspace::right_sidebar::tools::{Action, Tool};
use icons::UiIcon;
use plinth_theme::ColorPair;

fn surface(app: &App, y: f32) -> Color {
    let p = &app.palette;
    let bg = match app.right_sidebar_card() {
        Some((area, _)) if y < area.y => crate::view::sidebar_outer_bg(
            app,
            app.layout.right_sidebar,
            app.config.ui_right_sidebar_surface,
        ),
        Some(_) => p.sidebar_bg,
        None => workspace_sidebar_bg(app),
    };
    bg.over(p.frame_bg)
}

fn icon_colors(p: &Palette, bg: Color, state: ButtonState) -> ColorPair {
    let ButtonState { active, hovered } = state;
    let fill = if active || hovered {
        p.controls().ghost.resolve(true, hovered, active).background
    } else {
        Color::hex(0).alpha(0.)
    };
    ColorPair::on(
        bg,
        fill,
        if active || hovered {
            p.text
        } else {
            p.chrome_icon()
        },
    )
}

struct RowColors {
    normal: ColorPair,
    hover: ColorPair,
    highlight: ColorPair,
    muted: ColorPair,
    accent: ColorPair,
}

impl RowColors {
    // A dock can use a different surface from the file tree. Resolve once per list.
    fn on(p: &Palette, bg: Color) -> Self {
        let ink = |fg| ColorPair::on(bg, Color::hex(0).alpha(0.), fg);
        let row = |pair: ColorPair| ColorPair::on(bg, pair.background, pair.foreground);
        Self {
            normal: ink(p.text),
            hover: row(p.sidebar.row.hover),
            highlight: row(p.sidebar.row.selected),
            muted: ink(p.text_muted),
            accent: ink(p.accent),
        }
    }
}

fn icon(tool: Tool) -> UiIcon {
    match tool {
        Tool::Outline => UiIcon::ListTree,
        Tool::Incoming => UiIcon::Link,
        Tool::Outgoing => UiIcon::ExternalLink,
        Tool::Tags => UiIcon::Hash,
        Tool::Keys => UiIcon::Database,
        Tool::Properties => UiIcon::Info,
        Tool::Plugins => UiIcon::Puzzle,
    }
}

pub(super) fn tabs(app: &App, frame: &mut Frame<'_>, body: Rect, hits: &mut PanelHits) -> Rect {
    const MIN_SLOT: f32 = 22.;
    let tabs = app.sidebar_tools();
    let current = app.sidebar_tool();
    let toggle = app.layout.right_sidebar_button;
    let dock = app.layout.right_sidebar;
    // Use the full dock for the caption, independent of the card inset below it.
    let available = toggle.x.min(dock.right()) - dock.x - 16.;
    let inline = !app.panels.right_sidebar.peek && toggle.w > 0. && available >= 2. * MIN_SLOT;
    let (area, y, space) = if inline {
        (dock, toggle.y + (toggle.h - 28.) * 0.5, available)
    } else {
        (body, body.y, body.w - 16.)
    };
    let bg = surface(app, y + 14.);
    let count = ((space / MIN_SLOT) as usize).clamp(2, tabs.len());
    let width = (space / count as f32).min(32.);
    let clip = area.intersect(app.layout.window);
    let more = count < tabs.len();
    let visible = count - usize::from(more);
    for i in 0..count {
        let r = Rect::new(area.x + 8. + i as f32 * width, y, width, 28.).inset(1., 1.);
        // Reserve the last visible position for the selected tool after a resize or menu choice.
        let (hit, glyph, active) = if i == visible {
            (
                PanelHit::More,
                UiIcon::Ellipsis,
                app.overlays.menu_button == Some(crate::app::MenuButton::SidebarMore),
            )
        } else {
            let tool = if i + 1 == visible
                && !tabs[..visible].contains(&current)
                && tabs.contains(&current)
            {
                current
            } else {
                tabs[i]
            };
            (PanelHit::Tool(tool), icon(tool), tool == current)
        };
        let state = ButtonState {
            active,
            hovered: app.shell_hovered(r, clip),
        };
        draw_button(frame, &app.palette, r, clip, state);
        icons::ui(
            frame,
            glyph,
            center(r),
            15.,
            icon_colors(&app.palette, bg, state).foreground,
            clip,
        );
        hits.rows.push(r.intersect(clip), hit);
    }
    if inline {
        body
    } else {
        Rect::new(body.x, body.y + 34., body.w, (body.h - 34.).max(0.))
    }
}

pub(super) fn list(
    app: &App,
    frame: &mut Frame<'_>,
    body: Rect,
    hits: &mut PanelHits,
) -> Option<f32> {
    let panel = &app.panels.right_sidebar;
    let tools = &panel.tools;
    let p = &app.palette;
    let tool = app.sidebar_tool();
    let bg = surface(app, body.y);
    let colors = RowColors::on(p, bg);
    let muted = colors.muted.foreground;
    let head = Rect::new(body.x + 14., body.y, body.w - 28., 26.);
    let mut name = tool.title().to_owned();
    if !tools.rows.is_empty() && tool != Tool::Properties {
        name.push_str(&format!("   {}", tools.rows.len()));
    }
    label(
        frame,
        app,
        app.fonts.ui_small,
        (head.x, head),
        &name,
        muted,
        body,
    );
    let mut edge = head.right();
    for (hit, icon, on, show) in [
        (
            PanelHit::Tree,
            UiIcon::FolderTree,
            tools.tree,
            tool == Tool::Tags,
        ),
        (
            PanelHit::Sort,
            UiIcon::ArrowUpNarrowWide,
            tools.alphabetical,
            tool == Tool::Keys || (tool == Tool::Tags && !tools.tree),
        ),
    ] {
        if !show {
            continue;
        }
        edge -= 26.;
        let r = Rect::new(edge, head.y, 24., 24.);
        let state = ButtonState {
            active: on,
            hovered: app.shell_hovered(r, body),
        };
        draw_button(frame, p, r, body, state);
        icons::ui(
            frame,
            icon,
            center(r),
            14.,
            icon_colors(p, bg, state).foreground,
            body,
        );
        hits.rows.push(r.intersect(body), hit);
    }
    let clip = Rect::new(
        body.x + 7.,
        head.bottom() + 2.,
        body.w - 14.,
        (body.bottom() - head.bottom() - 2.).max(0.),
    )
    .intersect(app.layout.window);
    if clip.h <= 0. {
        return None;
    }
    let h = (app.fonts.ui + 14.).max(27.);
    if tools.rows.is_empty() {
        let r = Rect::new(head.x, clip.y, head.w, h);
        let text = ellipsize(frame, &tools.message, app.fonts.ui, head.w);
        label(frame, app, app.fonts.ui, (r.x, r), &text, muted, clip);
    }
    hits.max_scroll = (h * tools.visible.len() as f32 - clip.h).max(0.);
    let mut scroll = panel.plugin.scroll.clamp(0., hits.max_scroll);
    let selected = tools.selected.filter(|_| app.focus == Focus::RightSidebar);
    if panel.plugin.reveal
        && let Some(i) = selected
    {
        let y = i as f32 * h;
        scroll = scroll.min(y).max(y + h - clip.h).clamp(0., hits.max_scroll);
    }
    let active = if tool == Tool::Outline {
        app.outline_current()
    } else {
        None
    };
    let first = (scroll / h).floor() as usize;
    for (position, &i) in tools
        .visible
        .iter()
        .enumerate()
        .skip(first)
        .take((clip.h / h).ceil() as usize + 1)
    {
        let item = &tools.rows[i];
        let r = Rect::new(clip.x, clip.y + position as f32 * h - scroll, clip.w, h);
        let hit = r.intersect(clip);
        if hit.h <= 0. {
            continue;
        }
        let enabled = !matches!(item.action, Action::ReadOnly);
        let action = if enabled {
            Some(PanelHit::Item(i))
        } else if tools.parent(i) {
            Some(PanelHit::Fold(i))
        } else {
            None
        };
        let hovered = action.is_some() && app.shell_hovered(r, clip);
        if selected == Some(position) && hit.h >= r.h - 0.1 {
            hits.keyboard = action;
        }
        let current = selected == Some(position) || (selected.is_none() && active == Some(i));
        let color = if current {
            colors.highlight
        } else if hovered {
            colors.hover
        } else {
            colors.normal
        };
        let secondary = if current || hovered {
            frame.rect_clipped(r.inset(0., 1.), color.background, 5., clip);
            color.foreground
        } else {
            muted
        };
        let mut x = r.x + 8. + item.depth.min(5) as f32 * 11.;
        let disclosure = Rect::new(x - 4., r.y, 17., r.h);
        if tool == Tool::Outline || (tool == Tool::Tags && tools.tree) {
            x += 15.;
        }
        let right = r.right() - 8.;
        let mut end = right;
        if !item.detail.is_empty() {
            let size = app.fonts.ui_small;
            let detail = ellipsize(frame, &item.detail, size, (right - x) * 0.5);
            let w = frame.measure(FontKind::Ui, size, &detail);
            label(frame, app, size, (right - w, r), &detail, secondary, clip);
            end -= w + 10.;
        }
        let name = ellipsize(frame, &item.name, app.fonts.ui, (end - x).max(0.));
        label(
            frame,
            app,
            app.fonts.ui,
            (x, r),
            &name,
            if matches!(item.action, Action::Add) && !current && !hovered {
                colors.accent.foreground
            } else {
                color.foreground
            },
            clip,
        );
        if let Some(action) = action {
            hits.rows.push(hit, action);
        }
        if tools.parent(i) {
            let direction = if tools.folded.contains(&i) {
                icons::Direction::Right
            } else {
                icons::Direction::Down
            };
            icons::chevron(frame, center(disclosure), 8., direction, secondary, clip);
            if enabled {
                hits.rows
                    .push(disclosure.intersect(clip), PanelHit::Fold(i));
            }
        }
    }
    Some(scroll)
}

#[test]
fn right_sidebar_contrast_on_docked_surfaces() {
    for theme in plinth_theme::builtin_themes() {
        for dark in [false, true] {
            let v = theme.variant(dark).unwrap();
            let p = Palette::resolve(v.palette, v, &theme.layout);
            for surface in [p.sidebar_bg, p.secondary_bg(), p.editor_bg] {
                let bg = surface.over(p.frame_bg);
                let c = RowColors::on(&p, bg);
                for pair in [
                    c.normal,
                    c.hover,
                    c.highlight,
                    c.muted,
                    c.accent,
                    icon_colors(&p, bg, ButtonState::default()),
                    icon_colors(
                        &p,
                        bg,
                        ButtonState {
                            active: true,
                            hovered: false,
                        },
                    ),
                    icon_colors(&p, bg, ButtonState::hover(true)),
                ] {
                    assert!(
                        pair.contrast_on(bg) >= plinth_theme::CONTROL_CONTRAST,
                        "{} dark={dark}",
                        theme.meta.id
                    );
                }
            }
        }
    }
}
