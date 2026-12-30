//! 粘贴文件和图片：复制到目录中时取不重名的名字，粘贴到 Markdown 中时写成图片或链接。

use std::ffi::{OsStr, OsString};
use std::io;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

mod rewrite;
pub use rewrite::rewrite_cross_doc_markdown;

pub use plinth_core::percent::encode_link_path as percent_encode_link_path;
use plinth_i18n::t;

use crate::tools::copying::{Copying, copy_item, copy_symlink};

/// 粘贴到 Markdown 时写成图片（`![…](…)`）的文件扩展名，小写；其他文件写成链接。
///
/// 比较前统一转成小写。依据：覆盖常见的位图与矢量图片格式，包括编辑器自己不作预览、写进
/// Markdown 后仍能显示成图片的格式。
const IMAGE_EXTENSIONS: [&str; 13] = [
    "apng", "avif", "bmp", "gif", "heic", "ico", "jpeg", "jpg", "png", "svg", "tif", "tiff", "webp",
];

/// 保存剪贴板中的图片时用的文件名；重名时依次改为 `image-1.png`、`image-2.png` 等。
const IMAGE_NAME: &str = "image.png";

/// 图片目录和图片名设置中表示文档主名的占位符。
const FILENAME: &str = "${filename}";
/// 图片名设置中表示粘贴时刻的占位符。
const DATE: &str = "${date}";

/// 文件 `path` 粘贴到 Markdown 时是否写成图片（按扩展名判断，不区分大小写）。
///
/// 与 [`plinth_preview::image::is_image`]（编辑器能否作为图片预览）不同：这里还包括 SVG、AVIF、
/// HEIC、TIFF 等编辑器自己不作预览、但写进 Markdown 后能显示成图片的格式。
pub fn is_markdown_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// 取不重名文件名的方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Naming {
    /// `image.png`、`image-1.png`、`image-2.png`……：粘贴的图片。
    Numbered,
    /// `a.txt`、`a 副本.txt`、`a 副本 2.txt`……：复制来的文件和目录。
    Copy,
}

/// 把文件名分成主名和扩展名（含 `.`）。
///
/// 以 `.` 开头且没有其他 `.` 的名字（如 `.env`）整个是主名。名字不必是 UTF-8。
fn split_name(name: &OsStr) -> (OsString, OsString) {
    let path = Path::new(name);
    match (path.file_stem(), path.extension()) {
        (Some(stem), Some(ext)) => {
            let mut dotted = OsString::from(".");
            dotted.push(ext);
            (stem.to_owned(), dotted)
        }
        _ => (name.to_owned(), OsString::new()),
    }
}

/// 返回第 `n` 个候选名字（`n` 为 0 时是原名）；主名 `stem` 和扩展名 `ext` 原样保留。
fn candidate(stem: &OsStr, ext: &OsStr, n: u32, naming: Naming) -> OsString {
    // 模板用文件名中不会出现的 NUL 和 `/` 占位，再换回原样的主名和扩展名：它们可以不是 UTF-8。
    let (s, e) = ("\0", "/");
    let template = match (naming, n) {
        (_, 0) => format!("{s}{e}"),
        (Naming::Numbered, n) => format!("{s}-{n}{e}"),
        (Naming::Copy, 1) => t!("editor-paste-copy-name", stem = s, ext = e),
        (Naming::Copy, n) => t!(
            "editor-paste-copy-name-numbered",
            stem = s,
            number = n,
            ext = e
        ),
    };
    let mut name = OsString::new();
    for c in template.chars() {
        match c {
            '\0' => name.push(stem),
            '/' => name.push(ext),
            c => name.push(c.encode_utf8(&mut [0; 4])),
        }
    }
    name
}

/// 返回目录 `dir` 中以 `name` 为基础、不与已有项重名的、可以直接使用的路径。
/// `is_dir` 为真时名字不分扩展名，`naming` 决定重名时怎么取名。
fn free_path(dir: &Path, name: &OsStr, is_dir: bool, naming: Naming) -> PathBuf {
    let (stem, ext) = match is_dir {
        true => (name.to_owned(), OsString::new()),
        false => split_name(name),
    };
    (0u32..)
        .map(|n| dir.join(candidate(&stem, &ext, n, naming)))
        .find(|path| plinth_backend::fs::symlink_metadata(path).is_err())
        .expect("候选名字无穷多，总有一个未被占用")
}

