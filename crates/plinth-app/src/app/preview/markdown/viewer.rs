//! 全屏查看 Mermaid 图与图片灯箱的状态与交互。
//!
//! 覆盖整个编辑区（分栏时含右侧预览）：拖动或滚动平移；捏合，或按住 `⌘`（其他系统为 `Ctrl`）
//! 滚动，以鼠标处为中心缩放；`Esc` 或点击图片外遮罩关闭。绘制见
//! `view::preview::markdown::viewer`。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use plinth_editor::DocumentId;
use plinth_preview::image::{Picture, Pixels, Source};
use plinth_render::{Color, Rect};
use plinth_typeset::Item;
use winit::keyboard::{Key, NamedKey};

use crate::app::{App, BackgroundJob};
use crate::theme::VIEWER_GAP;

/// 缩放倍数的下限（相对预览正文中图的默认字号）。
///
/// 取自调参：倍数为 0.25 时图中的字号约 3.5 逻辑像素，文字已无法辨认，更小的倍数只能看到
/// 连线的走向。
pub(crate) const MIN_ZOOM: f32 = 0.25;
/// 缩放倍数的上限（相对预览正文中图的默认字号）。
///
/// 取自调参：倍数为 4 时图中的字号约 56 逻辑像素，单个节点已接近查看区域的宽度。
pub(crate) const MAX_ZOOM: f32 = 4.0;
/// 图片很长时允许缩到适应窗口的比例，其余图片可缩至 10%。
pub(crate) const IMAGE_MIN_ZOOM: f32 = 0.1;
pub(crate) const IMAGE_MAX_ZOOM: f32 = 8.0;
/// 放大、缩小按钮（以及 `+`、`-` 键）每次缩放的倍数：连按 3 次约为 2 倍。
const ZOOM_STEP: f32 = 1.25;
/// 滚动缩放时，每逻辑像素滚动量对应的缩放倍数的自然对数。
///
/// 取自调参：滚动 100 逻辑像素缩放约 1.6 倍，触控板一次滑动的缩放幅度与按钮缩放两级相近。
const WHEEL_ZOOM: f32 = 0.005;

/// 全屏查看工具栏与查看区边缘间距（逻辑像素）。
pub(crate) const VIEWER_INSET: f32 = 12.0;
/// 右上角与底部信息条留出的四周空白（逻辑像素）。
pub(crate) const VIEWER_MARGIN: f32 = VIEWER_INSET + crate::theme::BUTTON + 8.0;
/// 底部图片信息胶囊的高度（逻辑像素）。
pub(crate) const FOOTER_H: f32 = 30.0;
/// 底部缩略图条单个缩略图的边长（逻辑像素）。
pub(crate) const THUMB_SIZE: f32 = 56.0;
/// 底部缩略图之间的水平间距（逻辑像素）。
pub(crate) const THUMB_GAP: f32 = 8.0;
/// 底部缩略图圆角半径（逻辑像素）。
pub(crate) const THUMB_RADIUS: f32 = 7.0;
/// 底部缩略图轨道左右内边距（逻辑像素）。
pub(crate) const THUMB_PAD_X: f32 = 12.0;
/// 底部缩略图轨道上下内边距（逻辑像素）。
pub(crate) const THUMB_PAD_Y: f32 = 10.0;
/// 底部缩略图架总高度（逻辑像素）。
pub(crate) const THUMB_STRIP_H: f32 = THUMB_SIZE + THUMB_PAD_Y * 2.0;
/// 后台并发生成灯箱缩略图的上限。
const MAX_THUMB_INFLIGHT: usize = 4;

/// 返回图片灯箱主图可用舞台矩形：预留顶部工具栏、底部信息胶囊以及多图时的缩略图条。
pub(crate) fn image_stage(area: Rect, multi: bool) -> Rect {
    let top = VIEWER_MARGIN;
    let side = VIEWER_MARGIN;
    let bottom = (if multi { THUMB_STRIP_H } else { 0.0 }) + FOOTER_H + VIEWER_INSET * 2.0 + 4.0;
    Rect::new(
        area.x + side,
        area.y + top,
        (area.w - side * 2.0).max(1.0),
        (area.h - top - bottom).max(1.0),
    )
}

/// 返回底部缩略图条内容的总宽度（逻辑像素）。
pub(crate) fn thumb_content_width(count: usize) -> f32 {
    if count == 0 {
        0.0
    } else {
        count as f32 * THUMB_SIZE + count.saturating_sub(1) as f32 * THUMB_GAP
    }
}

/// 返回底部缩略图条的最大水平滚动偏移（逻辑像素）。
pub(crate) fn thumb_max_scroll(count: usize, strip_w: f32) -> f32 {
    let track_w = (strip_w - THUMB_PAD_X * 2.0).max(0.0);
    (thumb_content_width(count) - track_w).max(0.0)
}

/// 计算把第 `index` 项滚动到可见区域的 `thumb_scroll`。
pub(crate) fn reveal_thumb_scroll(
    index: usize,
    count: usize,
    strip_w: f32,
    current: f32,
    center_if_far: bool,
) -> f32 {
    let track_w = (strip_w - THUMB_PAD_X * 2.0).max(0.0);
    let max = thumb_max_scroll(count, strip_w);
    if max <= 0.0 || track_w <= 0.0 || count == 0 {
        return 0.0;
    }
    let idx = index.min(count - 1);
    let item_left = idx as f32 * (THUMB_SIZE + THUMB_GAP);
    let item_right = item_left + THUMB_SIZE;
    let current = current.clamp(0.0, max);
    if center_if_far || item_right < current || item_left > current + track_w {
        let item_center = item_left + THUMB_SIZE * 0.5;
        return (item_center - track_w * 0.5).clamp(0.0, max);
    }
    let pad = THUMB_SIZE * 0.5;
    let desired_left = (item_left - pad).max(0.0);
    let desired_right = (item_right + pad).min(thumb_content_width(count));
    let next = if desired_left < current {
        desired_left
    } else if desired_right > current + track_w {
        desired_right - track_w
    } else {
        current
    };
    next.clamp(0.0, max)
}

