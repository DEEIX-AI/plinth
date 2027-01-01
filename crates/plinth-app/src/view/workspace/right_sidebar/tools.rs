use super::*;
use crate::app::workspace::right_sidebar::tools::{Action, LinksFilter, Tool};
use icons::UiIcon;
use plinth_i18n::t;
use plinth_theme::ColorPair;

pub(super) const HEADING_HEIGHT: f32 = 28.;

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
        Tool::Plugin(_) => UiIcon::Puzzle,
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
        let r = Rect::new(area.x + 8. + i as f32 * width, y + 2., width, 24.).inset(1., 0.);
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
        let mut pressed = false;
        if let Some(crate::app::input::ArmedPress::SidebarTab { tool, dragging, .. }) =
            app.pointer.armed_press
        {
            pressed = hit == PanelHit::Tool(tool) && (dragging || hovered);
            if dragging
                && !pressed
                && hovered
                && let PanelHit::Tool(to) = hit
                && let Some((from, to)) = app.sidebar_drop_indices(tool, to)
            {
                let x = if from < to { r.right() } else { r.x - 2. };
                frame.rect_clipped(
                    Rect::new(x, r.y + 2., 2., r.h - 4.),
                    app.palette.text,
                    1.,
                    clip,
                );
            }
        }
        let color = if active {
            frame.rect_clipped(
                r,
                app.palette.tint_neutral(TintTier::Soft),
                RADIUS_ROW,
                clip,
            );
            app.palette.text
        } else if hovered || pressed {
            let pair = app.palette.controls().ghost.resolve(true, hovered, pressed);
            frame.rect_clipped(r, pair.background, RADIUS_ROW, clip);
            ColorPair::on(bg, pair.background, app.palette.text).foreground
        } else {
            app.palette.chrome_icon()
        };
        if let PanelHit::Tool(Tool::Plugin(index)) = hit
            && app.plugin_panels().len() > 1
        {
            let title = &app.plugin_panels()[index].title;
            let initial = unicode_segmentation::UnicodeSegmentation::graphemes(title.trim(), true)
                .next()
                .unwrap_or("·");
            let size = app.fonts.ui_small;
            let w = frame.measure(FontKind::Ui, size, initial);
            label(
                frame,
                app,
                size,
                (r.x + (r.w - w) * 0.5, r),
                initial,
                color,
                r.intersect(clip),
            );
        } else {
            icons::with_emphasized(active, || {
                icons::ui(frame, glyph, center(r), 15., color, clip);
            });
        }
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
    let total = area.w.max(0.);
    let track = Rect::new(area.x, center(area).1 - 12., total, 24.);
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

fn draw_panel_heading(
    app: &App,
    frame: &mut Frame<'_>,
    (head, clip): (Rect, Rect),
    title: &str,
    count_badge: Option<&str>,
    right_limit: f32,
    colors: &RowColors,
) {
    let text_x = head.x + 2.;
    let mut end = right_limit;
    if let Some(count) = count_badge {
        let size = app.fonts.ui_small;
        let cw = frame.measure(FontKind::Ui, size, count);
        label(
            frame,
            app,
            size,
            (end - cw, head),
            count,
            colors.muted.foreground,
            clip,
        );
        end -= cw + 8.;
    }
    let semibold = plinth_render::Faux {
        bold: false,
        italic: false,
        weight: Some(600),
    };
    let shown = ellipsize(frame, title, app.fonts.ui, (end - text_x).max(0.));
    let baseline = crate::view::text::ui_baseline(app, head, app.fonts.ui);
    frame.text_faux(
        FontKind::Ui,
        semibold,
        app.fonts.ui,
        text_x,
        baseline,
        &shown,
        colors.normal.foreground,
        clip,
    );
}

fn draw_controls(
    app: &App,
    frame: &mut Frame<'_>,
    head: Rect,
    colors: &RowColors,
    clip: Rect,
    hits: &mut PanelHits,
) {
    let tool = app.sidebar_tool();
    let tools = &app.panels.right_sidebar.tools;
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
        Tool::Tags => {
            let btn_size = 26.;
            let gap = 2.;
            let sort_rect = Rect::new(head.right() - btn_size, head.y + 1., btn_size, btn_size);
            let tree_rect = Rect::new(
                sort_rect.x - gap - btn_size,
                head.y + 1.,
                btn_size,
                btn_size,
            );
            draw_panel_heading(
                app,
                frame,
                (head, clip),
                tool.title(),
                None,
                tree_rect.x - 6.,
                colors,
            );
            tool_button(
                app,
                frame,
                hits,
                tree_rect,
                PanelHit::Tree,
                UiIcon::NestedList,
                tools.tree,
            );
            tool_button(
                app,
                frame,
                hits,
                sort_rect,
                PanelHit::Sort,
                UiIcon::ArrowUpNarrowWide,
                tools.alphabetical,
            );
        }
        Tool::History => {
            let count = (!tools.rows.is_empty()).then(|| tools.rows.len().to_string());
            draw_panel_heading(
                app,
                frame,
                (head, clip),
                tool.title(),
                count.as_deref(),
                head.right(),
                colors,
            );
        }
        _ => {
            draw_panel_heading(
                app,
                frame,
                (head, clip),
                tool.title(),
                None,
                head.right(),
                colors,
            );
        }
    }
}

