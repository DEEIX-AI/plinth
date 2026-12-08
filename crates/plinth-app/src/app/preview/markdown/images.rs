//! Markdown 预览中的图片：后台读取与解码、按显示大小绘制，以及释放屏幕之外的图片数据。

use std::collections::VecDeque;

use super::*;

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
        /// 解码后的图片；不再需要绘制时释放，为 `None`，需要绘制时重新读取。
        picture: Option<Arc<Picture>>,
        /// 按显示大小绘制的像素。
        pixels: Vec<Arc<Pixels>>,
        /// 正在后台绘制的大小（物理像素）。
        drawing: Vec<(u32, u32)>,
    },
    /// 无法读取（文件不存在或格式不支持）：显示替代文字。
    Failed,
}

/// 切换文档时最多保留的本地图片缓存数量与渲染像素总字节上限。
const RECENT_IMAGE_SLOTS: usize = 12;
const RECENT_IMAGE_BYTES: usize = 32 * 1024 * 1024;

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
    pixels: Vec<Arc<Pixels>>,
    bytes: usize,
}

impl CachedImage {
    fn to_slot(&self) -> ImageSlot {
        ImageSlot::Ready {
            width: self.width,
            height: self.height,
            density: self.density,
            picture: None,
            pixels: self.pixels.clone(),
            drawing: Vec::new(),
        }
    }
}

/// Markdown 预览的图片缓存池：统一管理图片槽位、原始地址、内嵌媒体和失效版本。
#[derive(Default)]
pub(crate) struct ImagePool {
    /// 用到的图片，键为解析后的本地路径。
    slots: HashMap<PathBuf, ImageSlot>,
    /// 各图片在文件中写的地址，键同 `slots`：解码后的图片释放之后据此重新读取。
    urls: HashMap<PathBuf, String>,
    /// docx / EPUB 包中的内嵌图片内容，读取时直接取这里的数据，不读磁盘。
    embedded: HashMap<PathBuf, Arc<[u8]>>,
    /// 刚读取完成（或读取失败）的图片：只重排用到这些图片的块，无需整份重排。
    loaded: Vec<PathBuf>,
    /// 最近访问文档中已按显示尺寸渲染好的本地图片，用于文档来回切换时首帧直接复用。
    recent: VecDeque<CachedImage>,
    /// `recent` 中已渲染像素的总字节数。
    recent_bytes: usize,
    /// 图片全部作废的计数：联网设置改变或切换文档时递增，触发整份重排。
    version: u64,
}

impl ImagePool {
    /// 丢弃已读取的图片并递增版本号（联网设置改变或完全清理缓存时调用）。
    pub(crate) fn forget(&mut self) {
        self.slots.clear();
        self.urls.clear();
        self.recent.clear();
        self.recent_bytes = 0;
        self.version += 1;
    }

    /// 切换文档时保留有界数量的最近本地渲染图片供切回时首帧复用，释放内嵌媒体与待刷新队列。
    pub(super) fn reset(&mut self, seed_recent: bool) {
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
                pixels,
                drawing,
                ..
            } = slot
            else {
                continue;
            };
            if !drawing.is_empty() {
                continue;
            }
            let existing = self.recent.iter().position(|c| c.path == path);
            if pixels.is_empty() && existing.is_some() {
                // 上一个文档没用到这张图时 `release_unused` 会清空其像素，保留 `recent` 里已有的渲染像素。
                continue;
            }
            let url = self.urls.get(&path).cloned().unwrap_or_default();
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
        self.embedded.clear();
        self.loaded.clear();
        self.version += 1;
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
            self.version += 1;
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

    /// 接收后台读取完成的结果；若加载期间缓存已被作废则忽略，返回是否已应用。
    pub(super) fn finish_load(
        &mut self,
        path: PathBuf,
        result: Result<Arc<Picture>, String>,
    ) -> bool {
        if !matches!(self.slots.get(&path), Some(ImageSlot::Loading)) {
            return false;
        }
        let slot = match result {
            Ok(picture) => ImageSlot::Ready {
                width: picture.width,
                height: picture.height,
                density: picture.density,
                picture: Some(picture),
                pixels: Vec::new(),
                drawing: Vec::new(),
            },
            Err(_) => ImageSlot::Failed,
        };
        self.slots.insert(path.clone(), slot);
        self.loaded.push(path);
        true
    }