/// 全屏查看时工具栏与切换栏的按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiagramTool {
    /// 上一张图片（仅图片灯箱有多张图时显示）。
    Prev,
    /// 下一张图片（仅图片灯箱有多张图时显示）。
    Next,
    /// 底部缩略图条中的第 `usize` 项。
    Thumb(usize),
    /// 缩小一级。
    ZoomOut,
    /// 显示当前倍数；点击后恢复适应查看区域的倍数，图居中。
    Fit,
    /// 放大一级。
    ZoomIn,
    /// 关闭全屏查看。
    Close,
}

/// 底部缩略图缓存项状态。
#[derive(Clone)]
pub(crate) enum ThumbState {
    Loading,
    Ready(Arc<Pixels>),
    Failed,
}

/// 图片灯箱中的一张文档图片。
#[derive(Clone)]
pub(crate) struct GalleryImage {
    pub(crate) path: PathBuf,
    pub(crate) url: String,
    pub(crate) label: String,
}

/// 打开图片灯箱时记录的正文阅读锚点，关闭时按原行或新宽度下的相对位置恢复。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ImageOpenAnchor {
    pub(crate) doc_scroll: f32,
    pub(crate) layout_width: f32,
    pub(crate) block: usize,
    pub(crate) source: Option<u32>,
    pub(crate) item: usize,
    /// 可见焦点在图片内的纵向比例 `[0.0, 1.0]`。
    pub(crate) image_ratio_v: f32,
    /// 可见焦点在正文视口内的纵向比例 `[0.0, 1.0]`。
    pub(crate) viewport_frac_v: f32,
}

/// 全屏图片灯箱的状态。
pub(crate) struct ImageLightbox {
    pub(crate) gallery: Vec<GalleryImage>,
    pub(crate) index: usize,
    pub(crate) picture: Option<Arc<Picture>>,
    pub(crate) fallback: Option<Arc<Pixels>>,
    pub(crate) loading: bool,
    /// 原图逻辑尺寸（已按像素密度换算）。
    pub(crate) natural: (f32, f32),
    /// 原图物理像素宽高，供底部信息条展示。
    pub(crate) pixel_size: (u32, u32),
    /// 按当前显示大小光栅化/缩小后的缓存（像素宽、高、RGBA 缓冲）。
    pub(crate) rendered: Option<crate::app::preview::images::Raster>,
    /// 上一帧图片主体在窗口中的范围，用于点击背景关闭和指针命中。
    pub(crate) shown_rect: Rect,
    /// 底部缩略图缓存，按图片路径索引。
    pub(crate) thumbs: HashMap<PathBuf, ThumbState>,
    /// 当前缓存缩略图对应的物理像素边长。
    pub(crate) thumb_edge: u32,
    /// 底部缩略图条当前水平滚动偏移（逻辑像素）。
    pub(crate) thumb_scroll: f32,
    /// 是否需要在下一帧把当前图片滚动进缩略图可视区。
    pub(crate) thumb_reveal: bool,
    /// 上一帧底部缩略图条在窗口中的范围（单图时为空矩形）。
    pub(crate) strip_rect: Rect,
    /// 上一帧底部信息胶囊在窗口中的范围。
    pub(crate) footer_rect: Rect,
    /// 从正文打开时记录的阅读位置，退出灯箱时恢复。
    pub(crate) open_anchor: Option<ImageOpenAnchor>,
    /// 首次绘制（或异步解码完）时待应用的长图聚焦纵向比例。
    pub(crate) pending_focus_v: Option<f32>,
    /// 用户是否已手动缩放、平移、适应窗口或切换图片。
    pub(crate) user_adjusted: bool,
}

/// 全屏查看器的内容：Mermaid 图或图片灯箱。
pub(crate) enum ViewerContent {
    Mermaid {
        source: Arc<str>,
        laid: Option<DiagramLaid>,
    },
    Image(ImageLightbox),
}

/// 全屏查看中的图或图片灯箱。
pub(crate) struct DiagramView {
    /// 所在的文档；切换到其他标签或不再显示预览时关闭全屏查看。
    pub doc: DocumentId,
    /// 查看的内容与各自渲染缓存。
    pub content: ViewerContent,
    /// 缩放倍数（Mermaid 相对默认字号，图片相对原图 1:1 逻辑尺寸）。
    ///
    /// 为 `None` 时取适应查看区域的倍数 `fit`，窗口大小改变后随之更新。
    pub zoom: Option<f32>,
    /// 适应查看区域的倍数，绘制时由图的大小和查看区域的大小计算。
    pub fit: f32,
    /// 中心相对查看区域中心的偏移（逻辑像素）。
    pub pan: (f32, f32),
    /// 上一帧的查看区域（窗口坐标，逻辑像素）。
    pub area: Rect,
    /// 上一帧工具栏与切换栏各按钮的位置。
    pub buttons: Vec<(Rect, DiagramTool)>,
    /// 鼠标所在的按钮。
    pub hover: Option<DiagramTool>,
    /// 拖动平移的起点：按下时鼠标的位置（窗口坐标）和当时的 `pan`；未在拖动时为 `None`。
    pub grab: Option<((f32, f32), (f32, f32))>,
}

