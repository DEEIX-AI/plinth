//! 工作区文件树与快速打开共用的可见性规则与格式分类判定。

use std::path::{Path, PathBuf};

use super::excludes::Excludes;
use super::tree::{DirEntry, EntryKind, HiddenEntries};

/// 文件按用途划分的可见性类别，用于黑名单/白名单格式筛选。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileFormatCategory {
    /// 笔记与纯文本文档（`.md`、`.markdown`、`.txt`、`.org` 等）。
    Notes,
    /// 图片、音视频、办公文档、表格与压缩包等附件。
    Attachments,
    /// 配置文件（`.json`、`.toml`、`.yaml`、`.xml`、`.ini`、`.env` 等）。
    Config,
    /// 源代码文件（由语法检测识别且不属于笔记或配置）。
    Code,
    /// 其他未归类文件。
    Other,
}

/// 统一规范化扩展名：去空白、前导 `*.` 或 `.`，并转为 ASCII 小写。
pub fn normalize_ext(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("*.")
        .or_else(|| trimmed.strip_prefix('.'))
        .unwrap_or(trimmed);
    stripped.trim().to_ascii_lowercase()
}

/// 将文件按扩展名与文件名归入 [`FileFormatCategory`]。
///
/// 判定顺序：笔记 → 附件 → 配置 → 代码 → 其他，避免 `.md`、`.json` 等被语法高亮误归为代码。
pub fn classify_file(path: &Path) -> FileFormatCategory {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return FileFormatCategory::Other;
    };
    let lower_name = name.to_ascii_lowercase();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);

    if matches!(
        ext.as_deref(),
        Some("md" | "markdown" | "mdx" | "txt" | "rst" | "adoc" | "org" | "tex")
    ) {
        return FileFormatCategory::Notes;
    }

    if plinth_preview::image::is_image(path)
        || plinth_preview::image::is_svg(path)
        || plinth_preview::pdf::is_pdf(path)
        || plinth_preview::docx::is_docx(path)
        || plinth_preview::epub::is_epub(path)
        || plinth_preview::table::is_workbook(path)
        || plinth_preview::table::is_delimited(path)
        || plinth_preview::docxml::is_docxml_extension(path)
        || matches!(
            ext.as_deref(),
            Some(
                "mp3"
                    | "wav"
                    | "m4a"
                    | "ogg"
                    | "flac"
                    | "aac"
                    | "mp4"
                    | "mov"
                    | "webm"
                    | "mkv"
                    | "avi"
                    | "zip"
                    | "tar"
                    | "gz"
                    | "bz2"
                    | "xz"
                    | "7z"
                    | "rar"
                    | "pptx"
                    | "ppt"
                    | "doc"
                    | "xls"
                    | "odt"
                    | "odp"
                    | "ods"
                    | "key"
                    | "pages"
                    | "numbers"
            )
        )
    {
        return FileFormatCategory::Attachments;
    }

    if matches!(
        lower_name.as_str(),
        ".gitignore" | ".ignore" | ".editorconfig" | ".env" | ".gitattributes"
    ) || lower_name.starts_with(".env.")
        || matches!(
            ext.as_deref(),
            Some(
                "json"
                    | "jsonc"
                    | "json5"
                    | "toml"
                    | "yaml"
                    | "yml"
                    | "xml"
                    | "ini"
                    | "cfg"
                    | "conf"
                    | "env"
                    | "properties"
                    | "editorconfig"
            )
        )
    {
        return FileFormatCategory::Config;
    }

    if plinth_syntax::detect(name).id != "text" {
        return FileFormatCategory::Code;
    }

    FileFormatCategory::Other
}

/// 工作区文件树与快速打开共用的可见性筛选规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibilityRules {
    /// 隐藏文件/系统目录控制模式。
    pub hidden_entries: HiddenEntries,
    /// 是否遵循 `.gitignore` / `.ignore` 规则隐藏被忽略的文件与目录。
    pub respect_gitignore: bool,
    /// 是否仅允许受支持（可编辑/可预览）的文件。
    pub supported_only: bool,
    /// `false` 为黑名单（排除关闭的类别与自定义扩展名）；`true` 为白名单（仅显示开启的类别与自定义扩展名）。
    pub whitelist_mode: bool,
    /// 是否允许笔记文档。
    pub show_notes: bool,
    /// 是否允许附件与办公文档。
    pub show_attachments: bool,
    /// 是否允许配置文件。
    pub show_config: bool,
    /// 是否允许源代码文件。
    pub show_code: bool,
    /// 自定义扩展名列表（规范化为无前导点的小写字符串）。
    pub custom_extensions: Vec<String>,
}