/// A workspace override replaces the global destination. Its scope is independent of its base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageLocation {
    /// Next to the document.
    Document,
    /// A subfolder of the document directory.
    DocumentFolder,
    /// At the root of the active workspace folder.
    Workspace,
    /// A subfolder of the active workspace folder.
    WorkspaceFolder,
    /// An absolute or parent-relative path.
    Custom,
}

impl ImageLocation {
    /// Display order in the location picker.
    pub const ALL: [Self; 5] = [
        Self::Document,
        Self::DocumentFolder,
        Self::Workspace,
        Self::WorkspaceFolder,
        Self::Custom,
    ];

    /// Whether this mode takes a path from the user.
    pub fn has_path(self) -> bool {
        !matches!(self, Self::Document | Self::Workspace)
    }

    /// Old workspace paths containing a filename template were document-relative.
    /// An explicit workspace prefix keeps that distinction even when editing a template.
    pub fn parse<'a>(project: Option<&'a str>, global: Option<&'a str>) -> (Self, &'a str) {
        let project = project.map(str::trim).filter(|s| !s.is_empty());
        let raw = project.or(global).unwrap_or_default().trim();
        match raw {
            "" | "." | "./" => (Self::Document, ""),
            "${workspace}" | "${workspace}/" => (Self::Workspace, ""),
            _ if let Some(path) = raw.strip_prefix("${workspace}/") => {
                (Self::WorkspaceFolder, path)
            }
            _ if Path::new(raw).is_absolute()
                || raw == ".."
                || raw.starts_with("../")
                || raw.starts_with("..\\") =>
            {
                (Self::Custom, raw)
            }
            _ if let Some(path) = raw.strip_prefix("./") => (Self::DocumentFolder, path),
            _ if project.is_none() || raw.contains(FILENAME) || raw.starts_with(".\\") => {
                (Self::DocumentFolder, raw)
            }
            _ => (Self::WorkspaceFolder, raw),
        }
    }

    /// Serialize an explicit location without changing the meaning of legacy paths.
    pub fn setting(self, path: &str, project: bool) -> Option<String> {
        let path = path.trim();
        if self.has_path()
            && path
                .split('\\')
                .any(|part| plinth_backend::is_workspace_metadata(Path::new(part)))
        {
            return None;
        }
        match self {
            Self::Document => Some(".".into()),
            Self::Workspace => Some("${workspace}".into()),
            Self::Custom => {
                (Self::parse(None, Some(path)).0 == Self::Custom).then(|| path.to_owned())
            }
            Self::DocumentFolder | Self::WorkspaceFolder => {
                if path.is_empty()
                    || path.starts_with(['/', '\\'])
                    || path.contains(':')
                    || path
                        .split(['/', '\\'])
                        .any(|part| matches!(part, "." | ".."))
                {
                    return None;
                }
                let prefix = match self {
                    Self::WorkspaceFolder
                        if !project
                            || path.contains(FILENAME)
                            || path.starts_with("${workspace}") =>
                    {
                        "${workspace}/"
                    }
                    Self::DocumentFolder if project || path.starts_with("${workspace}") => "./",
                    _ => "",
                };
                Some(format!("{prefix}{path}"))
            }
        }
    }

    /// Expand the document stem and resolve against the selected base without disk access.
    pub fn resolve(self, root: Option<&Path>, doc: &Path, path: &str) -> PathBuf {
        let dir = doc.parent().unwrap_or(Path::new(""));
        let base = match self {
            Self::Workspace | Self::WorkspaceFolder => root.unwrap_or(dir),
            _ => dir,
        };
        if !self.has_path() {
            return base.to_path_buf();
        }
        base.join(path.replace(FILENAME, &doc_stem(doc)))
    }
}

/// Resolve a document-relative image setting with no workspace.
pub fn image_folder(doc: &Path, folder: Option<&str>) -> PathBuf {
    let (location, path) = ImageLocation::parse(None, folder);
    location.resolve(None, doc, path)
}