impl DiagramView {
    /// 当前的缩放倍数。
    pub(crate) fn scale(&self) -> f32 {
        self.zoom.unwrap_or(self.fit)
    }

    /// 缩放操作和工具栏共用边界，长图允许缩到适应窗口的倍数。
    pub(crate) fn zoom_limits(&self) -> (f32, f32) {
        match self.content {
            ViewerContent::Mermaid { .. } => (MIN_ZOOM, MAX_ZOOM),
            ViewerContent::Image(_) => (IMAGE_MIN_ZOOM.min(self.fit), IMAGE_MAX_ZOOM),
        }
    }

    /// 返回 `(x, y)`（窗口坐标）处的工具栏按钮。
    fn tool_at(&self, x: f32, y: f32) -> Option<DiagramTool> {
        self.buttons
            .iter()
            .find(|(r, _)| r.contains(x, y))
            .map(|&(_, tool)| tool)
    }
}

impl DiagramView {
    pub(crate) fn mermaid(doc: DocumentId, source: Arc<str>) -> Self {
        Self {
            doc,
            content: ViewerContent::Mermaid { source, laid: None },
            zoom: None,
            fit: 1.0,
            pan: (0.0, 0.0),
            area: Rect::default(),
            buttons: Vec::new(),
            hover: None,
            grab: None,
        }
    }
}

impl App {
    /// 全屏查看上一帧绘制了全屏按钮的图（`MarkdownPreview::expand`）。
    #[cfg(test)]
    pub(crate) fn open_diagram_view(&mut self) {
        let (Some(source), Some(doc)) = (
            self.hits.markdown_expand.clone(),
            self.editor.active().map(|d| d.id),
        ) else {
            return;
        };
        self.preview.markdown.diagram = Some(DiagramView::mermaid(doc, source));
        self.request_redraw();
    }

