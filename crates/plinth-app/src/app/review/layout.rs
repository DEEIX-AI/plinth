//! Hit testing uses the same clipped rectangles that are drawn.
use super::*;

const ROW: f32 = 25.0;

#[derive(Clone, Copy)]
pub(crate) enum Style {
    Heading(bool),
    Chevron(bool),
    Item(bool),
    Folder { selected: bool, open: bool },
    External,
    Muted,
    Button,
    Selected,
    Primary,
    Warning,
}

pub(crate) struct Control {
    pub rect: Rect,
    pub clip: Rect,
    pub action: Option<Action>,
    pub label: String,
    pub style: Style,
    pub stats: Option<Stats>,
}

impl Control {
    fn new(rect: Rect, action: Option<Action>, label: impl Into<String>, style: Style) -> Self {
        Self {
            rect,
            clip: rect,
            action,
            label: label.into(),
            style,
            stats: None,
        }
    }
    fn counts(mut self, stats: Stats) -> Self {
        self.stats = Some(stats);
        self
    }
    fn clipped(mut self, clip: Rect) -> Self {
        self.clip = self.rect.intersect(clip);
        self
    }
}

pub(super) fn verbs(kind: &ChangeKind) -> (&'static str, &'static str) {
    match kind {
        ChangeKind::Added => (t!("workspace-review-trash"), t!("workspace-review-keep")),
        ChangeKind::Deleted => (
            t!("workspace-review-recover"),
            t!("workspace-review-keep-delete"),
        ),
        ChangeKind::Renamed { .. } => (
            t!("workspace-review-rename"),
            t!("workspace-review-keep-rename"),
        ),
        ChangeKind::Modified => (t!("workspace-review-restore"), t!("workspace-review-keep")),
    }
}

impl ReviewState {
    pub(in crate::app) fn clear_panel(&mut self) {
        self.panel = Rect::default();
        self.viewport = Rect::default();
        self.sidebar.clear();
    }

    pub(in crate::app) fn hit(&self, x: f32, y: f32) -> Option<Option<Action>> {
        if let Some(action) = self.inline.hit(x, y) {
            return Some(Some(action));
        }
        let controls = if self.panel.contains(x, y) {
            &self.sidebar
        } else if self.bar.contains(x, y) {
            &self.buttons
        } else {
            return None;
        };
        Some(
            controls
                .iter()
                .find(|c| c.clip.contains(x, y))
                .and_then(|c| c.action),
        )
    }

    pub(in crate::app) fn wheel(&mut self, (x, y): (f32, f32), dy: f32) -> bool {
        if !self.panel.contains(x, y) {
            return false;
        }
        if self.viewport.h > 0.0 {
            self.offset = (self.offset - dy).clamp(0.0, self.max_offset());
        }
        true
    }

    fn max_offset(&self) -> f32 {
        (self.visible.len() as f32 * ROW - self.viewport.h).max(0.0)
    }

    pub(crate) fn thumb(&self) -> Option<Rect> {
        let v = self.viewport;
        let max = self.max_offset();
        if v.h <= 0.0 || max <= 0.0 {
            return None;
        }
        let h = (v.h * v.h / (v.h + max)).max(10.0);
        Some(Rect::new(
            v.right() - 2.0,
            v.y + (v.h - h) * self.offset / max,
            2.0,
            h,
        ))
    }

    pub(super) fn in_scope(&self, change: &ExternalChange) -> bool {
        self.scope.as_deref().is_none_or(|p| {
            if p.ends_with('/') {
                change.path.starts_with(p)
            } else {
                change.path == p
            }
        })
    }

