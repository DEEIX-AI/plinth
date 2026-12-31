//! Markdown 预览中的图片：后台读取与解码、按显示大小绘制，以及释放屏幕之外的图片数据。

use std::collections::VecDeque;
use std::sync::Weak;

use super::*;
use crate::app::BackgroundJob;
use crate::app::preview::images::Raster;
use plinth_preview::links::wiki_embed_name;
use plinth_typeset::RemoteImageFailure;

/// 整图的显示尺寸，或大图本次需要绘制的区域（左、上、宽、高，物理像素）。
#[derive(Clone, Copy)]
pub(crate) struct ImageTarget {
    pub(crate) size: (u32, u32),
    pub(crate) region: Option<[u32; 4]>,
}

impl ImageTarget {
    pub(crate) fn whole(size: (u32, u32)) -> Self {
        Self { size, region: None }
    }

    pub(crate) fn needs_region(size: (u32, u32)) -> bool {
        size.0.max(size.1) > image::PREVIEW_EDGE
    }
}

/// 一个本地图片的磁盘快照：大小与修改时间，用于 `check_disk` 识别外部改图。
type FileStamp = (u64, Option<plinth_backend::fs::Stamp>);

/// 一张图片在应用层的解码与渲染缓存状态。
pub(crate) enum ImageSlot {
    /// 正在后台读取。
    Loading,
    /// 已读取；`pixels` 是按显示大小绘制的像素，最近绘制的在前（同一张图可能以多种大小出现，
    /// 例如并排的截图和表格中的缩略图）；`drawing` 是正在后台绘制的大小。
    Ready {
        /// 原图的宽度（像素）。
        width: u32,
        /// 原图的高度（像素）。
        height: u32,
        /// 每个逻辑像素对应的像素数（见 `plinth_preview::image::density`）。
        density: u32,
        /// 本地文件读取时的大小与修改时间（网址 / 内嵌 / Data URI 图片为 `None`）。
        stamp: Option<FileStamp>,
        /// 解码后的图片；不再需要绘制时释放，为 `None`，需要绘制时重新读取。
        picture: Option<Arc<Picture>>,
        /// 按显示大小绘制的像素。
        pixels: Vec<Arc<Pixels>>,
        /// 正在后台绘制的大小（物理像素）。
        drawing: Option<Arc<ImageTarget>>,
        /// 仅在可见时保留的大图局部，不能当作整图交给灯箱或缩略图。
        regions: Vec<Raster>,
        /// 最近一次参与绘制或完成绘制时的访问序号（用于文档内 LRU 像素预算淘汰）。
        last_used: u64,
    },
    /// 无法读取（文件不存在或格式不支持）：显示替代文字。
    Failed,
    RemoteFailed(RemoteImageFailure),
}

/// 切换文档时最多保留的本地图片缓存数量与渲染像素总字节上限。
const RECENT_IMAGE_SLOTS: usize = 12;
const RECENT_IMAGE_BYTES: usize = 16 * 1024 * 1024;
/// 当前活动文档内保留的已绘制图片像素总字节预算（超出后按 LRU 淘汰离屏图片）。
const ACTIVE_DOC_IMAGE_BYTES: usize = 64 * 1024 * 1024;
/// 打开文档时同步预探测本地图片头的总时间预算。
const PREPROBE_BUDGET: web_time::Duration = web_time::Duration::from_millis(6);
/// 首帧同步解码可见本地图片的最大张数。
const FIRST_PAINT_WARM_MAX: usize = 4;

impl App {
    pub(in crate::app) fn copy_image_pixels(&mut self, path: PathBuf) {
        let embedded = self.preview.markdown.images.embedded.get(&path).cloned();
        let proxy = self.link.proxy.clone();
        let read = move || {
            let picture = if let Some(bytes) = embedded {
                plinth_preview::image::load_bytes(&bytes)
            } else {
                plinth_preview::image::load(&path)
            }?;
            let pixels = match picture.source {
                plinth_preview::image::Source::Raster(pixels) => pixels,
                plinth_preview::image::Source::Vector(drawing) => {
                    let scale = (2560.0 / picture.width.max(picture.height).max(1) as f32).min(1.0);
                    let dimension = |value| (value as f32 * scale).round().max(1.0) as u32;
                    drawing.render(dimension(picture.width), dimension(picture.height))
                }
            };
            Ok(pixels)
        };
        if let Some(proxy) = proxy {
            plinth_editor::background::spawn(move || {
                let _ = proxy.send_event(UserEvent::CopiedImage(read()));
            });
        } else {
            self.finish_copy_image(read());
        }
    }

    pub(in crate::app) fn finish_copy_image(&mut self, pixels: Result<Pixels, String>) {
        match pixels {
            Ok(pixels) => {
                if self.clipboard.set_pixels(pixels) {
                    self.flash(t!("menu-image-pixels-copied"));
                } else {
                    self.flash(t!("menu-copy-image-failed"));
                }
            }
            Err(_) => self.flash(t!("menu-copy-image-failed")),
        }
    }
}

struct CachedImage {
    path: PathBuf,
    url: String,
    width: u32,
    height: u32,
    density: u32,
    stamp: Option<FileStamp>,
    pixels: Vec<Arc<Pixels>>,
    bytes: usize,
}

impl CachedImage {
    fn to_slot(&self) -> ImageSlot {
        ImageSlot::Ready {
            width: self.width,
            height: self.height,
            density: self.density,
            stamp: self.stamp,
            picture: None,
            pixels: self.pixels.clone(),
            drawing: None,
            regions: Vec::new(),
            last_used: 0,
        }
    }
}

/// 后台首次加载图片的结果：位图仅通过文件头探测尺寸，SVG 按矢量解析。
pub(super) enum LoadedImage {
    RemoteFailed(RemoteImageFailure),
    /// 仅探测到的位图逻辑尺寸与像素密度，像素延迟到进入视口时再解码。
    Probed(image::Dimensions, Option<FileStamp>),
    /// 已解析或解码的完整图片（SVG 等）。
    Full(Arc<Picture>, Option<FileStamp>),
}

/// 批量读取多张图片时合并触发重排的等待窗口。
const IMAGE_LOAD_COALESCE: web_time::Duration = web_time::Duration::from_millis(50);

/// Only for the current document. Never write local pixels into the URL cache:
/// an uploader may transform the image or return an unreachable address.
struct UploadPreview {
    local: PathBuf,
    path: PathBuf,
    url: String,
    status: plinth_typeset::ImageStatus,
    picture: Option<Arc<Picture>>,
    pixels: Option<Arc<Pixels>>,
}

/// Reserve the final layout while the saved PNG decodes. Only raw clipboards
/// already have pixels available at paste time.
struct PendingPaste {
    path: PathBuf,
    status: plinth_typeset::ImageStatus,
    thumbnail: Option<Arc<Pixels>>,
}

/// Markdown 预览的图片缓存池：统一管理图片槽位、原始地址、内嵌媒体和失效版本。
#[derive(Default)]
pub(crate) struct ImagePool {
    /// Invalidated when the document or image permission changes. A queued
    /// request must not start a download or fill a newer slot for the same URL.
    scope: Arc<()>,
    pasted: Option<PathBuf>,
    pending_paste: Option<PendingPaste>,
    upload: Option<UploadPreview>,
    /// 用到的图片，键为解析后的本地路径。
    slots: HashMap<PathBuf, ImageSlot>,
    /// 各图片在文件中写的地址，键同 `slots`：解码后的图片释放之后据此重新读取。
    urls: HashMap<PathBuf, String>,
    /// 短名只复用本文唯一匹配，带目录的 Wiki 引用只尝试所在工作区的完整相对路径。
    wiki_candidates: HashMap<String, PathBuf>,
    note_embeds: HashMap<String, plinth_typeset::NoteEmbed>,
    /// docx / EPUB 包中的内嵌图片内容，读取时直接取这里的数据，不读磁盘。
    embedded: HashMap<PathBuf, Arc<[u8]>>,
    /// 刚读取完成（或读取失败）的图片：只重排用到这些图片的块，无需整份重排。
    loaded: Vec<PathBuf>,
    /// 当前批次最早一张已加载图片入队的时间，用于合并突发 `ImageReady` 触发的重排。
    loaded_since: Option<web_time::Instant>,
    /// 处于 [`ImageSlot::Loading`] 状态的槽位数量，用于判断后台批量读图是否仍在进行。
    loading_count: usize,
    /// 最近访问文档中已按显示尺寸渲染好的本地图片，用于文档来回切换时首帧直接复用。
    recent: VecDeque<CachedImage>,
    /// `recent` 中已渲染像素的总字节数。
    recent_bytes: usize,
    /// 当前图片绘制版本号。
    version: u64,
    /// 图片加载结果或已渲染像素发生变化时递增，用于使像素滚动搬运快照失效。
    paint_rev: u64,
    /// 单调递增的使用计数，供 `release_unused` 淘汰最久未使用的离屏像素。
    use_clock: u64,
    /// 上次绘制时仍缺少像素且正在视口内展示的图片，供后台完成绘制后决定是否请求重绘。
    visible_missing: HashSet<PathBuf>,
}

