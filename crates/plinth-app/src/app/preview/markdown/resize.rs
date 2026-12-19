//! 可编辑与只读预览中的图片交互：悬停操作浮条（编辑源码 / 替换 / 大图预览 / 删除）、
//! 右侧拖拽调整宽度与右键菜单「图片大小」。改写原文占一步撤销，光标状态按原逻辑保持。

use std::path::Path;

use plinth_editor::paste::CopyError;
use plinth_editor::{DocumentId, display_name};
use plinth_i18n::t;
use plinth_preview::markdown::resize::{self, Width};
use plinth_render::Rect;

use crate::app::{App, Focus, NoticeKind, Pick};

/// 把手的宽度（逻辑像素）。
const HANDLE: f32 = 4.0;
/// 把手高度的下限和上限（逻辑像素），其间取图片高度的 30%。
const GRIP: (f32, f32) = (20.0, 32.0);
/// 把手与图片右边缘的距离（逻辑像素）。
const HANDLE_GAP: f32 = 4.0;
/// 拖动时外框与图片边缘的距离（逻辑像素）。
pub(crate) const OUTLINE_GAP: f32 = 2.0;
/// 鼠标距图片多远之内仍算停在图片上（逻辑像素），须覆盖图片外侧的把手。
const REACH: f32 = 12.0;
/// 显示把手的最小图片宽高（逻辑像素）。
const HANDLE_ROOM: f32 = 32.0;
/// 拖动时图片的最小宽度（逻辑像素）。
const MIN_WIDTH: f32 = 24.0;
/// 显示悬停操作浮条的最小图片尺寸（逻辑像素）：跳过行内极小图标。
const OVERLAY_MIN_W: f32 = 32.0;
const OVERLAY_MIN_H: f32 = 28.0;
/// 底部居中的浮条按钮大小与边距。
const ACTION_BTN_W: f32 = 28.0;
const ACTION_BTN_H: f32 = 24.0;
const ACTION_GAP: f32 = 2.0;
const PILL_PAD: f32 = 4.0;
const PILL_INSET_Y: f32 = 8.0;
/// 右上角删除按钮尺寸与边距。
const DELETE_BTN: f32 = 26.0;
const DELETE_INSET: f32 = 8.0;
/// 图片内部容纳整条浮条所需最小尺寸。
const INSIDE_PILL_H: f32 = 72.0;

/// 右键菜单「图片大小」中的比例（百分数），0 表示去掉写明的大小。
pub(crate) const PRESETS: [u32; 5] = [25, 50, 75, 100, 0];

/// 悬停图片时提供的快捷操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageAction {
    /// 展开/定位该图片源码进行编辑。
    Edit,
    /// 打开文件选择器替换图片来源。
    Replace,
    /// 打开全屏图片灯箱预览。
    Preview,
    /// 从文档删除该图片。
    Delete,
}

impl ImageAction {
    pub(crate) fn label(self) -> &'static str {
        match self {
            ImageAction::Edit => t!("preview-image-edit"),
            ImageAction::Replace => t!("preview-image-replace"),
            ImageAction::Preview => t!("preview-image-preview"),
            ImageAction::Delete => t!("preview-image-delete"),
        }
    }
}

/// 悬停在图片上时浮动工具栏与右上角删除按钮的几何布局（窗口坐标，逻辑像素）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ImageOverlay {
    pub(crate) pill: Rect,
    pub(crate) pill_buttons: Vec<(Rect, ImageAction)>,
    pub(crate) delete: Option<Rect>,
}

/// 上一帧绘制的图片及其原文索引。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ImageAt {
    /// 在窗口中的范围。
    pub(crate) rect: Rect,
    /// 所在的顶层块。
    pub(crate) block: usize,
    /// 在块的各项中的序号。
    pub(crate) item: usize,
    /// 原文是否可改写（实时可编辑预览且非只读图片块）。
    pub(crate) editable: bool,
}

impl ImageAt {
    /// 返回调整宽度把手的范围（窗口坐标）；只读或图片太小时为 `None`。
    pub(crate) fn handle(&self) -> Option<Rect> {
        let r = self.rect;
        if !self.editable || r.w < HANDLE_ROOM || r.h < HANDLE_ROOM {
            return None;
        }
        let h = (r.h * 0.3).clamp(GRIP.0, GRIP.1).round();
        let y = (r.y + (r.h - h) / 2.0).round();
        Some(Rect::new((r.right() + HANDLE_GAP).round(), y, HANDLE, h))
    }

