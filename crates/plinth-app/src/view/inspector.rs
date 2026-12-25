//! 右侧边栏「历史」面板：固定行高时间线列表，按需格式化、测量与登记可见行命中，
//! 复用 Plinth `card_surface` / 分段底槽 / 强调色高亮胶囊视觉语言。

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use plinth_cpui::widgets::{paint_card_surface, paint_segment_track};
    use plinth_editor::git::revisions::Source;
    use plinth_render::{Faux, rounded_outline};

    use super::super::*;
    use crate::app::inspector::{
        Action, Filter, InspectorFrame, Panel, Row, Scope, kind_label, source_label,
    };
    use crate::app::workspace::local_history::format_timestamp;
    use crate::view::workspace::over;

    const PAD_X: f32 = 10.0;
    const PAD_TOP: f32 = 4.0;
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
        let (x, y) = app.mouse();
        let rect = p
            .hits
            .iter()
            .find(|(r, action)| *action == a && r.contains(x, y))?
            .0;
        let text = match a {
            Action::Toggle => t!("history-close"),
            Action::Restore => t!("history-restore-tip"),
            Action::Refresh => t!("history-refresh"),
            Action::Search => t!("history-search"),
            Action::Clear => t!("history-clear"),
            Action::Add => t!("history-tracked"),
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
        Pill,
        Accent,
        CardRow,
    }

    struct Paint<'a, 'b> {
        app: &'a App,
        frame: &'a mut Frame<'b>,
        hits: Vec<(Rect, Action)>,
        clip: Rect,
        size: f32,
        words: Option<usize>,
        side_bg: Color,
        translucent: bool,
    }

    impl Paint<'_, '_> {
        fn hovered(&self, clip: Rect, a: Action) -> bool {
            let (mx, my) = self.app.mouse();
            self.app.pointer.hover == Hover::Preview(crate::app::PreviewHover::Inspector(a))
                && clip.contains(mx, my)
        }

        fn active_colors(&self) -> (Color, Color) {
            let p = &self.app.palette;
            let fill = if self.translucent {
                p.accent.alpha(if p.dark { 0.24 } else { 0.16 })
            } else {
                over(
                    self.side_bg,
                    p.accent.alpha(if p.dark { 0.17 } else { 0.11 }),
                )
            };
            let text_col = if p.dark {
                over(p.text, p.accent.alpha(0.35))
            } else {
                over(p.accent, p.text.alpha(0.28))
            };
            (fill, text_col)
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
            self.hits.push((clip, a));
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
                BtnStyle::Pill => {
                    let fill = if on {
                        active_fill
                    } else {
                        theme.pill_bg(hover)
                    };
                    self.frame.rect_clipped(r, fill, p.control_radius, clip);
                    let border = if on {
                        p.accent.alpha(0.32)
                    } else {
                        theme.surface_border
                    };
                    let outline = rounded_outline(r.x, r.y, r.w, r.h, p.control_radius);
                    self.frame.stroke(&outline, 1.0, border, clip);
                    if on {
                        active_text
                    } else if hover {
                        p.text
                    } else {
                        p.text_muted
                    }
                }
                BtnStyle::CardRow => {
                    if hover {
                        self.frame.rect_clipped(
                            r,
                            theme.controls.ghost.hover.background,
                            5.0,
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
                        style != BtnStyle::CardRow,
                        faux,
                    );
                }
            }
        }

        fn render(&mut self, p: &Panel, body: Rect) -> (f32, f32) {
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

            // 1. 顶部操作行：范围切换 + 搜索/刷新/归档操作
            if body.h > 170. {
                let mut trail = right;
                if p.root().is_some() {
                    let add_label = format!("+ {}", t!("history-add"));
                    let add_w = (self
                        .frame
                        .measure_faux(FontKind::Ui, MEDIUM, size, &add_label)
                        + 16.0)
                        .clamp(58.0, 96.0);
                    trail -= add_w;
                    self.button(
                        Rect::new(trail, y, add_w, 24.),
                        Action::Add,
                        &add_label,
                        true,
                        BtnStyle::Accent,
                    );
                    trail -= 4.0;
                }
                trail -= 24.0;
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
                        BtnStyle::Pill,
                    );
                } else {
                    self.text(
                        Rect::new(x + 2., y, lead_w, 24.),
                        t!("history-workspace"),
                        size,
                        palette.text_muted,
                        false,
                        Some(MEDIUM),
                    );
                }
                y += 32.;
            }

            // 2. 当前文档与链接摘要卡片（复用 `card_surface` 与信息面板一致的统计网格）
            if file
                && !compact
                && let Some(path) = p.file()
            {
                let card_h = 74.0;
                let card = Rect::new(x, y, w, card_h);
                paint_card_surface(self.frame, theme, card, body);

                let name = plinth_editor::display_name(path);
                let cur_on = self.app.editor.active().map(|d| d.id) != p.preview;
                let cur_rect = Rect::new(card.x + 4., card.y + 3., (card.w - 8.).max(0.), 24.);
                self.button(
                    cur_rect,
                    Action::Current,
                    &format!("{} · {name}", t!("history-current")),
                    cur_on,
                    BtnStyle::CardRow,
                );

                let sep_y = card.y + 30.;
                self.frame.rect_clipped(
                    Rect::new(card.x + 1., sep_y, (card.w - 2.).max(0.), 1.),
                    theme.divider,
                    0.,
                    body,
                );

                let stats_y = sep_y + 2.;
                let stats_h = card.bottom() - stats_y - 2.;
                let part = card.w / 3.;
                let big_size = (self.app.fonts.ui + 1.0).clamp(13.5, 15.5);
                for (i, (label, count)) in [
                    (t!("history-words"), self.words),
                    (t!("history-outgoing"), p.counts[0]),
                    (t!("history-incoming"), p.counts[1]),
                ]
                .into_iter()
                .enumerate()
                {
                    let left = card.x + i as f32 * part;
                    let title = count.map_or_else(|| "—".to_owned(), |n| n.to_string());
                    if i != 0 {
                        self.frame.rect_clipped(
                            Rect::new(left, stats_y + 4., 1., (stats_h - 8.).max(0.)),
                            theme.divider,
                            0.,
                            body,
                        );
                        if count.is_some() {
                            let cell = Rect::new(
                                left + 3.,
                                stats_y + 1.,
                                (part - 6.).max(0.),
                                stats_h - 2.,
                            );
                            let clip = cell.intersect(self.clip);
                            if clip.w >= 1. && clip.h >= 1. {
                                let act = Action::Links(i == 2);
                                self.hits.push((clip, act));
                                if self.hovered(clip, act) {
                                    self.frame.rect_clipped(
                                        cell,
                                        theme.controls.ghost.hover.background,
                                        5.,
                                        clip,
                                    );
                                }
                            }
                        }
                    }
                    self.text(
                        Rect::new(left, stats_y + 2., part, 20.),
                        &title,
                        big_size,
                        theme.title_color(),
                        true,
                        Some(SEMIBOLD),
                    );
                    self.text(
                        Rect::new(left, stats_y + 22., part, 16.),
                        label,
                        small,
                        palette.text_dim,
                        true,
                        None,
                    );
                }
                y += card_h + 10.;
            }

            // 3. 搜索筛选词条（如有）
            if !p.query.is_empty() {
                let chip = Rect::new(x, y, w, 24.);
                paint_card_surface(self.frame, theme, chip, body);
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

            // 4. Plinth 风格分段筛选条（全部 / 归档 / 保存 / Git）
            if file && body.h > 210. {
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
                    self.hits.push((clip, act));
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

            // 5. 分组小标题（与左侧栏「置顶 / 文档」及信息/大纲面板对齐）
            if !compact {
                let section = match p.scope {
                    Scope::File => t!("history-timeline").to_owned(),
                    Scope::Workspace => t!("history-workspace").to_owned(),
                    Scope::Files(ts) => format_timestamp(ts),
                    Scope::Links(true) => t!("history-incoming").to_owned(),
                    Scope::Links(false) => t!("history-outgoing").to_owned(),
                };
                self.text(
                    Rect::new(x + 4., y, w, 20.),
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
            self.list(p, list)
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
                    let part = (w - gap * 2.).max(0.) / 3.;
                    for (i, (act, name, on, style)) in [
                        (
                            Action::Anchor,
                            if p.anchor.is_some() {
                                t!("history-reset")
                            } else {
                                t!("history-anchor")
                            },
                            p.anchor.is_some(),
                            BtnStyle::Pill,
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
                            BtnStyle::Pill,
                        ),
                    ]
                    .into_iter()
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
            if let Some(error) = &p.error {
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
                    BtnStyle::Pill,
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
            let max = (height - list.h).max(0.);
            let scroll = p.scroll.min(max);
            let (active_fill, active_text) = self.active_colors();

            if p.rows.is_empty() {
                let title = if p.loading() {
                    t!("history-loading")
                } else if matches!(p.scope, Scope::Links(_)) {
                    t!("history-empty-links")
                } else {
                    t!("history-empty")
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
                self.hits.push((clip, action));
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
            if list.h > 0.
                && let Some(thumb) = scrollbar_thumb(list, scroll, height)
            {
                self.frame
                    .rect_clipped(thumb, ink.text_dim.alpha(0.42), 2., list);
            }
            (scroll, max)
        }
    }

    pub(in crate::view) fn draw_in(app: &App, frame: &mut Frame<'_>, body: Rect) -> InspectorFrame {
        let p = &app.history.inspector.panel;
        let new_words = p.open.then(|| app.word_count().map(|(w, _)| w)).flatten();
        let mut paint = Paint {
            app,
            frame,
            hits: Vec::with_capacity(p.hits.len()),
            clip: body,
            size: app.fonts.ui_small,
            words: new_words.or(p.words),
            side_bg: workspace_sidebar_bg(app),
            translucent: sidebar_backdrop_translucent(app),
        };
        let (scroll, max_scroll) = if p.open && body.w > 0. && body.h > 0. {
            paint.render(p, body)
        } else {
            (0., 0.)
        };
        InspectorFrame {
            words: new_words,
            hits: paint.hits,
            scroll,
            max_scroll,
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use crate::app::App;
    use crate::app::inspector::{Action, InspectorFrame};
    use plinth_render::{Frame, Rect};

    pub(in crate::view) fn tooltip(_app: &App, _a: Action) -> Option<(Rect, String)> {
        None
    }

    pub(in crate::view) fn draw_in(
        _app: &App,
        _frame: &mut Frame<'_>,
        _body: Rect,
    ) -> InspectorFrame {
        InspectorFrame::default()
    }
}

pub(super) use imp::*;
