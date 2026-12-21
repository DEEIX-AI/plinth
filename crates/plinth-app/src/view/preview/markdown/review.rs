//! Project stable source ranges onto the current layout, including virtual
//! deleted blocks. All targets are rebuilt from this frame's clipped bands.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::super::*;
    use crate::app::Hover;
    use crate::app::review::Action;
    use crate::app::review::inline::{CAPSULE_BOTTOM, CAPSULE_HEIGHT, NavOutput, OverlayOutput};
    use plinth_richtext::layout::Laid;
    use plinth_richtext::review::ReviewHunk;

    fn body(laid: &Laid, text: &str, h: &ReviewHunk) -> Option<(f32, f32)> {
        let mut start = h.source.start + h.new_yaml;
        if start == h.source.end {
            return None;
        }
        if h.new_yaml > 0 {
            start = h.source.end
                - text[start..h.source.end]
                    .trim_start_matches(['\r', '\n'])
                    .len();
            if start == h.source.end {
                return None;
            }
        }
        let last = text[start..h.source.end]
            .trim_end_matches(['\r', '\n'])
            .char_indices()
            .next_back()
            .map_or(start, |p| p.0 + start);
        // Hidden list markers can map to the previous item's trailing caret.
        // Resolve the first displayed character instead, including on pure inserts.
        let line = text[start..h.source.end]
            .split(['\r', '\n'])
            .next()
            .unwrap_or_default();
        let first = plinth_preview::markdown::syntax::list_prefix_end(line)
            .filter(|&n| n < line.len() && line.is_char_boundary(n))
            .map_or(start, |n| start + n);
        let top = laid.content_y(laid.source_top(first).unwrap_or_default());
        let bottom = laid
            .caret_point(last)
            .map(|(_, y, height)| laid.content_y(y) + height)
            .or_else(|| {
                laid.source_top(last)
                    .map(|y| laid.content_y(y) + laid.key.base * 1.5)
            })
            .unwrap_or(top);
        Some((top, bottom.max(top + laid.key.base * 1.35)))
    }

    pub(in crate::view) fn draw(
        app: &App,
        frame: &mut Frame<'_>,
        area: Rect,
        left: f32,
        origin: f32,
    ) -> Option<OverlayOutput> {
        if !app.inline_matches() {
            return None;
        }
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref()?;
        let s = &app.history.changes.inline;
        if s.hidden || s.layout.is_none() {
            return None;
        }
        let data = s.data.as_ref()?;
        let p = &app.palette;
        let width = laid.width();
        let base = laid.key.base;
        let stable = md.motion.as_ref().is_none_or(|m| !m.moving());
        let computed_geometry = (s.geometry.len() != data.hunks.len()).then(|| {
            data.hunks
                .iter()
                .enumerate()
                .map(|(i, h)| {
                    let widget = laid.widget_by_id(ReviewHunk::slot(i)).map(|w| Rect {
                        h: s.cards[i].height,
                        ..w.rect
                    });
                    (widget, body(laid, &data.text, h))
                })
                .collect::<Vec<_>>()
        });
        let geometry = computed_geometry.as_deref().unwrap_or(&s.geometry);
        let mut positions = Vec::with_capacity(data.hunks.len());
        let mut hits = Vec::new();
        let mut bands = Vec::new();
        let mut active = s.active;
        let mut auto = s.auto;
        let mut visible = s.visible;
        let mut anchor = s.anchor;
        for (i, h) in data.hunks.iter().enumerate() {
            let tone = if h.lines.old.is_empty() {
                p.git_added
            } else if h.lines.new.is_empty() {
                p.git_deleted
            } else if p.dark {
                p.warning
            } else {
                // The thin gutter needs a lighter amber than warning text.
                p.warning.mix(Color::hex(0xF4CE36), 0.35)
            };
            let (widget, live) = geometry[i];
            let top = widget
                .map(|r| r.y)
                .or_else(|| live.map(|r| r.0))
                .unwrap_or_default();
            let end = live
                .map(|r| r.1)
                .unwrap_or(top)
                .max(widget.map_or(top, |r| r.bottom()));
            positions.push(top + laid.origin_y(0.0, 0.0));
            let y = area.y + 4.0 + (area.h - 12.0) * (top / laid.height.max(1.0)).clamp(0.0, 1.0);
            let mark = Rect::new(
                area.right() - crate::theme::SCROLLBAR_HIT - 8.0,
                y,
                6.0,
                ((end - top) / laid.height.max(1.0) * area.h).clamp(3.0, 18.0),
            );
            frame.rect_clipped(mark, tone, 1.0, area);
            hits.push((
                Rect::new(mark.x - 2.0, y - 1.0, 10.0, mark.h + 2.0).intersect(area),
                Action::Locate(i),
            ));
            // Only arm from a painted band, never from the gap between bands.
            let old = widget.map(|r| Rect::new(left, origin + r.y, width, r.h));
            let new = live.map(|(from, to)| Rect::new(left, origin + from, width, to - from));
            let x = (left - 12.0 - s.cards[i].marker_overhang).max(area.x + 2.0);
            // Bridge only the typesetter's small inter-block padding. It is
            // decorative and must not enlarge the hunk's activation region.
            if let (Some(a), Some(b)) = (old, new)
                && let Some(bridge) = visible_bridge(x, a.bottom(), b.y, base, area)
                && frame.intersects_damage(bridge)
            {
                frame.rect_clipped(bridge, tone, 1.0, area);
            }
            for (deleted, band) in [(true, old), (false, new)] {
                let Some(band) = band else { continue };
                let clip = band.intersect(area);
                if clip.h < 1.0 || clip.w <= 0.0 {
                    continue;
                }
                if deleted {
                    super::super::review_cards::paint(frame, &s.cards[i], band, p, area);
                    hits.push((clip, Action::Locate(i)));
                } else {
                    frame.rect_clipped(band, p.git_added.alpha(0.095), 3.0, area);
                }
                let enough = clip.h >= base.min(band.h);
                if auto && stable && enough {
                    active = Some(i);
                    auto = false;
                }
                let on = active == Some(i) && stable;
                frame.rect_clipped(
                    Rect::new(x, band.y, if on { 4.0 } else { 2.5 }, band.h),
                    tone,
                    1.4,
                    area,
                );
                hits.push((
                    Rect::new(x - 6.0, clip.y, 13.0, clip.h).intersect(area),
                    Action::Locate(i),
                ));
                bands.push((clip, i));
                if on && s.armed && enough {
                    visible = Some(i);
                    anchor = Some(clip);
                }
            }
        }
        Some(OverlayOutput {
            geometry: computed_geometry,
            positions,
            hits,
            bands,
            active,
            auto,
            visible,
            anchor,
            painted: (md.scroll(), area),
        })
    }

    fn visible_bridge(x: f32, from: f32, to: f32, base: f32, area: Rect) -> Option<Rect> {
        let gap = to - from;
        (gap > 0.0 && gap <= base && from - 1.0 < area.bottom() && to + 1.0 > area.y)
            .then(|| Rect::new(x, from - 1.0, 2.5, gap + 2.0))
    }

    // Decide where controls belong even when no hunk is armed yet. All bands
    // share the article column, including the read-only deletion widgets.
    /// 绘制带阴影、1px 边框与半透实底的圆角胶囊或按钮基底。
    fn draw_capsule(frame: &mut Frame<'_>, p: &Palette, rect: Rect, radius: f32, clip: Rect) {
        frame.within(clip, |frame| {
            let covered = frame.covered(rect, radius);
            frame.shadow(rect, radius, 10.0, 3.0, p.shadow, Some(covered));
            frame.rect_clipped(rect, p.popup_bg, radius, clip);
            frame.rect_clipped(rect, p.popup_border, radius, clip);
            let inner = rect.inset(1.0, 1.0);
            frame.rect_clipped(inner, p.popup_bg, (radius - 1.0).max(0.0), clip);
        });
    }

    fn capsule(
        app: &App,
        frame: &mut Frame<'_>,
        slot: Rect,
        active: Option<Rect>,
        prepended_hits: &mut Vec<(Rect, Action)>,
    ) -> (f32, Option<bool>) {
        let area = app.preview.markdown.area;
        let p = &app.palette;
        let size = app.fonts.ui_small;
        let state = &app.history.changes.inline;
        let Some((column, _)) = state.bands.first() else {
            return (0.0, None);
        };
        let mut labels = [
            t!("workspace-review-hunk-restore"),
            t!("workspace-review-hunk-keep"),
        ];
        let mut measure = |label: &str| frame.measure(FontKind::Ui, size, label) + 20.0;
        let mut widths = labels.map(&mut measure);
        let edge = area.right() - crate::theme::SCROLLBAR_HIT - 12.0;
        let margin = edge - column.right() - 10.0;
        let mut compact = widths.iter().sum::<f32>() + 6.0;
        let dock = compact > margin;
        let Some(r) = active else {
            return (0.0, Some(dock));
        };
        if dock {
            let scoped = [
                t!("workspace-review-revert-here"),
                t!("workspace-review-keep-here"),
            ];
            let natural = scoped.map(measure);
            let required = natural.iter().sum::<f32>() + 6.0;
            if required <= slot.w {
                labels = scoped;
                widths = natural;
                compact = required;
            }
        }
        let room = if dock { slot.w.min(compact) } else { margin };
        if room < 54.0 {
            return (0.0, Some(dock));
        }
        let hints = crate::view::review::HUNK_KEYS;
        let small = (size - 1.0).max(9.0);
        let hint_widths = if dock {
            [0.0; 2]
        } else {
            hints.map(|hint| frame.measure(FontKind::Ui, small, hint) + 6.0)
        };
        let hint = !dock && compact + hint_widths.iter().sum::<f32>() <= room;
        for (i, w) in widths.iter_mut().enumerate() {
            if hint {
                *w += hint_widths[i];
            } else if compact > room {
                *w *= (room - 6.0) / (compact - 6.0);
            }
        }
        let w = widths.iter().sum::<f32>() + 6.0;
        let (x, y, clip) = if dock {
            (slot.x, slot.y + (slot.h - CAPSULE_HEIGHT) * 0.5, slot)
        } else {
            let y = (r.bottom() - CAPSULE_HEIGHT)
                .min(area.bottom() - CAPSULE_BOTTOM)
                .max(area.y);
            (r.right() + 10.0, y, area)
        };
        let mut left = x;
        for (i, action) in [Action::RestoreHunk, Action::KeepHunk]
            .into_iter()
            .enumerate()
        {
            let b = Rect::new(left, y, widths[i], CAPSULE_HEIGHT);
            let hover =
                app.pointer.hover == Hover::Preview(crate::app::PreviewHover::Review(action));
            let primary = action == Action::KeepHunk;
            let tint = if primary { p.text_on_accent } else { p.text };
            if !dock {
                draw_capsule(frame, p, b, 7.0, clip);
            } else if !primary {
                frame.rect_clipped(b, p.text.alpha(0.055), 6.0, clip);
            }
            if primary {
                let fill = if hover {
                    p.accent_fill.mix(tint, 0.88)
                } else {
                    p.accent_fill
                };
                frame.rect_clipped(b, fill, 7.0, clip);
            } else if hover {
                frame.rect_clipped(b, tint.alpha(0.08), 7.0, clip);
            }
            let clip = b.intersect(clip);
            if b.w < frame.measure(FontKind::Ui, size, labels[i]) + 6.0 {
                let center = (b.x + b.w * 0.5, b.y + b.h * 0.5);
                if primary {
                    icons::check(frame, center, 10.0, tint, clip);
                } else {
                    icons::return_key(frame, center, tint, clip);
                }
            } else {
                let base = crate::view::text::ui_baseline(app, b, size);
                let x = if hint {
                    b.x + 10.0
                } else {
                    b.x + (b.w - frame.measure(FontKind::Ui, size, labels[i])) * 0.5
                };
                let end = frame.text(FontKind::Ui, size, x, base, labels[i], tint, clip);
                if hint {
                    frame.text(
                        FontKind::Ui,
                        small,
                        end + 6.0,
                        base,
                        hints[i],
                        tint.alpha(if primary { 0.82 } else { 0.58 }),
                        clip,
                    );
                }
            }
            prepended_hits.push((clip, action));
            left += b.w + 6.0;
        }
        (if dock { w + 10.0 } else { 0.0 }, Some(dock))
    }

    pub(in crate::view) fn navigation(app: &App, frame: &mut Frame<'_>) -> Option<NavOutput> {
        let s = &app.history.changes.inline;
        let nav = s.nav?;
        if nav.w <= 0.0 || !app.inline_matches() || !s.ready() {
            return None;
        }
        let count = s.data.as_ref().map_or(0, |d| d.hunks.len());
        let size = app.fonts.ui_small;
        // Reserve the same slots while hidden, off screen or over a long hunk.
        // A second click on Show must never land on Previous or a decision.
        let arrows = 50.0_f32.min(nav.w * 0.36);
        let room = (nav.w - arrows - 32.0).max(0.0);
        let slot_w = (nav.w * 0.48).min(room);
        let slot = Rect::new(nav.x, nav.y, slot_w, nav.h);
        let hunk = app.visible_hunk();
        let active = s.anchor.filter(|_| hunk.is_some());
        let mut prepended_hits = Vec::new();
        let mut appended_hits = Vec::new();
        let (occupied, docked) = capsule(app, frame, slot, active, &mut prepended_hits);
        let p = &app.palette;
        let base = crate::view::text::ui_baseline(app, nav, size);
        let show = t!("workspace-review-show");
        let hide = t!("workspace-review-hide");
        let natural =
            frame
                .measure(FontKind::Ui, size, show)
                .max(frame.measure(FontKind::Ui, size, hide))
                + 16.0;
        let budget = (nav.w - slot_w - arrows - 6.0).max(0.0);
        let icon = budget < natural + 40.0;
        let w = if icon { 26.0_f32.min(budget) } else { natural };
        let progress_w = (size * 5.5).min(budget - w);
        let b = Rect::new(nav.right() - arrows - progress_w - w, nav.y, w, nav.h);
        let hover = app.pointer.hover
            == Hover::Preview(crate::app::PreviewHover::Review(Action::ToggleInline));
        frame.rect_clipped(b, p.accent.alpha(if hover { 0.16 } else { 0.08 }), 6.0, nav);
        if icon {
            let tint = if s.hidden { p.text_muted } else { p.accent };
            icons::eye(frame, (b.x + b.w * 0.5, b.y + b.h * 0.5), 1.0, tint, b);
        } else {
            let toggle = if s.hidden { show } else { hide };
            let x = b.x + (b.w - frame.measure(FontKind::Ui, size, toggle)) * 0.5;
            frame.text(FontKind::Ui, size, x, base, toggle, p.accent, b);
        }
        appended_hits.push((b, Action::ToggleInline));
        if s.hidden {
            return Some(NavOutput {
                docked,
                prepended_hits,
                appended_hits,
            });
        }
        if let Some(hunk) = hunk {
            let lines = hunk.old.len().max(hunk.new.len());
            if lines >= 10 {
                let note = t!("workspace-review-hunk-lines", count = lines);
                let x = b.x - 10.0 - frame.measure(FontKind::Ui, size, &note);
                if x >= nav.x + occupied {
                    frame.text(FontKind::Ui, size, x, base, &note, p.text_muted, nav);
                }
            }
        }
        if progress_w > 20.0 {
            let progress = match s.visible {
                Some(i) => format!("{}/{count}", i + 1),
                None => t!("workspace-review-remaining", count = count),
            };
            let label = crate::view::ellipsize(frame, &progress, size, progress_w - 6.0);
            let x = b.right() + (progress_w - frame.measure(FontKind::Ui, size, &label)) * 0.5;
            frame.text(FontKind::Ui, size, x, base, &label, p.text_muted, nav);
        }
        let pair = Rect::new(nav.right() - arrows, nav.y, arrows, nav.h);
        frame.rect_clipped(pair, p.text.alpha(0.055), 6.0, nav);
        frame.rect_clipped(
            Rect::new(pair.x + arrows * 0.5, pair.y + 5.0, 1.0, pair.h - 10.0),
            p.chrome_border(),
            0.0,
            nav,
        );
        for (i, (action, dir)) in [
            (Action::PrevHunk, icons::Direction::Up),
            (Action::NextHunk, icons::Direction::Down),
        ]
        .into_iter()
        .enumerate()
        {
            let button = Rect::new(pair.x + i as f32 * arrows * 0.5, b.y, arrows * 0.5, b.h);
            if app.pointer.hover == Hover::Preview(crate::app::PreviewHover::Review(action)) {
                frame.rect_clipped(button, p.text.alpha(0.09), 5.0, nav);
            }
            icons::chevron(
                frame,
                (button.x + button.w * 0.5, button.y + button.h * 0.5),
                7.0,
                dir,
                p.text_muted,
                nav,
            );
            appended_hits.push((button, action));
        }
        Some(NavOutput {
            docked,
            prepended_hits,
            appended_hits,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_visible_inter_block_bridges_reach_the_renderer() {
            let area = Rect::new(0.0, 100.0, 680.0, 400.0);
            let bridge = |from, to| visible_bridge(20.0, from, to, 16.0, area);
            assert!(bridge(94.0, 99.0).is_none());
            assert!(bridge(501.0, 505.0).is_none());
            assert!(bridge(100.0, 120.0).is_none());
            assert!(bridge(96.0, 100.0).is_some());
            assert!(bridge(500.0, 504.0).is_some());
            assert_eq!(
                (0..350)
                    .filter(|i| {
                        let y = *i as f32 * 50.0 + 10.0;
                        bridge(y, y + 8.0).is_some()
                    })
                    .count(),
                8
            );
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use crate::app::App;
    use crate::app::review::inline::{NavOutput, OverlayOutput};
    use plinth_render::{Frame, Rect};

    pub(in crate::view) fn draw(
        _app: &App,
        _frame: &mut Frame<'_>,
        _area: Rect,
        _left: f32,
        _origin: f32,
    ) -> Option<OverlayOutput> {
        None
    }

    pub(in crate::view) fn navigation(_app: &App, _frame: &mut Frame<'_>) -> Option<NavOutput> {
        None
    }
}

pub(in crate::view) use imp::*;