    /// 打开图片灯箱，收集当前排版文档中的全部图片以便前后切换。
    pub(crate) fn open_image_view(&mut self, image: super::resize::ImageAt) {
        if !self.markdown_version_matches(image.version) {
            return;
        }
        let (Some(doc), Some(laid)) = (
            self.editor.active().map(|d| d.id),
            self.preview.markdown.session.layout.as_ref(),
        ) else {
            return;
        };
        let md = &self.preview.markdown;
        let mut gallery = Vec::new();
        let mut start_index = None;
        for (block_idx, _, block) in laid.iter_blocks() {
            for (item_idx, item) in block.items().iter().enumerate() {
                if let Item::Image { path, at, .. } = item {
                    let url = md.images.url_for(path).unwrap_or_default().to_owned();
                    let label = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| url.clone());
                    let source = at.map(|(_, source)| source);
                    if block_idx == image.block
                        && source == image.source
                        && (source.is_some() || item_idx == image.item)
                    {
                        start_index = Some(gallery.len());
                    }
                    gallery.push(GalleryImage {
                        path: path.clone(),
                        url,
                        label,
                    });
                }
            }
        }
        let Some(entry) = start_index.and_then(|i| gallery.get(i)) else {
            return;
        };
        let index = start_index.unwrap_or(0);
        let (natural, pixel_size, picture, fallback) =
            viewer_image_snapshot(&md.images, &entry.path, image.rect);
        let need_load = picture.is_none();
        let viewport = md.area;
        let visible = image.rect.intersect(viewport);
        let (image_ratio_v, viewport_frac_v) =
            if image.rect.h > 1.0 && visible.h > 0.0 && viewport.h > 1.0 {
                let vis_center_y = visible.y + visible.h * 0.5;
                (
                    ((vis_center_y - image.rect.y) / image.rect.h).clamp(0.0, 1.0),
                    ((vis_center_y - viewport.y) / viewport.h).clamp(0.0, 1.0),
                )
            } else {
                (0.5, 0.5)
            };
        let open_anchor = ImageOpenAnchor {
            doc_scroll: md.scroll(),
            layout_width: laid.width(),
            block: image.block,
            source: image.source,
            item: image.item,
            image_ratio_v,
            viewport_frac_v,
        };
        self.pointer.hover_tools = None;
        self.preview.markdown.image_hover = None;
        self.preview.markdown.diagram = Some(DiagramView {
            doc,
            content: ViewerContent::Image(ImageLightbox {
                gallery,
                index,
                picture,
                fallback,
                loading: need_load,
                natural,
                pixel_size,
                rendered: None,
                shown_rect: Rect::default(),
                thumbs: HashMap::new(),
                thumb_edge: 0,
                thumb_scroll: 0.0,
                thumb_reveal: true,
                strip_rect: Rect::default(),
                footer_rect: Rect::default(),
                open_anchor: Some(open_anchor),
                pending_focus_v: Some(image_ratio_v),
                user_adjusted: false,
            }),
            zoom: None,
            fit: 1.0,
            pan: (0.0, 0.0),
            area: Rect::default(),
            buttons: Vec::new(),
            hover: None,
            grab: None,
        });
        if need_load {
            self.load_viewer_image();
        }
        self.update_cursor_icon();
        self.request_redraw();
    }

    /// 异步解码当前灯箱图片的完整分辨率像素（用于已释放解码图或缩放查看）。
    fn load_viewer_image(&mut self) {
        let Some(DiagramView {
            content: ViewerContent::Image(img),
            ..
        }) = self.preview.markdown.diagram.as_mut()
        else {
            return;
        };
        let Some(entry) = img.gallery.get(img.index).cloned() else {
            return;
        };
        img.loading = true;
        let read = self.markdown_image_reader(&entry.path, &entry.url);
        let (sender, proxy) = (
            self.preview.markdown.sender.clone(),
            self.link.proxy.clone(),
        );
        let remote = entry.url.starts_with("http://") || entry.url.starts_with("https://");
        let load = move || {
            if sender
                .send(super::Done::ViewerLoaded(entry.path, read().map(Arc::new)))
                .is_ok()
                && let Some(proxy) = proxy
            {
                let _ = proxy.send_event(BackgroundJob::ImageReady.into());
            }
        };
        if remote {
            plinth_editor::background::spawn_blocking(load);
        } else {
            plinth_editor::background::spawn(load);
        }
    }

    /// 接收全屏查看器的后台读图结果。
    pub(super) fn finish_viewer_image_load(
        &mut self,
        path: &Path,
        result: Result<Arc<Picture>, String>,
    ) {
        let Some(DiagramView {
            content: ViewerContent::Image(img),
            ..
        }) = self.preview.markdown.diagram.as_mut()
        else {
            return;
        };
        if img.gallery.get(img.index).is_none_or(|g| g.path != path) {
            return;
        }
        img.loading = false;
        if let Ok(picture) = result {
            let d = picture.density.max(1) as f32;
            img.natural = (
                (picture.width as f32 / d).max(1.0),
                (picture.height as f32 / d).max(1.0),
            );
            img.pixel_size = (picture.width, picture.height);
            img.picture = Some(picture);
            img.rendered = None;
            if !img.user_adjusted {
                img.pending_focus_v = img.open_anchor.map(|a| a.image_ratio_v);
            }
            self.request_redraw();
        }
    }

    /// 在多图灯箱中切换上一张（`delta = -1`）或下一张（`delta = 1`）。
    fn step_viewer_image(&mut self, delta: isize) {
        let target = {
            let Some(view) = self.preview.markdown.diagram.as_ref() else {
                return;
            };
            let ViewerContent::Image(img) = &view.content else {
                return;
            };
            if img.gallery.len() <= 1 {
                return;
            }
            let len = img.gallery.len() as isize;
            (img.index as isize + delta).rem_euclid(len) as usize
        };
        self.select_viewer_image(target);
    }

    /// 切换到图片灯箱中第 `idx` 张图片，并请求在缩略图条中显现该项。
    pub(crate) fn select_viewer_image(&mut self, idx: usize) {
        let next = {
            let Some(view) = self.preview.markdown.diagram.as_mut() else {
                return;
            };
            let ViewerContent::Image(img) = &mut view.content else {
                return;
            };
            if idx >= img.gallery.len() {
                return;
            }
            img.thumb_reveal = true;
            if idx == img.index {
                self.request_redraw();
                return;
            }
            img.index = idx;
            view.zoom = None;
            view.pan = (0.0, 0.0);
            img.rendered = None;
            img.shown_rect = Rect::default();
            img.user_adjusted = true;
            img.pending_focus_v = None;
            let entry = &img.gallery[idx];
            let (natural, pixel_size, picture, fallback) = viewer_image_snapshot(
                &self.preview.markdown.images,
                &entry.path,
                Rect::new(0.0, 0.0, 64.0, 64.0),
            );
            img.natural = natural;
            img.pixel_size = pixel_size;
            img.loading = picture.is_none();
            img.picture = picture;
            img.fallback = fallback;
            img.loading
        };
        if next {
            self.load_viewer_image();
        }
        self.request_redraw();
    }

    /// 异步生成并缓存可视区域及邻近缩略图的居中裁切正方形像素，控制并发上限为 `MAX_THUMB_INFLIGHT`。
    pub(crate) fn load_viewer_thumbnails(
        &mut self,
        items: Vec<(PathBuf, String)>,
        edge: u32,
        radius_px: f32,
    ) {
        let mut to_spawn = Vec::new();
        {
            let Some(DiagramView {
                content: ViewerContent::Image(img),
                ..
            }) = self.preview.markdown.diagram.as_mut()
            else {
                return;
            };
            if img.thumb_edge != edge {
                return;
            }
            let in_flight = img
                .thumbs
                .values()
                .filter(|state| matches!(state, ThumbState::Loading))
                .count();
            let slots = MAX_THUMB_INFLIGHT.saturating_sub(in_flight);
            if slots == 0 {
                return;
            }
            let mut seen = HashSet::new();
            for (path, url) in items {
                if to_spawn.len() >= slots {
                    break;
                }
                if !seen.insert(path.clone()) || img.thumbs.contains_key(&path) {
                    continue;
                }
                img.thumbs.insert(path.clone(), ThumbState::Loading);
                to_spawn.push((path, url));
            }
        }
        for (path, url) in to_spawn {
            let read = self.markdown_image_reader(&path, &url);
            let (sender, proxy) = (
                self.preview.markdown.sender.clone(),
                self.link.proxy.clone(),
            );
            let remote = url.starts_with("http://") || url.starts_with("https://");
            let load = move || {
                let result =
                    read().map(|pic| Arc::new(build_thumbnail_from_picture(&pic, edge, radius_px)));
                if sender
                    .send(super::Done::ViewerThumbLoaded(path, edge, result))
                    .is_ok()
                    && let Some(proxy) = proxy
                {
                    let _ = proxy.send_event(BackgroundJob::ImageReady.into());
                }
            };
            if remote {
                plinth_editor::background::spawn_blocking(load);
            } else {
                plinth_editor::background::spawn(load);
            }
        }
    }

    /// 接收后台缩略图生成结果。
    pub(super) fn finish_viewer_thumb_load(
        &mut self,
        path: &Path,
        edge: u32,
        result: Result<Arc<Pixels>, String>,
    ) {
        let Some(DiagramView {
            content: ViewerContent::Image(img),
            ..
        }) = self.preview.markdown.diagram.as_mut()
        else {
            return;
        };
        if img.thumb_edge != edge {
            return;
        }
        let state = match result {
            Ok(px) => ThumbState::Ready(px),
            Err(_) => ThumbState::Failed,
        };
        img.thumbs.insert(path.to_path_buf(), state);
        self.request_redraw();
    }

    /// 关闭全屏查看；图片灯箱退出时恢复打开前正在阅读的正文位置。
    pub(crate) fn close_diagram_view(&mut self) {
        let Some(view) = self.preview.markdown.diagram.take() else {
            return;
        };
        if let ViewerContent::Image(img) = view.content
            && let Some(anchor) = img.open_anchor
            && self.editor.active().is_some_and(|doc| doc.id == view.doc)
        {
            self.restore_image_open_anchor(view.doc, anchor);
        }
        self.request_redraw();
        self.update_cursor_icon();
    }

    /// 退出图片灯箱时恢复正文阅读位置：同宽直接回到进入前滚动值，宽变时按图片内相对位置恢复。
    pub(crate) fn restore_image_open_anchor(
        &mut self,
        doc_id: DocumentId,
        anchor: ImageOpenAnchor,
    ) {
        let area = self
            .markdown_shown_area()
            .unwrap_or(self.preview.markdown.area);
        let target_w = self.markdown_column(area).width;
        let same_width = (target_w - anchor.layout_width).abs() < 0.5;
        let Some(laid) = self.preview.markdown.session.layout.as_ref() else {
            self.preview.markdown.pending_image_return = Some((doc_id, anchor));
            return;
        };
        if self.preview.markdown.session.doc_id != Some(doc_id) {
            return;
        }
        if (laid.width() - target_w).abs() >= 0.5 {
            self.preview.markdown.pending_image_return = Some((doc_id, anchor));
            return;
        }
        if same_width {
            self.preview.markdown.scroll_to(anchor.doc_scroll);
            return;
        }
        if let Some((img_top, img_h)) = find_laid_image_bounds(laid, anchor) {
            let target = img_top + anchor.image_ratio_v * img_h - anchor.viewport_frac_v * area.h;
            self.preview.markdown.scroll_to(target.max(0.0));
        } else {
            self.preview.markdown.scroll_to(anchor.doc_scroll);
        }
    }

    /// 排版完成后消费因窗口宽变延迟的图片灯箱返回锚点。
    pub(super) fn apply_pending_image_return(&mut self) {
        let Some((doc_id, anchor)) = self.preview.markdown.pending_image_return.take() else {
            return;
        };
        if !self.editor.active().is_some_and(|doc| doc.id == doc_id)
            || self.preview.markdown.session.doc_id != Some(doc_id)
        {
            return;
        }
        let Some(laid) = self.preview.markdown.session.layout.as_ref() else {
            self.preview.markdown.pending_image_return = Some((doc_id, anchor));
            return;
        };
        let area = self
            .markdown_shown_area()
            .unwrap_or(self.preview.markdown.area);
        let target_w = self.markdown_column(area).width;
        if (laid.width() - target_w).abs() >= 0.5 {
            self.preview.markdown.pending_image_return = Some((doc_id, anchor));
            return;
        }
        if (target_w - anchor.layout_width).abs() < 0.5 {
            self.preview.markdown.scroll_to(anchor.doc_scroll);
        } else if let Some((img_top, img_h)) = find_laid_image_bounds(laid, anchor) {
            let target = img_top + anchor.image_ratio_v * img_h - anchor.viewport_frac_v * area.h;
            self.preview.markdown.scroll_to(target.max(0.0));
        } else {
            self.preview.markdown.scroll_to(anchor.doc_scroll);
        }
    }

    /// 把缩放倍数乘以 `factor`，结果限制在对应查看器的上下限之间。
    ///
    /// 缩放中心为 `around`（窗口坐标），为 `None` 时取查看区域的中心；缩放中心处的内容位置不变。
    pub(crate) fn zoom_diagram(&mut self, factor: f32, around: Option<(f32, f32)>) {
        let Some(view) = self.preview.markdown.diagram.as_mut() else {
            return;
        };
        let (min_zoom, max_zoom) = view.zoom_limits();
        let from = view.scale();
        let to = (from * factor).clamp(min_zoom, max_zoom);
        let stage = match &view.content {
            ViewerContent::Image(img) => image_stage(view.area, img.gallery.len() > 1),
            ViewerContent::Mermaid { .. } => view.area,
        };
        let center = (stage.x + stage.w / 2.0, stage.y + stage.h / 2.0);
        // 图按倍数等比缩放，各点相对缩放中心的偏移同比例变化，因此缩放中心处的内容位置不变。
        let (cx, cy) = around.map_or((0.0, 0.0), |(x, y)| (x - center.0, y - center.1));
        let k = to / from;
        view.pan = (cx + (view.pan.0 - cx) * k, cy + (view.pan.1 - cy) * k);
        view.zoom = Some(to);
        if let ViewerContent::Image(img) = &mut view.content {
            img.user_adjusted = true;
            img.pending_focus_v = None;
        }
        self.request_redraw();
    }

    /// 恢复适应查看区域的倍数，图居中。
    fn fit_diagram(&mut self) {
        if let Some(view) = self.preview.markdown.diagram.as_mut() {
            view.zoom = None;
            view.pan = (0.0, 0.0);
            if let ViewerContent::Image(img) = &mut view.content {
                img.user_adjusted = true;
                img.pending_focus_v = None;
            }
            self.request_redraw();
        }
    }

    /// 处理全屏查看时在 `(x, y)`（窗口坐标）按下左键：按在工具栏按钮上时执行该按钮；图片灯箱中
    /// 点击背景遮罩关闭，双击图片在适应与 1:1 / 2x 间切换，其余位置开始拖动平移。
    ///
    /// 返回是否已处理；按在查看区域以外（标签栏、侧栏）时返回 `false`，由调用方按常规处理。
    pub(crate) fn diagram_view_mouse_down(&mut self, x: f32, y: f32) -> bool {
        let (tool, is_image, on_chrome, outside_image) = {
            let Some(view) = self.preview.markdown.diagram.as_ref() else {
                return false;
            };
            if !view.area.contains(x, y) {
                return false;
            }
            let tool = view.tool_at(x, y);
            // 两组按钮间的空隙仍属于工具栏，不能穿透到底图触发关闭或拖动。
            if tool.is_none()
                && view.buttons.iter().any(|(r, tool)| {
                    *tool == DiagramTool::Close
                        && Rect::new(r.x - VIEWER_GAP, r.y, VIEWER_GAP, r.h).contains(x, y)
                })
            {
                return true;
            }
            let (is_image, on_chrome, outside) = match &view.content {
                ViewerContent::Image(img) => {
                    let on_chrome = img.strip_rect.contains(x, y) || img.footer_rect.contains(x, y);
                    let outside =
                        img.shown_rect.w > 0.0 && !img.shown_rect.contains(x, y) && !on_chrome;
                    (true, on_chrome, outside)
                }
                ViewerContent::Mermaid { .. } => (false, false, false),
            };
            (tool, is_image, on_chrome, outside)
        };
        match tool {
            Some(DiagramTool::Prev) => {
                self.step_viewer_image(-1);
                return true;
            }
            Some(DiagramTool::Next) => {
                self.step_viewer_image(1);
                return true;
            }
            Some(DiagramTool::Thumb(idx)) => {
                self.select_viewer_image(idx);
                return true;
            }
            Some(DiagramTool::ZoomOut) => {
                self.zoom_diagram(1.0 / ZOOM_STEP, None);
                return true;
            }
            Some(DiagramTool::ZoomIn) => {
                self.zoom_diagram(ZOOM_STEP, None);
                return true;
            }
            Some(DiagramTool::Fit) => {
                self.fit_diagram();
                return true;
            }
            Some(DiagramTool::Close) => {
                self.close_diagram_view();
                return true;
            }
            None => {}
        }
        if is_image && on_chrome {
            return true;
        }
        if is_image && outside_image {
            self.close_diagram_view();
            return true;
        }
        if is_image && self.click_count(x, y) == 2 {
            let zoomed_target = self.preview.markdown.diagram.as_ref().map(|v| {
                if v.zoom.is_some() {
                    None
                } else {
                    let target = if v.fit >= 0.95 { 2.0 } else { 1.0 };
                    Some(target / v.scale())
                }
            });
            match zoomed_target {
                Some(Some(factor)) => self.zoom_diagram(factor, Some((x, y))),
                Some(None) => self.fit_diagram(),
                None => {}
            }
            return true;
        }
        if let Some(view) = self.preview.markdown.diagram.as_mut() {
            view.grab = Some(((x, y), view.pan));
            self.update_cursor_icon();
        }
        true
    }

    /// 处理全屏查看时鼠标移到 `(x, y)`（窗口坐标）：拖动中平移图，否则更新悬停的按钮。
    ///
    /// 鼠标位于查看区域内或正在拖动时返回 `true`。
    pub(crate) fn diagram_view_mouse_move(&mut self, x: f32, y: f32) -> bool {
        let Some(view) = self.preview.markdown.diagram.as_mut() else {
            return false;
        };
        if let Some(((x0, y0), (px, py))) = view.grab {
            view.pan = (px + x - x0, py + y - y0);
            if let ViewerContent::Image(img) = &mut view.content {
                img.user_adjusted = true;
                img.pending_focus_v = None;
            }
            self.request_redraw();
            return true;
        }
        let hover = view.tool_at(x, y);
        let inside = view.area.contains(x, y);
        if hover != view.hover {
            view.hover = hover;
            self.request_redraw();
        }
        if inside {
            self.update_cursor_icon();
        }
        inside
    }

    /// 松开左键时结束拖动平移；返回松开前是否在拖动。
    pub(crate) fn diagram_view_mouse_up(&mut self) -> bool {
        let grabbed = self
            .preview
            .markdown
            .diagram
            .as_mut()
            .is_some_and(|v| v.grab.take().is_some());
        if grabbed {
            self.update_cursor_icon();
        }
        grabbed
    }

    /// 处理全屏查看时的滚动 `(dx, dy)`（逻辑像素）：按住 `⌘`（其他系统为 `Ctrl`）时以鼠标处为
    /// 中心缩放，否则平移。
    ///
    /// 鼠标位于查看区域内时返回 `true`。
    pub(crate) fn diagram_view_wheel(&mut self, dx: f32, dy: f32) -> bool {
        let (x, y) = self.pointer.mouse;
        let Some(view) = self.preview.markdown.diagram.as_mut() else {
            return false;
        };
        if !view.area.contains(x, y) {
            return false;
        }
        if let ViewerContent::Image(img) = &mut view.content
            && img.gallery.len() > 1
            && img.strip_rect.contains(x, y)
        {
            let along = if dx.abs() > dy.abs() { dx } else { dy };
            let max = thumb_max_scroll(img.gallery.len(), img.strip_rect.w);
            img.thumb_scroll = (img.thumb_scroll - along).clamp(0.0, max);
            self.request_redraw();
            return true;
        }
        let zooming = if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        };
        if zooming {
            self.zoom_diagram((dy * WHEEL_ZOOM).exp(), Some((x, y)));
        } else {
            view.pan = (view.pan.0 + dx, view.pan.1 + dy);
            if let ViewerContent::Image(img) = &mut view.content {
                img.user_adjusted = true;
                img.pending_focus_v = None;
            }
            self.request_redraw();
        }
        true
    }

    /// 处理触控板捏合 `delta`（放大为正）：鼠标位于查看区域内时以鼠标处为中心缩放。
    pub(crate) fn diagram_view_pinch(&mut self, delta: f32) {
        let (x, y) = self.pointer.mouse;
        if self
            .preview
            .markdown
            .diagram
            .as_ref()
            .is_some_and(|v| v.area.contains(x, y))
        {
            self.zoom_diagram(1.0 + delta, Some((x, y)));
        }
    }

    /// 处理全屏查看时的按键：`Esc` 关闭，`+`、`-` 缩放，`0` 恢复适应，图片灯箱还支持
    /// `1` 恢复 100% 及左右方向键切换；是否同时按下 `cmd` 不影响结果。
    ///
    /// 返回是否已处理。焦点在编辑区时，其余不带 `cmd` 的按键同样视为已处理：遮罩遮住了文字，
    /// 输入不应写入不可见的文档。带 `cmd` 的快捷键返回 `false`，按常规处理。
    pub(crate) fn diagram_view_key(&mut self, key: &Key, base: &str, cmd: bool) -> bool {
        let Some(view) = self.preview.markdown.diagram.as_ref() else {
            return false;
        };
        let is_image = matches!(view.content, ViewerContent::Image(_));
        match (key, base) {
            (Key::Named(NamedKey::Escape), _) => self.close_diagram_view(),
            (_, "=" | "+") => self.zoom_diagram(ZOOM_STEP, None),
            (_, "-") => self.zoom_diagram(1.0 / ZOOM_STEP, None),
            (_, "0") => self.fit_diagram(),
            (_, "1") if is_image => {
                if let Some(view) = self.preview.markdown.diagram.as_mut() {
                    view.zoom = Some(1.0);
                    view.pan = (0.0, 0.0);
                    if let ViewerContent::Image(img) = &mut view.content {
                        img.user_adjusted = true;
                        img.pending_focus_v = None;
                    }
                    self.request_redraw();
                }
            }
            (Key::Named(NamedKey::ArrowLeft), _) if is_image => self.step_viewer_image(-1),
            (Key::Named(NamedKey::ArrowRight), _) if is_image => self.step_viewer_image(1),
            _ => return !cmd && self.focus == crate::app::Focus::Editor,
        }
        true
    }
}

