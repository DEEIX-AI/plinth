//! 处理从系统文件管理器等来源拖入窗口的文件和目录。
//!
//! 拖动经过窗口时标出落点：文件树上标出目标目录及其已展开的子行，终端上标出终端面板，
//! 编辑区上标出目标窗格或四条边拆分出的新窗格；目录拖入任意位置均经由 [`App::drop_folder`]
//! 询问添加为附加目录、打开或复制。
//!
//! 系统只在拖入窗口、拖出窗口和松手时各通知一次（`HoveredFile`、`HoveredFileCancelled`、
//! `DroppedFile`），拖动移动过程中既没有通知也没有鼠标移动事件。经过窗口期间按 [`POLL`] 的间隔
//! 查询鼠标位置，落点随之更新。

use std::path::{Path, PathBuf};
use web_time::{Duration, Instant};

use plinth_i18n::t;

use super::drag_bridge::{DragEffect, DragPayload, OsDragEvent};
use super::drop_plan::{
    DropAction, DropContext, DropOrigin, DropOverlayHit, DropPlan, DropRegion, PayloadKind,
    resolve_drop,
};
use super::*;

/// The prompt is asynchronous. Never apply a reply to a replacement document or selection.
#[derive(Debug)]
pub struct FileDropChoice {
    target: FileDropTarget,
    paths: Vec<PathBuf>,
    plan: DropPlan,
}

#[derive(Clone, Debug, PartialEq)]
struct FileDropTarget {
    document: plinth_editor::DocumentId,
    revision: u64,
    selections: (Vec<plinth_core::Selection>, usize),
}

/// 拖动文件经过窗口时查询鼠标位置的间隔。
///
/// 取 16 667 µs，即 60 Hz 的一帧；系统在拖动期间不发送鼠标移动事件，落点更新频率不能低于帧率。
const POLL: Duration = Duration::from_micros(16_667);

/// 拖拽悬停在主区域超过该时长后才渐显悬浮动作选择条，确保快速拖放遵循用户偏好。
pub(crate) const DROP_DOCK_DELAY: Duration = Duration::from_millis(360);
/// 悬浮动作选择条淡入动画时长（三次缓出）。
pub(crate) const DROP_DOCK_FADE: Duration = Duration::from_millis(180);

/// 拖入窗口的文件或目录此刻松手时的落点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropZone {
    /// 文件树中的目录：文件复制进去，目录询问添加为附加目录或复制进去。
    Tree(PathBuf),
    /// 将图片嵌入目标窗格正在编辑的 Markdown 笔记中。
    EmbedImage,
    /// 将非图片文件作为相对路径 Markdown 链接插入目标窗格正在编辑的 Markdown 笔记中。
    InsertLink,
    /// 终端：输入转义过的路径。
    Terminal,
    /// 其他位置：文件在编辑区打开，目录询问添加为附加目录或打开。落在编辑区里时记着落点所在的
    /// 窗格，以及贴近的那条边（文件在那一侧拆出的新窗格里打开）。
    Open(Option<PaneDrop>),
}

/// 拖进来的文件落在编辑区的哪个窗格、贴近它的哪条边（拆分的方向，新窗格是否在前）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneDrop {
    /// 落点所在的窗格。
    pub pane: plinth_editor::panes::PaneId,
    /// 贴近的边；在窗格中部或标签栏那一行时为 `None`。
    pub edge: Option<(plinth_editor::panes::Axis, bool)>,
}

impl App {
    /// 读取此刻的修饰键状态：在 macOS / Windows 真机窗口上直接查询系统全局修饰键，确保外部拖入窗口
    /// 尚未聚焦时也能实时响应 `⌘` / `Ctrl` / `⌥` / `Shift`。
    pub(crate) fn live_modifiers(&self) -> winit::keyboard::ModifiersState {
        #[cfg(target_os = "macos")]
        if self.window.handle.is_some() {
            return crate::macos::modifier_flags();
        }
        #[cfg(windows)]
        if self.window.handle.is_some() {
            return crate::windows::modifier_flags();
        }
        self.pointer.modifiers
    }