impl App {
    pub(in crate::app) fn stage_paste(
        &mut self,
        path: &Path,
        png: &[u8],
        thumbnail: Option<Pixels>,
    ) {
        let images = &mut self.preview.markdown.images;
        if images.slots.contains_key(path) {
            return;
        }
        let Ok(dims) = image::probe_bytes(png) else {
            return;
        };
        if thumbnail.is_some()
            || png.len() > 8 * 1024 * 1024
            || dims.width.saturating_mul(dims.height) > 4_194_304
        {
            images.pending_paste = Some(PendingPaste {
                path: path.to_owned(),
                status: plinth_typeset::ImageStatus::Ready {
                    width: dims.width,
                    height: dims.height,
                    density: image::density(Some(path), png),
                },
                thumbnail: thumbnail.map(Arc::new),
            });
            self.request_markdown_image(path, &path.to_string_lossy());
            return;
        }
        let Ok(pic) = image::load_bytes(png) else {
            return;
        };
        images.slots.insert(
            path.to_owned(),
            ImageSlot::Ready {
                width: pic.width,
                height: pic.height,
                density: image::density(Some(path), png),
                stamp: local_file_stamp(path),
                picture: Some(Arc::new(pic)),
                pixels: vec![],
                drawing: None,
                regions: vec![],
                last_used: 0,
            },
        );
        images
            .urls
            .insert(path.to_owned(), path.to_string_lossy().into_owned());
        images.pasted = Some(path.to_owned());
    }
}

impl ImagePool {
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn preview_upload(&mut self, local: &Path, url: &str) {
        let Some(path) = image_path(None, url, true) else {
            return;
        };
        if self.slots.contains_key(&path) {
            return;
        }
        let pending = self.pending_paste.as_ref().filter(|p| p.path == local);
        let (status, picture, pixels) = match self.slots.get(local) {
            Some(ImageSlot::Ready {
                width,
                height,
                density,
                picture,
                pixels,
                ..
            }) => (
                plinth_typeset::ImageStatus::Ready {
                    width: *width,
                    height: *height,
                    density: *density,
                },
                picture.clone(),
                pixels.first().cloned(),
            ),
            Some(ImageSlot::Loading) => {
                let Some(paste) = pending else { return };
                (paste.status, None, paste.thumbnail.clone())
            }
            _ => return,
        };
        if picture.is_none() && pixels.is_none() && pending.is_none() {
            return;
        }
        self.upload = Some(UploadPreview {
            local: local.to_owned(),
            status,
            path,
            url: url.to_owned(),
            picture,
            pixels,
        });
    }

    pub(crate) fn needs_paste_paint(&self) -> bool {
        self.pasted.is_some()
    }

    pub(crate) fn warm_paste(&mut self, targets: &[(PathBuf, (u32, u32))]) {
        let size = |path: &Path| {
            targets
                .iter()
                .find(|(p, s)| p == path && s.0 > 0 && s.1 > 0)
                .map(|(_, s)| *s)
        };
        if let Some(path) = self.pasted.take()
            && let Some((w, h)) = size(&path)
            && let Some(ImageSlot::Ready {
                picture: Some(pic), ..
            }) = self.slots.get(&path)
        {
            self.finish_draw(&path, pic.render(w, h), None);
        }
    }

    pub(crate) fn awaiting_paste(&self, path: &Path) -> bool {
        self.pending_paste.as_ref().is_some_and(|p| p.path == path)
            || self.upload.as_ref().is_some_and(|u| u.path == path)
    }

    /// A preview never satisfies the request for the final display resolution.
    pub(crate) fn preview_pixels(&self, path: &Path) -> Option<&Pixels> {
        if let Some(upload) = self.upload.as_ref().filter(|u| u.path == path) {
            return upload
                .pixels
                .as_deref()
                .or_else(|| match &upload.picture.as_ref()?.source {
                    image::Source::Raster(px) => Some(px),
                    image::Source::Vector(_) => None,
                });
        }
        let pending = self.pending_paste.as_ref().filter(|p| p.path == path)?;
        self.regions_for(path).1.or(pending.thumbnail.as_deref())
    }

    fn recount_loading(&mut self) {
        self.loading_count = self
            .slots
            .values()
            .filter(|slot| matches!(slot, ImageSlot::Loading))
            .count();
    }

    /// 返回当前图片缓存版本号。
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// 记录本帧视口内仍缺少像素等待绘制的图片集合。
    pub(crate) fn set_visible_missing(&mut self, paths: HashSet<PathBuf>) {
        self.visible_missing = paths;
    }

    /// 丢弃已读取的图片并递增版本号（联网设置改变或完全清理缓存时调用）。
    pub(crate) fn forget(&mut self) {
        self.scope = Arc::default();
        self.pasted = None;
        self.pending_paste = None;
        self.upload = None;
        self.slots.clear();
        self.urls.clear();
        self.wiki_candidates.clear();
        self.note_embeds.clear();
        self.loaded.clear();
        self.loaded_since = None;
        self.loading_count = 0;
        self.recent.clear();
        self.recent_bytes = 0;
        self.visible_missing.clear();
        self.version += 1;
        self.paint_rev = self.paint_rev.wrapping_add(1);
    }

    /// 当前图片绘制版本号。
    pub(crate) fn paint_rev(&self) -> u64 {
        self.paint_rev
    }

    /// 是否有刚读好待并入排版的新图片。
    pub(crate) fn has_pending_loaded(&self) -> bool {
        !self.loaded.is_empty()
    }

    /// 切换文档时保留有界数量的最近本地渲染图片供切回时首帧复用，释放内嵌媒体与待刷新队列。
    pub(super) fn reset(&mut self, seed_recent: bool) {
        self.scope = Arc::default();
        self.pasted = None;
        self.pending_paste = None;
        self.upload = None;
        for (path, slot) in self.slots.drain() {
            if self.embedded.contains_key(&path)
                || self.urls.get(&path).is_some_and(|u| u.contains("://"))
            {
                continue;
            }
            let ImageSlot::Ready {
                width,
                height,
                density,
                stamp,
                pixels,
                drawing,
                ..
            } = slot
            else {
                continue;
            };
            if drawing.is_some() {
                continue;
            }
            let existing = self.recent.iter().position(|c| c.path == path);
            if pixels.is_empty() && existing.is_some() {
                // 上一个文档没用到这张图时 `release_unused` 会清空其像素，保留 `recent` 里已有的渲染像素。
                continue;
            }
            let url = self.urls.get(&path).cloned().unwrap_or_default();
            if is_data_image(&url) {
                continue;
            }
            let bytes: usize = pixels.iter().map(|p| p.rgba.len()).sum();
            if bytes > RECENT_IMAGE_BYTES {
                continue;
            }
            if let Some(pos) = existing
                && let Some(old) = self.recent.remove(pos)
            {
                self.recent_bytes = self.recent_bytes.saturating_sub(old.bytes);
            }
            self.recent_bytes += bytes;
            self.recent.push_front(CachedImage {
                path,
                url,
                width,
                height,
                density,
                stamp,
                pixels,
                bytes,
            });
            while self.recent.len() > RECENT_IMAGE_SLOTS || self.recent_bytes > RECENT_IMAGE_BYTES {
                if let Some(evicted) = self.recent.pop_back() {
                    self.recent_bytes = self.recent_bytes.saturating_sub(evicted.bytes);
                } else {
                    break;
                }
            }
        }
        self.urls.clear();
        self.wiki_candidates.clear();
        self.note_embeds.clear();
        self.embedded.clear();
        self.loaded.clear();
        self.loaded_since = None;
        self.loading_count = 0;
        self.visible_missing.clear();
        self.version += 1;
        self.paint_rev = self.paint_rev.wrapping_add(1);
        if seed_recent {
            for cached in &self.recent {
                self.slots.insert(cached.path.clone(), cached.to_slot());
                self.urls.insert(cached.path.clone(), cached.url.clone());
            }
        }
    }

    /// 磁盘上的图片文件发生变化时淘汰对应缓存，避免展示旧像素。
    pub(crate) fn evict_paths(&mut self, rescan: bool, paths: &[PathBuf]) {
        let mut removed = false;
        if rescan {
            if !self.recent.is_empty() {
                self.recent.clear();
                self.recent_bytes = 0;
                removed = true;
            }
            let embedded = &self.embedded;
            let urls = &self.urls;
            let before = self.slots.len();
            self.slots.retain(|path, _| {
                embedded.contains_key(path) || urls.get(path).is_some_and(|u| u.contains("://"))
            });
            removed |= self.slots.len() != before;
        } else {
            for path in paths {
                if let Some(pos) = self.recent.iter().position(|c| &c.path == path)
                    && let Some(old) = self.recent.remove(pos)
                {
                    self.recent_bytes = self.recent_bytes.saturating_sub(old.bytes);
                    removed = true;
                }
                if !self.embedded.contains_key(path) && self.slots.remove(path).is_some() {
                    self.urls.remove(path);
                    removed = true;
                }
            }
        }
        if removed {
            if self
                .pending_paste
                .as_ref()
                .is_some_and(|p| !self.slots.contains_key(&p.path))
            {
                self.pending_paste = None;
            }
            if rescan {
                self.loaded.clear();
                self.loaded_since = None;
            }
            self.recount_loading();
            self.version += 1;
            self.paint_rev = self.paint_rev.wrapping_add(1);
        }
    }