/// 在排版结果中定位与灯箱打开锚点对应的图片纵向范围（滚动坐标 `(top, height)`，含顶部留白）。
fn find_laid_image_bounds(laid: &super::laid::Laid, anchor: ImageOpenAnchor) -> Option<(f32, f32)> {
    let pad = laid.origin_y(0.0, 0.0);
    for (block_idx, block_y, block) in laid.iter_blocks() {
        if block_idx != anchor.block {
            continue;
        }
        for (item_idx, item) in block.items().iter().enumerate() {
            if let Item::Image { rect, at, .. } = item {
                let source = at.map(|(_, source)| source);
                if source == anchor.source && (source.is_some() || item_idx == anchor.item) {
                    return Some((pad + block_y + rect.y, rect.h));
                }
            }
        }
    }
    None
}

/// 从已解码或绘制好的 [`Pixels`] 生成居中裁切、抗锯齿圆角遮罩的 `edge × edge` 正方形缩略图。
pub(crate) fn build_thumbnail_from_pixels(src: &Pixels, edge: u32, radius_px: f32) -> Pixels {
    let edge = edge.max(1);
    let expected = (src.width as usize).saturating_mul(src.height as usize) * 4;
    if src.width == 0 || src.height == 0 || src.rgba.len() < expected {
        return Pixels {
            width: edge,
            height: edge,
            rgba: vec![0u8; (edge as usize) * (edge as usize) * 4],
        };
    }
    let mut out = if src.width == src.height {
        if src.width == edge {
            src.clone()
        } else {
            plinth_preview::image::resize(src, edge, edge)
        }
    } else {
        let cropped = crop_center_square(src);
        if cropped.width == edge {
            cropped
        } else {
            plinth_preview::image::resize(&cropped, edge, edge)
        }
    };
    mask_rounded_corners(&mut out, radius_px);
    out
}