fn draw_drill_heading(
    app: &App,
    frame: &mut Frame<'_>,
    (head, body): (Rect, Rect),
    drill_name: &str,
    colors: &RowColors,
    hits: &mut PanelHits,
) {
    let p = &app.palette;
    let tool = app.sidebar_tool();
    let tools = &app.panels.right_sidebar.tools;
    let muted = colors.muted.foreground;
    let edge = head.right();
    let back_w = frame.measure(FontKind::Ui, app.fonts.ui_small, t!("sidebar-drill-back")) + 28.;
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

fn draw_section_heading_row(
    app: &App,
    frame: &mut Frame<'_>,
    (r, clip): (Rect, Rect),
    position: usize,
    item: &crate::app::workspace::right_sidebar::tools::Row,
    colors: &RowColors,
) {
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
        colors.muted.foreground,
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
    let top = if let Some(drill_name) = drill {
        draw_drill_heading(app, frame, (head, body), drill_name, &colors, hits);
        head.bottom() + 4.
    } else if tool == Tool::Outline {
        body.y + 4.
    } else {
        draw_controls(app, frame, head, &colors, body, hits);
        head.bottom() + 4.
    };
    let track =
        Rect::new(body.x, top, body.w, (body.bottom() - top).max(0.)).intersect(app.layout.window);
    if track.h <= 0. {
        return None;
    }
    let clip = Rect::new(track.x + 8., track.y, (track.w - 16.).max(0.), track.h);
    let h = app.sidebar_list_row_height();
    if tools.rows.is_empty() {
        hits.scrollbar = None;
        hits.max_scroll = 0.;
        draw_empty_state(app, frame, (track, track), &tools.message, None);
        return Some(0.);
    }
    let content = h * tools.visible.len() as f32;
    hits.max_scroll = (content - track.h).max(0.);
    hits.scrollbar = (content > track.h && track.h > 0.).then_some((track, content));
    let mut scroll = panel.plugin.scroll.clamp(0., hits.max_scroll);
    let selected = tools.selected.filter(|_| app.focus == Focus::RightSidebar);
    let active = if tool == Tool::Outline {
        tools.active_heading
    } else {
        None
    };
    if panel.plugin.reveal
        && let Some(i) = selected.or_else(|| tools.visible.binary_search(&active?).ok())
    {
        let y = i as f32 * h;
        scroll = scroll.min(y).max(y + h - clip.h).clamp(0., hits.max_scroll);
    }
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
            draw_section_heading_row(app, frame, (r, clip), position, item, &colors);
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
        let pressed = hovered
            && action.is_some_and(|hit| {
                app.pointer.armed_press == Some(crate::app::input::ArmedPress::SidebarTool(hit))
            });
        if selected == Some(position) && hit.h >= r.h - 0.1 {
            hits.keyboard = action;
        }
        let current = selected == Some(position) || (selected.is_none() && active == Some(i));
        let color = if current {
            colors.highlight
        } else if pressed {
            ColorPair::on(bg, p.controls().ghost.pressed.background, p.text)
        } else if hovered {
            colors.hover
        } else {
            colors.normal
        };
        let secondary = if current || hovered || pressed {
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
        let tree_x = outline_text_x(r, item.depth, tools.has_parents);
        let disclosure = outline_disclosure_rect(r, tree_x);
        let tree = tool == Tool::Outline || (tool == Tool::Tags && drill.is_none() && tools.tree);
        if tree {
            if tool == Tool::Tags {
                draw_indent_guides(frame, r.inset(0., 1.), depth, p.chrome_border(), clip);
            }
            x = tree_x;
        } else if item.property_kind.is_some() || matches!(item.action, Action::Add) {
            let glyph = item
                .property_kind
                .map_or(UiIcon::Plus, |kind| property_icon(&item.name, kind));
            icons::ui(frame, glyph, (x + 7., center(r).1), 14., secondary, clip);
            x += 21.;
        } else if let Some(incoming) = item.link_incoming {
            let glyph = if incoming {
                UiIcon::ArrowDownLeft
            } else {
                UiIcon::ArrowUpRight
            };
            icons::ui(frame, glyph, (x + 7., center(r).1), 13.5, secondary, clip);
            x += 20.;
        }
        let right = r.right() - 8.;
        let mut end = right;
        let mut truncated = false;
        let pill_text = if !item.badge.is_empty() {
            Some(item.badge.as_str())
        } else if tool == Tool::Tags && drill.is_none() && !item.detail.is_empty() {
            Some(item.detail.as_str())
        } else {
            None
        };
        if let Some(count) = pill_text {
            let size = app.fonts.ui_small;
            let cw = frame.measure(FontKind::Ui, size, count);
            let pill_w = (cw + 10.).max(20.);
            let pill_h = 18.;
            let pill = Rect::new(end - pill_w, center(r).1 - pill_h * 0.5, pill_w, pill_h);
            let pill_bg = if current || hovered || pressed {
                Color::hex(0).alpha(0.)
            } else {
                p.tint_neutral(TintTier::Subtle)
            };
            if pill_bg.a > 0. {
                frame.rect_clipped(pill, pill_bg, (RADIUS_ROW - 1.).max(2.), clip);
            }
            let pill_fg = ColorPair::on(bg, pill_bg, secondary).foreground;
            label(
                frame,
                app,
                size,
                (pill.x + (pill.w - cw) * 0.5, pill),
                count,
                pill_fg,
                clip,
            );
            end = pill.x - 6.;
        }
        if item.property_kind == Some(plinth_preview::markdown::properties::Kind::Checkbox) {
            let value_x = x + ((right - x) * 0.43).min(128.);
            end = value_x - 8.;
            let checked = item.detail == "true";
            let cx = value_x + 7.;
            let cy = center(r).1;
            if checked {
                let ink = if current {
                    color.foreground
                } else {
                    colors.accent.foreground
                };
                icons::ui(frame, UiIcon::SquareCheck, (cx, cy), 14.5, ink, clip);
            } else {
                let box_r = Rect::new(cx - 6., cy - 6., 12., 12.);
                let outline = icons::rounded_outline(box_r.x, box_r.y, box_r.w, box_r.h, 3.0);
                frame.stroke(&outline, 1.25, secondary, clip);
            }
        } else if item.property_kind.is_some() {
            let value_x = x + ((right - x) * 0.43).min(128.);
            end = value_x - 8.;
            let (raw_value, ink) = if item.detail.is_empty() {
                (t!("properties-empty-value"), secondary)
            } else {
                (item.detail.as_str(), color.foreground)
            };
            let value = ellipsize(frame, raw_value, app.fonts.ui, (right - value_x).max(0.));
            truncated = value != raw_value;
            label(frame, app, app.fonts.ui, (value_x, r), &value, ink, clip);
        } else if !item.detail.is_empty() && !(tool == Tool::Tags && drill.is_none()) {
            let size = app.fonts.ui_small;
            let detail = ellipsize(frame, &item.detail, size, (end - x) * 0.5);
            truncated = detail != item.detail;
            let w = frame.measure(FontKind::Ui, size, &detail);
            label(frame, app, size, (end - w, r), &detail, secondary, clip);
            end -= w + 10.;
        }
        let name = ellipsize(frame, &item.name, app.fonts.ui, (end - x).max(0.));
        let name_color = if item.property_kind.is_some()
            || matches!(item.action, Action::Add)
            || tool == Tool::Outline
        {
            secondary
        } else {
            color.foreground
        };
        if tool == Tool::Outline && current {
            let medium = plinth_render::Faux {
                bold: false,
                italic: false,
                weight: Some(500),
            };
            let baseline = crate::view::text::ui_baseline(app, r, app.fonts.ui);
            frame.text_faux(
                FontKind::Ui,
                medium,
                app.fonts.ui,
                x,
                baseline,
                &name,
                name_color,
                clip,
            );
        } else {
            label(frame, app, app.fonts.ui, (x, r), &name, name_color, clip);
        }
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
            icons::chevron(frame, center(disclosure), 5.5, direction, secondary, clip);
            if enabled {
                hits.rows
                    .push(disclosure.intersect(clip), PanelHit::Fold(i));
            }
        }
    }
    if let Some(thumb) = scrollbar_thumb(track, scroll, content) {
        draw_thumb(
            frame,
            p,
            thumb,
            ThumbLook {
                opacity: 0.65,
                heat: 0.,
            },
        );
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
