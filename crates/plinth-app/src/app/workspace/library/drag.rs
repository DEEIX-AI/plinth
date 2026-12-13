//! Library grid card drag: mini paper / chip carrier, folder mouth opening, arrival slide, and manual grid reorder.
//! Ported and adapted from Quiet MD (`folder_card.rs`, revision 2450b5b6).
//! Copyright (c) 2026 s1dashu, MIT; see the repository NOTICE.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use web_time::Instant;

use super::{CardContent, folder_preview};
use crate::app::animation::spring::Spring;
use crate::app::{App, Rect};

const DRAG_THRESHOLD: f32 = 5.0;
pub(crate) const MINI_W: f32 = 110.0;
pub(crate) const MINI_H: f32 = MINI_W * 264.0 / 236.0;
pub(crate) const CHIP_W: f32 = 240.0;
pub(crate) const CHIP_H: f32 = 40.0;
const EDGE_MARGIN: f32 = 48.0;
const EDGE_SPEED: f32 = 600.0;

#[derive(Clone)]
struct SlotItem {
    path: PathBuf,
    /// Unscrolled card rectangle in editor coordinates (`y + initial_scroll`).
    rect: Rect,
    is_folder: bool,
}

pub(crate) struct LibraryCardDrag {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) is_folder: bool,
    pub(crate) list_mode: bool,
    pub(crate) seed: u64,
    start: (f32, f32),
    at: (f32, f32),
    pub(crate) started: bool,
    pub(crate) returning: bool,
    grab: (f32, f32),
    origin_content: Rect,
    pub(crate) rect: Spring<4>,
    slots: Vec<SlotItem>,
    pub(crate) source: usize,
    pub(crate) target: usize,
    pub(crate) over: Option<PathBuf>,
    last: Option<Instant>,
}

impl LibraryCardDrag {
    fn slot_rect(&self, index: usize, scroll: f32) -> Rect {
        let r = self.slots[index].rect;
        Rect::new(r.x, r.y - scroll, r.w, r.h)
    }

    fn rest_rect(&self, scroll: f32) -> [f32; 4] {
        let o = Rect::new(
            self.origin_content.x,
            self.origin_content.y - scroll,
            self.origin_content.w,
            self.origin_content.h,
        );
        if !self.is_folder {
            return [o.x, o.y, o.w, o.h];
        }
        let w = CHIP_W.min(o.w);
        let x = o.x + (o.w - w) / 2.0;
        let y = o.y + (o.h - CHIP_H) / 2.0;
        [x, y, w, CHIP_H]
    }

    fn drag_order(&self) -> Vec<&Path> {
        let mut order: Vec<&Path> = self
            .slots
            .iter()
            .map(|s| s.path.as_path())
            .filter(|p| *p != self.path.as_path())
            .collect();
        order.insert(self.target.min(order.len()), self.path.as_path());
        order
    }

    fn aim_reorder(&self, at: (f32, f32), scroll: f32) -> (Option<PathBuf>, Option<usize>) {
        if self.slots.is_empty() {
            return (None, None);
        }
        let order = self.drag_order();
        let placed = (0..self.slots.len()).map(|i| (i, self.slot_rect(i, scroll)));
        let hit = placed.clone().find(|(_, b)| b.contains(at.0, at.1));
        let Some((k, b)) = hit.or_else(|| {
            placed.min_by(|(_, a), (_, b)| {
                let da = (at.0 - (a.x + a.w * 0.5)).powi(2) + (at.1 - (a.y + a.h * 0.5)).powi(2);
                let db = (at.0 - (b.x + b.w * 0.5)).powi(2) + (at.1 - (b.y + b.h * 0.5)).powi(2);
                da.total_cmp(&db)
            })
        }) else {
            return (None, None);
        };
        let Some(&occupant) = order.get(k).filter(|&&o| o != self.path.as_path()) else {
            return (None, None);
        };
        let rx = ((at.0 - b.x) / b.w.max(1.0)).clamp(0.0, 1.0);
        let ry = ((at.1 - b.y) / b.h.max(1.0)).clamp(0.0, 1.0);
        let primary = if self.list_mode { ry } else { rx };
        let takes = self
            .slots
            .iter()
            .find(|s| s.path.as_path() == occupant)
            .is_some_and(|s| s.is_folder && !s.path.starts_with(&self.path));
        if hit.is_some() && takes && (0.25..=0.75).contains(&primary) {
            return (Some(occupant.to_path_buf()), None);
        }
        let Some(j) = order
            .iter()
            .filter(|&&o| o != self.path.as_path())
            .position(|&o| o == occupant)
        else {
            return (None, None);
        };
        let after = primary >= 0.5;
        (None, Some(j + usize::from(after)))
    }
}