    /// 检查已缓存的本地图片在磁盘上是否发生修改、删除或新建，淘汰变化项以触发重新加载。
    pub(crate) fn evict_changed_local(&mut self) {
        let mut stale = Vec::new();
        for (path, slot) in &self.slots {
            if self.embedded.contains_key(path)
                || is_data_image_path(path)
                || self
                    .urls
                    .get(path)
                    .is_some_and(|u| is_remote(u) || is_data_image(u))
            {
                continue;
            }
            match slot {
                ImageSlot::Ready {
                    stamp: Some(saved), ..
                } => {
                    if local_file_stamp(path).as_ref() != Some(saved) {
                        stale.push(path.clone());
                    }
                }
                ImageSlot::Failed
                    if plinth_backend::fs::metadata(path).is_ok_and(|m| m.is_file()) =>
                {
                    stale.push(path.clone());
                }
                _ => {}
            }
        }
        let mut removed = false;
        let mut i = 0;
        while i < self.recent.len() {
            let entry = &self.recent[i];
            if entry
                .stamp
                .is_some_and(|saved| local_file_stamp(&entry.path) != Some(saved))
            {
                if let Some(old) = self.recent.remove(i) {
                    self.recent_bytes = self.recent_bytes.saturating_sub(old.bytes);
                    removed = true;
                }
            } else {
                i += 1;
            }
        }
        for path in stale {
            if self.slots.remove(&path).is_some() {
                self.urls.remove(&path);
                removed = true;
            }
        }
        if removed {
            self.recount_loading();
            self.version += 1;
            self.paint_rev = self.paint_rev.wrapping_add(1);
        }
    }

    /// 用转换结果里的内嵌媒体替换当前内嵌图片集合。
    pub(super) fn replace_embedded(&mut self, items: HashMap<PathBuf, Arc<[u8]>>) {
        self.embedded = items;
    }

    /// 清空内嵌图片集合。
    pub(super) fn clear_embedded(&mut self) {
        self.embedded.clear();
    }

    /// 释放跨文档保留的近期已渲染图片像素缓存。
    pub(crate) fn clear_recent(&mut self) {
        self.recent.clear();
        self.recent_bytes = 0;
    }

    /// 接收后台读取或探尺寸完成的结果；若加载期间缓存已被作废则忽略，返回是否已应用。
    pub(super) fn finish_load(
        &mut self,
        path: PathBuf,
        result: Result<LoadedImage, String>,
        now: web_time::Instant,
    ) -> bool {
        if !matches!(self.slots.get(&path), Some(ImageSlot::Loading)) {
            return false;
        }
        self.loading_count = self.loading_count.saturating_sub(1);
        let slot = match result {
            Ok(LoadedImage::Probed(dims, stamp)) => ImageSlot::Ready {
                width: dims.width,
                height: dims.height,
                density: dims.density,
                stamp,
                picture: None,
                pixels: Vec::new(),
                drawing: None,
                regions: Vec::new(),
                last_used: 0,
            },
            Ok(LoadedImage::Full(picture, stamp)) => ImageSlot::Ready {
                width: picture.width,
                height: picture.height,
                density: picture.density,
                stamp,
                picture: Some(picture),
                pixels: Vec::new(),
                drawing: None,
                regions: Vec::new(),
                last_used: 0,
            },
            Ok(LoadedImage::RemoteFailed(reason)) => ImageSlot::RemoteFailed(reason),
            Err(_) => ImageSlot::Failed,
        };
        if self.pending_paste.as_ref().is_some_and(|p| p.path == path) {
            if let ImageSlot::Ready { picture, .. } = &slot {
                // An upload can commit before the first local decode completes.
                if let Some(upload) = self.upload.as_mut().filter(|u| u.local == path) {
                    upload.picture.clone_from(picture);
                }
            } else {
                self.pending_paste = None;
            }
        }
        if !matches!(slot, ImageSlot::Ready { .. })
            && self.upload.as_ref().is_some_and(|u| u.path == path)
        {
            self.upload = None;
        }
        self.slots.insert(path.clone(), slot);
        // 之前显示的是失败文案时，块里还没有候选路径，按路径局部重排找不到它。
        if path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|name| self.wiki_candidates.get(name))
            == Some(&path)
        {
            self.version += 1;
        }
        self.loaded.push(path);
        self.loaded_since.get_or_insert(now);
        self.paint_rev = self.paint_rev.wrapping_add(1);
        true
    }

    /// 是否仍有图片处于后台读取中。
    pub(crate) fn has_loading(&self) -> bool {
        self.loading_count > 0
    }

    /// 本批已加载图片是否可以触发重排：全部读取完成，或距离本批首张入队已满合并窗口。
    pub(crate) fn ready_to_relayout(&self, now: web_time::Instant) -> bool {
        !self.loaded.is_empty()
            && (!self.has_loading()
                || self
                    .loaded_since
                    .is_none_or(|t| now.saturating_duration_since(t) >= IMAGE_LOAD_COALESCE))
    }

    /// 若有待合并应用的图片重排，返回应唤醒重绘的时刻。
    pub(crate) fn relayout_due(&self) -> Option<web_time::Instant> {
        if self.loaded.is_empty() {
            return None;
        }
        if !self.has_loading() {
            return Some(self.loaded_since.unwrap_or_else(web_time::Instant::now));
        }
        self.loaded_since.map(|t| t + IMAGE_LOAD_COALESCE)
    }

    /// 同一路径可能已重新加载，旧请求不能写回新槽位。
    pub(super) fn finish_request(
        &mut self,
        path: &Path,
        target: &Arc<ImageTarget>,
        result: Option<(Arc<Picture>, Pixels)>,
    ) -> bool {
        let Some(ImageSlot::Ready { drawing, .. }) = self.slots.get_mut(path) else {
            return false;
        };
        if !drawing.as_ref().is_some_and(|d| Arc::ptr_eq(d, target)) {
            return false;
        }
        *drawing = None;
        // 局部请求只来自可见区，快速滚动离开后不再保留迟到的图块。
        if target.region.is_some() && !self.visible_missing.contains(path) {
            return false;
        }
        let Some((picture, pixels)) = result else {
            self.cancel_draw(path);
            return true;
        };
        self.finish_draw(path, pixels, Some((picture, **target)))
    }

    fn finish_draw(
        &mut self,
        path: &Path,
        drawn: Pixels,
        source: Option<(Arc<Picture>, ImageTarget)>,
    ) -> bool {
        if self.upload.as_ref().is_some_and(|u| u.path == path) {
            self.upload = None;
        }
        if self.pending_paste.as_ref().is_some_and(|p| p.path == path) {
            self.pending_paste = None;
        }
        let was_visible_missing = self.visible_missing.remove(path);
        if let Some(ImageSlot::Ready {
            pixels,
            picture,
            regions,
            last_used,
            ..
        }) = self.slots.get_mut(path)
        {
            if let Some((
                source,
                ImageTarget {
                    size,
                    region: Some([x, y, _, _]),
                },
            )) = source
            {
                *picture = Some(source);
                // 同一路径在上下相邻的两个图片块中可以同时显示首尾两段。
                regions.insert(
                    0,
                    Raster {
                        pixels: drawn,
                        size,
                        origin: (x, y),
                    },
                );
                regions.truncate(2);
            } else {
                let size = (drawn.width, drawn.height);
                pixels.retain(|p| (p.width, p.height) != size);
                pixels.insert(0, Arc::new(drawn));
                pixels.truncate(SIZES);
            }
            self.use_clock = self.use_clock.wrapping_add(1);
            *last_used = self.use_clock;
            if was_visible_missing {
                self.paint_rev = self.paint_rev.wrapping_add(1);
            }
        }
        was_visible_missing
    }

    /// 后台重新读取并绘制失败时清除正在绘制的尺寸记录；若因文件体损坏而读取失败且尚未缓存任何像素，
    /// 转为 [`ImageSlot::Failed`] 避免重复重试。
    pub(super) fn cancel_draw(&mut self, path: &Path) {
        if let Some(slot) = self.slots.get_mut(path)
            && let ImageSlot::Ready {
                pixels, regions, ..
            } = slot
            && pixels.is_empty()
            && regions.is_empty()
        {
            self.visible_missing.remove(path);
            if self.pending_paste.as_ref().is_some_and(|p| p.path == path) {
                self.pending_paste = None;
            }
            if self.upload.as_ref().is_some_and(|u| u.path == path) {
                self.upload = None;
            }
            *slot = ImageSlot::Failed;
            if !self.loaded.iter().any(|p| p == path) {
                self.loaded.push(path.to_path_buf());
            }
            self.loaded_since.get_or_insert_with(web_time::Instant::now);
            self.paint_rev = self.paint_rev.wrapping_add(1);
        }
    }

    /// 排版开始前取出当前图片版本号并按合并/延后策略取出本帧新读好的图片队列。
    pub(crate) fn begin_layout(
        &mut self,
        now: web_time::Instant,
        defer_loaded: bool,
    ) -> (u64, Vec<PathBuf>) {
        if defer_loaded || !self.ready_to_relayout(now) {
            if !self.loaded.is_empty() {
                self.loaded_since.get_or_insert(now);
            }
            return (self.version, Vec::new());
        }
        self.loaded_since = None;
        (self.version, std::mem::take(&mut self.loaded))
    }

    /// 返回供排版器查询尺寸的图片表。
    #[cfg(test)]
    pub(crate) fn as_typeset_map(&self) -> &HashMap<PathBuf, ImageSlot> {
        &self.slots
    }

    /// 查询图片 `path` 在目标物理尺寸 `size` 下已绘制好的像素。
    pub(crate) fn pixels_for(&self, path: &Path, size: (u32, u32)) -> Option<&Arc<Pixels>> {
        match self.slots.get(path) {
            Some(ImageSlot::Ready { pixels, .. }) => {
                pixels.iter().find(|px| (px.width, px.height) == size)
            }
            _ => None,
        }
    }

    /// 大图局部正在生成时，先用缓存的整图填充未覆盖的部分。
    pub(crate) fn regions_for(&self, path: &Path) -> (&[Raster], Option<&Pixels>) {
        if let Some(ImageSlot::Ready {
            regions, picture, ..
        }) = self.slots.get(path)
        {
            let base = picture.as_ref().and_then(|pic| match &pic.source {
                image::Source::Raster(p) => Some(p),
                image::Source::Vector(_) => None,
            });
            (regions, base)
        } else {
            (&[], None)
        }
    }

    /// 图片 `path` 是否为本地文件（右键菜单可提供「在新标签中打开图片」）。
    pub(crate) fn is_local(&self, path: &Path) -> bool {
        !is_data_image_path(path)
            && self
                .urls
                .get(path)
                .is_none_or(|u| !is_remote(u) && !is_data_image(u))
    }

    /// 返回图片 `path` 在文档中写明的原始地址。
    pub(super) fn url_for(&self, path: &Path) -> Option<&str> {
        self.urls.get(path).map(String::as_str)
    }

    /// 供全屏图片查看器读取已缓存的尺寸、源图和首份已绘制像素。
    #[allow(
        clippy::type_complexity,
        reason = "complex generic return type kept as-is for now"
    )]
    pub(crate) fn snapshot_for_viewer(
        &self,
        path: &Path,
    ) -> Option<(u32, u32, u32, Option<Arc<Picture>>, Option<Arc<Pixels>>)> {
        match self.slots.get(path) {
            Some(ImageSlot::Ready {
                width,
                height,
                density,
                picture,
                pixels,
                ..
            }) => Some((
                *width,
                *height,
                *density,
                picture.clone(),
                pixels.first().cloned(),
            )),
            _ => None,
        }
    }

    /// 保留活跃（视口及预取）范围与不超过 [`ACTIVE_DOC_IMAGE_BYTES`] 的已绘制像素，释放多余解码源图与最久未用的离屏像素。
    fn release_unused(&mut self, active: &[PathBuf], wanted: &[PathBuf]) {
        self.use_clock = self.use_clock.wrapping_add(1);
        let now_tick = self.use_clock;
        let mut total_bytes = 0usize;
        let mut evictable: Vec<(u64, PathBuf, usize)> = Vec::new();
        for (path, slot) in &mut self.slots {
            let ImageSlot::Ready {
                picture,
                pixels,
                regions,
                drawing,
                last_used,
                ..
            } = slot
            else {
                continue;
            };
            let is_active = active.contains(path);
            if is_active {
                *last_used = now_tick;
            }
            if !is_active {
                regions.clear();
            } else {
                total_bytes += regions.iter().map(|r| r.pixels.rgba.len()).sum::<usize>();
            }
            if regions.is_empty() && !wanted.contains(path) {
                *picture = None;
            }
            let bytes: usize = pixels.iter().map(|p| p.rgba.len()).sum();
            total_bytes += bytes;
            if !is_active && drawing.is_none() && bytes > 0 {
                evictable.push((*last_used, path.clone(), bytes));
            }
        }
        if total_bytes > ACTIVE_DOC_IMAGE_BYTES {
            evictable.sort_unstable_by_key(|(used, ..)| *used);
            for (_, path, bytes) in evictable {
                if total_bytes <= ACTIVE_DOC_IMAGE_BYTES {
                    break;
                }
                if let Some(ImageSlot::Ready { pixels, .. }) = self.slots.get_mut(&path) {
                    pixels.clear();
                    total_bytes = total_bytes.saturating_sub(bytes);
                }
            }
        }
    }

    #[cfg(test)]
    pub(super) fn is_busy(&self) -> bool {
        self.slots.values().any(|slot| match slot {
            ImageSlot::Loading => true,
            ImageSlot::Ready { drawing, .. } => drawing.is_some(),
            ImageSlot::Failed | ImageSlot::RemoteFailed(_) => false,
        })
    }

    #[cfg(test)]
    pub(crate) fn get(&self, path: &Path) -> Option<&ImageSlot> {
        self.slots.get(path)
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn insert_for_test(&mut self, path: PathBuf, slot: ImageSlot) {
        self.slots.insert(path, slot);
        self.recount_loading();
    }
}