    pub(in crate::app) fn place_sidebar(
        &mut self,
        area: Rect,
        active: Option<DocumentId>,
        size: f32,
    ) -> f32 {
        let report = &self.snapshot.report;
        if self.refreshing || report.changes.is_empty() || area.w < 48.0 || area.h < ROW {
            return 0.0;
        }
        let mut y = area.y;
        let x = area.x;
        let w = area.w;
        let heading = t!("workspace-review-changes", count = report.changes.len());
        let scoped =
            !self.collapsed && !self.readonly(active) && (self.scope.is_some() || self.needs_scope);
        // Changing the scope must never put a batch action under the pointer
        // that just cleared the filter, even on a delayed double click.
        if scoped {
            let back = if self.needs_scope {
                t!("workspace-review-rescope")
            } else {
                t!("workspace-review-all")
            };
            let back_w = (estimated_width(back, size) + 24.0).min(w * 0.55);
            let name = self.scope.as_deref().map(|name| name.trim_end_matches('/'));
            self.sidebar.push(Control::new(
                Rect::new(x, y, w - back_w, ROW),
                Some(Action::Collapse),
                name.unwrap_or(&heading),
                Style::Heading(false),
            ));
            self.sidebar.push(Control::new(
                Rect::new(x + w - back_w, y, back_w, ROW),
                Some(Action::ScopeAll),
                format!("‹ {back}"),
                Style::Muted,
            ));
        } else {
            self.sidebar.push(
                Control::new(
                    Rect::new(x, y, w, ROW),
                    Some(Action::Collapse),
                    heading,
                    Style::Heading(self.collapsed),
                )
                .counts(self.snapshot.totals),
            );
        }
        y += ROW;
        if !self.collapsed {
            if self.readonly(active) {
                self.sidebar.push(Control::new(
                    Rect::new(x, y, w, ROW),
                    Some(Action::External),
                    t!("workspace-review-resume"),
                    Style::Button,
                ));
                y += ROW;
            } else {
                if report.head_changed || report.bulk_change {
                    let label = if report.head_changed {
                        t!("workspace-review-head-changed")
                    } else {
                        t!("workspace-review-bulk")
                    };
                    self.sidebar.push(Control::new(
                        Rect::new(x, y, w, ROW),
                        Some(Action::Reset),
                        label,
                        Style::Warning,
                    ));
                    y += ROW;
                }
                if !self.needs_scope {
                    let count = self.scope_stats.files;
                    let restore = count > 0 && !self.scope_stats.restore_blocked;
                    let (left, right) = if count == 1
                        && let Some(c) = self
                            .snapshot
                            .report
                            .changes
                            .iter()
                            .find(|c| self.in_scope(c))
                    {
                        let (l, r) = verbs(&c.kind);
                        (l.to_owned(), r.to_owned())
                    } else {
                        (
                            t!("workspace-review-restore-many", count = count),
                            t!("workspace-review-keep-many", count = count),
                        )
                    };
                    let width = (w - 6.0) * 0.5;
                    self.sidebar.push(Control::new(
                        Rect::new(x, y, width, ROW),
                        restore.then_some(Action::RestoreScope),
                        left,
                        Style::Button,
                    ));
                    self.sidebar.push(Control::new(
                        Rect::new(x + width + 6.0, y, width, ROW),
                        Some(Action::KeepScope),
                        right,
                        Style::Primary,
                    ));
                    y += ROW + 5.0;
                }
            }
            let height = (area.bottom() - y)
                .max(ROW)
                .min(self.visible.len() as f32 * ROW);
            self.viewport = Rect::new(x, y, w, height);
            self.offset = self.offset.clamp(0.0, self.max_offset());
            let start = (self.offset / ROW) as usize;
            let end = (start + (height / ROW).ceil() as usize + 1).min(self.visible.len());
            for n in start..end {
                let index = self.visible[n];
                let row = &self.snapshot.rows[index];
                let y = y + n as f32 * ROW - self.offset;
                let indent = (row.depth as f32 * 12.0).min(w * 0.24);
                let mut r = Rect::new(x + indent, y, w - indent - 3.0, ROW);
                let (label, action, style) = match &row.key {
                    RowKey::Directory(path) => {
                        let arrow = Rect::new(r.x, y, 19.0, ROW);
                        self.sidebar.push(
                            Control::new(
                                arrow,
                                Some(Action::Fold(index)),
                                "",
                                Style::Chevron(self.folded.contains(path)),
                            )
                            .clipped(self.viewport),
                        );
                        r.x += arrow.w;
                        r.w -= arrow.w;
                        (
                            row.label.clone(),
                            Action::Select(index),
                            Style::Folder {
                                selected: self.scope.as_ref() == Some(path),
                                open: !self.folded.contains(path),
                            },
                        )
                    }
                    RowKey::File(i) => {
                        let change = &report.changes[*i];
                        let name = change.path.rsplit('/').next().unwrap_or_default();
                        let label = match &change.kind {
                            ChangeKind::Renamed { from } => format!("{name} ← {from}"),
                            _ => name.to_owned(),
                        };
                        (
                            label,
                            Action::Open(*i),
                            Style::Item(self.scope.as_ref() == Some(&change.path)),
                        )
                    }
                };
                let mut item = Control::new(r, Some(action), label, style).clipped(self.viewport);
                if !matches!(style, Style::Folder { open: true, .. }) {
                    item.stats = Some(row.stats);
                }
                self.sidebar.push(item);
            }
            y += height;
        }
        self.panel = Rect::new(x, area.y, w, y - area.y);
        self.panel.h + 5.0
    }
}

fn estimated_width(label: &str, size: f32) -> f32 {
    let units: f32 = label
        .chars()
        .map(|c| if c.is_ascii() { 0.59 } else { 1.0 })
        .sum();
    (units * size).ceil()
}

fn group_width(widths: &[f32]) -> f32 {
    widths.iter().sum::<f32>() + widths.len().saturating_sub(1) as f32 * 5.0
}