/// 按设置 `name`（`markdown.imageName`）返回粘贴图片的文件名（含扩展名 `.png`）。
///
/// `${filename}` 替换为文档 `doc` 的主名，`${date}` 替换为 `date()`，路径分隔符替换为 `-`；
/// 未设置时为 `image.png`。
pub fn image_name(doc: &Path, name: Option<&str>, date: impl FnOnce() -> String) -> String {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return IMAGE_NAME.to_owned();
    };
    let mut name = name.replace(FILENAME, &doc_stem(doc));
    if name.contains(DATE) {
        name = name.replace(DATE, &date());
    }
    let name = name.replace(['/', '\\'], "-");
    match name.trim() {
        "" => IMAGE_NAME.to_owned(),
        name => format!("{name}.png"),
    }
}

fn doc_stem(doc: &Path) -> String {
    doc.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Check the intended folder and its deepest existing ancestor before creating directories.
/// A global custom location can be outside the workspace but cannot use its metadata.
pub fn image_folder_allowed(root: Option<&Path>, folder: &Path) -> bool {
    if plinth_backend::is_workspace_metadata(folder) {
        return false;
    }
    for ancestor in folder.ancestors() {
        let ancestor = if ancestor.as_os_str().is_empty() {
            Path::new(".")
        } else {
            ancestor
        };
        match plinth_backend::fs::symlink_metadata(ancestor) {
            Ok(_) => {
                let Ok(real) = plinth_config::files::canonicalize(ancestor) else {
                    return false;
                };
                return !plinth_backend::is_workspace_metadata(&real)
                    && root.is_none_or(|root| {
                        plinth_config::files::canonicalize(root)
                            .is_ok_and(|root| real.starts_with(root))
                    });
            }
            Err(error)
                if error.kind() == io::ErrorKind::NotFound && ancestor.file_name().is_some() => {}
            Err(_) => return false,
        }
    }
    false
}

fn prepare_image_folder(dir: &Path) -> io::Result<()> {
    if !image_folder_allowed(None, dir) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    plinth_backend::fs::create_dir_all(dir)
}

/// 把 PNG 图片 `png` 以 `name` 为名存入目录 `dir`（不存在时创建），返回新文件的路径。
///
/// 重名时依次加 `-1`、`-2`……，不覆盖已有文件。
///
/// # Errors
///
/// 创建目录、文件或写入失败时返回对应的 `std::io::Error`；写入中途失败时删除未写完的文件。
pub fn save_image(dir: &Path, name: &str, png: &[u8]) -> io::Result<PathBuf> {
    let file = Path::new(name);
    if file.file_name() != Some(file.as_os_str()) || plinth_backend::is_workspace_metadata(file) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    prepare_image_folder(dir)?;
    create_unique(dir, file.as_os_str(), png, Naming::Numbered)
}

/// Duplicate the in-memory text under the same naming rules as a filesystem copy.
///
/// # Errors
///
/// Encoding and exclusive creation failures leave the original untouched.
pub fn duplicate_text(
    dir: &Path,
    name: &OsStr,
    text: &str,
    encoding: crate::Encoding,
) -> io::Result<PathBuf> {
    let bytes = encoding.encode_for_save(text)?;
    create_unique(dir, name, &bytes, Naming::Copy)
}

fn create_unique(dir: &Path, name: &OsStr, bytes: &[u8], naming: Naming) -> io::Result<PathBuf> {
    loop {
        let path = free_path(dir, name, false, naming);
        match plinth_backend::fs::create_new(&path, bytes) {
            Ok(()) => return Ok(path),
            // 取名与创建之间文件名可能已被其他程序占用：此时换下一个名字。
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// 把文本粘贴为新文件时建议的文件名（不含目录）。
///
/// 按内容猜扩展名，猜不出时为 `.txt`；在目录 `dir` 中不与已有项重名（`untitled.txt`、
/// `untitled-1.txt`……）。
pub fn text_file_name(dir: &Path, text: &str) -> String {
    let name = format!("untitled.{}", guess_extension(text));
    file_name_of(&free_path(dir, OsStr::new(&name), false, Naming::Numbered))
}

/// 把图片粘贴为新文件时建议的文件名（不含目录）。
///
/// 文件名为 `image.png`，在目录 `dir` 中重名时依次加 `-1`、`-2` 等。
pub fn image_file_name(dir: &Path) -> String {
    file_name_of(&free_path(
        dir,
        OsStr::new(IMAGE_NAME),
        false,
        Naming::Numbered,
    ))
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 按文本开头的内容猜它适合的扩展名（不含 `.`），猜不出时为 `txt`。
///
/// 只看开头和结尾，不解析全文；支持 SVG、HTML、XML、JSON，以及带 `#!` 的脚本。
fn guess_extension(text: &str) -> &'static str {
    let text = text.trim();
    let head: String = text
        .chars()
        .take(256)
        .collect::<String>()
        .to_ascii_lowercase();
    if let Some(shebang) = head.strip_prefix("#!") {
        let line = shebang.lines().next().unwrap_or_default();
        return if line.contains("python") {
            "py"
        } else if line.contains("node") {
            "js"
        } else if ["sh", "bash", "zsh"]
            .iter()
            .any(|shell| line.ends_with(shell))
        {
            "sh"
        } else {
            "txt"
        };
    }
    if head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")) {
        "svg"
    } else if head.starts_with("<!doctype html") || head.starts_with("<html") {
        "html"
    } else if head.starts_with("<?xml") {
        "xml"
    } else if (text.starts_with('{') && text.ends_with('}'))
        || (text.starts_with('[') && text.ends_with(']'))
    {
        "json"
    } else {
        "txt"
    }
}

/// 把 RGBA 像素（每像素 4 字节，自上而下逐行，共 `width × height` 个）编码为 PNG。
///
/// 用于剪贴板只给出像素的平台；数据长度与尺寸不符或尺寸为 0 时返回 `None`。压缩用 png 库的
/// `Compression::Fast` 一档：截图常有数千万字节的像素，更高的压缩率会让粘贴明显变慢。
pub fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    let (w, h) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    if w == 0 || h == 0 || rgba.len() != width.checked_mul(height)?.checked_mul(4)? {
        return None;
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// 复制失败的项及原因。
#[derive(Debug)]
pub struct CopyError {
    /// 复制失败的源路径。
    pub path: PathBuf,
    /// 失败的原因。
    pub error: io::Error,
    /// 失败之前已经完成的各项的结果，顺序与输入相同。
    pub done: Vec<PathBuf>,
}

/// 依次对 `sources` 中的各项执行 `each`，返回各项的结果；某一项失败时停止，错误中带上失败的
/// 那一项和之前各项的结果。
fn each_until_error(
    sources: &[PathBuf],
    mut each: impl FnMut(&Path) -> io::Result<PathBuf>,
) -> Result<Vec<PathBuf>, CopyError> {
    let mut done = Vec::with_capacity(sources.len());
    for source in sources {
        match each(source) {
            Ok(result) => done.push(result),
            Err(error) => {
                let path = source.clone();
                return Err(CopyError { path, error, done });
            }
        }
    }
    Ok(done)
}

/// 把 `sources` 逐个复制到目录 `dir` 中（目录连同其中的内容），返回新路径，顺序与 `sources` 相同。
///
/// 重名时依次改为 `a 副本.txt`、`a 副本 2.txt`，不覆盖已有项；符号链接复制为指向同一目标的链接。
/// 目录粘贴到自身时在同级位置生成副本。进度记入 `copying`，经它可以取消。
///
/// # Errors
///
/// `sources` 中的项复制失败时停止，返回失败的那一项、原因和先前复制好的项（留在磁盘上）；
/// 复制到自身之内时返回 `InvalidInput`，被取消时返回 `Interrupted`（正在复制的一项已复制出的
/// 部分随之删除）。
pub fn copy_into(
    sources: &[PathBuf],
    dir: &Path,
    copying: &Copying,
) -> Result<Vec<PathBuf>, CopyError> {
    each_until_error(sources, |source| {
        let dir = match source.parent() {
            Some(parent) if same(source, dir) => parent,
            _ => dir,
        };
        copy_one(source, dir, Naming::Copy, copying, None)
    })
}

/// 把 `source` 复制到目录 `dir` 中，重名时按 `naming` 取名，返回新路径。
fn copy_one(
    source: &Path,
    dir: &Path,
    naming: Naming,
    copying: &Copying,
    renamed: Option<&OsStr>,
) -> io::Result<PathBuf> {
    let meta = plinth_backend::fs::symlink_metadata(source)?;
    let name = renamed.or_else(|| source.file_name()).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, t!("editor-paste-cannot-copy"))
    })?;

    if meta.is_dir() && inside(dir, source) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            t!("editor-paste-into-itself"),
        ));
    }

    let target = free_path(dir, name, meta.is_dir(), naming);
    copy_item(source, &target, copy_symlink, copying)?;
    Ok(target)
}