    fn has_native_drag_target(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.link.drag_target.is_some()
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            false
        }
    }

    fn pane_document(
        &self,
        pane: Option<plinth_editor::panes::PaneId>,
    ) -> Option<&plinth_editor::Document> {
        match pane {
            Some(id) if id != self.editor.panes.focused => self
                .editor
                .panes
                .others
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.active)
                .and_then(|doc_id| self.editor.document(doc_id)),
            _ => self.editor.active(),
        }
    }

    /// 只有可接受粘贴的文档才允许拖入正文。悬停、松手和弹窗确认共用这一判断。
    fn drop_document(
        &self,
        pane: Option<plinth_editor::panes::PaneId>,
    ) -> Option<&plinth_editor::Document> {
        self.pane_document(pane).filter(|doc| {
            doc.diff.is_none()
                && doc.edits_text()
                && doc
                    .edit_blocked(&plinth_editor::Command::Paste(String::new()))
                    .is_none()
        })
    }

    fn markdown_drop_document(doc: &plinth_editor::Document) -> bool {
        doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
    }

    /// 返回在 (`x`, `y`) 处松手时拖入的文件或目录的落点。
    ///
    /// 文件树显示搜索面板、平铺列表或侧栏收起时，落在侧栏位置上也算打开。
    #[cfg(all(test, unix, feature = "experimental-modules"))]
    pub(in crate::app) fn drop_zone(&self, x: f32, y: f32) -> DropZone {
        if self.terminal_takes_drop(x, y) {
            return DropZone::Terminal;
        }
        let on_tree = self.panels.sidebar.view == SidebarView::Files
            && !self.sidebar_flat_list()
            && self.layout.sidebar.right() > 0.0;
        match on_tree.then(|| self.tree_dir_at(x, y)).flatten() {
            Some(dir) => DropZone::Tree(dir),
            None => DropZone::Open((self.pane_drop_at((x, y))).map(|(pane, edge)| PaneDrop {
                pane: pane.id,
                edge,
            })),
        }
    }

    /// 将 [`DropPlan`] 映射回兼容旧调用方的 [`DropZone`]。
    pub(in crate::app) fn drop_zone_from_plan(plan: &DropPlan) -> DropZone {
        if let Some(dir) = &plan.tree_dir {
            return DropZone::Tree(dir.clone());
        }
        match plan.primary {
            DropAction::TerminalPath => DropZone::Terminal,
            DropAction::EmbedImage => DropZone::EmbedImage,
            DropAction::InsertLink => DropZone::InsertLink,
            DropAction::Split { pane, axis, before } => DropZone::Open(Some(PaneDrop {
                pane,
                edge: Some((axis, before)),
            })),
            DropAction::OpenNewTab | DropAction::Open => {
                DropZone::Open(plan.pane.map(|pane| PaneDrop { pane, edge: None }))
            }
            DropAction::Ask | DropAction::HandleFolder => DropZone::Open(None),
            DropAction::CopyToDir
            | DropAction::MoveToDir
            | DropAction::InsertText
            | DropAction::Forbidden => DropZone::Open(None),
        }
    }

    /// 计算给定载荷来源、路径批次与窗口坐标 (`x`, `y`) 对应的完整 [`DropPlan`]。
    pub(in crate::app) fn resolve_drop_plan_at(
        &self,
        origin: DropOrigin,
        paths: &[PathBuf],
        x: f32,
        y: f32,
    ) -> DropPlan {
        self.resolve_drop_plan_at_with_mods(origin, paths, x, y, self.live_modifiers())
    }

    fn resolve_drop_plan_at_with_mods(
        &self,
        origin: DropOrigin,
        paths: &[PathBuf],
        x: f32,
        y: f32,
        mods: winit::keyboard::ModifiersState,
    ) -> DropPlan {
        self.resolve_drop_plan_for_payload_with_mods(
            origin,
            &DragPayload::Files(paths.to_vec()),
            x,
            y,
            mods,
        )
    }

    fn resolve_drop_plan_for_payload_with_mods(
        &self,
        origin: DropOrigin,
        payload: &DragPayload,
        x: f32,
        y: f32,
        mods: winit::keyboard::ModifiersState,
    ) -> DropPlan {
        let paths = payload.files();
        let payload_kind = match payload {
            DragPayload::Files(_) => PayloadKind::Files,
            DragPayload::ImagePng { .. } => PayloadKind::ImageBytes,
            DragPayload::Url { .. } => PayloadKind::Url,
            DragPayload::Text(_) => PayloadKind::Text,
        };
        let has_dir = paths.iter().any(plinth_backend::fs::is_dir);
        let all_images = !paths.is_empty()
            && !has_dir
            && paths.iter().all(|p| {
                plinth_backend::fs::is_file(p) && plinth_editor::paste::is_markdown_image(p)
            });
        let all_in_workspace = !paths.is_empty()
            && self.editor.workspace.as_ref().is_some_and(|ws| {
                paths.iter().all(|p| {
                    let canon = plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.clone());
                    ws.folder_of(&canon).is_some()
                })
            });

        let hit = self.pane_drop_at((x, y));
        let option_pane = hit
            .map(|(p, _)| p.id)
            .or_else(|| self.panels.drop_plan.as_ref().and_then(|p| p.pane));
        let target_pane = option_pane;
        let same_as_active_doc = paths.len() == 1
            && target_pane.is_some_and(|pane| self.pane_shows_path(pane, &paths[0]));
        let document = self.drop_document(target_pane);
        let can_insert_markdown = document.is_some_and(Self::markdown_drop_document);
        let can_insert_text = document.is_some();
        let ctx = DropContext {
            payload_kind,
            can_insert_markdown,
            can_insert_text,
            all_images,
            has_dir,
            all_in_workspace,
            same_as_active_doc,
            has_splittable_tab: self.has_splittable_tab(),
            file_action: if mods.alt_key() || mods.shift_key() {
                plinth_config::DropFileAction::InsertLink
            } else {
                self.effective_drop_file_action()
            },
            copy_modifier: mods.alt_key(),
        };

        // 0. 模态浮层遮挡时禁止穿透放置。
        if self.overlay_covers(x, y) {
            return resolve_drop(origin, DropRegion::Forbidden, ctx, None, None);
        }

        // 1. 优先命中悬浮落点选项胶囊及外框缝隙。
        match self.hits.drop_options.at(x, y) {
            Some(&DropOverlayHit::Option(action))
                if self
                    .panels
                    .drop_plan
                    .as_ref()
                    .is_some_and(|plan| plan.choices.contains(&action)) =>
            {
                return resolve_drop(
                    origin,
                    DropRegion::OptionPill(action),
                    ctx,
                    None,
                    option_pane,
                );
            }
            Some(&DropOverlayHit::Dock) => {
                if let Some(prev) = self.panels.drop_plan.as_ref()
                    && !prev.choices.is_empty()
                {
                    if let Some(active) = prev.active_choice {
                        return resolve_drop(
                            origin,
                            DropRegion::OptionPill(active),
                            ctx,
                            None,
                            option_pane,
                        );
                    }
                    if let Some(pane) = option_pane {
                        return resolve_drop(
                            origin,
                            DropRegion::PaneBody { pane },
                            ctx,
                            None,
                            Some(pane),
                        );
                    }
                }
            }
            _ => {}
        }

        // 2. 终端面板。
        if self.terminal_takes_drop(x, y) {
            return resolve_drop(origin, DropRegion::Terminal, ctx, None, None);
        }

        // 3. 侧栏文件树。
        let in_sidebar = self.layout.sidebar.right() > 0.0
            && (self.layout.sidebar.contains(x, y) || self.in_tree_overflow(x, y));
        let on_tree = self.panels.sidebar.view == SidebarView::Files
            && !self.sidebar_flat_list()
            && self.layout.sidebar.right() > 0.0;
        if on_tree && let Some(dir) = self.tree_dir_at(x, y) {
            let valid_dir = if origin == DropOrigin::InternalTree {
                self.drop_target(paths, x, y, ctx.copy_modifier)
            } else {
                Some(dir)
            };
            return match valid_dir {
                Some(dir) => resolve_drop(origin, DropRegion::SidebarTree(dir), ctx, None, None),
                None => resolve_drop(origin, DropRegion::Forbidden, ctx, None, None),
            };
        }
        if origin == DropOrigin::InternalTree && in_sidebar {
            return resolve_drop(origin, DropRegion::Forbidden, ctx, None, None);
        }

        // 4. 编辑区窗格（顶栏 / 窄边缘 / 正文）。
        if let Some((pane, raw_edge)) = hit {
            if y < pane.editor.y {
                let tab_slot = self.tab_strip_shown().then(|| self.tab_slot_at(pane, x));
                return resolve_drop(
                    origin,
                    DropRegion::PaneHeader {
                        pane: pane.id,
                        tab_slot,
                    },
                    ctx,
                    None,
                    Some(pane.id),
                );
            }
            if let Some((axis, before)) = raw_edge
                && !has_dir
                && ctx.has_splittable_tab
            {
                let preview = self.drop_area(pane.id, Some((axis, before)));
                return resolve_drop(
                    origin,
                    DropRegion::PaneEdge {
                        pane: pane.id,
                        axis,
                        before,
                    },
                    ctx,
                    preview,
                    Some(pane.id),
                );
            }
            return resolve_drop(
                origin,
                DropRegion::PaneBody { pane: pane.id },
                ctx,
                None,
                Some(pane.id),
            );
        }

        resolve_drop(origin, DropRegion::Outside, ctx, None, None)
    }

    /// 拖动中的落点（见 [`DropZone`]），绘制时据此标出目标；没有拖动时为 `None`。
    pub(crate) fn file_hover(&self) -> Option<&DropZone> {
        self.panels.file_hover.as_ref()
    }

    /// 同步当前 `DropPlan` 给 macOS / Windows 原生拖放目标以更新默认与修饰键光标掩码。
    fn sync_os_drag_effect(
        &self,
        origin: DropOrigin,
        (x, y): (f32, f32),
        current_effect: DragEffect,
        mods: winit::keyboard::ModifiersState,
    ) {
        #[cfg(any(target_os = "macos", windows))]
        if let Some(target) = &self.link.drag_target {
            let blocked = self.settings.open
                || self.overlays.alert.is_some()
                || self.overlays.form_dialog.is_some();
            target.set_blocked(blocked);
            let mut flipped = mods;
            flipped.set(winit::keyboard::ModifiersState::ALT, !mods.alt_key());
            let other_effect = self
                .current_hover_payload()
                .map(|payload| {
                    self.resolve_drop_plan_for_payload_with_mods(origin, &payload, x, y, flipped)
                        .os_effect
                })
                .unwrap_or(current_effect);
            let (default_effect, alt_effect) = if mods.alt_key() {
                (other_effect, current_effect)
            } else {
                (current_effect, other_effect)
            };
            target.set_effects(default_effect, alt_effect);
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = (origin, x, y, current_effect, mods);
    }

    fn current_hover_payload(&self) -> Option<DragPayload> {
        self.panels.file_hover_payload.clone().or_else(|| {
            (!self.panels.file_hover_paths.is_empty())
                .then(|| DragPayload::Files(self.panels.file_hover_paths.clone()))
        })
    }

    /// 处理平台拖放桥推送的统一事件（macOS `NSDraggingDestination` / Windows `IDropTarget`）。
    pub(in crate::app) fn handle_os_drag(&mut self, event: OsDragEvent) {
        let zoom = self.zoom().max(0.01);
        match event {
            OsDragEvent::Entered {
                pos,
                payload,
                from_own_window,
            } => {
                if !from_own_window {
                    self.begin_exclusive_drag(
                        crate::app::input::mouse::drag_session::ActiveDragKind::ExternalDrop,
                    );
                }
                self.panes.dropped_into = None;
                self.panels.file_hover_paths = payload.files().to_vec();
                self.panels.file_hover_payload = Some(payload);
                let logical = (pos.0 / zoom, pos.1 / zoom);
                self.panels.file_hover_pos = Some(logical);
                let origin = if from_own_window {
                    DropOrigin::InternalTree
                } else {
                    DropOrigin::External
                };
                self.panels.file_hover_origin = origin;
                self.update_file_hover_with(origin, logical);
            }
            OsDragEvent::Updated {
                pos,
                from_own_window,
            } => {
                let logical = (pos.0 / zoom, pos.1 / zoom);
                let origin = if from_own_window {
                    DropOrigin::InternalTree
                } else {
                    DropOrigin::External
                };
                self.panels.file_hover_origin = origin;
                self.update_file_hover_with(origin, logical);
            }
            OsDragEvent::Exited => {
                self.end_file_hover();
            }
            OsDragEvent::Dropped {
                pos,
                payload,
                from_own_window,
            } => {
                let logical = (pos.0 / zoom, pos.1 / zoom);
                let origin = if from_own_window {
                    DropOrigin::InternalTree
                } else {
                    DropOrigin::External
                };
                self.drop_payload_at_with_origin(origin, &payload, logical.0, logical.1);
            }
        }
    }

    /// 文件或目录拖入了窗口（`HoveredFile`；同时拖动多项时每项触发一次）：开始跟踪落点。
    pub(in crate::app) fn hover_file(&mut self, path: &Path) {
        self.panes.dropped_into = None;
        if self.has_native_drag_target() {
            return;
        }
        self.panels.file_hover_origin = DropOrigin::External;
        let owned = path.to_path_buf();
        if !self.panels.file_hover_paths.contains(&owned) {
            self.panels.file_hover_paths.push(owned);
        }
        self.panels.file_hover_payload =
            Some(DragPayload::Files(self.panels.file_hover_paths.clone()));
        self.update_file_hover();
    }

    /// 拖出了窗口或松了手：不再标出落点。
    pub(in crate::app) fn end_file_hover(&mut self) {
        self.panels.file_hover_paths.clear();
        self.panels.file_hover_payload = None;
        self.panels.file_hover_pos = None;
        self.panels.file_hover_origin = DropOrigin::External;
        self.panels.drop_dock_since = None;
        self.panels.drop_dock_settled = false;
        let had_plan = self.panels.drop_plan.take().is_some();
        let had_hover = self.panels.file_hover.take().is_some();
        if had_plan || had_hover {
            self.request_redraw();
        }
    }

    /// 同步悬浮动作选择条的悬停计时器：进入带候选动作的主区域时启动，离开时立即清零。
    pub(in crate::app) fn sync_drop_dock_timer(&mut self) {
        let has_choices = self
            .panels
            .drop_plan
            .as_ref()
            .is_some_and(|p| !p.choices.is_empty());
        if has_choices {
            if self.panels.drop_dock_since.is_none() {
                self.panels.drop_dock_since = Some(Instant::now());
                self.panels.drop_dock_settled = false;
            }
        } else {
            self.panels.drop_dock_since = None;
            self.panels.drop_dock_settled = false;
        }
    }

    /// 返回悬浮动作选择条当前的渐显进度（`0.0` = 未到阈值完全隐藏，`1.0` = 完全显示）。
    pub(crate) fn drop_dock_progress(&self) -> f32 {
        if self
            .panels
            .drop_plan
            .as_ref()
            .is_none_or(|p| p.choices.is_empty())
        {
            return 0.0;
        }
        let Some(since) = self.panels.drop_dock_since else {
            return 0.0;
        };
        let elapsed = since.elapsed();
        if elapsed < DROP_DOCK_DELAY {
            return 0.0;
        }
        if !self.animations_on() {
            return 1.0;
        }
        let t = ((elapsed - DROP_DOCK_DELAY).as_secs_f32() / DROP_DOCK_FADE.as_secs_f32())
            .clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    /// 推进悬浮动作选择条的悬停等待与淡入重绘，返回下一次唤醒时刻。
    pub(in crate::app) fn drop_dock_tick(&mut self, now: Instant) -> Option<Instant> {
        if self
            .panels
            .drop_plan
            .as_ref()
            .is_none_or(|p| p.choices.is_empty())
        {
            self.panels.drop_dock_since = None;
            self.panels.drop_dock_settled = false;
            return None;
        }
        let since = self.panels.drop_dock_since?;
        let reveal_at = since + DROP_DOCK_DELAY;
        if now < reveal_at {
            return Some(reveal_at);
        }
        let done_at = reveal_at + DROP_DOCK_FADE;
        if now < done_at && self.animations_on() {
            self.request_redraw();
            return Some(now + self.frame.frame_interval);
        }
        if !self.panels.drop_dock_settled {
            self.panels.drop_dock_settled = true;
            self.request_redraw();
        }
        None
    }

    /// 拖动文件经过窗口时，在无原生拖放桥的回退后端上按 [`POLL`] 间隔查询鼠标位置。
    pub(in crate::app) fn file_hover_tick(&mut self, now: Instant) -> Option<Instant> {
        if self.has_native_drag_target() {
            return None;
        }
        if self.panels.file_hover_payload.is_none() && self.panels.file_hover_paths.is_empty() {
            return None;
        }
        self.update_file_hover();
        Some(now + POLL)
    }

    /// 按鼠标当前位置重新计算落点与 [`DropPlan`]，变化时请求重绘。
    pub(in crate::app) fn update_file_hover(&mut self) {
        let (x, y) = self.drop_point();
        let origin = self.panels.file_hover_origin;
        self.update_file_hover_with(origin, (x, y));
    }

    fn update_file_hover_with(&mut self, origin: DropOrigin, (x, y): (f32, f32)) {
        let pos_changed = self.panels.file_hover_pos != Some((x, y));
        self.panels.file_hover_pos = Some((x, y));
        let mods = self.live_modifiers();
        let Some(payload) = self.current_hover_payload() else {
            return;
        };
        let plan = self.resolve_drop_plan_for_payload_with_mods(origin, &payload, x, y, mods);
        let zone =
            (plan.primary != DropAction::Forbidden).then(|| Self::drop_zone_from_plan(&plan));
        self.sync_os_drag_effect(origin, (x, y), plan.os_effect, mods);
        let plan_changed = self.panels.drop_plan.as_ref() != Some(&plan);
        let zone_changed = self.panels.file_hover != zone;
        if plan_changed || zone_changed || pos_changed {
            self.panels.drop_plan = Some(plan);
            self.panels.file_hover = zone;
            self.sync_drop_dock_timer();
            self.request_redraw();
        }
    }

    /// 返回拖入中的文件此刻的位置（逻辑像素）。
    ///
    /// 系统在拖动期间不发送鼠标移动事件，需要向系统查询；查不到时（测试中没有窗口）使用最后一次
    /// 鼠标移动的位置。Wayland 上 winit 不传递拖入的文件，不会走到这里。
    fn drop_point(&self) -> (f32, f32) {
        #[cfg(target_os = "macos")]
        let query = crate::macos::mouse_location;
        #[cfg(windows)]
        let query = crate::windows::mouse_location;
        #[cfg(all(unix, not(target_os = "macos")))]
        let query = crate::x11::mouse_location;
        #[cfg(any(unix, windows))]
        if let Some((x, y)) = self.window.handle.as_ref().and_then(|w| query(w)) {
            return (x / self.zoom(), y / self.zoom());
        }
        self.pointer.mouse
    }

    /// 处理拖进窗口松手的文件或目录 `path`（回退路径：同帧合并为整批再执行）。
    pub(in crate::app) fn drop_file(&mut self, path: &Path) {
        if self.has_native_drag_target() {
            return;
        }
        if let Some(proxy) = self.link.proxy.clone() {
            if self.panels.pending_drop_point.is_none() {
                self.panels.pending_drop_point = Some(self.drop_point());
            }
            self.panels.pending_drops.push(path.to_path_buf());
            if self.panels.pending_drops.len() == 1 {
                let _ =
                    proxy.send_event(crate::app::WorkspaceTransferEvent::FlushPendingDrops.into());
            }
            return;
        }
        let (x, y) = self.drop_point();
        self.drop_file_at(path, x, y);
    }

    /// 合并执行同一帧收集到的全部 `DroppedFile` 路径（解决回退后端多文件拆散并发问题）。
    pub(in crate::app) fn flush_pending_drops(&mut self) {
        let paths = std::mem::take(&mut self.panels.pending_drops);
        let point = self
            .panels
            .pending_drop_point
            .take()
            .unwrap_or_else(|| self.drop_point());
        if !paths.is_empty() {
            self.drop_paths_at(&paths, point.0, point.1);
        }
    }

    /// 将拖入的图片或文件批次以相对链接形式插入当前编辑中的 Markdown 笔记。
    pub(in crate::app) fn insert_dropped_file_links(&mut self, paths: &[PathBuf]) {
        self.focus = Focus::Editor;
        self.paste_files(paths);
        if self.markdown_live() {
            self.finish_live_edit();
        }
        self.relayout();
        self.request_redraw();
    }

    /// 将单个拖入的图片或文件以相对链接形式插入当前编辑中的 Markdown 笔记。
    #[cfg(test)]
    pub(in crate::app) fn insert_dropped_file_link(&mut self, path: &Path) {
        self.insert_dropped_file_links(&[path.to_path_buf()]);
    }

    /// 处理在 (`x`, `y`) 处放下的外部文件或目录 `path`，经由统一 [`DropPlan`] 执行。
    pub(in crate::app) fn drop_file_at(&mut self, path: &Path, x: f32, y: f32) {
        self.drop_paths_at(&[path.to_path_buf()], x, y);
    }

    /// 处理在 (`x`, `y`) 处放下的一批外部路径。
    pub(in crate::app) fn drop_paths_at(&mut self, paths: &[PathBuf], x: f32, y: f32) {
        self.drop_paths_at_with_origin(DropOrigin::External, paths, x, y);
    }

    fn drop_payload_at_with_origin(
        &mut self,
        origin: DropOrigin,
        payload: &DragPayload,
        x: f32,
        y: f32,
    ) {
        if payload.is_empty() {
            self.end_file_hover();
            return;
        }
        if let DragPayload::Files(paths) = payload {
            self.drop_paths_at_with_origin(origin, paths, x, y);
            return;
        }
        self.clear_markdown_trigger();
        let mods = self.live_modifiers();
        let plan = self.resolve_drop_plan_for_payload_with_mods(origin, payload, x, y, mods);
        self.end_file_hover();
        if plan.primary == DropAction::TerminalPath {
            self.focus_terminal_pane_at(x, y);
        }
        self.execute_drop_payload(payload, plan);
    }

    fn execute_drop_payload(&mut self, payload: &DragPayload, plan: DropPlan) {
        let text = match (payload, plan.primary) {
            (DragPayload::Files(paths), _) => return self.execute_drop_plan(paths, plan),
            (DragPayload::ImagePng { bytes, .. }, DropAction::EmbedImage) if !bytes.is_empty() => {
                if let Some(pane) = plan.pane {
                    self.focus_pane(pane);
                }
                self.focus = Focus::Editor;
                self.paste_image(bytes);
                return;
            }
            (
                DragPayload::Url { url: text, .. } | DragPayload::Text(text),
                DropAction::TerminalPath,
            ) => {
                if self.terminal.tab().is_some() {
                    self.focus = Focus::Terminal;
                    self.request_terminal_paste(text.clone());
                    self.request_redraw();
                }
                return;
            }
            (DragPayload::Url { url, title }, DropAction::InsertLink) => {
                if self
                    .drop_document(plan.pane)
                    .is_some_and(Self::markdown_drop_document)
                {
                    DragPayload::format_markdown_url(url, title.as_deref())
                } else {
                    url.clone()
                }
            }
            (DragPayload::Text(text), DropAction::InsertText) => text.clone(),
            _ => return,
        };
        if let Some(pane) = plan.pane {
            self.focus_pane(pane);
        }
        self.focus = Focus::Editor;
        self.run(plinth_editor::Command::Paste(text));
        if self.markdown_live() {
            self.finish_live_edit();
        }
        self.relayout();
        self.request_redraw();
    }

    fn drop_paths_at_with_origin(&mut self, origin: DropOrigin, paths: &[PathBuf], x: f32, y: f32) {
        if paths.is_empty() {
            self.end_file_hover();
            return;
        }
        self.clear_markdown_trigger();
        let plan = self.resolve_drop_plan_at(origin, paths, x, y);
        self.end_file_hover();
        // 连续调用单文件 `drop_file_at` 落到分屏边缘时，后续文件归入首个拆分窗格。
        if paths.len() == 1
            && !plinth_backend::fs::is_dir(&paths[0])
            && plinth_backend::fs::is_file(&paths[0])
            && matches!(plan.primary, DropAction::Split { .. })
            && let Some(into) = self.panes.dropped_into.filter(|&p| self.has_pane(p))
        {
            self.focus_pane(into);
            self.open_external_file(&paths[0], true);
            self.note_opened_file(&paths[0]);
            return;
        }
        if plan.primary == DropAction::TerminalPath {
            self.focus_terminal_pane_at(x, y);
        }
        self.execute_drop_plan(paths, plan);
    }

    fn file_drop_target(&mut self, plan: &DropPlan) -> Option<FileDropTarget> {
        let pane = plan.pane?;
        // A document shown in two panes can have two independent cursor positions.
        self.with_pane(pane, |app| {
            if app.editor.panes.focused != pane {
                return None;
            }
            let doc = app
                .drop_document(Some(pane))
                .filter(|doc| Self::markdown_drop_document(doc))?;
            Some(FileDropTarget {
                document: doc.id,
                revision: doc.revision,
                selections: doc.selections(),
            })
        })
    }

    fn ask_file_drop(&mut self, paths: &[PathBuf], plan: DropPlan) {
        use super::folders::WorkspaceTransferEvent;
        use crate::app::lifecycle::alert::AlertButton;
        let Some(target) = self.file_drop_target(&plan) else {
            return;
        };
        let paths = paths.to_vec();
        let open = if plan.choices.contains(&DropAction::Open) {
            DropAction::Open
        } else {
            DropAction::OpenNewTab
        };
        self.show_alert(
            t!("workspace-drop-file-ask"),
            "",
            vec![
                AlertButton::new(t!("workspace-drop-file-open")),
                AlertButton::new(t!("workspace-drop-file-insert-link")),
                AlertButton::cancel(t!("common-cancel")),
            ],
            None,
            move |index, _| {
                let action = match index {
                    0 => open,
                    1 => DropAction::InsertLink,
                    _ => return None,
                };
                Some(
                    WorkspaceTransferEvent::FileDropChosen(Box::new(FileDropChoice {
                        target: target.clone(),
                        paths: paths.clone(),
                        plan: DropPlan {
                            primary: action,
                            ..plan.clone()
                        },
                    }))
                    .into(),
                )
            },
        );
    }

    pub(super) fn finish_file_drop(&mut self, choice: FileDropChoice) {
        let FileDropChoice {
            target,
            paths,
            plan,
        } = choice;
        if self.file_drop_target(&plan).as_ref() != Some(&target)
            || !paths.iter().all(plinth_backend::fs::is_file)
        {
            return;
        }
        self.execute_drop_plan(&paths, plan);
    }

    /// 执行已解析的 [`DropPlan`]（外部拖入与侧栏拖入共用）。
    pub(in crate::app) fn execute_drop_plan(&mut self, paths: &[PathBuf], plan: DropPlan) {
        if paths.is_empty() {
            return;
        }
        match plan.primary {
            DropAction::Ask => self.ask_file_drop(paths, plan),
            DropAction::TerminalPath => {
                for path in paths {
                    self.drop_path_on_terminal(path);
                }
            }
            DropAction::EmbedImage | DropAction::InsertLink => {
                if let Some(pane) = plan.pane {
                    self.focus_pane(pane);
                }
                self.insert_dropped_file_links(paths);
            }
            DropAction::OpenNewTab => {
                if let Some(pane) = plan.pane {
                    self.focus_pane(pane);
                }
                let slot = match plan.region {
                    DropRegion::PaneHeader {
                        tab_slot: Some((at, _)),
                        ..
                    } => Some(at),
                    _ => None,
                };
                for (k, path) in paths.iter().enumerate() {
                    if plinth_backend::fs::is_dir(path) {
                        self.drop_folder(path, None);
                        continue;
                    }
                    self.open_external_file(path, true);
                    self.note_opened_file(path);
                    if let Some(at) = slot
                        && let Some(index) = self.editor.active
                    {
                        let before = at + k;
                        let to = if index < before { before - 1 } else { before };
                        self.editor
                            .move_document(index, to.min(self.editor.tab_count() - 1));
                    }
                }
                self.panes.dropped_into = Some(self.editor.panes.focused);
            }
            DropAction::Open => {
                if let Some(pane) = plan.pane {
                    self.focus_pane(pane);
                }
                for (k, path) in paths.iter().enumerate() {
                    if plinth_backend::fs::is_dir(path) {
                        self.drop_folder(path, None);
                    } else if k == 0 {
                        self.drop_plain(path, None);
                    } else {
                        self.open_external_file(path, true);
                        self.note_opened_file(path);
                    }
                }
            }
            DropAction::Split { pane, axis, before } => {
                self.panes.dropped_into = None;
                for path in paths {
                    if plinth_backend::fs::is_file(path) {
                        self.open_dropped_in_split(path, pane, (axis, before));
                        self.note_opened_file(path);
                    } else if plinth_backend::fs::is_dir(path) {
                        self.drop_folder(path, None);
                    }
                }
            }
            DropAction::CopyToDir => {
                let Some(dir) = plan.tree_dir else {
                    return;
                };
                let canon_dir =
                    plinth_config::files::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
                let mut to_copy = Vec::new();
                let mut reveal_only = Vec::new();
                for path in paths {
                    let canon =
                        plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.clone());
                    if self.is_folder(&canon) && canon_dir.starts_with(&canon) && canon_dir != canon
                    {
                        self.notify(
                            NoticeKind::Error,
                            t!(
                                "workspace-tree-move-failed",
                                name = plinth_editor::display_name(&canon),
                                error = t!("workspace-tree-move-into-itself")
                            ),
                        );
                        continue;
                    }
                    if canon.parent() == Some(canon_dir.as_path()) || canon == canon_dir {
                        reveal_only.push(canon);
                    } else {
                        to_copy.push(canon);
                    }
                }
                if !to_copy.is_empty() {
                    self.copy_entries_into(to_copy, dir);
                } else if let Some(first) = reveal_only.first()
                    && let Some(ws) = self.editor.workspace.as_mut()
                {
                    ws.reveal(first);
                    self.panels.tree.motion = None;
                    self.focus = Focus::Tree;
                    if let Some(index) = ws.selected {
                        self.scroll_tree_to(index, false);
                    }
                    self.relayout();
                    self.request_redraw();
                }
            }
            DropAction::MoveToDir => {
                if let Some(dir) = plan.tree_dir {
                    self.ask_move(paths.to_vec(), dir);
                }
            }
            DropAction::HandleFolder => {
                let into = plan.tree_dir;
                for path in paths {
                    self.drop_folder(path, into.clone());
                }
            }
            DropAction::InsertText | DropAction::Forbidden => {}
        }
    }

    /// 按落点处理放下的 `path`：`into` 是文件树上的目标目录，为 `None` 时落在编辑区。
    ///
    /// 落在编辑区时打开它。落在文件树上时复制进目标目录；已在目标目录中时不复制，只在树中
    /// 选中它。
    pub(in crate::app) fn drop_plain(&mut self, path: &Path, into: Option<PathBuf>) {
        let Some(dir) = into else {
            if self.is_folder(path) {
                self.open_folder(path);
                return;
            }
            if !self.window.standalone_doc {
                let canon =
                    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if self
                    .editor
                    .workspace
                    .as_ref()
                    .is_none_or(|ws| ws.folder_of(&canon).is_none())
                    && let Some(ws_root) = self.state.recorded_workspace_for(path)
                {
                    if let Some(key) = self.link.shared.window_with(&ws_root, self.link.key) {
                        self.link
                            .shared
                            .request(crate::plinth::Request::OpenFileIn(key, path.to_path_buf()));
                        return;
                    }
                    if self.writing_workspace() {
                        let target = crate::cli::Target {
                            path: path.to_path_buf(),
                            line: None,
                            col: None,
                        };
                        if self.switch_folder_for(&ws_root, &[target]) {
                            return;
                        }
                    }
                }
            }
            self.open_external_file(path, false);
            self.note_opened_file(path);
            self.panes.dropped_into = Some(self.editor.panes.focused);
            if self.editor.workspace.is_none()
                && !self.window.standalone_doc
                && self.panels.sidebar.visible
            {
                self.set_sidebar(false);
            }
            return;
        };
        // 文件树里的路径是规范化的（例如 `/private/var` 而不是 `/var`），比较之前先规范化。
        let canon = plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let canon_dir = plinth_config::files::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if self.is_folder(&canon) && canon_dir.starts_with(&canon) && canon_dir != canon {
            self.notify(
                NoticeKind::Error,
                t!(
                    "workspace-tree-move-failed",
                    name = plinth_editor::display_name(&canon),
                    error = t!("workspace-tree-move-into-itself")
                ),
            );
            return;
        }
        let Some(ws) = self.editor.workspace.as_mut() else {
            return;
        };
        if canon.parent() != Some(canon_dir.as_path()) && canon != canon_dir {
            self.copy_entries_into(vec![canon], dir);
            return;
        }
        ws.reveal(&canon);
        self.panels.tree.motion = None;
        self.focus = Focus::Tree;
        if let Some(index) = ws.selected {
            self.scroll_tree_to(index, false);
        }
        self.relayout();
        self.request_redraw();
    }
}