impl App {
    pub(in crate::app) fn place_review_bar(&mut self) {
        let live = self.markdown_live();
        let s = &mut self.history.changes;
        s.buttons.clear();
        s.bar = Rect::default();
        s.inline.nav = None;
        s.inline.clear_frame();
        let Some(doc) = self.editor.active() else {
            return;
        };
        if s.refreshing || s.dismissed == Some(doc.id) {
            return;
        }
        s.dismissed = None;
        let Some(change) = s.current(doc) else { return };
        let preview = s.preview.as_ref().is_some_and(|p| p.id == doc.id);
        // An external write while reading a document is not an instruction
        // to open its review UI or reserve editor shortcuts.
        if !preview && s.scope.as_ref() != Some(&change.path) {
            return;
        }
        let head = s.readonly(Some(doc.id));
        let (restore, keep) = verbs(&change.kind);
        let can_restore = !change.metadata_only && !change.protected;
        let git = s.snapshot.head.is_some() && !change.whole_file;
        let whole = change.whole_file;
        let endings_only = s.snapshot.endings_only.contains(&change.path);
        let deleted = change.kind == ChangeKind::Deleted;
        let l = &mut self.layout;
        let area = l.editor;
        if area.w < 90.0 || area.h < 80.0 {
            return;
        }
        let mut groups = vec![(None, t!("workspace-review-external"), Style::External)];
        if git {
            groups[0] = (
                head.then_some(Action::External),
                t!("workspace-review-external"),
                if head { Style::Button } else { Style::Selected },
            );
            groups.push((
                (!head).then_some(Action::Head),
                t!("workspace-review-head"),
                if head { Style::Selected } else { Style::Button },
            ));
        }
        if head {
            groups.push((None, t!("workspace-review-readonly"), Style::Muted));
        } else {
            if change.protected {
                groups.push((None, t!("workspace-review-protected"), Style::Muted));
            } else if endings_only {
                groups.push((None, t!("workspace-review-endings"), Style::Muted));
            } else if whole {
                groups.push((None, t!("workspace-review-file-only"), Style::Muted));
            }
            if !whole && !preview && !endings_only {
                groups.push((
                    Some(Action::Compare),
                    t!("workspace-review-compare"),
                    Style::Button,
                ));
            } else if preview && !deleted {
                groups.push((
                    Some(Action::Article),
                    t!("workspace-review-article"),
                    Style::Button,
                ));
            }
            groups.push((
                can_restore.then_some(Action::Restore),
                restore,
                Style::Button,
            ));
            groups.push((Some(Action::Keep), keep, Style::Primary));
        }
        let available = area.w - 16.0;
        let inline = live
            && !preview
            && !whole
            && !change.protected
            && !endings_only
            && !deleted
            && change.kind != ChangeKind::Added
            && change.before != change.after;
        // Keep the two file decisions together at the trailing edge. Wrap
        // navigation as a unit instead of splitting actions across rows.
        let size = self.fonts.ui_small;
        let split = if head { groups.len() } else { groups.len() - 2 };
        let widths: Vec<_> = groups
            .iter()
            .map(|(_, title, style)| {
                estimated_width(title, size)
                    + if matches!(style, Style::External) {
                        34.0
                    } else {
                        22.0
                    }
            })
            .collect();
        let left = group_width(&widths[..split]);
        let right = group_width(&widths[split..]);
        // Reserve room for the two hunk actions when there is no page margin.
        let nav = if inline { 122.0 + 18.0 * size } else { 0.0 };
        let wrap = !head && (inline || area.h > 130.0) && left + right + nav + 16.0 > available;
        // Even a fully raised terminal leaves enough height for two rows.
        // In short panes compress file controls instead of losing inline review.
        let extra = wrap && inline && right + nav + 6.0 > available;
        let row = 26.0_f32.max(size + 10.0);
        let gap = 5.0;
        let first = area.y + gap;
        let next = if wrap { first + row + gap } else { first };
        // If navigation needs a full row, share the first row between the
        // baseline and file actions wherever possible.
        let file_y = if extra && (left + right + 6.0 <= available || area.h <= 160.0) {
            first
        } else if extra {
            next + row + gap
        } else {
            next
        };
        let h = file_y.max(next) + row + gap + 1.0 - area.y;
        s.bar = Rect::new(area.x, area.y, area.w, h);
        let start = area.x + 8.0;
        let end = area.right() - 8.0;
        let shared = !head && file_y == first;
        let right_w = if shared && left + right + 6.0 > available {
            right.min((available - 6.0) * 0.5)
        } else {
            right.min(available)
        };
        let left_w = if shared {
            left.min(available - right_w - 6.0)
        } else {
            left.min(available)
        };
        if inline {
            let x = if wrap { start } else { start + left_w + 6.0 };
            let edge = if extra { end } else { end - right_w - 6.0 };
            let w = (edge - x).max(0.0);
            s.inline.nav = Some(Rect::new(edge - w, next, w, row));
        }
        let mut x = start;
        for (i, (action, label, style)) in groups.into_iter().enumerate() {
            if i == split {
                x = end - right_w;
            }
            let (y, space, natural, count) = if i < split {
                (first, left_w, left, split)
            } else {
                (file_y, right_w, right, widths.len() - split)
            };
            let gaps = (count - 1) as f32 * gap;
            let w = widths[i] * (space - gaps).max(0.0) / (natural - gaps);
            s.buttons
                .push(Control::new(Rect::new(x, y, w, row), action, label, style));
            x += w + gap;
        }
        l.editor.y += h;
        l.editor.h -= h;
        l.gutter.y = l.editor.y;
        l.gutter.h = l.editor.h;
        l.text.y = l.editor.y;
        l.text.h = l.editor.h;
        if l.search.h > 0.0 {
            l.search.y = l.editor.y + 8.0;
        }
    }
}