/// 是否 `a` 和 `b` 指同一处（两边都能解析成真实路径时按真实路径比较）。
fn same(a: &Path, b: &Path) -> bool {
    match (
        plinth_config::files::canonicalize(a),
        plinth_config::files::canonicalize(b),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// 是否 `path` 就是 `dir` 或在 `dir` 之内。
///
/// 两边都能解析成真实路径时按真实路径比较（`/tmp` 与 `/private/tmp` 视为同一处），否则按
/// 字面比较。
fn inside(path: &Path, dir: &Path) -> bool {
    match (
        plinth_config::files::canonicalize(path),
        plinth_config::files::canonicalize(dir),
    ) {
        (Ok(path), Ok(dir)) => path.starts_with(dir),
        _ => path.starts_with(dir),
    }
}

/// Shared copy decision for file drops, file paste and links copied across notes.
#[derive(Clone, Copy)]
pub struct ImageCopyPolicy<'a> {
    /// Workspace root or, for a standalone note, the note's directory.
    pub home: &'a Path,
    /// Resolved attachment directory.
    pub into: &'a Path,
    /// Effective preference after workspace overrides.
    pub action: plinth_config::ImageInsertAction,
}

impl ImageCopyPolicy<'_> {
    /// An existing target can always be referenced in place.
    pub fn needs_copy(self, source: &Path) -> bool {
        use plinth_config::ImageInsertAction::*;
        match self.action {
            KeepPath => false,
            CopyExternal if inside(source, self.home) => false,
            CopyExternal | CopyAlways => !inside(source, self.into),
        }
    }

    /// Resolve a mixed file list using this policy after acquiring any required write lock.
    ///
    /// # Errors
    /// A failed copy returns the source, the cause and any files already processed.
    pub fn bring_files(self, files: &[PathBuf]) -> Result<Vec<PathBuf>, CopyError> {
        self.bring_named_files(files, None)
    }

    /// Use a resolved template for newly copied images, retaining each source extension.
    /// # Errors
    /// Keeps the same partial-copy information as [`Self::bring_files`].
    pub fn bring_named_files(
        self,
        files: &[PathBuf],
        name: Option<&str>,
    ) -> Result<Vec<PathBuf>, CopyError> {
        self.bring_named_files_tracked(files, name)
            .map(|items| items.into_iter().map(|(path, _)| path).collect())
    }

    /// Resolve a mixed file list and report for each item whether this call
    /// created a new file copy on disk.
    /// # Errors
    /// Keeps the same partial-copy information as [`Self::bring_files`].
    pub fn bring_named_files_tracked(
        self,
        files: &[PathBuf],
        name: Option<&str>,
    ) -> Result<Vec<(PathBuf, bool)>, CopyError> {
        let mut done = Vec::with_capacity(files.len());
        for file in files {
            let result = if is_markdown_image(file) && self.needs_copy(file) {
                if let Some(name) = name {
                    let stem = Path::new(name)
                        .file_stem()
                        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput));
                    stem.and_then(|stem| {
                        let mut filename = OsString::from(stem);
                        filename.push(".");
                        filename.push(
                            file.extension()
                                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?,
                        );
                        prepare_image_folder(self.into)?;
                        copy_one(
                            file,
                            self.into,
                            Naming::Numbered,
                            &Copying::default(),
                            Some(&filename),
                        )
                    })
                } else {
                    self.copy(file)
                }
                .map(|path| (path, true))
            } else {
                Ok((file.to_path_buf(), false))
            };
            match result {
                Ok(entry) => done.push(entry),
                Err(error) => {
                    return Err(CopyError {
                        path: file.clone(),
                        error,
                        done: done.into_iter().map(|(path, _)| path).collect(),
                    });
                }
            }
        }
        Ok(done)
    }

    fn copy(self, source: &Path) -> io::Result<PathBuf> {
        prepare_image_folder(self.into)?;
        copy_one(
            source,
            self.into,
            Naming::Numbered,
            &Copying::default(),
            None,
        )
    }
}

