use super::*;
use crate::app::workspace::right_sidebar::tools::{Action, LinksFilter, PropsScope, Tool};
use icons::UiIcon;
use plinth_i18n::t;
use plinth_theme::ColorPair;

pub(super) const HEADING_HEIGHT: f32 = 26.;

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
        Tool::Outline => UiIcon::Outline,
        Tool::Links => UiIcon::Related,
        Tool::Tags => UiIcon::Tags,
        Tool::Properties => UiIcon::TableProperties,
        Tool::History => UiIcon::History,
        Tool::Plugins => UiIcon::Puzzle,
    }
}

pub(super) fn tabs(app: &App, frame: &mut Frame<'_>, body: Rect, hits: &mut PanelHits) -> Rect {
    const MIN_SLOT: f32 = 22.;
    let tabs = app.sidebar_tools();
    let current = app.sidebar_tool();
    let toggle = app.layout.right_sidebar_button;
    let dock = app.layout.right_sidebar;
    let available = toggle.x.min(dock.right()) - dock.x - 16.;
    let inline = !app.panels.right_sidebar.peek && toggle.w > 0. && available >= 2. * MIN_SLOT;
    let (area, y, space) = if inline {
        (dock, toggle.y + (toggle.h - 28.) * 0.5, available)
    } else {
        (body, body.y, body.w - 16.)
    };
    let bg = workspace_sidebar_bg(app).over(app.palette.frame_bg);
    let count = ((space / MIN_SLOT) as usize).max(2).min(tabs.len());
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
        let hovered = app.shell_hovered(r, clip);
        let state = ButtonState {
            active: active
                || (hovered
                    && app.pointer.armed_press
                        == Some(crate::app::input::ArmedPress::SidebarTool(hit))),
            hovered,
        };
        draw_button(frame, &app.palette, r, clip, state);
        let color = icon_colors(&app.palette, bg, state).foreground;
        icons::ui(frame, glyph, center(r), 16., color, clip);
        hits.rows.push(r.intersect(clip), hit);
    }
    if inline {
        body
    } else {
        Rect::new(body.x, body.y + 34., body.w, (body.h - 34.).max(0.))
    }
}

fn draw_scope<T: Copy + PartialEq, const N: usize>(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    options: [(T, &str); N],
    current: T,
    hit_for: fn(T) -> PanelHit,
    hits: &mut PanelHits,
) {
    let p = &app.palette;
    let size = app.fonts.ui_small;
    let widths = options.map(|(_, text)| (frame.measure(FontKind::Ui, size, text) + 16.).max(32.));
    let natural = widths.iter().sum::<f32>();
    let total = (natural + 4.).min(area.w);
    let track = Rect::new(
        area.x + (area.w - total) * 0.5,
        center(area).1 - 12.,
        total,
        24.,
    );
    let track_bg = over(workspace_sidebar_bg(app), p.hover_fill());
    let (raised, edge) = segment_colors(p, track_bg);
    frame.rect_clipped(track, p.hover_fill(), 6.0, area);
    let mut x = track.x + 2.;
    for ((value, text), width) in options.into_iter().zip(widths) {
        let hit = hit_for(value);
        let w = width * (total - 4.) / natural;
        let r = Rect::new(x, track.y + 2., w, 20.);
        let active = value == current;
        let hovered = app.shell_hovered(r, area);
        if active {
            frame.rect_clipped(r, edge, 5.5, area);
            frame.rect_clipped(r.inset(0.5, 0.5), raised, 5.0, area);
        } else if hovered {
            let pressed =
                app.pointer.armed_press == Some(crate::app::input::ArmedPress::SidebarTool(hit));
            frame.rect_clipped(
                r,
                p.controls().ghost.resolve(true, true, pressed).background,
                5.0,
                area,
            );
        }
        let color = if active {
            ColorPair::on(track_bg, raised, p.text).foreground
        } else if hovered {
            p.text
        } else {
            ColorPair::on(track_bg, Color::hex(0).alpha(0.), p.text_muted).foreground
        };
        let text = ellipsize(frame, text, size, (w - 2.).max(0.));
        let tw = frame.measure(FontKind::Ui, size, &text);
        label(
            frame,
            app,
            size,
            (r.x + (r.w - tw) * 0.5, r),
            &text,
            color,
            area,
        );
        hits.rows.push(r.intersect(area), hit);
        x += w;
    }
}

fn property_icon(name: &str, kind: plinth_preview::markdown::properties::Kind) -> UiIcon {
    use plinth_preview::markdown::properties::Kind;
    if name.eq_ignore_ascii_case("tags") {
        return UiIcon::Tags;
    }
    match kind {
        Kind::Text => UiIcon::AlignLeft,
        Kind::Date => UiIcon::Calendar,
        Kind::Number => UiIcon::Hash,
        Kind::Checkbox => UiIcon::SquareCheck,
        Kind::Url | Kind::Link => UiIcon::Related,
        Kind::List | Kind::MultiSelect => UiIcon::Outline,
        Kind::Select => UiIcon::Radiobox,
    }
}