    /// 计算底部操作胶囊（编辑 / 替换 / 预览，只读模式下仅预览）和右上角删除按钮的布局。
    pub(crate) fn overlay_layout(&self, area: Rect) -> Option<ImageOverlay> {
        let r = self.rect;
        if r.w < OVERLAY_MIN_W || r.h < OVERLAY_MIN_H || area.w <= 0.0 || area.h <= 0.0 {
            return None;
        }
        let actions: &[ImageAction] = if self.editable {
            &[
                ImageAction::Edit,
                ImageAction::Replace,
                ImageAction::Preview,
            ]
        } else {
            &[ImageAction::Preview]
        };
        let n = actions.len() as f32;
        let pill_w = PILL_PAD * 2.0 + n * ACTION_BTN_W + (n - 1.0) * ACTION_GAP;
        let pill_h = PILL_PAD * 2.0 + ACTION_BTN_H;
        let raw_x = (r.x + (r.w - pill_w) / 2.0).round();
        let pill_x = raw_x.clamp(
            area.x + 4.0,
            (area.right() - pill_w - 4.0).max(area.x + 4.0),
        );
        let fits_inside = r.w >= pill_w + 16.0 && r.h >= INSIDE_PILL_H;
        let raw_y = if fits_inside {
            (r.bottom() - pill_h - PILL_INSET_Y).round()
        } else {
            (r.bottom() + 4.0).round()
        };
        let pill_y = raw_y.clamp(
            area.y + 4.0,
            (area.bottom() - pill_h - 4.0).max(area.y + 4.0),
        );
        let pill = Rect::new(pill_x, pill_y, pill_w, pill_h);

        let mut pill_buttons = Vec::with_capacity(actions.len());
        let mut bx = pill.x + PILL_PAD;
        let by = pill.y + PILL_PAD;
        for &action in actions {
            pill_buttons.push((Rect::new(bx, by, ACTION_BTN_W, ACTION_BTN_H), action));
            bx += ACTION_BTN_W + ACTION_GAP;
        }

        let delete = self.editable.then(|| {
            let dx = if r.w >= 56.0 {
                (r.right() - DELETE_BTN - DELETE_INSET).round()
            } else {
                (r.right() - DELETE_BTN + 2.0).round()
            };
            let dy = (r.y + DELETE_INSET).round();
            Rect::new(
                dx.clamp(
                    area.x + 4.0,
                    (area.right() - DELETE_BTN - 4.0).max(area.x + 4.0),
                ),
                dy.clamp(
                    area.y + 4.0,
                    (area.bottom() - DELETE_BTN - 4.0).max(area.y + 4.0),
                ),
                DELETE_BTN,
                DELETE_BTN,
            )
        });

        Some(ImageOverlay {
            pill,
            pill_buttons,
            delete,
        })
    }

    /// 返回 `(x, y)` 处命中的操作按钮。
    pub(crate) fn action_at(&self, x: f32, y: f32, area: Rect) -> Option<ImageAction> {
        let overlay = self.overlay_layout(area)?;
        if let Some(del) = overlay.delete
            && del.contains(x, y)
        {
            return Some(ImageAction::Delete);
        }
        overlay
            .pill_buttons
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|&(_, action)| action)
    }

    /// `(x, y)` 是否停留在图片、其外扩边缘或操作浮条上（含短图与下置浮条之间的竖向衔接区）。
    pub(crate) fn hover_contains(&self, x: f32, y: f32, area: Rect) -> bool {
        if self.rect.inset(-REACH, -REACH).contains(x, y) {
            return true;
        }
        let Some(overlay) = self.overlay_layout(area) else {
            return false;
        };
        if overlay.delete.is_some_and(|del| del.contains(x, y)) {
            return true;
        }
        let bridge = Rect::new(
            overlay.pill.x.min(self.rect.x),
            self.rect.bottom().min(overlay.pill.y),
            overlay.pill.right().max(self.rect.right()) - overlay.pill.x.min(self.rect.x),
            (overlay.pill.bottom() - self.rect.bottom().min(overlay.pill.y)).max(0.0),
        );
        overlay.pill.contains(x, y) || bridge.contains(x, y)
    }
}

/// 正在拖动把手的图片。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Resizing {
    /// 图片。
    pub(crate) image: ImageAt,
    /// 按下时鼠标的横坐标。
    from: f32,
    /// 图片是否在正文一栏中居中：居中时两侧同时改变宽度。
    pub(crate) centered: bool,
    /// 当前宽度（逻辑像素）。
    pub(crate) width: f32,
}