/// 准备粘贴到 Markdown 文档中的文件，返回要写进链接的路径，顺序与 `files` 相同。
///
/// 位于项目目录 `root`（没有项目时为文档所在的目录 `doc_dir`）之外的图片先复制到图片目录
/// `into`（不存在时创建），重名时加 `-1`、`-2`……；其余文件直接引用。
///
/// # Errors
///
/// 复制某张图片失败时停止，返回失败的那一项和原因，先前复制好的图片保留。
pub fn bring_images(
    doc_dir: &Path,
    into: &Path,
    root: Option<&Path>,
    files: &[PathBuf],
) -> Result<Vec<PathBuf>, CopyError> {
    bring_images_with_policy(
        doc_dir,
        into,
        root,
        files,
        plinth_config::ImageInsertAction::CopyExternal,
    )
}

/// 按插入策略 `action` 准备粘贴到 Markdown 文档中的本地图片，返回最终写入链接的路径列表。
///
/// - `CopyExternal`：仅复制工作区根目录 `root`（无工作区时为 `doc_dir`）之外的图片到 `into`；
/// - `CopyAlways`：把所有尚未位于 `into` 目录内的图片都复制到 `into`；
/// - `KeepPath`：不复制任何图片，保留原始文件路径。
///
/// # Errors
///
/// 复制某张图片失败时停止，返回失败的那一项和原因，先前复制好的图片保留。
pub fn bring_images_with_policy(
    doc_dir: &Path,
    into: &Path,
    root: Option<&Path>,
    files: &[PathBuf],
    action: plinth_config::ImageInsertAction,
) -> Result<Vec<PathBuf>, CopyError> {
    let policy = ImageCopyPolicy {
        home: root.unwrap_or(doc_dir),
        into,
        action,
    };
    policy.bring_files(files)
}