impl Default for VisibilityRules {
    fn default() -> Self {
        Self {
            hidden_entries: HiddenEntries::DotFiles,
            respect_gitignore: false,
            supported_only: false,
            whitelist_mode: false,
            show_notes: true,
            show_attachments: true,
            show_config: true,
            show_code: true,
            custom_extensions: Vec::new(),
        }
    }
}

impl VisibilityRules {
    /// 规范化自定义扩展名列表（去重、排序、剔除空项）。
    pub fn normalize(mut self) -> Self {
        self.custom_extensions = self
            .custom_extensions
            .into_iter()
            .map(|s| normalize_ext(&s))
            .filter(|s| !s.is_empty())
            .collect();
        self.custom_extensions.sort_unstable();
        self.custom_extensions.dedup();
        self
    }

    /// 是否启用了除默认隐藏项之外的任意格式筛选条件。
    pub fn has_format_filter(&self) -> bool {
        self.supported_only
            || self.whitelist_mode
            || !self.show_notes
            || !self.show_attachments
            || !self.show_config
            || !self.show_code
            || !self.custom_extensions.is_empty()
    }

    /// 是否需要在文件索引中执行逐条过滤。
    pub fn needs_filter(&self) -> bool {
        self.hidden_entries != HiddenEntries::All || self.has_format_filter()
    }

    /// 判断文件 `path` 是否满足当前格式与白/黑名单规则。
    pub fn allows_file(&self, path: &Path) -> bool {
        if self.supported_only && !is_supported_file(path) {
            return false;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        let in_custom = ext
            .as_deref()
            .is_some_and(|e| self.custom_extensions.iter().any(|c| c == e));
        let category_enabled = match classify_file(path) {
            FileFormatCategory::Notes => self.show_notes,
            FileFormatCategory::Attachments => self.show_attachments,
            FileFormatCategory::Config => self.show_config,
            FileFormatCategory::Code => self.show_code,
            FileFormatCategory::Other => !self.whitelist_mode,
        };
        if self.whitelist_mode {
            in_custom || category_enabled
        } else {
            !in_custom && category_enabled
        }
    }

    /// 判断工作区相对路径（`/` 分隔，不含附加文件夹前缀）是否满足隐藏项与格式规则。
    pub fn allows_relative_path(&self, relative: &str) -> bool {
        if relative
            .split('/')
            .any(|part| !part.is_empty() && self.hidden_entries.hides(part))
        {
            return false;
        }
        self.allows_file(Path::new(relative))
    }
}

/// 判断文件 `path` 是否为受支持（可编辑文本或可内置预览）的格式。
pub fn is_supported_file(path: &Path) -> bool {
    if plinth_preview::image::is_image(path)
        || plinth_preview::image::is_svg(path)
        || plinth_preview::pdf::is_pdf(path)
        || plinth_preview::docx::is_docx(path)
        || plinth_preview::epub::is_epub(path)
        || plinth_preview::table::is_workbook(path)
        || plinth_preview::table::is_delimited(path)
        || plinth_preview::docxml::is_docxml_extension(path)
    {
        return true;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if plinth_syntax::detect(name).id != "text" {
        return true;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    matches!(
        ext.as_deref(),
        Some(
            "txt"
                | "md"
                | "markdown"
                | "mdx"
                | "log"
                | "conf"
                | "cfg"
                | "ini"
                | "env"
                | "toml"
                | "json"
                | "jsonc"
                | "yaml"
                | "yml"
                | "xml"
                | "csv"
                | "tsv"
                | "rst"
                | "adoc"
                | "org"
                | "tex"
        )
    )
}

pub(super) fn visible_entry(
    entry: &DirEntry,
    rules: &VisibilityRules,
    excludes: &Excludes,
    root: &Path,
    extra: &[PathBuf],
    is_gitignored: impl Fn(&Path, &Path, bool) -> bool,
) -> bool {
    if rules.hidden_entries.hides(&entry.name) {
        return false;
    }
    if entry.kind == EntryKind::File && !rules.allows_file(&entry.path) {
        return false;
    }
    let needs_relative = rules.respect_gitignore || !excludes.patterns.is_empty();
    if !needs_relative {
        return true;
    }
    let matched = extra
        .iter()
        .map(PathBuf::as_path)
        .chain(std::iter::once(root))
        .find_map(|dir| Some((dir, entry.path.strip_prefix(dir).ok()?)));
    let Some((folder, relative)) = matched else {
        return true;
    };
    if relative.as_os_str().is_empty() {
        return true;
    }
    let is_dir = entry.kind == EntryKind::Dir;
    if rules.respect_gitignore && is_gitignored(folder, relative, is_dir) {
        return false;
    }
    if !excludes.patterns.is_empty() && excludes.matches(relative, is_dir) {
        return false;
    }
    true
}