impl App {
    /// 返回 Markdown 预览中 `(x, y)` 处的图片。
    pub(crate) fn image_at(&self, x: f32, y: f32) -> Option<ImageAt> {
        let area = self.preview.markdown.area;
        area.contains(x, y)
            .then(|| {
                self.hits
                    .markdown_images
                    .iter()
                    .rev()
                    .find(|i| i.rect.contains(x, y))
            })
            .flatten()
            .copied()
    }

    /// 返回 `(x, y)` 所在或靠近的图片（覆盖右侧把手与悬停浮条）。
    pub(crate) fn image_hovered(&self, x: f32, y: f32) -> Option<ImageAt> {
        let area = self.preview.markdown.area;
        let images = &self.hits.markdown_images;
        area.contains(x, y)
            .then(|| images.iter().rev().find(|i| i.hover_contains(x, y, area)))
            .flatten()
            .copied()
    }

    /// 返回 `(x, y)` 命中的悬停图片及其操作按钮（拖动调宽期间不拦截）。
    pub(crate) fn image_action_at(&self, x: f32, y: f32) -> Option<(ImageAt, ImageAction)> {
        if self.preview.markdown.resizing.is_some() {
            return None;
        }
        let area = self.preview.markdown.area;
        let image = self.image_hovered(x, y)?;
        if self.preview.markdown.image_hover != Some(image.rect) {
            return None;
        }
        let action = image.action_at(x, y, area)?;
        Some((image, action))
    }

    /// 返回把手位于 `(x, y)` 处的图片；把手的点击范围向外扩展 5 逻辑像素。
    pub(crate) fn image_handle_at(&self, x: f32, y: f32) -> Option<ImageAt> {
        let image = self.image_hovered(x, y)?;
        let handle = image.handle()?.inset(-5.0, -4.0);
        handle.contains(x, y).then_some(image)
    }

    /// 执行图片悬停工具栏/删除按钮的操作。
    pub(crate) fn run_image_action(&mut self, image: ImageAt, action: ImageAction) {
        match action {
            ImageAction::Edit => self.edit_image_source(image),
            ImageAction::Replace => self.replace_image_pick(image),
            ImageAction::Preview => self.open_image_view(image),
            ImageAction::Delete => self.delete_image(image),
        }
    }