/// 粘贴到 Markdown 文档中的一段文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// 要插入的文本。
    pub text: String,
    /// 只有一项时，其中占位文字（图片的替代文字或链接文字）在 `text` 中的字符范围（`char` 偏移，
    /// 左闭右开）；粘贴后选中，直接键入即可替换。
    ///
    /// 多项时为 `None`。
    pub placeholder: Option<Range<usize>>,
}

/// 把文件 `files` 写成 Markdown 链接，多项之间用一个空格隔开，返回插入的文本。
///
/// 图片写成 `![主名](路径)`，其他文件写成 `[文件名](路径)`。位于项目目录 `root` 或文档所在的
/// 目录 `doc_dir` 之内的文件写成相对 `doc_dir` 的路径，其余（以及文档尚未保存时）写成绝对路径；
/// 含空白、控制字符或括号不配对时用 `<…>` 括起来。
pub fn markdown_links(doc_dir: Option<&Path>, root: Option<&Path>, files: &[PathBuf]) -> Snippet {
    markdown_links_with_style(
        doc_dir,
        root,
        files,
        plinth_config::ImagePathStyle::Relative,
    )
}

/// 把文件 `files` 写成 Markdown 链接；本地图片按 `style` 格式化路径，其余文件沿用相对路径策略。
pub fn markdown_links_with_style(
    doc_dir: Option<&Path>,
    root: Option<&Path>,
    files: &[PathBuf],
    style: plinth_config::ImagePathStyle,
) -> Snippet {
    markdown_links_with_options(doc_dir, root, files, style, false)
}

/// 把文件 `files` 写成 Markdown 链接；本地图片按 `style` 格式化路径，`escape_url` 为真时对图片/附件路径做百分号编码。
pub fn markdown_links_with_options(
    doc_dir: Option<&Path>,
    root: Option<&Path>,
    files: &[PathBuf],
    style: plinth_config::ImagePathStyle,
    escape_url: bool,
) -> Snippet {
    inserted_links(
        doc_dir,
        root,
        files,
        ImageLinkOptions {
            style,
            escape_url,
            ..Default::default()
        },
    )
}

/// Formatting preferences for new image links.
#[derive(Debug, Default, Clone, Copy)]
pub struct ImageLinkOptions {
    /// Relative or absolute link style.
    pub style: plinth_config::ImagePathStyle,
    /// Percent-encode URL punctuation.
    pub escape_url: bool,
    /// Use HTML for images only.
    pub html: bool,
    /// Leave the alt text empty instead of inserting the file stem.
    pub empty_alt: bool,
}