impl App {
    pub(in crate::app) fn remote_image_action(&mut self, index: usize) {
        use plinth_typeset::RemoteImage;

        if !self.markdown_hits_current() {
            self.request_redraw();
            return;
        }
        let Some((_, state)) = self.hits.markdown_remote_images.get(index) else {
            return;
        };
        match state {
            RemoteImage::Blocked => {
                self.open_settings_target(crate::plinth::SettingsTarget::Item(
                    crate::layout::Setting::RemoteImages,
                ));
            }
            RemoteImage::Failed(path, _) if self.config.remote_images_enabled() => {
                // Invalidate just this failed entry. The next layout rechecks the
                // document and network setting before requesting the current URL.
                let images = &mut self.preview.markdown.images;
                if matches!(
                    images.slots.get(path),
                    Some(ImageSlot::Failed | ImageSlot::RemoteFailed(_))
                ) {
                    images.slots.remove(path);
                    images.urls.remove(path);
                    images.version = images.version.wrapping_add(1);
                    self.request_redraw();
                }
            }
            _ => {}
        }
    }

    /// HTML previews load SVG images without resolving any nested file references.
    fn markdown_allows_svg_file_references(&self) -> bool {
        self.editor
            .active()
            .is_none_or(|doc| doc.preview_kind() != Some(PreviewKind::Html))
    }

    /// 请求图片 `path`（文件中写的地址为 `url`）：尚未读取时交给后台仅探测尺寸，网址的图片先下载。
    pub(crate) fn request_markdown_image(&mut self, path: &Path, url: &str) {
        if is_remote(url) && !self.config.remote_images_enabled() {
            return;
        }
        if self.preview.markdown.images.slots.contains_key(path) {
            return;
        }
        let md = &mut self.preview.markdown;
        md.images
            .slots
            .insert(path.to_path_buf(), ImageSlot::Loading);
        md.images.loading_count += 1;
        md.images.urls.insert(path.to_path_buf(), url.to_owned());
        let (sender, proxy, path) = (
            md.sender.clone(),
            self.link.proxy.clone(),
            path.to_path_buf(),
        );
        let scope = Arc::downgrade(&md.images.scope);
        let pasted = md
            .images
            .pending_paste
            .as_ref()
            .is_some_and(|p| p.path == path);
        let probe = self.markdown_image_prober(&path, url);
        let load = move || {
            let result = if pasted {
                let stamp = local_file_stamp(&path);
                image::load(&path).map(|pic| LoadedImage::Full(Arc::new(pic), stamp))
            } else {
                probe()
            };
            if sender.send(Done::Loaded(path, scope, result)).is_ok()
                && let Some(proxy) = proxy
            {
                let _ = proxy.send_event(BackgroundJob::ImageReady.into());
            }
        };
        // 网络图片由 `curl` 下载，最长等待 `REMOTE_TIMEOUT`；
        // 在单独的线程上等待，不占用共用的线程池。
        if is_remote(url) {
            plinth_editor::background::spawn_blocking(load);
        } else {
            plinth_editor::background::spawn(load);
        }
    }

    fn remote_request(&self, url: &str) -> Option<RemoteRequest> {
        is_remote(url).then(|| RemoteRequest {
            url: url.to_owned(),
            scope: if self.config.remote_images_enabled() {
                Arc::downgrade(&self.preview.markdown.images.scope)
            } else {
                Weak::new()
            },
        })
    }