    /// 展开图片所在源码块并定位到图片源码进行编辑。
    fn edit_image_source(&mut self, image: ImageAt) {
        if !image.editable {
            return;
        }
        let Some((start, end, _)) = self.image_source(image) else {
            return;
        };
        let (doc_id, doc_rev, byte_pos, char_pos) = {
            let Some(doc) = self.editor.active() else {
                return;
            };
            let Some(rope) = doc.text().rope() else {
                return;
            };
            let end = end.min(rope.len_bytes());
            let tail = rope.byte_slice(start.min(end)..end).to_string();
            let offset = if tail.starts_with("![") { 2 } else { 0 };
            let byte_pos = (start + offset).min(end);
            (doc.id, doc.revision, byte_pos, rope.byte_to_char(byte_pos))
        };
        self.focus = Focus::Editor;
        self.preview.markdown.image_hover = None;
        self.preview.markdown.selection = None;
        self.preview.markdown.blocks.clear_selection();
        self.preview.markdown.session.live.clear_navigation();
        if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.record_cursors();
            doc.collapse_selections();
            doc.selection = plinth_core::Selection::point(char_pos);
        }
        self.preview
            .markdown
            .session
            .live
            .record_click(doc_id, byte_pos, false, char_pos, doc_rev);
        self.start_live_editing();
        self.reset_blink();
        self.request_redraw();
    }

    /// 打开系统文件面板以替换该图片。
    fn replace_image_pick(&mut self, image: ImageAt) {
        if !image.editable {
            return;
        }
        let Some((start, end, _)) = self.image_source(image) else {
            return;
        };
        let Some(doc) = self.editor.active() else {
            return;
        };
        if let Some(reason) = doc.edit_blocked(&plinth_editor::Command::Insert(String::new())) {
            self.flash(reason);
            return;
        }
        self.pick(Pick::ReplaceImage(doc.id, doc.revision, start, end));
    }

    /// 处理换图面板选中的文件 `picked`：必要时复制进图片目录，并原子替换原文中的 `src`。
    pub(in crate::app) fn replace_picked_image(
        &mut self,
        id: DocumentId,
        expected_rev: u64,
        start: usize,
        end: usize,
        picked: &Path,
    ) {
        if self.editor.active().is_none_or(|d| d.id != id) {
            let Some(index) = self.editor.documents.iter().position(|d| d.id == id) else {
                return;
            };
            self.activate_tab(index);
        }
        let (doc_dir, root, text, rope_len) = {
            let Some(doc) = self.editor.active() else {
                return;
            };
            if doc.revision != expected_rev || !doc.edits_text() {
                return;
            }
            if let Some(reason) = doc.edit_blocked(&plinth_editor::Command::Insert(String::new())) {
                self.flash(reason);
                return;
            }
            let Some(rope) = doc.text().rope() else {
                return;
            };
            let end = end.min(rope.len_bytes());
            if start >= end {
                return;
            }
            let doc_dir = doc
                .path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            let root = self.editor.root().map(Path::to_path_buf);
            let text = rope.byte_slice(start..end).to_string();
            (doc_dir, root, text, rope.len_bytes())
        };
        let _ = rope_len;
        let folder = self.markdown_image_folder();
        let insert_action = self.image_insert_action();
        let path_style = self.image_path_style();
        let files = [picked.to_path_buf()];
        let (target, copied) = match (&doc_dir, &folder) {
            (Some(dir), Some(folder)) => {
                match plinth_editor::paste::bring_images_with_policy(
                    dir,
                    folder,
                    root.as_deref(),
                    &files,
                    insert_action,
                ) {
                    Ok(mut targets) => {
                        let target = targets.pop().unwrap_or_else(|| picked.to_path_buf());
                        let mut copied = if target != picked {
                            vec![target.clone()]
                        } else {
                            Vec::new()
                        };
                        if !copied.is_empty() && doc_dir.as_ref() != Some(folder) {
                            copied.push(folder.to_path_buf());
                        }
                        (target, copied)
                    }
                    Err(CopyError { path, error, done }) => {
                        self.notify(
                            NoticeKind::Error,
                            t!(
                                "editor-paste-copy-failed",
                                name = display_name(&path),
                                error = error.to_string()
                            ),
                        );
                        self.files_created(done.into_iter().filter(|t| t != picked).collect());
                        return;
                    }
                }
            }
            _ => (picked.to_path_buf(), Vec::new()),
        };
        let rel_src = plinth_editor::paste::format_link_path(
            doc_dir.as_deref(),
            root.as_deref(),
            &target,
            path_style,
        );
        let Some((range, new)) = resize::replace_src(&text, &rel_src) else {
            self.files_created(copied);
            return;
        };
        let patch_range = (start + range.start)..(start + range.end);
        if self.apply_image_source_patch(patch_range, new) {
            self.preview.markdown.images.evict_paths(false, &[target]);
            self.preview.markdown.image_hover = None;
        }
        self.files_created(copied);
    }

    /// 从文档删除 `image`（独占一行或单图 `<p>` 时连带清理多余空行），支持一步撤销。
    fn delete_image(&mut self, image: ImageAt) {
        if !image.editable {
            return;
        }
        let Some((start, end, _)) = self.image_source(image) else {
            return;
        };
        let del_range = {
            let Some(doc) = self.editor.active() else {
                return;
            };
            if let Some(reason) = doc.edit_blocked(&plinth_editor::Command::Delete { word: false })
            {
                self.flash(reason);
                return;
            }
            let Some(rope) = doc.text().rope() else {
                return;
            };
            let end = end.min(rope.len_bytes());
            if start >= end {
                return;
            }
            let first_line = rope.byte_to_line(start).saturating_sub(8);
            let win_start = rope.line_to_byte(first_line);
            let last_line = (rope.byte_to_line(end) + 8).min(rope.len_lines());
            let win_end = rope.line_to_byte(last_line);
            let window = rope.byte_slice(win_start..win_end).to_string();
            let Some(rel) = resize::delete_range(&window, start - win_start, end - win_start)
            else {
                return;
            };
            (win_start + rel.start)..(win_start + rel.end)
        };
        if self.apply_image_source_patch(del_range, String::new()) {
            self.preview.markdown.image_hover = None;
            self.flash(t!("preview-image-deleted"));
        }
    }

    /// 开始拖动 `image` 的把手。
    pub(crate) fn start_image_resize(&mut self, image: ImageAt, x: f32) {
        let width = image.rect.w;
        let centered = (self.preview.markdown.session.layout.as_ref()).is_some_and(|l| {
            let (left, right) = l.column_bounds();
            let column = (left + right) / 2.0;
            (image.rect.x + image.rect.w / 2.0 - column).abs() < 1.0 && width < l.key.width
        });
        self.preview.markdown.resizing = Some(Resizing {
            image,
            from: x,
            centered,
            width,
        });
        self.pointer.drag = crate::app::Drag::ImageResize;
        self.request_redraw();
    }

    /// 按鼠标横坐标 `x` 更新拖动中的宽度，不超过正文一栏。
    pub(crate) fn drag_image_resize(&mut self, x: f32) {
        let column = self
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .map_or(f32::INFINITY, |l| l.key.width);
        if let Some(r) = self.preview.markdown.resizing.as_mut() {
            let pull = if r.centered { 2.0 } else { 1.0 };
            let width = r.image.rect.w + (x - r.from) * pull;
            r.width = width.clamp(MIN_WIDTH.min(column), column);
            self.request_redraw();
        }
    }

    /// 结束拖动；宽度改变时写回原文。
    pub(crate) fn finish_image_resize(&mut self) {
        if let Some(r) = self.preview.markdown.resizing.take() {
            if (r.width - r.image.rect.w).abs() >= 1.0 {
                self.resize_image(r.image, Some(Width::Px(r.width.round() as u32)));
            }
            self.request_redraw();
        }
    }

    /// 执行右键菜单「图片大小」中的一项；`percent` 为 0 时去掉写明的大小。
    pub(crate) fn resize_image_to(&mut self, percent: u32) {
        if let Some(image) = self.preview.markdown.menu_image.take() {
            let width = (percent > 0).then_some(Width::Percent(percent));
            self.resize_image(image, width);
        }
    }

    /// 把图片 `image` 的宽度改为 `width`（`None` 为去掉写明的大小），返回是否修改了原文。
    fn resize_image(&mut self, image: ImageAt, width: Option<Width>) -> bool {
        let Some((start, end, standalone)) = self.image_source(image) else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let end = end.min(rope.len_bytes());
        let text = rope.byte_slice(start.min(end)..end).to_string();
        let Some((range, new)) = resize::resize(&text, width, standalone) else {
            return false;
        };
        self.apply_image_source_patch((start + range.start)..(start + range.end), new)
    }

    /// 以单步撤销原子替换活动文档中指定字节区间 `range`，并保持光标与预览状态不被拉进源码。
    fn apply_image_source_patch(
        &mut self,
        range: std::ops::Range<usize>,
        replacement: String,
    ) -> bool {
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let (a, b) = (
            rope.byte_to_char(range.start.min(rope.len_bytes())),
            rope.byte_to_char(range.end.min(rope.len_bytes())),
        );
        let delta = replacement.chars().count() as isize - (b - a) as isize;
        let keep = |pos: usize| match pos {
            pos if pos <= a => pos,
            pos if pos >= b => pos.saturating_add_signed(delta),
            _ => a,
        };
        let old = doc.selection;
        let editing = self
            .preview
            .markdown
            .session
            .live
            .caret_shown_for(Some(doc.id));
        doc.collapse_selections();
        doc.selection = plinth_core::Selection::new(a, b);
        self.preview.markdown.slide = true;
        let cmd = if replacement.is_empty() {
            plinth_editor::Command::Delete { word: false }
        } else {
            plinth_editor::Command::Insert(replacement)
        };
        self.run_source_edit(cmd);
        if let Some(doc) = self.editor.active_mut() {
            doc.selection = plinth_core::Selection::new(keep(old.anchor), keep(old.head));
        }
        let current = self
            .live_caret_source()
            .zip(self.editor.active())
            .map(|(source, doc)| (doc.id, source, doc.revision));
        self.preview
            .markdown
            .session
            .live
            .sync_after_programmatic_edit(editing, false, current);
        true
    }

    /// 返回图片原文的开头（字节偏移）、所在顶层块的结尾，以及图片是否位于顶层块开头；排版
    /// 落后于文字时为 `None`。
    fn image_source(&self, image: ImageAt) -> Option<(usize, usize, bool)> {
        let md = &self.preview.markdown;
        let revision = self.editor.active()?.revision;
        let laid = md
            .session
            .layout
            .as_ref()
            .filter(|l| md.session.parsed.is_some() && l.source == md.parse_serial)?;
        if md.checked != Some(revision) {
            return None;
        }
        laid.image_source_at(image.block, image.item)
    }
}