/// 从 [`Picture`] 生成居中裁切、抗锯齿圆角遮罩的 `edge × edge` 正方形缩略图。
pub(crate) fn build_thumbnail_from_picture(pic: &Picture, edge: u32, radius_px: f32) -> Pixels {
    let edge = edge.max(1);
    match &pic.source {
        Source::Raster(px) => build_thumbnail_from_pixels(px, edge, radius_px),
        Source::Vector(drawing) => {
            let vw = drawing.width.max(1.0);
            let vh = drawing.height.max(1.0);
            let short = vw.min(vh);
            let rw = ((vw / short) * edge as f32)
                .round()
                .clamp(edge as f32, (edge * 4) as f32) as u32;
            let rh = ((vh / short) * edge as f32)
                .round()
                .clamp(edge as f32, (edge * 4) as f32) as u32;
            let rendered = drawing.render(rw, rh);
            build_thumbnail_from_pixels(&rendered, edge, radius_px)
        }
    }
}

/// 按中心裁出最大正方形像素。
fn crop_center_square(src: &Pixels) -> Pixels {
    let (sw, sh) = (src.width, src.height);
    let side = sw.min(sh).max(1);
    let ox = (sw - side) / 2;
    let oy = (sh - side) / 2;
    let row_len = (side as usize) * 4;
    let src_stride = (sw as usize) * 4;
    let x_byte = (ox as usize) * 4;
    let mut rgba = Vec::with_capacity(row_len * (side as usize));
    for row in 0..side as usize {
        let start = (oy as usize + row) * src_stride + x_byte;
        rgba.extend_from_slice(&src.rgba[start..start + row_len]);
    }
    Pixels {
        width: side,
        height: side,
        rgba,
    }
}