    /// 返回在后台线程上仅探测图片 `path` 尺寸与密度的函数：位图只读文件头，SVG 仍按矢量解析。
    fn markdown_image_prober(
        &self,
        path: &Path,
        url: &str,
    ) -> impl FnOnce() -> Result<LoadedImage, String> + Send + 'static {
        let svg_files = self.markdown_allows_svg_file_references();
        let path = path.to_path_buf();
        let data_url = is_data_image(url).then(|| url.to_owned());
        let remote = self.remote_request(url);
        let embedded = self.preview.markdown.images.embedded.get(&path).cloned();
        move || {
            if let Some(data_url) = data_url.as_deref() {
                let (svg, bytes) = parse_data_image_url(data_url)
                    .ok_or_else(|| "invalid data:image URI".to_owned())?;
                return if svg {
                    let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
                    image::load_svg(text, None, Some(system_glyphs()))
                        .map(|pic| LoadedImage::Full(Arc::new(pic), None))
                } else {
                    image::probe_bytes(&bytes).map(|dims| LoadedImage::Probed(dims, None))
                };
            }
            match (&remote, embedded) {
                (_, Some(bytes)) if image::is_svg(&path) => std::str::from_utf8(&bytes)
                    .map_err(|e| e.to_string())
                    .and_then(|text| image::load_svg(text, None, Some(system_glyphs())))
                    .map(|pic| LoadedImage::Full(Arc::new(pic), None)),
                (_, Some(bytes)) => {
                    image::probe_bytes(&bytes).map(|dims| LoadedImage::Probed(dims, None))
                }
                (Some(request), None) => Ok(request
                    .read(&path, probe_downloaded)
                    .unwrap_or_else(LoadedImage::RemoteFailed)),
                (None, None) if image::is_svg(&path) => {
                    let stamp = local_file_stamp(&path);
                    plinth_backend::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|text| {
                            let base = path.parent().filter(|_| svg_files);
                            image::load_svg(&text, base, Some(system_glyphs()))
                        })
                        .map(|pic| LoadedImage::Full(Arc::new(pic), stamp))
                }
                (None, None) => {
                    let stamp = local_file_stamp(&path);
                    image::probe(&path).map(|dims| LoadedImage::Probed(dims, stamp))
                }
            }
        }
    }

    /// 返回在后台线程上读取并解码图片 `path`（文件中写的地址为 `url`）的函数：文档内嵌的图片
    /// 取内嵌的数据，网址的图片先下载，其余从磁盘读取。
    pub(super) fn markdown_image_reader(
        &self,
        path: &Path,
        url: &str,
    ) -> impl FnOnce() -> Result<Picture, String> + Send + 'static {
        let svg_files = self.markdown_allows_svg_file_references();
        let path = path.to_path_buf();
        let data_url = is_data_image(url).then(|| url.to_owned());
        let remote = self.remote_request(url);
        let embedded = self.preview.markdown.images.embedded.get(&path).cloned();
        move || {
            if let Some(data_url) = data_url.as_deref() {
                let (svg, bytes) = parse_data_image_url(data_url)
                    .ok_or_else(|| "invalid data:image URI".to_owned())?;
                return if svg {
                    let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
                    image::load_svg(text, None, Some(system_glyphs()))
                } else {
                    image::load_bytes(&bytes)
                };
            }
            match (&remote, embedded) {
                (_, Some(bytes)) if image::is_svg(&path) => std::str::from_utf8(&bytes)
                    .map_err(|e| e.to_string())
                    .and_then(|text| image::load_svg(text, None, Some(system_glyphs()))),
                (_, Some(bytes)) => image::load_bytes(&bytes),
                (Some(request), None) => request
                    .read(&path, load_downloaded)
                    .map_err(|e| e.label().to_owned()),
                (None, None) if image::is_svg(&path) => plinth_backend::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| {
                        let base = path.parent().filter(|_| svg_files);
                        image::load_svg(&text, base, Some(system_glyphs()))
                    }),
                (None, None) => image::load(&path),
            }
        }
    }

    /// 请求把图片 `path` 按 `size`（物理像素）绘制：已有该尺寸的像素时不提交。
    ///
    /// 每张图同一时刻只在后台绘制一个尺寸：拖动改变窗口大小时每帧尺寸都不同，正在绘制时不提交，
    /// 当前尺寸完成后界面重绘，届时仍缺的尺寸再提交。解码后的图片已经释放时
    /// （见 [`Self::release_markdown_images`]）先重新读取。
    pub(crate) fn request_markdown_pixels(&mut self, path: &Path, target: ImageTarget) {
        let Some(ImageSlot::Ready {
            picture,
            pixels,
            drawing,
            ..
        }) = self.preview.markdown.images.slots.get_mut(path)
        else {
            return;
        };
        if drawing.is_some()
            || (target.region.is_none()
                && pixels.iter().any(|p| (p.width, p.height) == target.size))
        {
            return;
        }
        let target = Arc::new(target);
        *drawing = Some(Arc::clone(&target));
        let picture = picture.clone();
        let url = self.preview.markdown.images.urls.get(path).cloned();
        let reread = picture.is_none().then(|| {
            let url = url.as_deref().unwrap_or_default();
            (is_remote(url), self.markdown_image_reader(path, url))
        });
        let (sender, proxy, path) = (
            self.preview.markdown.sender.clone(),
            self.link.proxy.clone(),
            path.to_path_buf(),
        );
        let remote = reread.as_ref().is_some_and(|(remote, _)| *remote);
        let draw = move || {
            let picture = match (picture, reread) {
                (Some(picture), _) => Ok(picture),
                (None, Some((_, read))) => read().map(Arc::new),
                (None, None) => Err(String::new()),
            };
            let result = picture.ok().map(|picture| {
                let size = target.size;
                let pixels = match target.region {
                    Some(region) => picture.render_region(size, region),
                    None => picture.render(size.0, size.1),
                };
                (picture, pixels)
            });
            let done = Done::Drawn(path, target, result);
            if sender.send(done).is_ok()
                && let Some(proxy) = proxy
            {
                let _ = proxy.send_event(BackgroundJob::ImageReady.into());
            }
        };
        // 重新读取网址的图片可能要再次下载，与首次读取相同，在单独的线程上等待。
        if remote {
            plinth_editor::background::spawn_blocking(draw);
        } else {
            plinth_editor::background::spawn(draw);
        }
    }

    /// 释放这一帧没有用到的图片数据：`shown` 是这一帧绘制范围内的图片，`wanted` 是其中还缺
    /// 显示大小的像素、已请求绘制的图片。
    ///
    /// 排版只需要图片的宽高，绘制只需要显示大小的像素。不在绘制范围内的图片释放像素和解码后
    /// 的图片；在绘制范围内、像素已经齐全的图片只释放解码后的图片。占用的内存因此只取决于
    /// 屏幕上的图片，与文档中图片的数量无关；图片再次进入绘制范围时重新读取。
    pub(crate) fn release_markdown_images(&mut self, shown: &[PathBuf], wanted: &[PathBuf]) {
        self.preview.markdown.images.release_unused(shown, wanted);
    }

    /// 同步本帧可见与预取图片请求，并释放不再需要的图片缓存。
    pub(crate) fn sync_markdown_image_requests(
        &mut self,
        wanted: Vec<(PathBuf, ImageTarget)>,
        mut active_images: Vec<PathBuf>,
        prefetch_targets: Vec<(PathBuf, (u32, u32))>,
    ) {
        let images = &self.preview.markdown.images;
        if let Some(upload) = &images.upload
            && !images.slots.contains_key(&upload.path)
            && wanted.iter().any(|(p, _)| *p == upload.path)
        {
            self.request_markdown_image(&upload.path.clone(), &upload.url.clone());
        }
        let visible_missing: HashSet<_> = wanted.iter().map(|(path, _)| path.clone()).collect();
        let mut all_missing: Vec<_> = wanted.iter().map(|(path, _)| path.clone()).collect();
        self.preview
            .markdown
            .images
            .set_visible_missing(visible_missing);
        for (path, target) in &wanted {
            self.request_markdown_pixels(path, *target);
        }
        for (path, size) in prefetch_targets {
            if !active_images.contains(&path) {
                active_images.push(path.clone());
            }
            let already_wanted = wanted
                .iter()
                .any(|(wanted_path, wanted_size)| wanted_path == &path && wanted_size.size == size);
            if !already_wanted
                && self
                    .preview
                    .markdown
                    .images
                    .pixels_for(&path, size)
                    .is_none()
            {
                all_missing.push(path.clone());
                self.request_markdown_pixels(&path, ImageTarget::whole(size));
            }
        }
        self.release_markdown_images(&active_images, &all_missing);
    }

    /// 打开或重新解析文档后，按有限时间预算同步探测本地非云端占位位图的文件头尺寸，
    /// 使首帧排版即可拿到真实图片尺寸，消除首次打开时 `0×0` 占位导致的跳动与延迟。
    pub(crate) fn preprobe_markdown_images(&mut self, parsed: &Markdown) {
        let doc_path = self.editor.active().and_then(|d| d.path.as_deref());
        let root = doc_path.and_then(|path| self.editor.workspace.as_ref()?.folder_of(path));
        let md = &self.preview.markdown;
        if md
            .preprobed_key
            .as_ref()
            .is_some_and(|(doc, serial, version, workspace)| {
                *doc == md.session.doc_id
                    && *serial == md.session.parse_serial
                    && *version == md.images.version()
                    && workspace.as_deref() == root
            })
        {
            return;
        }
        let root = root.map(Path::to_path_buf);
        let dark = self.palette.dark;
        let doc_path = doc_path.map(Path::to_path_buf);
        let mut urls = Vec::new();
        if parsed.render_index.images > 0 {
            collect_inline_images(&parsed.blocks, dark, &mut urls);
        }
        let mut notes = HashMap::new();
        if urls
            .iter()
            .any(|(url, wiki)| *wiki && wiki_embed_name(url).is_some())
        {
            self.ensure_note_links();
            urls.retain(|(url, wiki)| {
                if *wiki && let Some(name) = wiki_embed_name(url) {
                    notes
                        .entry(url.clone())
                        .or_insert_with(|| self.note_embed(name));
                    return false;
                }
                true
            });
        }
        let candidates = wiki_candidates(&urls, doc_path.as_deref(), root.as_deref());
        let md = &mut self.preview.markdown;
        let images = &mut md.images;
        if images.wiki_candidates != candidates || images.note_embeds != notes {
            images.note_embeds = notes;
            images.wiki_candidates = candidates;
            // 增删同名引用也会改变未编辑的 Wiki 块，不能沿用其旧排版。
            images.version += 1;
        }
        md.preprobed_key = Some((
            md.session.doc_id,
            md.session.parse_serial,
            images.version(),
            root,
        ));
        if urls.is_empty() {
            return;
        }

        let deadline = web_time::Instant::now() + PREPROBE_BUDGET;
        let mut seen = HashSet::new();
        for (url, _) in urls {
            if is_remote(&url) || is_data_image(&url) {
                continue;
            }
            let Some(path) = image_path(doc_path.as_deref(), &url, false) else {
                continue;
            };
            if !seen.insert(path.clone()) || image::is_svg(&path) {
                continue;
            }
            {
                let images = &self.preview.markdown.images;
                if images.slots.contains_key(&path) || images.embedded.contains_key(&path) {
                    continue;
                }
            }
            let slot = match plinth_backend::fs::metadata(&path) {
                Ok(meta) if !meta.is_file() => Some(ImageSlot::Failed),
                Ok(meta) if !meta.cloud_placeholder => {
                    let stamp = Some((meta.len, meta.modified));
                    match image::probe(&path) {
                        Ok(dims) => Some(ImageSlot::Ready {
                            width: dims.width,
                            height: dims.height,
                            density: dims.density,
                            stamp,
                            picture: None,
                            pixels: Vec::new(),
                            drawing: None,
                            regions: Vec::new(),
                            last_used: 0,
                        }),
                        Err(_) => Some(ImageSlot::Failed),
                    }
                }
                Ok(_) => None,
                Err(_) => Some(ImageSlot::Failed),
            };
            if let Some(slot) = slot {
                let images = &mut self.preview.markdown.images;
                images.slots.insert(path.clone(), slot);
                images.urls.insert(path, url);
            }
            if web_time::Instant::now() >= deadline {
                break;
            }
        }
    }

    /// 首次绘制当前文档的 Markdown 预览前，同步并行解码首屏可见的本地/内联/内嵌图片（至多 4 张），
    /// 避免第一次打开文档时第一帧图片区域出现空白。
    pub(crate) fn warm_first_paint_markdown_images(&mut self, targets: Vec<(PathBuf, (u32, u32))>) {
        if targets.is_empty() {
            return;
        }
        let mut unique: Vec<(PathBuf, (u32, u32))> = Vec::new();
        for (path, size) in targets {
            if size.0 == 0 || size.1 == 0 {
                continue;
            }
            if unique.iter().any(|(p, _)| p == &path) {
                continue;
            }
            let ready_missing = matches!(
                self.preview.markdown.images.slots.get(&path),
                Some(ImageSlot::Ready { pixels, drawing, .. })
                    if drawing.is_none() && !pixels.iter().any(|p| (p.width, p.height) == size)
            );
            if !ready_missing || self.preview.markdown.images.awaiting_paste(&path) {
                continue;
            }
            let url = self
                .preview
                .markdown
                .images
                .urls
                .get(&path)
                .map(String::as_str)
                .unwrap_or_default();
            if is_remote(url) {
                continue;
            }
            let resident = is_data_image(url)
                || self.preview.markdown.images.embedded.contains_key(&path)
                || plinth_backend::fs::metadata(&path)
                    .is_ok_and(|meta| meta.is_file() && !meta.cloud_placeholder);
            if !resident {
                continue;
            }
            unique.push((path, size));
            if unique.len() >= FIRST_PAINT_WARM_MAX {
                break;
            }
        }
        if unique.is_empty() {
            return;
        }

        enum SourceJob {
            Picture(Arc<Picture>),
            Read(Box<dyn FnOnce() -> Result<Picture, String> + Send>),
        }
        let jobs: Vec<(PathBuf, (u32, u32), SourceJob)> = unique
            .into_iter()
            .map(|(path, size)| {
                let pic = match self.preview.markdown.images.slots.get(&path) {
                    Some(ImageSlot::Ready { picture, .. }) => picture.clone(),
                    _ => None,
                };
                let job = if let Some(picture) = pic {
                    SourceJob::Picture(picture)
                } else {
                    let url = self
                        .preview
                        .markdown
                        .images
                        .urls
                        .get(&path)
                        .cloned()
                        .unwrap_or_default();
                    SourceJob::Read(Box::new(self.markdown_image_reader(&path, &url)))
                };
                (path, size, job)
            })
            .collect();

        let render_job = |(path, size, job): (PathBuf, (u32, u32), SourceJob)| {
            let res = match job {
                SourceJob::Picture(picture) => Ok(picture.render(size.0, size.1)),
                SourceJob::Read(read) => read().map(|pic| pic.render(size.0, size.1)),
            };
            (path, size, res)
        };

        let results: Vec<_> = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                if jobs.len() == 1 {
                    jobs.into_iter().map(render_job).collect()
                } else {
                    std::thread::scope(|scope| {
                        let handles: Vec<_> = jobs
                            .into_iter()
                            .map(|item| scope.spawn(move || render_job(item)))
                            .collect();
                        handles.into_iter().filter_map(|h| h.join().ok()).collect()
                    })
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                jobs.into_iter().map(render_job).collect()
            }
        };

        let mut warmed_any = false;
        for (path, _, res) in results {
            match res {
                Ok(pixels) => {
                    self.preview
                        .markdown
                        .images
                        .finish_draw(&path, pixels, None);
                    warmed_any = true;
                }
                Err(_) => {
                    self.preview.markdown.images.cancel_draw(&path);
                }
            }
        }
        if warmed_any {
            let images = &mut self.preview.markdown.images;
            images.paint_rev = images.paint_rev.wrapping_add(1);
        }
    }

    /// 排版前取出图片缓存版本号与待应用的新加载图片列表：输入期间延后应用，未引用的图片直接跳过重排。
    pub(crate) fn begin_markdown_layout(
        &mut self,
        width: f32,
        current_rev: Option<u64>,
        live_key: Option<&plinth_richtext::LayoutLiveKey>,
    ) -> (u64, Vec<PathBuf>) {
        let md = &mut self.preview.markdown;
        let defer_loaded = md.session.layout.as_ref().is_some_and(|l| {
            l.key.width == width && !l.pending() && l.is_typing_update(current_rev, live_key)
        });
        let (version, mut loaded) = md
            .images
            .begin_layout(web_time::Instant::now(), defer_loaded);
        if !loaded.is_empty()
            && md
                .session
                .layout
                .as_ref()
                .is_some_and(|l| !l.uses_any_image(&loaded))
        {
            loaded.clear();
        }
        (version, loaded)
    }
}

