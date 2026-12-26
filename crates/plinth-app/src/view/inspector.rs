//! 右侧边栏「历史」面板：无边框轻盈时间线检查器，统一复用右侧边栏命中、悬停、提示与滚动视口管线。

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use plinth_cpui::HitMap;
    use plinth_cpui::widgets::paint_segment_track;
    use plinth_editor::git::revisions::Source;
    use plinth_render::Faux;

    use super::super::*;
    use crate::app::ScrollTarget;
    use crate::app::inspector::{
        Action, Filter, InspectorFrame, Panel, Row, Scope, kind_label, source_label,
    };
    use crate::app::workspace::local_history::format_timestamp;
    use crate::app::workspace::right_sidebar::RightSidebarHit;

    const PAD_X: f32 = 12.0;
    const PAD_TOP: f32 = 6.0;
    const MEDIUM: Faux = Faux {
        bold: false,
        italic: false,
        weight: Some(500),
    };
    const SEMIBOLD: Faux = Faux {
        bold: false,
        italic: false,
        weight: Some(600),
    };

    fn row_text(p: &Panel, row: Row) -> (String, String) {
        match row {
            Row::Version(i) => {
                let v = &p.entries[i];
                let label = source_label(&v.source);
                let time = format_timestamp(v.timestamp_ms);
                let detail = match &v.source {
                    Source::Git(_, oid, _) => format!(
                        "Git · {} · {} · {time}",
                        &oid[..oid.len().min(7)],
                        v.author.as_deref().unwrap_or_default()
                    ),
                    _ if v.note.is_some() => format!("{label} · {time}"),
                    _ => time,
                };
                (v.note.clone().unwrap_or_else(|| label.to_owned()), detail)
            }
            Row::Group(i, n) => {
                let text = if p.expanded.contains(&i) {
                    t!("history-collapse", count = n)
                } else {
                    t!("history-group", count = n)
                };
                (text, format_timestamp(p.entries[i].timestamp_ms))
            }
            Row::Archive(i) => {
                let a = &p.archives[i];
                let count = t!("history-count", count = a.count);
                let detail = format!("{count} · {}", format_timestamp(a.timestamp_ms));
                (
                    a.note
                        .clone()
                        .unwrap_or_else(|| kind_label(a.kind).to_owned()),
                    detail,
                )
            }
            Row::File(i) => {
                let path = &p.files[i].0;
                (
                    path.rsplit('/').next().unwrap_or(path).to_owned(),
                    path.clone(),
                )
            }
            Row::Link(i) => {
                let path = &p.links[i];
                (
                    plinth_editor::display_name(path).into_owned(),
                    path.strip_prefix(p.root().unwrap_or(path))
                        .unwrap_or(path)
                        .to_string_lossy()
                        .into_owned(),
                )
            }
        }
    }

    pub(in crate::view) fn tooltip(app: &App, a: Action) -> Option<(Rect, String)> {
        let p = &app.history.inspector.panel;
        let rect = app
            .hits
            .right_sidebar
            .rect_of(&RightSidebarHit::History(a))?;
        let text = match a {
            Action::Restore => t!("history-restore-tip"),
            Action::Refresh => t!("history-refresh"),
            Action::Search => t!("history-search"),
            Action::Clear => t!("history-clear"),
            Action::Add => t!("history-tracked"),
            Action::Temporary => t!("history-temporary-tip"),
            Action::Current => t!("history-current"),
            Action::Row(i) => {
                let row = *p.rows.get(i)?;
                let (title, detail) = row_text(p, row);
                return Some((rect, format!("{title} · {detail}")));
            }
            _ => return None,
        };
        Some((rect, text.to_owned()))
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum BtnStyle {
        Ghost,
        Soft,
        Accent,
    }

    struct Paint<'a, 'b> {
        app: &'a App,
        frame: &'a mut Frame<'b>,
        hits: &'a mut HitMap<RightSidebarHit>,
        clip: Rect,
        size: f32,
        side_bg: Color,
    }

    impl Paint<'_, '_> {
        fn hovered(&self, clip: Rect, a: Action) -> bool {
            let (mx, my) = self.app.mouse();
            self.app.pointer.hover
                == Hover::Sidebar(SidebarHover::RightSidebar(RightSidebarHit::History(a)))
                && clip.contains(mx, my)
        }

        fn active_colors(&self) -> (Color, Color) {
            crate::view::workspace::workspace_active_row_colors(self.app)
        }

        fn text(
            &mut self,
            r: Rect,
            label: &str,
            size: f32,
            color: Color,
            centered: bool,
            faux: Option<Faux>,
        ) {
            let clip = r.intersect(self.clip);
            if clip.w < 1. || clip.h < 1. {
                return;
            }
            let title = ellipsize(self.frame, label, size, r.w);
            let measured = match faux {
                Some(f) => self.frame.measure_faux(FontKind::Ui, f, size, &title),
                None => self.frame.measure(FontKind::Ui, size, &title),
            };
            let x = if centered {
                r.x + (r.w - measured) * 0.5
            } else {
                r.x
            };
            let baseline = text::ui_baseline(self.app, r, size);
            match faux {
                Some(f) => {
                    self.frame
                        .text_faux(FontKind::Ui, f, size, x, baseline, &title, color, clip);
                }
                None => {
                    self.frame
                        .text(FontKind::Ui, size, x, baseline, &title, color, clip);
                }
            }
        }

        fn button(&mut self, r: Rect, a: Action, title: &str, on: bool, style: BtnStyle) {
            let clip = r.intersect(self.clip);
            if clip.w < 1. || clip.h < 1. {
                return;
            }
            let p = &self.app.palette;
            let theme = p.cpui_theme();
            let hover = self.hovered(clip, a);
            self.hits.push(clip, RightSidebarHit::History(a));
            let (active_fill, active_text) = self.active_colors();

            let ink = match style {
                BtnStyle::Accent => {
                    let fill = if hover {
                        p.accent.alpha(if p.dark { 0.28 } else { 0.18 })
                    } else {
                        active_fill
                    };
                    self.frame.rect_clipped(r, fill, p.control_radius, clip);
                    active_text
                }
                BtnStyle::Soft => {
                    let fill = if on {
                        active_fill
                    } else {
                        theme.pill_bg(hover)
                    };
                    self.frame.rect_clipped(r, fill, p.control_radius, clip);
                    if on {
                        active_text
                    } else if hover {
                        p.text
                    } else {
                        p.text_muted
                    }
                }
                BtnStyle::Ghost => {
                    if on {
                        self.frame
                            .rect_clipped(r, active_fill, p.control_radius, clip);
                    } else if hover {
                        self.frame.rect_clipped(
                            r,
                            p.sidebar.row.hover.background,
                            p.control_radius,
                            clip,
                        );
                    }
                    if on {
                        active_text
                    } else if hover {
                        p.text
                    } else {
                        p.text_muted
                    }
                }
            };

            let c = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            match a {
                Action::Clear => icons::close(self.frame, c, 8.5, ink, clip),
                Action::Refresh => icons::refresh(self.frame, c, ink, clip),
                Action::Search => icons::search(self.frame, c, 0.88, ink, clip),
                _ => {
                    let faux = (on || style == BtnStyle::Accent).then_some(MEDIUM);
                    self.text(
                        Rect::new(r.x + 5., r.y, (r.w - 10.).max(0.), r.h),
                        title,
                        self.size,
                        ink,
                        !matches!(a, Action::Switch | Action::Current),
                        faux,
                    );
                }
            }
        }

        fn render(&mut self, p: &Panel, body: Rect) -> (f32, Rect, f32) {
            let palette = &self.app.palette;
            let theme = palette.cpui_theme();
            let x = body.x + PAD_X;
            let right = body.right() - PAD_X;
            let w = (right - x).max(0.0);
            let mut y = body.y + PAD_TOP;
            let size = self.size;
            let small = (size - 0.5).max(10.5);
            let file = p.scope == Scope::File;
            let compact = body.h < 320.;
            self.clip = body;

            // 1. 顶部操作行：范围切换、搜索、刷新
            if body.h > 170. {
                let mut trail = right - 24.0;
                self.button(
                    Rect::new(trail, y, 24., 24.),
                    Action::Refresh,
                    "",
                    false,
                    BtnStyle::Ghost,
                );
                if !matches!(p.scope, Scope::Links(_)) {
                    trail -= 26.0;
                    self.button(
                        Rect::new(trail, y, 24., 24.),
                        Action::Search,
                        "",
                        !p.query.is_empty(),
                        BtnStyle::Ghost,
                    );
                }
                let lead_w = (trail - x - 4.0).max(0.0);
                let switch = match p.scope {
                    Scope::File => t!("history-workspace"),
                    Scope::Workspace | Scope::Links(_) => t!("history-back"),
                    Scope::Files(_) => t!("history-back-archives"),
                };
                if p.root().is_some()
                    && (p.file().is_some() || !matches!(p.scope, Scope::Workspace))
                {
                    self.button(
                        Rect::new(x, y, lead_w, 24.),
                        Action::Switch,
                        &format!("{} {switch}", if file { "↗" } else { "‹" }),
                        false,
                        BtnStyle::Ghost,
                    );
                } else {
                    self.text(
                        Rect::new(x + 2., y, lead_w, 24.),
                        if file {
                            t!("history-timeline")
                        } else {
                            t!("history-workspace")
                        },
                        size,
                        palette.text_muted,
                        false,
                        Some(MEDIUM),
                    );
                }
                y += 30.;
                if file
                    && !compact
                    && p.selected.is_none()
                    && !p.loading()
                    && p.file().is_some_and(plinth_preview::markdown::is_markdown)
                {
                    self.button(
                        Rect::new(x, y, w, 24.),
                        Action::Temporary,
                        if p.temporary() {
                            t!("history-temporary-clear")
                        } else {
                            t!("history-temporary-add")
                        },
                        false,
                        BtnStyle::Soft,
                    );
                    y += 30.;
                }
                if p.scope == Scope::Workspace
                    && let Some(root) = p.root()
                {
                    let tracking = self.app.review_enabled_for(root);
                    let pending = self.app.review_tracking_pending();
                    let action = Rect::new(x, y, w, 24.);
                    if pending {
                        self.text(
                            action,
                            t!("history-track-pending"),
                            small,
                            palette.text_muted,
                            true,
                            None,
                        );
                    } else {
                        self.button(
                            action,
                            Action::Track,
                            if tracking {
                                t!("history-stop-tracking")
                            } else {
                                t!("history-track-workspace")
                            },
                            false,
                            BtnStyle::Soft,
                        );
                    }
                    y += 30.;
                    if tracking && !pending {
                        self.button(
                            Rect::new(x, y, w, 24.),
                            Action::Add,
                            t!("history-add"),
                            true,
                            BtnStyle::Accent,
                        );
                        y += 30.;
                    } else if !pending && p.can_cleanup && !p.loading() {
                        self.button(
                            Rect::new(x, y, w, 24.),
                            Action::Cleanup,
                            t!("history-cleanup"),
                            false,
                            BtnStyle::Soft,
                        );
                        y += 30.;
                    }
                }
            }

            // 2. 紧凑状态与链接条（移除与「信息」重复的字数统计和白底卡片框）
            if file && (!compact || p.selected.is_some()) && p.file().is_some() {
                let mut trail = right;
                for (incoming, label) in [
                    (true, t!("history-incoming")),
                    (false, t!("history-outgoing")),
                ] {
                    let Some(count) = p.counts[usize::from(incoming)] else {
                        continue;
                    };
                    let chip_text = format!("{label} {count}");
                    let chip_w = (self.frame.measure(FontKind::Ui, small, &chip_text) + 12.0)
                        .clamp(38.0, 92.0);
                    if trail - chip_w < x + 64.0 {
                        break;
                    }
                    trail -= chip_w;
                    self.button(
                        Rect::new(trail, y, chip_w, 22.),
                        Action::Links(incoming),
                        &chip_text,
                        false,
                        BtnStyle::Ghost,
                    );
                    trail -= 2.0;
                }
                let cur_w = (trail - x - 4.0).max(0.0);
                let cur_on = self.app.editor.active().map(|d| d.id) != p.preview;
                self.button(
                    Rect::new(x, y, cur_w, 22.),
                    Action::Current,
                    t!("history-current"),
                    cur_on,
                    BtnStyle::Ghost,
                );
                y += 28.;
            }

            // 3. 搜索筛选词条（无描边柔底胶囊）
            if !p.query.is_empty() {
                let chip = Rect::new(x, y, w, 24.);
                self.frame.rect_clipped(
                    chip,
                    palette.sidebar.search.normal.background,
                    palette.control_radius,
                    body,
                );
                self.text(
                    Rect::new(chip.x + 8., chip.y, (chip.w - 30.).max(0.), 24.),
                    &p.query,
                    size,
                    palette.accent,
                    false,
                    Some(MEDIUM),
                );
                self.button(
                    Rect::new(chip.right() - 22., chip.y + 2., 20., 20.),
                    Action::Clear,
                    "",
                    false,
                    BtnStyle::Ghost,
                );
                y += 30.;
            }

            // 4. Plinth 风格分段筛选条（全部 / 存档 / 保存 / Git）
            if file && !p.entries.is_empty() && body.h > 210. {
                let count = if p.git { 4 } else { 3 };
                let track = Rect::new(x, y, w, 26.);
                let inner_w = (w - 4.).max(0.);
                let seg_w = inner_w / count as f32;
                let active_idx = match p.filter {
                    Filter::All => 0,
                    Filter::Archives => 1,
                    Filter::Saves => 2,
                    Filter::Git if p.git => 3,
                    Filter::Git => 0,
                };
                let active_slot = Rect::new(
                    track.x + 2. + seg_w * active_idx as f32,
                    track.y + 2.,
                    seg_w,
                    track.h - 4.,
                );
                paint_segment_track(
                    self.frame,
                    theme,
                    track,
                    self.side_bg,
                    Some(active_slot),
                    body,
                );
                for (i, (filter, name)) in [
                    (Filter::All, t!("history-all")),
                    (Filter::Archives, t!("history-archives")),
                    (Filter::Saves, t!("history-saves")),
                    (Filter::Git, "Git"),
                ]
                .into_iter()
                .take(count)
                .enumerate()
                {
                    let seg = Rect::new(
                        track.x + 2. + seg_w * i as f32,
                        track.y + 2.,
                        seg_w,
                        track.h - 4.,
                    );
                    let clip = seg.intersect(self.clip);
                    if clip.w < 1. || clip.h < 1. {
                        continue;
                    }
                    let act = Action::Filter(filter);
                    self.hits.push(clip, RightSidebarHit::History(act));
                    let selected = filter == p.filter;
                    let hovered = self.hovered(clip, act);
                    if !selected && hovered {
                        self.frame.rect_clipped(
                            seg,
                            palette.sidebar.search.hover.background,
                            theme.row_radius,
                            clip,
                        );
                    }
                    let ink = if selected || hovered {
                        palette.text
                    } else {
                        palette.text_muted
                    };
                    self.text(
                        Rect::new(seg.x + 2., seg.y, (seg.w - 4.).max(0.), seg.h),
                        name,
                        small,
                        ink,
                        true,
                        selected.then_some(MEDIUM),
                    );
                }
                y += 34.;
            }

            // 5. 极细分隔线与分组小标题（与左侧栏「置顶 / 文档」及信息/大纲面板对齐）
            if !compact {
                self.frame
                    .rect_clipped(Rect::new(x, y, w, 1.), theme.divider, 0., body);
                y += 8.;
                let section = match p.scope {
                    Scope::File => t!("history-timeline").to_owned(),
                    Scope::Workspace => t!("history-workspace").to_owned(),
                    Scope::Files(ts) => format_timestamp(ts),
                    Scope::Links(true) => t!("history-incoming").to_owned(),
                    Scope::Links(false) => t!("history-outgoing").to_owned(),
                };
                self.text(
                    Rect::new(x + 2., y, w, 20.),
                    &section,
                    size,
                    palette.text_dim,
                    false,
                    Some(SEMIBOLD),
                );
                y += 24.;
            }

            let bottom = self.render_footer(p, body, x, w, small);
            let list = Rect::new(body.x + 6., y, (body.w - 12.).max(0.), (bottom - y).max(0.));
            let (scroll, content_h) = self.list(p, list);
            (scroll, list, content_h)
        }

        fn render_footer(&mut self, p: &Panel, body: Rect, x: f32, w: f32, small: f32) -> f32 {
            let file = p.scope == Scope::File;
            let compact = body.h < 320.;
            let palette = &self.app.palette;
            let theme = palette.cpui_theme();
            let size = self.size;
            let start_bottom = body.bottom() - 10.;
            let mut bottom = start_bottom;

            if let Some(i) = p.anchor.and_then(|i| p.entries.get(i)) {
                bottom -= 22.;
                self.text(
                    Rect::new(x + 2., bottom, w, 20.),
                    &format!(
                        "{} · {}",
                        t!("history-base"),
                        format_timestamp(i.timestamp_ms)
                    ),
                    small,
                    palette.accent,
                    false,
                    Some(MEDIUM),
                );
            }
            if p.loading() && !p.rows.is_empty() {
                bottom -= 24.;
                self.text(
                    Rect::new(x, bottom, w, 22.),
                    t!("history-loading"),
                    size,
                    palette.text_muted,
                    true,
                    None,
                );
            } else if let Some(selected) = p.selected {
                if file
                    && !compact
                    && let Some(item) = p.entries.get(selected)
                {
                    bottom -= 20.;
                    let label = format!(
                        "{} · {}",
                        source_label(&item.source),
                        format_timestamp(item.timestamp_ms)
                    );
                    self.text(
                        Rect::new(x + 2., bottom, w, 18.),
                        &label,
                        small,
                        palette.text_dim,
                        false,
                        None,
                    );
                }
                bottom -= 32.;
                if file {
                    let gap = 5.;
                    let count = if p.can_restore() { 3 } else { 2 };
                    let part = (w - gap * (count - 1) as f32).max(0.) / count as f32;
                    for (i, (act, name, on, style)) in [
                        (
                            Action::Anchor,
                            if p.anchor.is_some() {
                                t!("history-reset")
                            } else {
                                t!("history-anchor")
                            },
                            p.anchor.is_some(),
                            BtnStyle::Soft,
                        ),
                        (
                            Action::Compare,
                            if p.anchor.is_some() && p.anchor != p.selected {
                                t!("history-pair")
                            } else {
                                t!("history-compare")
                            },
                            true,
                            BtnStyle::Accent,
                        ),
                        (
                            Action::Restore,
                            t!("history-restore"),
                            false,
                            BtnStyle::Soft,
                        ),
                    ]
                    .into_iter()
                    .take(count)
                    .enumerate()
                    {
                        self.button(
                            Rect::new(x + (part + gap) * i as f32, bottom, part, 26.),
                            act,
                            name,
                            on,
                            style,
                        );
                    }
                } else if matches!(p.scope, Scope::Files(_)) {
                    self.button(
                        Rect::new(x, bottom, w, 26.),
                        Action::OpenFile,
                        t!("history-open"),
                        true,
                        BtnStyle::Accent,
                    );
                }
            }
            if !p.rows.is_empty()
                && let Some(error) = &p.error
            {
                bottom -= 22.;
                self.text(
                    Rect::new(x + 2., bottom, w, 20.),
                    error,
                    small,
                    palette.warning,
                    false,
                    None,
                );
            }
            let more = file && p.more && matches!(p.filter, Filter::All | Filter::Git);
            if more {
                bottom -= 28.;
                self.button(
                    Rect::new(x, bottom, w, 24.),
                    Action::More,
                    t!("history-more"),
                    false,
                    BtnStyle::Soft,
                );
            }
            if bottom < start_bottom {
                bottom -= 8.;
                self.frame
                    .rect_clipped(Rect::new(x, bottom, w, 1.), theme.divider, 0., body);
                bottom -= 4.;
            }
            bottom
        }

        fn list(&mut self, p: &Panel, list: Rect) -> (f32, f32) {
            self.clip = list;
            let ink = &self.app.palette;
            let size = self.size;
            let small = (size - 0.5).max(10.5);
            let stride = (size * 2. + 26.).max(48.);
            let height = p.rows.len() as f32 * stride;
            let view = self
                .app
                .scroll_viewport(ScrollTarget::RightSidebar, list, height, p.scroll);
            let scroll = view.visual_offset();
            let offset = view.metrics().offset;
            let (active_fill, active_text) = self.active_colors();

            if p.rows.is_empty() {
                let title = if p.loading() {
                    t!("history-loading")
                } else if let Some(error) = p.error.as_deref() {
                    error
                } else {
                    match p.scope {
                        Scope::Links(_) => t!("history-empty-links"),
                        Scope::Workspace if p.query.is_empty() => t!("history-empty-workspace"),
                        Scope::File if p.query.is_empty() && p.filter == Filter::All => {
                            t!("history-empty-file")
                        }
                        _ => t!("history-empty"),
                    }
                };
                self.text(
                    Rect::new(list.x + 8., list.y + 8., (list.w - 16.).max(0.), 26.),
                    title,
                    size,
                    ink.text_dim,
                    false,
                    None,
                );
            }

            let start = (scroll / stride) as usize;
            for (i, &row) in p.rows.iter().enumerate().skip(start) {
                let y = list.y + i as f32 * stride - scroll;
                if y >= list.bottom() {
                    break;
                }
                let r = Rect::new(list.x + 2., y, (list.w - 6.).max(0.), stride - 2.);
                let clip = r.intersect(list);
                let on = match row {
                    Row::Version(index) | Row::File(index) => p.selected == Some(index),
                    _ => false,
                };
                let action = Action::Row(i);
                self.hits.push(clip, RightSidebarHit::History(action));
                let hover = self.hovered(clip, action);
                let base = matches!(row, Row::Version(j) if p.anchor == Some(j));
                if on {
                    self.frame.rect_clipped(r, active_fill, 6., list);
                } else if base {
                    self.frame.rect_clipped(r, ink.accent.alpha(0.08), 6., list);
                } else if hover {
                    self.frame
                        .rect_clipped(r, ink.sidebar.row.hover.background, 6., list);
                }
                let (title, detail) = row_text(p, row);
                let x = r.x + 14.;
                let color = match row {
                    Row::Version(k) if matches!(p.entries[k].source, Source::Git(..)) => {
                        ink.git_added
                    }
                    Row::Version(k) if crate::app::inspector::is_save(&p.entries[k].source) => {
                        ink.text_dim
                    }
                    Row::Group(..) | Row::Link(_) | Row::File(_) => ink.text_dim,
                    _ => ink.accent,
                };
                let radius = if on || base { 4.2 } else { 3.2 };
                self.frame.rect_clipped(
                    Rect::new(x - 0.5, y, 1., stride),
                    ink.cpui_theme().divider,
                    0.,
                    list,
                );
                self.frame.rect_clipped(
                    Rect::new(x - radius, y + 15. - radius, 2. * radius, 2. * radius),
                    color,
                    radius,
                    list,
                );
                let text_w = (r.right() - x - 16.).max(0.);
                self.text(
                    Rect::new(x + 12., y + 4., text_w, 20.),
                    &title,
                    size,
                    if on || base { active_text } else { ink.text },
                    false,
                    (on || base).then_some(MEDIUM),
                );
                self.text(
                    Rect::new(x + 12., y + 24., text_w, 18.),
                    &detail,
                    small,
                    ink.text_dim,
                    false,
                    None,
                );
            }
            (offset, height)
        }
    }

    pub(in crate::view) fn draw_in(
        app: &App,
        frame: &mut Frame<'_>,
        body: Rect,
        all_hits: &mut HitMap<RightSidebarHit>,
    ) -> InspectorFrame {
        let p = &app.history.inspector.panel;
        let mut paint = Paint {
            app,
            frame,
            hits: all_hits,
            clip: body,
            size: app.fonts.ui_small,
            side_bg: workspace_sidebar_bg(app),
        };
        let (scroll, list_area, list_content_h) = if p.open && body.w > 0. && body.h > 0. {
            paint.render(p, body)
        } else {
            (0., Rect::default(), 0.)
        };
        InspectorFrame {
            scroll,
            list_area,
            list_content_h,
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use crate::app::App;
    use crate::app::inspector::{Action, InspectorFrame};
    use crate::app::workspace::right_sidebar::RightSidebarHit;
    use plinth_cpui::HitMap;
    use plinth_render::{Frame, Rect};

    pub(in crate::view) fn tooltip(_app: &App, _a: Action) -> Option<(Rect, String)> {
        None
    }

    pub(in crate::view) fn draw_in(
        _app: &App,
        _frame: &mut Frame<'_>,
        _body: Rect,
        _all_hits: &mut HitMap<RightSidebarHit>,
    ) -> InspectorFrame {
        InspectorFrame::default()
    }
}

pub(super) use imp::*;
