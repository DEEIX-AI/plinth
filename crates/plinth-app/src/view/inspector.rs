//! Timeline rows use fixed strides. Only visible labels are formatted, measured
//! and registered for hit testing, even in very large workspace archives.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::super::*;
    use crate::app::inspector::{
        Action, Filter, InspectorFrame, Panel, Row, Scope, kind_label, source_label,
    };
    use crate::app::workspace::local_history::format_timestamp;
    use plinth_editor::git::revisions::Source;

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
            Action::Toggle if rect == p.button => t!("history-title"),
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

    struct Paint<'a, 'b> {
        app: &'a App,
        frame: &'a mut Frame<'b>,
        hits: Vec<(Rect, Action)>,
        clip: Rect,
        size: f32,
        words: Option<usize>,
    }

    impl Paint<'_, '_> {
        fn text(&mut self, r: Rect, label: &str, size: f32, color: Color, centered: bool) {
            let clip = r.intersect(self.clip);
            if clip.w < 1. || clip.h < 1. {
                return;
            }
            let title = ellipsize(self.frame, label, size, r.w);
            let x = if centered {
                r.x + (r.w - self.frame.measure(FontKind::Ui, size, &title)) * 0.5
            } else {
                r.x
            };
            self.frame.text(
                FontKind::Ui,
                size,
                x,
                text::ui_baseline(self.app, r, size),
                &title,
                color,
                clip,
            );
        }

        fn button(&mut self, r: Rect, a: Action, title: &str, on: bool) {
            let clip = r.intersect(self.clip);
            if clip.w < 1. || clip.h < 1. {
                return;
            }
            let p = &self.app.palette;
            let (mx, my) = self.app.mouse();
            let hover = self.app.pointer.hover
                == Hover::Preview(crate::app::PreviewHover::Inspector(a))
                && clip.contains(mx, my);
            self.hits.push((clip, a));
            let ink = if on {
                p.accent
            } else if hover {
                p.text
            } else {
                p.text_muted
            };
            if on
                || hover
                || matches!(
                    a,
                    Action::Compare | Action::Anchor | Action::Restore | Action::OpenFile
                )
            {
                let fill = if on {
                    p.accent.alpha(if hover { 0.19 } else { 0.115 })
                } else {
                    p.text.alpha(if hover { 0.09 } else { 0.045 })
                };
                self.frame.rect_clipped(r, fill, 7., clip);
            }
            let c = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            match a {
                Action::Toggle if r == self.app.history.inspector.panel.button => {
                    let (x, y) = c;
                    self.frame.stroke(
                        &[
                            Stroke::Arc(x, y, 7., -PI * 0.98, PI * 0.8),
                            Stroke::Line(x - 7., y, x - 7., y - 4.),
                            Stroke::Line(x - 7., y, x - 3., y),
                            Stroke::Line(x, y - 3.8, x, y),
                            Stroke::Line(x, y, x + 3., y + 1.6),
                        ],
                        1.45,
                        ink,
                        clip,
                    );
                }
                Action::Toggle | Action::Clear => icons::close(self.frame, c, 9., ink, clip),
                Action::Refresh => icons::refresh(self.frame, c, ink, clip),
                Action::Search => icons::search(self.frame, c, 0.92, ink, clip),
                _ => self.text(
                    Rect::new(r.x + 3., r.y, (r.w - 6.).max(0.), r.h),
                    title,
                    self.size,
                    ink,
                    true,
                ),
            }
        }

        fn render(&mut self, p: &Panel) -> (f32, f32) {
            let a = p.area;
            let palette = &self.app.palette;
            let x = a.x + 14.;
            let right = a.right() - 14.;
            let w = right - x;
            let mut y = a.y + 8.;
            let size = self.size;
            let small = (size - 1.).max(10.);
            let file = p.scope == Scope::File;
            let compact = a.h < 350.;
            self.clip = a;
            self.frame
                .rect(a, palette.text.mix(palette.editor_bg, 0.018));
            self.frame
                .rect(Rect::new(a.x, a.y, 1., a.h), palette.text.alpha(0.09));
            self.text(
                Rect::new(x + 3., y, w - 90., 28.),
                t!("history-title"),
                size + 2.5,
                palette.text,
                false,
            );
            self.button(
                Rect::new(right - 24., y, 26., 26.),
                Action::Toggle,
                "",
                false,
            );
            self.button(
                Rect::new(right - 52., y, 26., 26.),
                Action::Refresh,
                "",
                false,
            );
            if !matches!(p.scope, Scope::Links(_)) {
                self.button(
                    Rect::new(right - 80., y, 26., 26.),
                    Action::Search,
                    "",
                    !p.query.is_empty(),
                );
            }
            y += 34.;
            if file
                && !compact
                && let Some(path) = p.file()
            {
                let name = plinth_editor::display_name(path);
                self.button(
                    Rect::new(x, y, w, 26.),
                    Action::Current,
                    &format!("{}  ·  {name}", t!("history-current")),
                    self.app.editor.active().map(|d| d.id) != p.preview,
                );
                y += 33.;
                let part = w / 3.;
                for (i, (label, count)) in [
                    (t!("history-words"), self.words),
                    (t!("history-outgoing"), p.counts[0]),
                    (t!("history-incoming"), p.counts[1]),
                ]
                .into_iter()
                .enumerate()
                {
                    let left = x + i as f32 * part;
                    let title = count.map_or_else(|| "—".to_owned(), |n| n.to_string());
                    if i != 0 {
                        self.frame
                            .rect(Rect::new(left, y + 6., 1., 27.), palette.text.alpha(0.08));
                        if count.is_some() {
                            self.button(
                                Rect::new(left + 2., y, part - 4., 41.),
                                Action::Links(i == 2),
                                "",
                                false,
                            );
                        }
                    }
                    self.text(
                        Rect::new(left, y, part, 21.),
                        &title,
                        size + 3.,
                        palette.text,
                        true,
                    );
                    self.text(
                        Rect::new(left, y + 21., part, 18.),
                        label,
                        small,
                        palette.text_muted,
                        true,
                    );
                }
                y += 52.;
                self.frame
                    .rect(Rect::new(x, y, w, 1.), palette.text.alpha(0.08));
                y += 10.;
            }
            let switch = match p.scope {
                Scope::File => t!("history-workspace"),
                Scope::Workspace | Scope::Links(_) => t!("history-back"),
                Scope::Files(_) => t!("history-back-archives"),
            };
            if a.h > 194. {
                if p.root().is_some()
                    && (p.file().is_some() || !matches!(p.scope, Scope::Workspace))
                {
                    self.button(
                        Rect::new(x, y, w - 107., 26.),
                        Action::Switch,
                        &format!("{} {switch}", if file { "↗" } else { "‹" }),
                        false,
                    );
                } else {
                    self.text(
                        Rect::new(x, y, w - 107., 26.),
                        t!("history-workspace"),
                        size,
                        palette.text,
                        false,
                    );
                }
                if p.root().is_some() {
                    self.button(
                        Rect::new(right - 103., y, 103., 26.),
                        Action::Add,
                        &format!("＋ {}", t!("history-add")),
                        true,
                    );
                }
                y += 34.;
            }
            if !p.query.is_empty() {
                self.text(
                    Rect::new(x + 5., y, w - 32., 24.),
                    &p.query,
                    size,
                    palette.accent,
                    false,
                );
                self.button(
                    Rect::new(right - 24., y, 24., 24.),
                    Action::Clear,
                    "",
                    false,
                );
                y += 28.;
            }
            if file && a.h > 240. {
                let width = (w - 4.) / if p.git { 4. } else { 3. };
                self.frame
                    .rect_clipped(Rect::new(x, y, w, 29.), palette.text.alpha(0.042), 9., a);
                for (i, (filter, name)) in [
                    (Filter::All, t!("history-all")),
                    (Filter::Archives, t!("history-archives")),
                    (Filter::Saves, t!("history-saves")),
                    (Filter::Git, "Git"),
                ]
                .into_iter()
                .enumerate()
                {
                    if filter == Filter::Git && !p.git {
                        break;
                    }
                    self.button(
                        Rect::new(x + 2. + width * i as f32, y + 2., width, 25.),
                        Action::Filter(filter),
                        name,
                        filter == p.filter,
                    );
                }
                y += 38.;
            }
            if !compact {
                let section = match p.scope {
                    Scope::File => t!("history-timeline").to_owned(),
                    Scope::Workspace => t!("history-workspace").to_owned(),
                    Scope::Files(ts) => format_timestamp(ts),
                    Scope::Links(true) => t!("history-incoming").to_owned(),
                    Scope::Links(false) => t!("history-outgoing").to_owned(),
                };
                self.text(
                    Rect::new(x + 4., y, w, 23.),
                    &section,
                    size,
                    palette.text_muted,
                    false,
                );
                y += 25.;
            }
            let bottom = self.render_footer(p, x, w, small);
            let list = Rect::new(a.x + 7., y, a.w - 14., (bottom - y).max(0.));
            self.list(p, list)
        }

        fn render_footer(&mut self, p: &Panel, x: f32, w: f32, small: f32) -> f32 {
            let file = p.scope == Scope::File;
            let compact = p.area.h < 350.;
            let palette = &self.app.palette;
            let size = self.size;
            let mut bottom = p.area.bottom() - 10.;
            if let Some(i) = p.anchor.and_then(|i| p.entries.get(i)) {
                bottom -= 25.;
                self.text(
                    Rect::new(x + 3., bottom, w, 24.),
                    &format!(
                        "{}  ·  {}",
                        t!("history-base"),
                        format_timestamp(i.timestamp_ms)
                    ),
                    small,
                    palette.accent,
                    false,
                );
            }
            if p.loading() && !p.rows.is_empty() {
                bottom -= 27.;
                self.text(
                    Rect::new(x, bottom, w, 24.),
                    t!("history-loading"),
                    size,
                    palette.text_muted,
                    true,
                );
            } else if let Some(selected) = p.selected {
                if file
                    && !compact
                    && let Some(item) = p.entries.get(selected)
                {
                    bottom -= 24.;
                    let label = format!(
                        "{} · {}",
                        source_label(&item.source),
                        format_timestamp(item.timestamp_ms)
                    );
                    self.text(
                        Rect::new(x + 3., bottom, w, 22.),
                        &label,
                        small,
                        palette.text_muted,
                        false,
                    );
                }
                bottom -= 34.;
                if file {
                    let part = (w - 10.) / 3.;
                    for (i, (act, name, on)) in [
                        (
                            Action::Anchor,
                            if p.anchor.is_some() {
                                t!("history-reset")
                            } else {
                                t!("history-anchor")
                            },
                            p.anchor.is_some(),
                        ),
                        (
                            Action::Compare,
                            if p.anchor.is_some() && p.anchor != p.selected {
                                t!("history-pair")
                            } else {
                                t!("history-compare")
                            },
                            true,
                        ),
                        (Action::Restore, t!("history-restore"), false),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        self.button(
                            Rect::new(x + (part + 5.) * i as f32, bottom, part, 28.),
                            act,
                            name,
                            on,
                        );
                    }
                } else if matches!(p.scope, Scope::Files(_)) {
                    self.button(
                        Rect::new(x, bottom, w, 28.),
                        Action::OpenFile,
                        t!("history-open"),
                        true,
                    );
                }
            }
            if let Some(error) = &p.error {
                bottom -= 23.;
                self.text(
                    Rect::new(x, bottom, w, 21.),
                    error,
                    small,
                    palette.warning,
                    false,
                );
            }
            let more = file && p.more && matches!(p.filter, Filter::All | Filter::Git);
            if more {
                bottom -= 27.;
                self.button(
                    Rect::new(x, bottom, w, 25.),
                    Action::More,
                    t!("history-more"),
                    false,
                );
            }
            bottom
        }

        fn list(&mut self, p: &Panel, list: Rect) -> (f32, f32) {
            self.clip = list;
            let ink = &self.app.palette;
            let size = self.size;
            let small = (size - 1.).max(10.);
            let stride = (size * 2. + 29.).max(50.);
            let height = p.rows.len() as f32 * stride;
            let max = (height - list.h).max(0.);
            let scroll = p.scroll.min(max);
            if p.rows.is_empty() {
                let title = if p.loading() {
                    t!("history-loading")
                } else if matches!(p.scope, Scope::Links(_)) {
                    t!("history-empty-links")
                } else {
                    t!("history-empty")
                };
                self.text(
                    Rect::new(list.x, list.y + 5., list.w, 30.),
                    title,
                    size,
                    ink.text_muted,
                    true,
                );
            }
            let start = (scroll / stride) as usize;
            for (i, &row) in p.rows.iter().enumerate().skip(start) {
                let y = list.y + i as f32 * stride - scroll;
                if y >= list.bottom() {
                    break;
                }
                let r = Rect::new(list.x + 2., y, list.w - 5., stride - 2.);
                let clip = r.intersect(list);
                let on = match row {
                    Row::Version(index) | Row::File(index) => p.selected == Some(index),
                    _ => false,
                };
                let action = Action::Row(i);
                self.hits.push((clip, action));
                let hover = self.app.pointer.hover
                    == Hover::Preview(crate::app::PreviewHover::Inspector(action));
                let base = matches!(row,Row::Version(j) if p.anchor==Some(j));
                if on || hover || base {
                    let tint = if on {
                        ink.accent.alpha(0.115)
                    } else {
                        ink.text.alpha(0.045)
                    };
                    self.frame.rect_clipped(r, tint, 8., list);
                }
                let (title, detail) = row_text(p, row);
                let x = r.x + 16.;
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
                let radius = if on || base { 5. } else { 3.5 };
                self.frame.rect_clipped(
                    Rect::new(x - 0.5, y, 1., stride),
                    ink.text.alpha(0.12),
                    0.,
                    list,
                );
                self.frame.rect_clipped(
                    Rect::new(x - radius, y + 16. - radius, 2. * radius, 2. * radius),
                    color,
                    radius,
                    list,
                );
                let w = r.right() - x - 19.;
                self.text(
                    Rect::new(x + 14., y + 5., w, 21.),
                    &title,
                    size,
                    if on || base { ink.accent } else { ink.text },
                    false,
                );
                self.text(
                    Rect::new(x + 14., y + 26., w, 19.),
                    &detail,
                    small,
                    ink.text_muted,
                    false,
                );
            }
            if list.h > 0.
                && let Some(thumb) = scrollbar_thumb(list, scroll, height)
            {
                self.frame
                    .rect_clipped(thumb, ink.text_dim.alpha(0.48), 2., list);
            }
            (scroll, max)
        }
    }

    pub(in crate::view) fn draw(app: &App, frame: &mut Frame<'_>) -> InspectorFrame {
        let p = &app.history.inspector.panel;
        let new_words = p.open.then(|| app.word_count().map(|(w, _)| w)).flatten();
        let mut paint = Paint {
            app,
            frame,
            hits: Vec::with_capacity(p.hits.len()),
            clip: app.layout.window,
            size: app.fonts.ui_small,
            words: new_words.or(p.words),
        };
        if p.button.w > 0. {
            paint.button(p.button, Action::Toggle, "", p.open);
        }
        let (scroll, max_scroll) = if p.open && p.area.w > 0. {
            paint.render(p)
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

    pub(in crate::view) fn draw(_app: &App, _frame: &mut Frame<'_>) -> InspectorFrame {
        InspectorFrame::default()
    }
}

pub(super) use imp::*;