/// 按物理像素圆角半径 `radius_px` 对四个角落应用抗锯齿 alpha 遮罩。
fn mask_rounded_corners(px: &mut Pixels, radius_px: f32) {
    if radius_px <= 0.0 || px.width == 0 || px.height == 0 {
        return;
    }
    let w = px.width as f32;
    let h = px.height as f32;
    let r = radius_px.min(w * 0.5).min(h * 0.5);
    let span = (r.ceil() as u32).min(px.width).min(px.height);
    let stride = (px.width as usize) * 4;
    let corners = [
        (0..span, 0..span, r, r, -1.0_f32, -1.0_f32),
        (
            px.width.saturating_sub(span)..px.width,
            0..span,
            w - r,
            r,
            1.0,
            -1.0,
        ),
        (
            0..span,
            px.height.saturating_sub(span)..px.height,
            r,
            h - r,
            -1.0,
            1.0,
        ),
        (
            px.width.saturating_sub(span)..px.width,
            px.height.saturating_sub(span)..px.height,
            w - r,
            h - r,
            1.0,
            1.0,
        ),
    ];
    for (xs, ys, cx0, cy0, sx, sy) in corners {
        for y in ys {
            let cy = y as f32 + 0.5;
            let dy = (cy - cy0) * sy;
            if dy <= 0.0 {
                continue;
            }
            for x in xs.clone() {
                let cx = x as f32 + 0.5;
                let dx = (cx - cx0) * sx;
                if dx <= 0.0 {
                    continue;
                }
                let dist = (dx * dx + dy * dy).sqrt() - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov < 1.0 {
                    let a_idx = (y as usize) * stride + (x as usize) * 4 + 3;
                    px.rgba[a_idx] = (px.rgba[a_idx] as f32 * cov).round() as u8;
                }
            }
        }
    }
}