/// 先沿用文档相对路径。只有含目录的 Wiki 才允许在当前工作区根下精确再试一次。
fn root_candidate(root: &Path, url: &str) -> Option<PathBuf> {
    let decoded = super::links::percent_decode(url).replace('\\', "/");
    if !decoded.contains('/')
        || decoded.contains([':', '?', '#', '\0'])
        || decoded
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
    {
        return None;
    }
    Some(root.join(decoded))
}

fn wiki_has_directory(url: &str) -> bool {
    url.contains(['/', '\\'])
        || (url.contains('%') && super::links::percent_decode(url).contains(['/', '\\']))
}

/// 短名只在文内已有路径里匹配，重复引用同一文件不算重名。
fn wiki_candidates(
    urls: &[(String, bool)],
    doc: Option<&Path>,
    root: Option<&Path>,
) -> HashMap<String, PathBuf> {
    let names: HashSet<_> = urls
        .iter()
        .filter(|(url, wiki)| *wiki && !url.contains([':', '?', '#']) && !wiki_has_directory(url))
        .map(|(url, _)| url.as_str())
        .collect();
    let mut unique = HashMap::new();
    if let Some(root) = root.filter(|root| Some(*root) != doc.and_then(Path::parent)) {
        for (url, wiki) in urls {
            if *wiki && let Some(path) = root_candidate(root, url) {
                unique.insert(url.clone(), path);
            }
        }
    }
    if names.is_empty() {
        return unique;
    }
    let mut ambiguous = HashSet::new();
    for (url, _) in urls {
        if !url.contains(['/', '\\']) || is_data_image(url) || is_remote(url) {
            continue;
        }
        let Some(path) = local_target(doc, url) else {
            continue;
        };
        let Some(name) = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| names.contains(*s))
        else {
            continue;
        };
        if doc.and_then(Path::parent) == path.parent() {
            continue;
        }
        if let Some(old) = unique.get(name) {
            if old != &path {
                ambiguous.insert(name.to_owned());
            }
        } else {
            unique.insert(name.to_owned(), path);
        }
    }
    unique.retain(|name, _| !ambiguous.contains(name));
    unique
}