fn tool_button(
    app: &App,
    frame: &mut Frame<'_>,
    hits: &mut PanelHits,
    area: Rect,
    hit: PanelHit,
    glyph: UiIcon,
    active: bool,
) {
    let hovered = app.shell_hovered(area, area);
    let pressed =
        hovered && app.pointer.armed_press == Some(crate::app::input::ArmedPress::SidebarTool(hit));
    let state = ButtonState {
        active: active || pressed,
        hovered,
    };
    draw_button(frame, &app.palette, area, area, state);
    let bg = workspace_sidebar_bg(app).over(app.palette.frame_bg);
    icons::ui(
        frame,
        glyph,
        center(area),
        16.,
        icon_colors(&app.palette, bg, state).foreground,
        area,
    );
    hits.rows.push(area.intersect(app.layout.window), hit);
}

/// Keep scope controls in the same place when their trailing sort action appears.
fn draw_controls(app: &App, frame: &mut Frame<'_>, head: Rect, hits: &mut PanelHits) -> bool {
    let tool = app.sidebar_tool();
    let tools = &app.panels.right_sidebar.tools;
    let sort = (
        PanelHit::Sort,
        UiIcon::ArrowUpNarrowWide,
        tools.alphabetical,
    );
    let fold = (
        PanelHit::FoldAll,
        if tools.folded.is_empty() {
            UiIcon::ChevronsDownUp
        } else {
            UiIcon::ChevronsUpDown
        },
        false,
    );
    let mut buttons = [None, None];
    match tool {
        Tool::Links => draw_scope(
            app,
            frame,
            head,
            [
                (LinksFilter::All, t!("sidebar-links-all")),
                (LinksFilter::Incoming, t!("sidebar-links-in")),
                (LinksFilter::Outgoing, t!("sidebar-links-out")),
            ],
            tools.links_filter,
            PanelHit::LinksFilter,
            hits,
        ),
        Tool::Properties => {
            let slot = 30.;
            let scope = if head.w >= 140. {
                head.inset(slot, 0.)
            } else {
                Rect::new(head.x, head.y, head.w - slot, head.h)
            };
            draw_scope(
                app,
                frame,
                scope,
                [
                    (PropsScope::Note, t!("sidebar-props-note")),
                    (PropsScope::All, t!("sidebar-props-all")),
                ],
                tools.props_scope,
                PanelHit::PropsScope,
                hits,
            );
            if tools.props_scope == PropsScope::All {
                let (hit, glyph, active) = sort;
                tool_button(
                    app,
                    frame,
                    hits,
                    Rect::new(scope.right() + 2., head.y, slot - 2., head.h),
                    hit,
                    glyph,
                    active,
                );
            }
        }
        Tool::Tags => {
            buttons[0] = Some((PanelHit::Tree, UiIcon::NestedList, tools.tree));
            buttons[1] = if tools.tree {
                tools.has_parents.then_some(fold)
            } else {
                Some(sort)
            };
        }
        Tool::Outline if tools.has_parents => buttons[0] = Some(fold),
        _ => return false,
    }
    let count = buttons.iter().flatten().count();
    let start = center(head).0 - count as f32 * 15.;
    for (i, (hit, glyph, active)) in buttons.into_iter().flatten().enumerate() {
        let area = Rect::new(start + i as f32 * 30. + 1., head.y, 28., head.h);
        tool_button(app, frame, hits, area, hit, glyph, active);
    }
    true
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
    let bg = workspace_sidebar_bg(app).over(app.palette.frame_bg);
    let mut colors = RowColors::on(p, bg);
    if !app.window_active() {
        colors.highlight = ColorPair::on(bg, p.hover_fill(), p.text_muted);
    }
    let muted = colors.muted.foreground;
    let head = Rect::new(body.x + 12., body.y, body.w - 24., HEADING_HEIGHT);
    let drill = tools.drill_label();
    if let Some(drill_name) = drill {
        let edge = head.right();
        let back_w =
            frame.measure(FontKind::Ui, app.fonts.ui_small, t!("sidebar-drill-back")) + 28.;
        let back = Rect::new(head.x - 4.0, head.y + 1.0, back_w, HEADING_HEIGHT - 2.0);
        let hovered = app.shell_hovered(back, body);
        draw_button(
            frame,
            p,
            back,
            body,
            ButtonState {
                hovered,
                active: hovered
                    && app.pointer.armed_press
                        == Some(crate::app::input::ArmedPress::SidebarTool(PanelHit::Back)),
            },
        );
        let ink = if hovered {
            p.text
        } else {
            colors.accent.foreground
        };
        icons::ui(
            frame,
            UiIcon::ArrowLeft,
            (back.x + 10., center(back).1),
            15.,
            ink,
            body,
        );
        label(
            frame,
            app,
            app.fonts.ui_small,
            (back.x + 18.0, back),
            t!("sidebar-drill-back"),
            ink,
            body,
        );
        hits.rows.push(back.intersect(body), PanelHit::Back);

        let title_x = back.right() + 6.0;
        let prefix = if tool == Tool::Tags { "#" } else { "" };
        let full = format!("{prefix}{drill_name}");
        let count = tools.rows.len().to_string();
        let count_x = edge - frame.measure(FontKind::Ui, app.fonts.ui_small, &count);
        label(
            frame,
            app,
            app.fonts.ui_small,
            (count_x, head),
            &count,
            muted,
            body,
        );
        let shown = ellipsize(
            frame,
            &full,
            app.fonts.ui_small,
            (count_x - title_x - 8.).max(0.0),
        );
        label(
            frame,
            app,
            app.fonts.ui_small,
            (title_x, head),
            &shown,
            colors.normal.foreground,
            body,
        );
    }
    let top = if drill.is_some() || draw_controls(app, frame, head, hits) {
        head.bottom() + 6.
    } else {
        body.y + 4.
    };
    let clip = Rect::new(
        body.x + 8.,
        top,
        body.w - 16.,
        (body.bottom() - top).max(0.),
    )
    .intersect(app.layout.window);
    if clip.h <= 0. {
        return None;
    }
    let h = app.sidebar_list_row_height();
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
        if matches!(item.action, Action::SectionHeading) {
            let gap = if position > 0 { 6. } else { 0. };
            let heading_r = Rect::new(r.x, r.y + gap, r.w, r.h - gap);
            let text_x = heading_r.x + 8.;
            let size = app.fonts.ui_small;
            let count_w = frame.measure(FontKind::Ui, size, &item.detail);
            label(
                frame,
                app,
                size,
                (heading_r.right() - 8. - count_w, heading_r),
                &item.detail,
                muted,
                clip,
            );
            let title = ellipsize(
                frame,
                &item.name,
                size,
                (heading_r.right() - 16. - count_w - text_x).max(0.),
            );
            let semibold = plinth_render::Faux {
                bold: false,
                italic: false,
                weight: Some(600),
            };
            let baseline = crate::view::text::ui_baseline(app, heading_r, size);
            frame.text_faux(
                FontKind::Ui,
                semibold,
                size,
                text_x,
                baseline,
                &title,
                colors.normal.foreground,
                clip,
            );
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
        if selected == Some(position) {
            sidebar_focus_ring(app, frame, Focus::RightSidebar, r.inset(0., 1.), clip);
        }
        let depth = usize::from(item.depth.min(5));
        let mut x = r.x + 8.;
        let tree_x = outline_text_x(r, item.depth);
        let disclosure = Rect::new(tree_x - 19., r.y, 16., r.h);
        let tree = tool == Tool::Outline || (tool == Tool::Tags && drill.is_none() && tools.tree);
        if tree {
            draw_indent_guides(frame, r.inset(0., 1.), depth, p.chrome_border(), clip);
            x = tree_x;
        } else if item.property_kind.is_some() || matches!(item.action, Action::Add) {
            let glyph = item
                .property_kind
                .map_or(UiIcon::Plus, |kind| property_icon(&item.name, kind));
            icons::ui(frame, glyph, (x + 7., center(r).1), 14., secondary, clip);
            x += 21.;
        } else if tool == Tool::Links && tools.links_filter == LinksFilter::All {
            x += 16.;
        }
        let right = r.right() - 8.;
        let mut end = right;
        let mut truncated = false;
        if item.property_kind.is_some() {
            let value_x = x + ((right - x) * 0.43).min(128.);
            end = value_x - 8.;
            let value = ellipsize(frame, &item.detail, app.fonts.ui, (right - value_x).max(0.));
            truncated = value != item.detail;
            label(
                frame,
                app,
                app.fonts.ui,
                (value_x, r),
                &value,
                color.foreground,
                clip,
            );
        } else if !item.detail.is_empty() {
            let size = app.fonts.ui_small;
            let detail = ellipsize(frame, &item.detail, size, (right - x) * 0.5);
            truncated = detail != item.detail;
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
            if item.property_kind.is_some() || matches!(item.action, Action::Add) {
                secondary
            } else {
                color.foreground
            },
            clip,
        );
        if let Some(action) = action {
            if truncated || name != item.name {
                hits.truncated.push(i);
            }
            hits.rows.push(hit, action);
        }
        if tools.parent(i) {
            let direction = if tools.folded.contains(&i) {
                icons::Direction::Right
            } else {
                icons::Direction::Down
            };
            icons::chevron(frame, center(disclosure), 7.5, direction, secondary, clip);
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