    /// 接收后台按目标尺寸绘制完成的像素缓存。
    pub(super) fn finish_draw(&mut self, path: &Path, drawn: Arc<Pixels>) {
        if let Some(ImageSlot::Ready {
            pixels, drawing, ..
        }) = self.slots.get_mut(path)
        {
            let size = (drawn.width, drawn.height);
            drawing.retain(|&d| d != size);
            pixels.retain(|p| (p.width, p.height) != size);
            pixels.insert(0, drawn);
            pixels.truncate(SIZES);
        }
    }

    /// 后台重新读取并绘制失败时清除正在绘制的尺寸记录。
    pub(super) fn cancel_draw(&mut self, path: &Path, size: (u32, u32)) {
        if let Some(ImageSlot::Ready { drawing, .. }) = self.slots.get_mut(path) {
            drawing.retain(|&d| d != size);
        }
    }

    /// 排版开始前取出当前图片版本号并清空本帧新读好的图片队列。
    pub(crate) fn begin_layout(&mut self) -> (u64, Vec<PathBuf>) {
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

    /// 图片 `path` 是否为本地文件（右键菜单可提供「在新标签中打开图片」）。
    pub(crate) fn is_local(&self, path: &Path) -> bool {
        self.urls.get(path).is_none_or(|u| !u.contains("://"))
    }

    /// 返回图片 `path` 在文档中写明的原始地址。
    pub(super) fn url_for(&self, path: &Path) -> Option<&str> {
        self.urls.get(path).map(String::as_str)
    }

    /// 供全屏图片查看器读取已缓存的尺寸、源图和首份已绘制像素。
    #[allow(clippy::type_complexity)]
    pub(super) fn snapshot_for_viewer(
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

    /// 释放这一帧未使用的像素与解码图，内存占用仅与屏幕可见图片相关。
    fn release_unused(&mut self, shown: &[PathBuf], wanted: &[PathBuf]) {
        for (path, slot) in &mut self.slots {
            let ImageSlot::Ready {
                picture,
                pixels,
                drawing,
                ..
            } = slot
            else {
                continue;
            };
            // 正在后台绘制的图片保持不变：绘制的结果仍然要采用。
            if !drawing.is_empty() {
                continue;
            }
            if !shown.contains(path) {
                pixels.clear();
                *picture = None;
            } else if !wanted.contains(path) {
                *picture = None;
            }
        }
    }

    #[cfg(test)]
    pub(super) fn is_busy(&self) -> bool {
        self.slots.values().any(|slot| match slot {
            ImageSlot::Loading => true,
            ImageSlot::Ready { drawing, .. } => !drawing.is_empty(),
            ImageSlot::Failed => false,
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
    pub(crate) fn iter(&self) -> std::collections::hash_map::Iter<'_, PathBuf, ImageSlot> {
        self.slots.iter()
    }

    #[cfg(test)]
    pub(crate) fn first_slot(&self) -> Option<&ImageSlot> {
        self.slots.values().next()
    }

    #[cfg(test)]
    pub(crate) fn first_key(&self) -> Option<PathBuf> {
        self.slots.keys().next().cloned()
    }

    #[cfg(test)]
    pub(crate) fn insert_for_test(&mut self, path: PathBuf, slot: ImageSlot) {
        self.slots.insert(path, slot);
    }

    #[cfg(test)]
    pub(crate) fn mark_loaded_for_test(&mut self, path: PathBuf) {
        self.loaded.push(path);
    }

    #[cfg(test)]
    pub(crate) fn set_height_for_test(&mut self, path: &Path, new_height: u32) {
        if let Some(ImageSlot::Ready { height, .. }) = self.slots.get_mut(path) {
            *height = new_height;
        }
        self.loaded.push(path.to_path_buf());
        self.version += 1;
    }
}

impl App {
    /// 请求图片 `path`（文件中写的地址为 `url`）：尚未读取时交给后台读取，网址的图片先下载。
    pub(crate) fn request_markdown_image(&mut self, path: &Path, url: &str) {
        if self.preview.markdown.images.slots.contains_key(path) {
            return;
        }
        let md = &mut self.preview.markdown;
        md.images
            .slots
            .insert(path.to_path_buf(), ImageSlot::Loading);
        md.images.urls.insert(path.to_path_buf(), url.to_owned());
        let (sender, proxy, path) = (
            md.sender.clone(),
            self.link.proxy.clone(),
            path.to_path_buf(),
        );
        let read = self.markdown_image_reader(&path, url);
        let load = move || {
            if sender
                .send(Done::Loaded(path, read().map(Arc::new)))
                .is_ok()
                && let Some(proxy) = proxy
            {
                let _ = proxy.send_event(UserEvent::ImageReady);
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

    /// 返回在后台线程上读取并解码图片 `path`（文件中写的地址为 `url`）的函数：文档内嵌的图片
    /// 取内嵌的数据，网址的图片先下载，其余从磁盘读取。
    pub(super) fn markdown_image_reader(
        &self,
        path: &Path,
        url: &str,
    ) -> impl FnOnce() -> Result<Picture, String> + Send + 'static {
        let path = path.to_path_buf();
        let remote = is_remote(url).then(|| url.to_owned());
        let embedded = self.preview.markdown.images.embedded.get(&path).cloned();
        move || match (&remote, embedded) {
            (_, Some(bytes)) if image::is_svg(&path) => std::str::from_utf8(&bytes)
                .map_err(|e| e.to_string())
                .and_then(|text| image::load_svg(text, None, Some(system_glyphs()))),
            (_, Some(bytes)) => image::load_bytes(&bytes),
            (Some(url), None) => download(url, &path).and_then(|()| load_downloaded(&path)),
            (None, None) if image::is_svg(&path) => plinth_backend::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| image::load_svg(&text, path.parent(), Some(system_glyphs()))),
            (None, None) => image::load(&path),
        }
    }

    /// 请求把图片 `path` 按 `size`（物理像素）绘制：已有该尺寸的像素时不提交。
    ///
    /// 每张图同一时刻只在后台绘制一个尺寸：拖动改变窗口大小时每帧尺寸都不同，正在绘制时不提交，
    /// 当前尺寸完成后界面重绘，届时仍缺的尺寸再提交。解码后的图片已经释放时
    /// （见 [`Self::release_markdown_images`]）先重新读取。
    pub(crate) fn request_markdown_pixels(&mut self, path: &Path, size: (u32, u32)) {
        let Some(ImageSlot::Ready {
            picture,
            pixels,
            drawing,
            ..
        }) = self.preview.markdown.images.slots.get_mut(path)
        else {
            return;
        };
        if pixels.iter().any(|p| (p.width, p.height) == size) || !drawing.is_empty() {
            return;
        }
        drawing.push(size);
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
            let done = match picture {
                Ok(picture) => Done::Drawn(path, Arc::new(picture.render(size.0, size.1))),
                Err(_) => Done::Undrawn(path, size),
            };
            if sender.send(done).is_ok()
                && let Some(proxy) = proxy
            {
                let _ = proxy.send_event(UserEvent::ImageReady);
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
}

/// 网址图片的下载缓存目录，文件名为网址的哈希。
const REMOTE_CACHE: &str = "plinth-markdown-images";

/// 下载一张图片的最长等待时间（秒），传给 `curl` 的 `--max-time`。
const REMOTE_TIMEOUT: &str = "20";

/// 单张图片的最大下载大小（字节，20 MB），传给 `curl` 的 `--max-filesize`。
const REMOTE_MAX: &str = "20000000";

/// `url` 是否为需要联网的地址。
fn is_remote(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// 返回文档 `doc`（未保存过的文档为 `None`）中图片地址 `url` 对应的文件：本地图片见
/// [`local_target`]；网址的图片为下载的缓存文件，`remote` 为假（不允许联网）时返回 `None`。
pub(crate) fn image_path(doc: Option<&Path>, url: &str, remote: bool) -> Option<PathBuf> {
    if is_remote(url) {
        // FNV-1a：同一网址在每次启动时都映射到同一个文件，已下载的图片无需重新下载。
        let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        // 扩展名统一按位图写，读取时按内容判断真实格式。优先放在用户私有状态目录下，避免共享 `/tmp` 路径被抢占。
        return remote.then(|| {
            let base = plinth_config::state_path()
                .and_then(|p| p.parent().map(|d| d.join("cache").join(REMOTE_CACHE)))
                .unwrap_or_else(|| std::env::temp_dir().join(REMOTE_CACHE));
            base.join(format!("{hash:016x}.png"))
        });
    }
    local_target(doc?, url)
}

/// 缓存图片的最长未使用时间（30 天），超过时删除。
pub(in crate::app) const CACHE_AGE: std::time::Duration =
    std::time::Duration::from_secs(30 * 24 * 3600);

/// 缓存目录占用的磁盘上限（字节），200 MB。
const CACHE_MAX: u64 = 200 * 1024 * 1024;

/// 把 `url` 下载到 `path`。
///
/// 已下载过时只更新修改时间（清理缓存时据此判断最久未使用的文件）。先写入同目录的临时
/// 文件，下载完成后再改名，中途失败不会留下不完整的文件。每次启动后首次下载前清理一次缓存
/// （[`clean_cache`]）。
#[allow(clippy::disallowed_methods, reason = "只访问本机：图片缓存在本机")]
fn download(url: &str, path: &Path) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (url, path);
        return Err("remote images unavailable in web preview".to_owned());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = path
            .parent()
            .ok_or(t!("preview-markdown-cache-folder-invalid"))?;
        static CLEANED: std::sync::Once = std::sync::Once::new();
        CLEANED.call_once(|| clean_cache(dir, web_time::SystemTime::now()));
        if path.is_file() {
            if let Ok(file) = std::fs::File::options().write(true).open(path) {
                let _ = file.set_modified(std::time::SystemTime::now());
            }
            return Ok(());
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        static PART_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = PART_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let part = path.with_extension(format!("part{}-{seq}", std::process::id()));
        let mut command = crate::web::curl();
        #[cfg(test)]
        if url.starts_with("http://127.0.0.1:") {
            command.args(["--noproxy", "127.0.0.1"]);
        }
        command
            .args(["--proto", "=http,https", "--proto-redir", "=http,https"])
            .args([
                "-fsSL",
                "--globoff",
                "--max-time",
                REMOTE_TIMEOUT,
                "--max-filesize",
                REMOTE_MAX,
                "-o",
            ])
            .arg(&part)
            .args(["--", url])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let status = command.status().map_err(|e| e.to_string())?;
        if !status.success() {
            let _ = std::fs::remove_file(&part);
            return Err(t!("preview-markdown-download-failed").to_owned());
        }
        plinth_config::files::replace_file(&part, path).map_err(|e| e.to_string())
    }
}

/// 删除 `dir` 中超过 [`CACHE_AGE`] 未使用的图片，以及超过一小时未下载完成的临时文件；
/// 剩余文件超过 [`CACHE_MAX`] 时从最久未使用的开始删除。
#[allow(clippy::disallowed_methods, reason = "只访问本机：图片缓存在本机")]
pub(in crate::app) fn clean_cache(dir: &Path, now: web_time::SystemTime) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (dir, now);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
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

/// 读取下载的图片：内容为 SVG（徽章多为 SVG）时按 SVG 读取，否则按位图读取。
///
/// SVG 中的文字（徽章上的字）用系统字体绘制，与直接预览 SVG 文件时相同。
#[allow(clippy::disallowed_methods, reason = "只访问本机：图片缓存在本机")]
pub(super) fn load_downloaded(path: &Path) -> Result<Picture, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let head = &bytes[..bytes.len().min(1024)];
    if head.windows(4).any(|w| w == b"<svg") {
        let text = String::from_utf8_lossy(&bytes);
        return image::load_svg(&text, None, Some(system_glyphs()));
    }
    image::load(path)
}

impl plinth_typeset::ImageMetrics for ImagePool {
    fn image_status(&self, path: &Path) -> Option<plinth_typeset::ImageStatus> {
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
            ImageSlot::Failed => plinth_typeset::ImageStatus::Failed,
        })
    }
}