/// 递归提取 Markdown AST 中所有行内图片地址（匹配当前深浅主题的 `<picture>` 来源）。
fn collect_inline_images(
    blocks: &[plinth_preview::markdown::Block],
    dark: bool,
    urls: &mut Vec<(String, bool)>,
) {
    use plinth_preview::markdown::Block;

    let push_inline = |inline: &plinth_preview::markdown::Inline, out: &mut Vec<(String, bool)>| {
        for img in &inline.images {
            let url = match &img.dark {
                Some(d) if dark => d,
                _ => &img.url,
            };
            if !url.is_empty() {
                out.push((url.clone(), img.wiki));
            }
        }
    };

    for block in blocks {
        match block {
            Block::Paragraph(inline) | Block::Heading(_, inline) => push_inline(inline, urls),
            Block::Table(_, rows, _) => {
                for row in rows {
                    for cell in row {
                        push_inline(cell, urls);
                    }
                }
            }
            Block::Quote(_, inner) | Block::Footnote(_, inner) => {
                collect_inline_images(inner, dark, urls);
            }
            Block::List(_, items) => {
                for item in items {
                    collect_inline_images(&item.blocks, dark, urls);
                }
            }
            Block::Details {
                summary, blocks, ..
            } => {
                push_inline(summary, urls);
                collect_inline_images(blocks, dark, urls);
            }
            Block::Code { .. } | Block::Math(..) | Block::Rule(_) => {}
        }
    }
}

/// 网址图片的下载缓存目录，文件名为网址的哈希。
const REMOTE_CACHE: &str = "plinth-markdown-images";

/// 探测远端下载图片是否为 SVG 时检查的前缀长度（字节）。
const SVG_SNIFF_BYTES: usize = 4096;

/// `url` 是否为需要联网的地址。
fn is_remote(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

const DATA_IMAGE_KEY_PREFIX: &str = "data-image://";
const MAX_DATA_IMAGE_BYTES: usize = 20_000_000;

fn is_data_image_path(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|s| s.starts_with(DATA_IMAGE_KEY_PREFIX))
}

fn is_data_image(url: &str) -> bool {
    url.get(..11)
        .is_some_and(|p| p.eq_ignore_ascii_case("data:image/"))
}

fn data_image_svg_tag(url: &str) -> Option<bool> {
    let comma = url.find(',')?;
    let meta = url.get(5..comma)?;
    let mime = meta.split(';').next()?.trim();
    if mime.eq_ignore_ascii_case("image/svg+xml") {
        Some(true)
    } else if mime.eq_ignore_ascii_case("image/png")
        || mime.eq_ignore_ascii_case("image/jpeg")
        || mime.eq_ignore_ascii_case("image/jpg")
        || mime.eq_ignore_ascii_case("image/gif")
        || mime.eq_ignore_ascii_case("image/webp")
    {
        Some(false)
    } else {
        None
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() || !clean.len().is_multiple_of(4) {
        return None;
    }
    let out_cap = (clean.len() / 4) * 3;
    if out_cap > MAX_DATA_IMAGE_BYTES {
        return None;
    }
    let mut out = Vec::with_capacity(out_cap);
    for (idx, chunk) in clean.as_chunks::<4>().0.iter().enumerate() {
        let last = idx + 1 == clean.len() / 4;
        let b0 = val(chunk[0])?;
        let b1 = val(chunk[1])?;
        out.push((b0 << 2) | (b1 >> 4));
        if chunk[2] == b'=' {
            if !last || chunk[3] != b'=' {
                return None;
            }
            break;
        }
        let b2 = val(chunk[2])?;
        out.push((b1 << 4) | (b2 >> 2));
        if chunk[3] == b'=' {
            if !last {
                return None;
            }
            break;
        }
        let b3 = val(chunk[3])?;
        out.push((b2 << 6) | b3);
    }
    Some(out)
}

pub(crate) fn parse_data_image_url(url: &str) -> Option<(bool, Vec<u8>)> {
    if !is_data_image(url) {
        return None;
    }
    let comma = url.find(',')?;
    let is_svg = data_image_svg_tag(url)?;
    let meta = url.get(5..comma)?;
    let is_base64 = meta
        .split(';')
        .skip(1)
        .any(|p| p.trim().eq_ignore_ascii_case("base64"));
    let payload = &url[comma + 1..];
    if is_base64 {
        let bytes = decode_base64(payload)?;
        Some((is_svg, bytes))
    } else if is_svg && payload.len() <= MAX_DATA_IMAGE_BYTES {
        let decoded = percent_decode(payload);
        Some((true, decoded.into_bytes()))
    } else {
        None
    }
}

fn local_file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = plinth_backend::fs::metadata(path).ok()?;
    meta.is_file().then_some((meta.len, meta.modified))
}

/// 返回文档 `doc`（未保存过的文档为 `None`）中图片地址 `url` 对应的文件：本地图片见
/// [`local_target`]；网址的图片为下载的缓存文件，`remote` 为假（不允许联网）时返回 `None`；
/// `data:image/...` 内联图片映射到虚拟缓存键。
pub(crate) fn image_path(doc: Option<&Path>, url: &str, remote: bool) -> Option<PathBuf> {
    if is_data_image(url) {
        let is_svg = data_image_svg_tag(url)?;
        let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        let ext = if is_svg { "svg" } else { "png" };
        return Some(PathBuf::from(format!(
            "{DATA_IMAGE_KEY_PREFIX}{hash:016x}.{ext}"
        )));
    }
    if is_remote(url) {
        // FNV-1a：同一网址在每次启动时都映射到同一个文件，已下载的图片无需重新下载。
        let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        // 扩展名统一按位图写，读取时按内容判断真实格式。
        return remote
            .then(|| plinth_config::files::cache_dir().or_else(plinth_config::files::runtime_dir))
            .flatten()
            .map(|base| base.join(REMOTE_CACHE).join(format!("{hash:016x}.png")));
    }
    local_target(doc, url)
}

struct RemoteRequest {
    url: String,
    scope: Weak<()>,
}

impl RemoteRequest {
    /// Reuse a cache entry only if the caller can actually read it. A stale error
    /// page or truncated raster gets one fresh attempt, including at decode time.
    fn read<T>(
        &self,
        path: &Path,
        read: impl Fn(&Path) -> Result<T, String>,
    ) -> Result<T, RemoteImageFailure> {
        remote_cache::read(self, path, read)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(in crate::app) use remote_cache::{CACHE_AGE, clean_cache};

#[cfg(not(target_arch = "wasm32"))]
mod remote_cache {
    use super::{RemoteImageFailure, RemoteRequest};
    use std::path::Path;

    /// 下载一张图片的最长等待时间（秒）。
    const REMOTE_TIMEOUT_SECS: u64 = 20;

    /// 单张图片的最大下载大小（字节，20 MB）。
    const REMOTE_MAX_BYTES: u64 = 20_000_000;

    /// 缓存图片的最长未使用时间（30 天），超过时删除。
    pub(in crate::app) const CACHE_AGE: std::time::Duration =
        std::time::Duration::from_secs(30 * 24 * 3600);

    /// 缓存目录占用的磁盘上限（字节），200 MB。
    const CACHE_MAX: u64 = 200 * 1024 * 1024;

    pub(super) fn read<T>(
        req: &RemoteRequest,
        path: &Path,
        read: impl Fn(&Path) -> Result<T, String>,
    ) -> Result<T, RemoteImageFailure> {
        let check = || {
            (req.scope.strong_count() > 0)
                .then_some(())
                .ok_or(RemoteImageFailure::Invalid)
        };
        check()?;
        cached_remote_image(
            path,
            |file| {
                check().map_err(|error| error.label().to_owned())?;
                read(file)
            },
            |part| {
                check()?;
                crate::web::image::fetch(
                    &req.url,
                    part,
                    REMOTE_MAX_BYTES,
                    std::time::Duration::from_secs(REMOTE_TIMEOUT_SECS),
                )
            },
        )
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "Only the private local image cache is accessed"
    )]
    pub(super) fn cached_remote_image<T>(
        path: &Path,
        read: impl Fn(&Path) -> Result<T, String>,
        fetch: impl FnOnce(&Path) -> Result<(), RemoteImageFailure>,
    ) -> Result<T, RemoteImageFailure> {
        let dir = path.parent().ok_or(RemoteImageFailure::Cache)?;
        plinth_config::files::ensure_private_dir(dir).map_err(|_| RemoteImageFailure::Cache)?;
        static CLEANED: std::sync::Once = std::sync::Once::new();
        CLEANED.call_once(|| clean_cache(dir, web_time::SystemTime::now()));
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= REMOTE_MAX_BYTES)
            && let Ok(value) = read(path)
        {
            if let Ok(file) = std::fs::File::options().write(true).open(path) {
                let _ = file.set_modified(std::time::SystemTime::now());
            }
            return Ok(value);
        }
        static PART_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = PART_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let part = path.with_extension(format!("part{}-{seq}", std::process::id()));
        // fetch_public_to_file creates its own file exclusively and owns cleanup
        // until success. Never remove another request's partial file on failure.
        fetch(&part)?;
        let result = read(&part)
            .map_err(|_| RemoteImageFailure::Invalid)
            .and_then(|value| {
                plinth_config::files::replace_file(&part, path)
                    .map_err(|_| RemoteImageFailure::Cache)?;
                Ok(value)
            });
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        result
    }