fn hash_seed(path: &Path) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in path.to_string_lossy().as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl super::Library {
    pub(crate) fn has_card_drag(&self) -> bool {
        self.card_drag.is_some()
    }

    pub(crate) fn card_dragging(&self, path: &Path) -> bool {
        self.card_drag
            .as_ref()
            .is_some_and(|d| d.started && d.path == path)
    }

    pub(crate) fn drop_over_folder(&self) -> Option<&Path> {
        self.card_drag
            .as_ref()
            .filter(|d| d.started && !d.returning)
            .and_then(|d| d.over.as_deref())
    }
}

impl App {
    pub(super) fn arm_library_card_drag(&mut self, index: usize, at: (f32, f32)) {
        let Some(card) = self.library.cards.get(index) else {
            return;
        };
        let list_mode = self.library_list_view();
        let grid = self.library_grid(self.layout.editor);
        let scroll = self
            .library
            .scroll
            .min(grid.max_scroll(self.library.cards.len()));
        let is_folder = card.is_folder();
        let origin = grid.card(index, scroll, is_folder);
        let origin_content = Rect::new(origin.x, origin.y + scroll, origin.w, origin.h);
        let grab = (
            ((at.0 - origin.x) / origin.w.max(1.0)).clamp(0.0, 1.0),
            ((at.1 - origin.y) / origin.h.max(1.0)).clamp(0.0, 1.0),
        );
        let slots = self
            .library
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let r = grid.card(i, scroll, c.is_folder());
                SlotItem {
                    path: c.path.clone(),
                    rect: Rect::new(r.x, r.y + scroll, r.w, r.h),
                    is_folder: c.is_folder(),
                }
            })
            .collect();
        self.library.card_drag = Some(LibraryCardDrag {
            path: card.path.clone(),
            name: card.name.clone(),
            is_folder,
            list_mode,
            seed: hash_seed(&card.path),
            start: at,
            at,
            started: false,
            returning: false,
            grab,
            origin_content,
            rect: Spring::new([origin.x, origin.y, origin.w, origin.h]),
            slots,
            source: index,
            target: index,
            over: None,
            last: None,
        });
    }

    pub(in crate::app) fn drag_library_card(&mut self, x: f32, y: f32) {
        let Some(d) = self.library.card_drag.as_mut() else {
            return;
        };
        if d.returning {
            return;
        }
        d.at = (x, y);
        if !d.started {
            if (x - d.start.0).hypot(y - d.start.1) < DRAG_THRESHOLD {
                return;
            }
            d.started = true;
            self.library.pressed = None;
            self.library.press_shot = None;
        }

        let scroll = self.library.scroll;
        let (over, target) = {
            let Some(d) = self.library.card_drag.as_ref() else {
                return;
            };
            d.aim_reorder((x, y), scroll)
        };
        let prev_over = self.library.card_drag.as_ref().and_then(|d| d.over.clone());
        let Some(d) = self.library.card_drag.as_mut() else {
            return;
        };
        if over.is_some() {
            d.target = d.source;
        } else if let Some(t) = target {
            d.target = t;
        }
        if over != prev_over {
            if let Some(folder) = &over {
                self.library.folders.notice_over(folder);
            }
            if let Some(d) = self.library.card_drag.as_mut() {
                d.over = over;
            }
        }
        self.request_redraw();
    }

    pub(in crate::app) fn release_library_card(&mut self) -> bool {
        let Some(drag) = self.library.card_drag.as_ref() else {
            return false;
        };
        if drag.returning {
            return true;
        }
        if !drag.started {
            let path = drag.path.clone();
            let is_folder = drag.is_folder;
            self.library.card_drag = None;
            self.library.pressed = None;
            if let Some(index) = self.library_card_at_pointer()
                && self
                    .library
                    .cards
                    .get(index)
                    .is_some_and(|c| c.path == path)
            {
                if is_folder {
                    self.release_library_folder(index, &path);
                } else {
                    self.open_path(&path);
                }
            }
            return true;
        }

        let Some(drag) = self.library.card_drag.take() else {
            return false;
        };
        self.library.pressed = None;
        self.library.press_shot = None;
        let animate =
            (cfg!(target_arch = "wasm32") || self.window.handle.is_some()) && self.animations_on();
        let now = Instant::now();
        let scroll = self.library.scroll;

        // 1. Dropped onto a folder card's mouth: move into that folder!
        if let Some(folder_path) = drag.over.clone() {
            let folder_rect = drag
                .slots
                .iter()
                .position(|s| s.path == folder_path)
                .map(|idx| drag.slot_rect(idx, scroll));
            if let Some(b) = folder_rect {
                let [x, y, w, h] = drag.rect.p;
                let local = [x - b.x, y - b.y, w, h];
                self.library
                    .folders
                    .accept_drop(&folder_path, local, drag.path.clone(), animate);
            }
            let rest_order: Vec<PathBuf> = drag
                .slots
                .iter()
                .map(|s| s.path.clone())
                .filter(|p| *p != drag.path)
                .collect();
            self.settle_library_card_motion(&drag, &rest_order, scroll, animate, now);

            if self.config.confirm_drag_and_drop == Some(true) && self.window.handle.is_some() {
                self.ask_move_library_item(drag.path, folder_path);
            } else {
                self.execute_library_move_into(drag.path, folder_path);
            }
            self.refresh_pointer_hover();
            self.request_redraw();
            return true;
        }

        // 2. Dropped into a different grid slot: commit manual reorder.
        if drag.target != drag.source
            && let Some(current_dir) = self.library.folder.clone()
        {
            let order: Vec<PathBuf> = drag
                .drag_order()
                .into_iter()
                .map(Path::to_path_buf)
                .collect();
            let [x, y, ..] = drag.rect.p;
            let landing = drag.slots.get(drag.target).map(|slot| {
                let dst = Rect::new(slot.rect.x, slot.rect.y - scroll, slot.rect.w, slot.rect.h);
                [x - dst.x, y - dst.y]
            });
            self.settle_library_card_motion(&drag, &order, scroll, animate, now);
            if let Some(from) = landing {
                self.library
                    .folders
                    .insert_card_glide(drag.path.clone(), from, animate, now);
            }
            let names: Vec<String> = order
                .iter()
                .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_owned))
                .collect();
            self.apply_manual_reorder(&current_dir, names);
            self.refresh_pointer_hover();
            self.request_redraw();
            return true;
        }

        // 3. Dropped back at origin slot: spring smoothly back to rest.
        if animate {
            let mut returning = drag;
            returning.returning = true;
            returning.rect.target = returning.rest_rect(scroll);
            self.library.card_drag = Some(returning);
        } else {
            self.library.folders.card_offsets.clear();
        }
        self.refresh_pointer_hover();
        self.request_redraw();
        true
    }

    fn settle_library_card_motion(
        &mut self,
        drag: &LibraryCardDrag,
        order: &[PathBuf],
        scroll: f32,
        animate: bool,
        now: Instant,
    ) {
        if !animate {
            self.library.folders.card_offsets.clear();
            return;
        }
        for (to, path) in order.iter().enumerate() {
            if *path == drag.path {
                continue;
            }
            let Some(from) = drag.slots.iter().position(|s| s.path == *path) else {
                continue;
            };
            if to >= drag.slots.len() {
                continue;
            }
            let a = drag.slot_rect(from, scroll);
            let b = drag.slot_rect(to, scroll);
            let current = self.library.folders.card_offset(path);
            let shifted = [current[0] - (b.x - a.x), current[1] - (b.y - a.y)];
            self.library
                .folders
                .insert_card_glide(path.clone(), shifted, true, now);
        }
    }

    fn ask_move_library_item(&mut self, from: PathBuf, into: PathBuf) {
        use crate::app::AlertButton;
        use plinth_i18n::t;

        let message = t!(
            "workspace-tree-move-confirm-one",
            name = plinth_editor::display_name(&from),
            folder = plinth_editor::display_name(&into)
        );
        let buttons = vec![
            AlertButton::new(t!("workspace-tree-move")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        let asked = Some((t!("workspace-tree-dont-ask"), false));
        self.show_alert(&message, "", buttons, asked, move |index, never| {
            (index == 0)
                .then(|| crate::app::UserEvent::Move(vec![from.clone()], into.clone(), never))
        });
    }

    fn execute_library_move_into(&mut self, from: PathBuf, into: PathBuf) {
        self.library.cards.retain(|c| c.path != from);
        if let Some(root) = self.library_root().map(Path::to_path_buf)
            && let Some(folder_card) = self.library.cards.iter_mut().find(|c| c.path == into)
            && let CardContent::Folder(preview) = &mut folder_card.content
        {
            if let Some(p) = preview {
                p.count += 1;
            } else {
                *preview = folder_preview(&root, &into, self.panels.sidebar.show_hidden_files);
            }
        }
        self.move_entries(&[from], &into);
        self.refresh_library();
    }

    pub(in crate::app) fn cancel_library_card_drag(&mut self) {
        let Some(drag) = self.library.card_drag.take() else {
            return;
        };
        self.library.pressed = None;
        self.library.press_shot = None;
        let animate =
            (cfg!(target_arch = "wasm32") || self.window.handle.is_some()) && self.animations_on();
        if animate && drag.started {
            let scroll = self.library.scroll;
            let mut returning = drag;
            returning.returning = true;
            returning.rect.target = returning.rest_rect(scroll);
            self.library.card_drag = Some(returning);
        } else {
            self.library.folders.card_offsets.clear();
        }
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    pub(in crate::app) fn library_drag_tick(&mut self, now: Instant) -> Option<Instant> {
        let drag = self
            .library
            .card_drag
            .as_ref()
            .filter(|d| d.started && !d.returning)?;
        let at = drag.at;
        let grid = self.library_grid(self.layout.editor);
        let top = grid.body.y;
        let bottom = grid.body.bottom();
        let dir = if at.1 < top + EDGE_MARGIN {
            -((top + EDGE_MARGIN - at.1) / EDGE_MARGIN).min(1.0)
        } else if at.1 > bottom - EDGE_MARGIN {
            ((at.1 - (bottom - EDGE_MARGIN)) / EDGE_MARGIN).min(1.0)
        } else {
            0.0
        };
        if dir == 0.0 {
            return None;
        }
        let max_scroll = grid.max_scroll(self.library.cards.len());
        let dt = self.frame.frame_interval.as_secs_f32().min(0.032);
        let next_scroll = (self.library.scroll + dir * EDGE_SPEED * dt).clamp(0.0, max_scroll);
        if (next_scroll - self.library.scroll).abs() > 0.01 {
            self.library.scroll = next_scroll;
            self.drag_library_card(at.0, at.1);
            self.request_redraw();
        }
        Some(now + self.frame.frame_interval)
    }

    pub(super) fn sync_library_drag_motion(&mut self, now: Instant, animate: bool) {
        let mut offsets: HashMap<PathBuf, [f32; 2]> = HashMap::new();
        let scroll = self.library.scroll;
        if let Some(d) = self
            .library
            .card_drag
            .as_ref()
            .filter(|d| d.started && !d.returning)
        {
            let order = d.drag_order();
            for (to, path) in order.iter().enumerate() {
                if **path == d.path {
                    continue;
                }
                let Some(from) = d.slots.iter().position(|s| s.path.as_path() == *path) else {
                    continue;
                };
                if from != to && to < d.slots.len() {
                    let a = d.slot_rect(from, scroll);
                    let b = d.slot_rect(to, scroll);
                    offsets.insert((*path).to_path_buf(), [b.x - a.x, b.y - a.y]);
                }
            }
        }
        for slot in self
            .library
            .card_drag
            .as_ref()
            .map(|d| d.slots.as_slice())
            .unwrap_or(&[])
        {
            if self
                .library
                .card_drag
                .as_ref()
                .is_some_and(|d| d.path == slot.path)
            {
                continue;
            }
            let target = offsets.get(&slot.path).copied().unwrap_or([0.0, 0.0]);
            self.library
                .folders
                .set_card_target(&slot.path, target, animate, now);
        }

        let over_bounds = self.library.card_drag.as_ref().and_then(|d| {
            let folder = d.over.as_ref()?;
            let idx = d.slots.iter().position(|s| s.path == *folder)?;
            Some(d.slot_rect(idx, scroll))
        });

        let mut finish_return = false;
        if let Some(d) = self.library.card_drag.as_mut().filter(|d| d.started) {
            let dt = d.last.replace(now).map_or(1.0 / 120.0, |last| {
                now.saturating_duration_since(last).as_secs_f32().min(0.032)
            });
            if !d.returning {
                let (w, h) = if d.is_folder {
                    (CHIP_W.min(d.origin_content.w), CHIP_H)
                } else {
                    (MINI_W, MINI_H)
                };
                let grab_x = if d.is_folder {
                    (d.grab.0 * d.origin_content.w).clamp(24.0, (w - 24.0).max(24.0)) / w.max(1.0)
                } else {
                    d.grab.0
                };
                let grab_y = if d.is_folder { 0.5 } else { d.grab.1 };
                let mut x = d.at.0 - grab_x * w;
                let mut y = d.at.1 - grab_y * h;
                if let Some(b) = over_bounds {
                    let (fx, fy) = (b.x + b.w * 0.5 - w * 0.5, b.y + 0.56 * b.h - h);
                    x += (fx - x) * 0.45;
                    y += (fy - y) * 0.45;
                }
                d.rect.target = [x, y, w, h];
            } else {
                d.rect.target = d.rest_rect(scroll);
            }
            if !animate {
                d.rect.snap();
                if d.returning {
                    finish_return = true;
                }
            } else if !d.rect.step(dt) && d.returning {
                finish_return = true;
            }
        }
        if finish_return {
            self.library.card_drag = None;
        }
    }
}