/// 读取 `ImagePool` 中已缓存的尺寸与像素，供图片灯箱立即首帧渲染。
#[allow(
    clippy::type_complexity,
    reason = "complex generic return type kept as-is for now"
)]
fn viewer_image_snapshot(
    images: &super::images::ImagePool,
    path: &Path,
    fallback_rect: Rect,
) -> (
    (f32, f32),
    (u32, u32),
    Option<Arc<Picture>>,
    Option<Arc<Pixels>>,
) {
    if let Some((w, h, density, picture, fallback)) = images.snapshot_for_viewer(path) {
        let d = density.max(1) as f32;
        return (
            ((w as f32 / d).max(1.0), (h as f32 / d).max(1.0)),
            (w, h),
            picture,
            fallback,
        );
    }
    (
        (fallback_rect.w.max(1.0), fallback_rect.h.max(1.0)),
        (
            fallback_rect.w.round().max(1.0) as u32,
            fallback_rect.h.round().max(1.0) as u32,
        ),
        None,
        None,
    )
}

/// 按某个缩放倍数排版的图。
pub(crate) struct DiagramLaid {
    /// 基准（1.0x）排版依据：正文字号、正文颜色、底色；任何一项改变时重新排版。
    pub(crate) base_key: (f32, Color, Color),
    /// 基准（1.0x）排版得到的各项，缩放时统一从这里等比放大缩小，避免换行跳变。
    pub(crate) base_items: Arc<[Item]>,
    /// 当前缩放倍数下用于绘制的各项，图的左上角位于原点。
    pub(crate) items: Vec<Item>,
    /// 当前缩放倍数下已应用的倍数。
    pub(crate) applied_zoom: f32,
    /// 图的宽高（逻辑像素）。
    pub(crate) size: (f32, f32),
    /// 倍数为 1 时图的宽高（逻辑像素），用于计算适应查看区域的倍数。
    pub(crate) natural: (f32, f32),
    /// 计算 `natural` 时可用的查看区域大小（逻辑像素）；区域改变后重新选择是否折窄。
    pub(crate) room: (f32, f32),
}