    /// 删除 `dir` 中超过 [`CACHE_AGE`] 未使用的图片，以及超过一小时未下载完成的临时文件；
    /// 剩余文件超过 [`CACHE_MAX`] 时从最久未使用的开始删除。
    #[allow(
        clippy::disallowed_methods,
        reason = "local-only: image cache lives on the local machine"
    )]
    pub(in crate::app) fn clean_cache(dir: &Path, now: web_time::SystemTime) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut kept = Vec::new();
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let path = entry.path();
            let age = meta
                .modified()
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .unwrap_or_default();
            let partial = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.starts_with("part"));
            let stale = if partial {
                age > std::time::Duration::from_secs(3600)
            } else {
                age > CACHE_AGE
            };
            if stale {
                let _ = std::fs::remove_file(&path);
            } else if !partial {
                kept.push((age, meta.len(), path));
            }
        }
        let mut total: u64 = kept.iter().map(|k| k.1).sum();
        // 最久未使用的排在前面。
        kept.sort_by_key(|k| std::cmp::Reverse(k.0));
        for (_, len, path) in kept {
            if total <= CACHE_MAX {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total -= len;
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod remote_cache {
    use super::{RemoteImageFailure, RemoteRequest};
    use std::path::Path;

    pub(super) fn read<T>(
        req: &RemoteRequest,
        path: &Path,
        read: impl Fn(&Path) -> Result<T, String>,
    ) -> Result<T, RemoteImageFailure> {
        let _ = (&req.url, &req.scope, path, read);
        Err(RemoteImageFailure::Network)
    }
}

/// 判断下载文件头是否为 SVG（不区分大小写，要求 `<svg` 后紧跟空白、`>` 或 `/`，并排除二进制文件头）。
pub(super) fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(SVG_SNIFF_BYTES)];
    if head.is_empty() || head.contains(&0) {
        return false;
    }
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    if head.starts_with(b"\x89PNG\r\n\x1a\n")
        || head.starts_with(b"\xFF\xD8\xFF")
        || head.starts_with(b"GIF87a")
        || head.starts_with(b"GIF89a")
        || (head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP")
    {
        return false;
    }
    head.windows(5).any(|w| {
        w[0] == b'<'
            && w[1].eq_ignore_ascii_case(&b's')
            && w[2].eq_ignore_ascii_case(&b'v')
            && w[3].eq_ignore_ascii_case(&b'g')
            && matches!(w[4], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
    })
}

/// 探测下载的图片：前缀含 `<svg` 标签时按 SVG 解析，否则仅通过文件头探测位图尺寸。
fn probe_downloaded(path: &Path) -> Result<LoadedImage, String> {
    let opened = plinth_backend::fs::open(path, SVG_SNIFF_BYTES).map_err(|e| e.to_string())?;
    if looks_like_svg(&opened.head) {
        let text = plinth_backend::fs::read_to_string(path).map_err(|e| e.to_string())?;
        return image::load_svg(&text, None, Some(system_glyphs()))
            .map(|pic| LoadedImage::Full(Arc::new(pic), None));
    }
    // Both a temporary file and the final cache key have synthetic extensions.
    // Sniff bytes, falling back to the complete file for long JPEG headers.
    let dims = image::probe_bytes(&opened.head).or_else(|err| {
        if opened.metadata.len <= opened.head.len() as u64 {
            return Err(err);
        }
        let bytes = plinth_backend::fs::read(path).map_err(|e| e.to_string())?;
        image::probe_bytes(&bytes)
    })?;
    Ok(LoadedImage::Probed(dims, None))
}

/// 读取下载的图片：内容为 SVG（徽章多为 SVG）时按 SVG 读取，否则按位图读取。
///
/// SVG 中的文字（徽章上的字）用系统字体绘制，与直接预览 SVG 文件时相同。
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: image cache lives on the local machine"
)]
pub(super) fn load_downloaded(path: &Path) -> Result<Picture, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if looks_like_svg(&bytes) {
        let text = String::from_utf8_lossy(&bytes);
        return image::load_svg(&text, None, Some(system_glyphs()));
    }
    image::load_bytes(&bytes)
}

impl plinth_typeset::ImageMetrics for ImagePool {
    fn remote_placeholder(
        &self,
        url: &str,
        path: Option<&Path>,
    ) -> Option<plinth_typeset::RemoteImage> {
        use plinth_typeset::RemoteImage;
        if !is_remote(url) {
            return None;
        }
        if self
            .upload
            .as_ref()
            .is_some_and(|u| Some(u.path.as_path()) == path && u.url == url)
        {
            return None;
        }
        let Some(path) = path else {
            return Some(RemoteImage::Blocked);
        };
        match self.slots.get(path) {
            None | Some(ImageSlot::Loading) => Some(RemoteImage::Loading(path.to_owned())),
            Some(ImageSlot::Failed) => Some(RemoteImage::Failed(
                path.to_owned(),
                RemoteImageFailure::Invalid,
            )),
            Some(ImageSlot::RemoteFailed(reason)) => {
                Some(RemoteImage::Failed(path.to_owned(), *reason))
            }
            Some(ImageSlot::Ready { .. }) => None,
        }
    }

    fn note_embed(&self, url: &str) -> Option<&plinth_typeset::NoteEmbed> {
        self.note_embeds.get(url)
    }
    fn wiki_image_fallback(&self, name: &str) -> Option<&Path> {
        let path = self.wiki_candidates.get(name)?;
        // 完整路径不依赖文内其他图片，在排版到该引用时才异步请求。
        if wiki_has_directory(name) {
            return Some(path);
        }
        (self.is_local(path)
            && !self.embedded.contains_key(path)
            && matches!(self.slots.get(path), Some(ImageSlot::Ready { .. })))
        .then_some(path.as_path())
    }

    fn image_status(&self, path: &Path) -> Option<plinth_typeset::ImageStatus> {
        if let Some(p) = self.pending_paste.as_ref().filter(|p| p.path == path)
            && matches!(self.slots.get(path), Some(ImageSlot::Loading))
        {
            return Some(p.status);
        }
        if let Some(u) = self.upload.as_ref().filter(|u| u.path == path)
            && matches!(self.slots.get(path), None | Some(ImageSlot::Loading))
        {
            return Some(u.status);
        }
        self.slots.get(path).map(|slot| match slot {
            ImageSlot::Loading => plinth_typeset::ImageStatus::Loading,
            ImageSlot::Ready {
                width,
                height,
                density,
                ..
            } => plinth_typeset::ImageStatus::Ready {
                width: *width,
                height: *height,
                density: *density,
            },
            ImageSlot::Failed | ImageSlot::RemoteFailed(_) => plinth_typeset::ImageStatus::Failed,
        })
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod cache_tests {
    use super::*;

    #[test]
    fn remote_images_queued_reads_expire_when_the_pool_is_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.png");
        std::fs::write(
            &path,
            plinth_editor::paste::encode_png(2, 3, &[84; 24]).unwrap(),
        )
        .unwrap();
        let mut pool = ImagePool::default();
        let request = RemoteRequest {
            url: "https://example.invalid/stale.png".to_owned(),
            scope: Arc::downgrade(&pool.scope),
        };
        assert!(request.read(&path, probe_downloaded).is_ok());
        pool.forget();
        assert!(request.read(&path, probe_downloaded).is_err());
        let current = RemoteRequest {
            scope: Arc::downgrade(&pool.scope),
            ..request
        };
        pool.reset(false);
        assert!(current.read(&path, load_downloaded).is_err());
    }

    #[test]
    fn remote_images_repair_corrupt_cache_and_reject_invalid_responses() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.png");
        let invalid = b"<html>temporarily unavailable</html>";
        std::fs::write(&path, invalid).unwrap();
        let png = plinth_editor::paste::encode_png(2, 3, &[84; 24]).unwrap();
        use super::remote_cache::cached_remote_image;
        let loaded = cached_remote_image(&path, probe_downloaded, |part| {
            std::fs::write(part, &png).unwrap();
            Ok(())
        })
        .unwrap();
        assert!(matches!(loaded, LoadedImage::Probed(d, _) if d.width == 2 && d.height == 3));
        assert_eq!(std::fs::read(&path).unwrap(), png);
        cached_remote_image(&path, load_downloaded, |_| {
            panic!("valid cache must not fetch")
        })
        .unwrap();
        // A readable header does not imply a decodable body.
        let data = png.windows(4).position(|chunk| chunk == b"IDAT").unwrap();
        std::fs::write(&path, &png[..data + 5]).unwrap();
        assert!(probe_downloaded(&path).is_ok());
        assert!(load_downloaded(&path).is_err());
        cached_remote_image(&path, load_downloaded, |part| {
            std::fs::write(part, &png).unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), png);
        std::fs::write(&path, invalid).unwrap();
        assert!(
            cached_remote_image(&path, probe_downloaded, |part| {
                std::fs::write(part, b"error page").unwrap();
                Ok(())
            })
            .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), invalid);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