/// Format a mixed selection of images and regular attachments, selecting the single label when applicable.
pub fn inserted_links(
    doc_dir: Option<&Path>,
    root: Option<&Path>,
    files: &[PathBuf],
    options: ImageLinkOptions,
) -> Snippet {
    formatted_links(
        files.iter().map(PathBuf::as_path),
        options,
        |file, image| {
            if image {
                format_link_path(doc_dir, root, file, options.style)
            } else {
                link_path(doc_dir, root, file)
            }
        },
    )
}

/// Format a candidate link without accessing the filesystem. The file may not exist yet.
/// The actual insertion resolves symlinks and any collision suffix after saving.
pub fn preview_image_link(
    doc_dir: Option<&Path>,
    root: Option<&Path>,
    file: &Path,
    options: ImageLinkOptions,
) -> String {
    formatted_links(std::iter::once(file), options, |file, _| {
        if options.style != plinth_config::ImagePathStyle::Absolute
            && let Some(dir) = doc_dir
            && (file.starts_with(dir) || root.is_some_and(|r| file.starts_with(r)))
            && let Some(relative) = relative_components(dir, file)
        {
            return apply_path_style(slash_components(&relative), options.style);
        }
        apply_path_style(slash_components(file), options.style)
    })
    .text
}

fn formatted_links<'a>(
    files: impl ExactSizeIterator<Item = &'a Path>,
    options: ImageLinkOptions,
    path: impl Fn(&Path, bool) -> String,
) -> Snippet {
    let ImageLinkOptions {
        escape_url,
        html,
        empty_alt,
        ..
    } = options;
    let single = files.len() == 1;
    let mut text = String::new();
    let mut placeholder = None;
    for (i, file) in files.enumerate() {
        if i > 0 {
            text.push(' ');
        }
        let image = is_markdown_image(file);
        let label = if image && empty_alt {
            None
        } else if image {
            file.file_stem()
        } else {
            file.file_name()
        };
        let label = label.unwrap_or_default().to_string_lossy();
        let raw = path(file, image);
        if image && html {
            let src = if escape_url {
                percent_encode_link_path(&raw)
            } else {
                // HTML quoting does not protect fragments, queries or literal percent escapes.
                plinth_core::percent::encode_path_delimiters(&raw)
            };
            let attr = |s: &str| plinth_preview::export::escape_html_text(s).replace('"', "&quot;");
            text.push_str(&format!(r#"<img src="{}" alt=""#, attr(&src)));
            let start = text.chars().count();
            text.push_str(&attr(&label));
            placeholder = Some(start..text.chars().count());
            text.push_str("\">");
            continue;
        }
        let label = escape_brackets(&label);
        let opening = if image { "![" } else { "[" };

        text.push_str(opening);
        let start = text.chars().count();
        text.push_str(&label);
        placeholder = Some(start..start + label.chars().count());
        text.push_str("](");
        let target = if escape_url {
            percent_encode_link_path(&raw)
        } else {
            escape_link_path(&raw, "")
        };
        text.push_str(&target);
        text.push(')');
    }
    Snippet {
        text,
        placeholder: placeholder.filter(|_| single),
    }
}

/// 链接、图片里指向 `file` 的地址：写法同 [`markdown_links`]，需要时用 `<…>` 括起来。
pub fn link_target(doc_dir: Option<&Path>, root: Option<&Path>, file: &Path) -> String {
    escape_link_path(&link_path(doc_dir, root, file), "")
}

/// 按路径风格 `style` 格式化并转义图片或附件链接目标（必要时附带 `<…>`）。
pub fn format_link_target(
    doc_dir: Option<&Path>,
    root: Option<&Path>,
    file: &Path,
    style: plinth_config::ImagePathStyle,
) -> String {
    format_link_target_escaped(doc_dir, root, file, style, false)
}

/// 按路径风格 `style` 格式化图片或附件链接目标；`escape_url` 为真时以 `%XX` 百分号编码敏感字符。
pub fn format_link_target_escaped(
    doc_dir: Option<&Path>,
    root: Option<&Path>,
    file: &Path,
    style: plinth_config::ImagePathStyle,
    escape_url: bool,
) -> String {
    let raw = format_link_path(doc_dir, root, file, style);
    if escape_url {
        percent_encode_link_path(&raw)
    } else {
        escape_link_path(&raw, "")
    }
}

/// 按路径风格 `style` 返回原始路径字符串（不含尖括号转义）。
pub fn format_link_path(
    doc_dir: Option<&Path>,
    root: Option<&Path>,
    file: &Path,
    style: plinth_config::ImagePathStyle,
) -> String {
    if style == plinth_config::ImagePathStyle::Absolute {
        let abs = plinth_config::files::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        return slash_components(&abs);
    }
    apply_path_style(link_path(doc_dir, root, file), style)
}

fn apply_path_style(path: String, style: plinth_config::ImagePathStyle) -> String {
    if style == plinth_config::ImagePathStyle::DotSlash
        && !path.starts_with('/')
        && !path.starts_with("./")
        && !path.starts_with("../")
        && path.as_bytes().get(1) != Some(&b':')
    {
        format!("./{path}")
    } else {
        path
    }
}

/// 返回写入 Markdown / HTML 图片 `src` 的原始相对（或绝对）路径，不含尖括号转义。
pub fn raw_link_path(doc_dir: Option<&Path>, root: Option<&Path>, file: &Path) -> String {
    link_path(doc_dir, root, file)
}

/// 返回链接中写的路径：在 `root` 或 `doc_dir` 之内时相对 `doc_dir`，否则为绝对路径。
fn link_path(doc_dir: Option<&Path>, root: Option<&Path>, file: &Path) -> String {
    let relative = doc_dir
        .filter(|dir| inside(file, dir) || root.is_some_and(|root| inside(file, root)))
        .and_then(|dir| relative(dir, file));
    slash_components(relative.as_deref().unwrap_or(file))
}

fn slash_components(path: &Path) -> String {
    let mut out = String::new();
    for part in path.components() {
        match part {
            // 盘符（`C:`）原样写出，根目录写成 `/`，其余各部分之间用 `/` 隔开。
            Component::Prefix(prefix) => out.push_str(&prefix.as_os_str().to_string_lossy()),
            Component::RootDir => out.push('/'),
            part => {
                if !out.is_empty() && !out.ends_with('/') {
                    out.push('/');
                }
                out.push_str(&part.as_os_str().to_string_lossy());
            }
        }
    }
    out
}

/// 返回从目录 `from` 到 `to` 的相对路径；两者没有共同的上级（例如在不同的盘上）时返回 `None`。
fn relative(from: &Path, to: &Path) -> Option<PathBuf> {
    let (from, to) = match (
        plinth_config::files::canonicalize(from),
        plinth_config::files::canonicalize(to),
    ) {
        (Ok(from), Ok(to)) => (from, to),
        _ => (from.to_path_buf(), to.to_path_buf()),
    };
    relative_components(&from, &to)
}

fn relative_components(from: &Path, to: &Path) -> Option<PathBuf> {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if common == 0 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    for part in &to[common..] {
        out.push(part);
    }
    Some(out)
}

/// 转义链接文字中的方括号，避免提前结束链接文字。
fn escape_brackets(text: &str) -> String {
    text.replace('[', "\\[").replace(']', "\\]")
}

/// 先编码磁盘路径中的分隔符，再附上原样的查询和锚点。尖括号只解决 Markdown 语法，
/// 不能阻止 URL 解析器把文件名里的 `#`、`?` 或 `%20` 解释成其他含义。
fn escape_link_path(path: &str, suffix: &str) -> String {
    let mut dest = plinth_core::percent::encode_path_delimiters(path);
    dest.push_str(suffix);
    if needs_brackets(&dest) {
        format!("<{}>", dest.replace('<', "\\<").replace('>', "\\>"))
    } else {
        dest
    }
}

/// 链接目标是否需要用 `<…>` 括起来。
fn needs_brackets(path: &str) -> bool {
    if path.starts_with('<') || path.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return true;
    }
    // 不带尖括号的链接目标中，括号必须配对（转义的除外），否则链接在不配对的 `)` 处结束。
    let mut depth = 0i32;
    let mut escaped = false;
    for c in path.chars() {
        match c {
            '(' if !escaped => depth += 1,
            ')' if !escaped => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            _ => {}
        }
        escaped = c == '\\' && !escaped;
    }
    depth != 0
}

#[cfg(test)]
mod tests;
