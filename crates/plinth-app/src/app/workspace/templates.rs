//! Native static Markdown document templates (Issue #451).
//!
//! Pure text templates stored in a workspace-relative folder (configured via
//! `files.templatesFolder`, or auto-detected across existing `.templates/` and
//! `templates/` directories for backward compatibility). Supports Obsidian-compatible
//! placeholders (`{{title}}`, `{{date}}`, `{{date:<fmt>}}`, `{{time}}`, `{{time:<fmt>}}`,
//! `{{cursor}}`) and smart YAML front matter merging on insertion without script execution.

use std::io;
use std::path::{Component, Path, PathBuf};

use plinth_core::Selection;
use plinth_core::edit::{Change, EditKind, Transaction};
use plinth_editor::{EntryKind, PreviewKind};
use plinth_i18n::t;

use super::picker::PickerMode;
use crate::app::{App, NoticeKind};

mod plugin;
pub(crate) use plugin::PluginTemplateTarget;

pub(crate) const DEFAULT_DATE_FORMAT: &str = "YYYY-MM-DD";
pub(crate) const DEFAULT_TIME_FORMAT: &str = "HH:mm";
const DEFAULT_TEMPLATE_DIRS: [&str; 2] = [".templates", "templates"];
const MAX_TEMPLATE_DEPTH: usize = 4;
const MAX_TEMPLATE_FILES: usize = 256;
const MAX_TEMPLATE_BYTES: u64 = 1024 * 1024;

/// What happens when the user confirms a template in the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TemplatePickerAction {
    /// Create a new note from the selected template in `target_dir` (or active note's dir / workspace root).
    NewNote { target_dir: Option<PathBuf> },
    /// Insert the selected template into the active document at the current cursor.
    Insert,
}

/// A discovered Markdown template inside a workspace template directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TemplateEntry {
    /// Display name without file extension (includes nested subpath relative to template root, e.g. `work/weekly`).
    pub(crate) name: String,
    /// Workspace-relative display path (e.g. `templates/meeting.md` or `.templates/daily.md`).
    pub(crate) rel_path: String,
    /// Absolute filesystem path to the template file.
    pub(crate) path: PathBuf,
}

/// Picker payload for [`PickerMode::Templates`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TemplatePicker {
    pub(crate) action: TemplatePickerAction,
    pub(crate) entries: Vec<TemplateEntry>,
    pub(crate) folder_label: String,
    pub(crate) warning: Option<String>,
}

/// Validation failure reasons for `files.templatesFolder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TemplateFolderError {
    Absolute,
    ParentTraversal,
    NullByte,
}

impl TemplateFolderError {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Absolute => t!("settings-templates-folder-absolute"),
            Self::ParentTraversal => t!("settings-templates-folder-traversal"),
            Self::NullByte => t!("settings-templates-folder-invalid"),
        }
    }
}

/// Resolved template scan roots and preferred target folder inside a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedRoots {
    /// Existing valid template directories to scan (label, absolute path).
    pub(crate) existing: Vec<(String, PathBuf)>,
    /// Preferred directory label for UI display and creating/opening the templates folder.
    pub(crate) preferred_label: String,
    /// Preferred absolute directory path for creating/opening the templates folder.
    pub(crate) preferred_path: PathBuf,
    /// Validated workspace-relative path matching `preferred_path` (safe for component-by-component creation).
    pub(crate) rel_path: PathBuf,
}

/// Result of scanning workspace template directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TemplateScan {
    pub(crate) entries: Vec<TemplateEntry>,
    pub(crate) folder_label: String,
    pub(crate) preferred_path: PathBuf,
    pub(crate) skipped: usize,
    pub(crate) truncated: bool,
}

/// Context passed into [`expand_template`].
#[derive(Debug, Clone)]
pub(crate) struct TemplateContext<'a> {
    pub(crate) title: &'a str,
    /// Local time `(year, month, day, hour, minute, second)` from `crate::system::local_time()`.
    pub(crate) now: (i32, i32, i32, i32, i32, i32),
    pub(crate) date_format: &'a str,
    pub(crate) time_format: &'a str,
}

/// Result of expanding template placeholders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExpandedTemplate {
    pub(crate) text: String,
    /// Byte offset in `text` of the first `{{cursor}}` marker, if any.
    pub(crate) cursor_byte: Option<usize>,
}

/// Validate a user-configured `files.templatesFolder` value.
///
/// Empty/whitespace input returns `Ok(None)` (auto-detect `.templates/` and `templates/`).
/// Rejects absolute paths, Windows prefixes, `..` traversal, and NUL bytes.
pub(crate) fn validate_templates_folder(raw: &str) -> Result<Option<PathBuf>, TemplateFolderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.contains('\0') {
        return Err(TemplateFolderError::NullByte);
    }
    let normalized = trimmed.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(TemplateFolderError::Absolute);
    }
    // Reject Windows drive-letter prefixes such as `C:/templates` or `C:foo` on every platform.
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(TemplateFolderError::Absolute);
    }
    let mut out = PathBuf::new();
    for component in Path::new(&normalized).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => out.push(part),
            Component::ParentDir => return Err(TemplateFolderError::ParentTraversal),
            Component::Prefix(_) | Component::RootDir => {
                return Err(TemplateFolderError::Absolute);
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Ok(None);
    }
    Ok(Some(out))
}

fn path_to_slash(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn canonical_inside(root_canonical: &Path, candidate: &Path) -> Result<PathBuf, String> {
    let canonical = plinth_config::files::canonicalize(candidate).map_err(|e| e.to_string())?;
    if !canonical.starts_with(root_canonical) {
        return Err(t!("workspace-template-folder-outside").to_owned());
    }
    Ok(canonical)
}

fn validate_existing_ancestors_inside(root_canonical: &Path, rel: &Path) -> Result<(), String> {
    let mut cur = root_canonical.to_path_buf();
    for component in rel.components() {
        let Component::Normal(part) = component else {
            return Err(t!("workspace-template-folder-outside").to_owned());
        };
        cur.push(part);
        match plinth_backend::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.is_symlink() {
                    return Err(t!("workspace-template-folder-outside").to_owned());
                }
                if !meta.is_dir() {
                    return Err(t!(
                        "workspace-template-folder-not-dir",
                        path = path_to_slash(rel)
                    ));
                }
                canonical_inside(root_canonical, &cur)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

/// Create `rel` component-by-component beneath `root_canonical`, refusing symlinks and non-dirs.
fn ensure_dir_inside_workspace(root_canonical: &Path, rel: &Path) -> io::Result<PathBuf> {
    let mut cur = root_canonical.to_path_buf();
    for component in rel.components() {
        let Component::Normal(part) = component else {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        };
        cur.push(part);
        match plinth_backend::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.is_symlink() {
                    return Err(io::Error::from(io::ErrorKind::PermissionDenied));
                }
                if !meta.is_dir() {
                    return Err(io::Error::from(io::ErrorKind::AlreadyExists));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                plinth_backend::fs::create_dir(&cur)?;
            }
            Err(e) => return Err(e),
        }
    }
    let dir_canon = plinth_config::files::canonicalize(&cur)?;
    if !dir_canon.starts_with(root_canonical) {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(dir_canon)
}

/// Resolve workspace template roots from `configured` (`files.templatesFolder`).
///
/// When `configured` is unset/empty, checks existing `.templates/` and `templates/` directories
/// for backward compatibility without creating either directory.
pub(crate) fn resolve_scan_roots(
    workspace_root: &Path,
    configured: Option<&str>,
) -> Result<ResolvedRoots, String> {
    let rel = match configured {
        Some(raw) => validate_templates_folder(raw).map_err(|e| e.message().to_owned())?,
        None => None,
    };
    let root_canonical =
        plinth_config::files::canonicalize(workspace_root).map_err(|e| e.to_string())?;

    if let Some(rel) = rel {
        let label = path_to_slash(&rel);
        validate_existing_ancestors_inside(&root_canonical, &rel)?;
        let candidate = root_canonical.join(&rel);
        let mut existing = Vec::new();
        let preferred_path = match plinth_backend::fs::symlink_metadata(&candidate) {
            Ok(meta) => {
                if meta.is_symlink() {
                    return Err(t!("workspace-template-folder-outside").to_owned());
                } else if meta.is_dir() {
                    let resolved = canonical_inside(&root_canonical, &candidate)?;
                    existing.push((label.clone(), resolved.clone()));
                    resolved
                } else {
                    return Err(t!("workspace-template-folder-not-dir", path = label));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => candidate,
            Err(e) => return Err(e.to_string()),
        };
        return Ok(ResolvedRoots {
            existing,
            preferred_label: label,
            preferred_path,
            rel_path: rel,
        });
    }

    let mut existing = Vec::new();
    let mut first_existing: Option<(String, PathBuf, PathBuf)> = None;
    for dir_name in DEFAULT_TEMPLATE_DIRS {
        let candidate = workspace_root.join(dir_name);
        match plinth_backend::fs::symlink_metadata(&candidate) {
            Ok(meta) if meta.is_dir() && !meta.is_symlink() => {
                if let Ok(resolved) = canonical_inside(&root_canonical, &candidate) {
                    if first_existing.is_none() {
                        first_existing = Some((
                            dir_name.to_owned(),
                            resolved.clone(),
                            PathBuf::from(dir_name),
                        ));
                    }
                    existing.push((dir_name.to_owned(), resolved));
                }
            }
            _ => {}
        }
    }
    let (preferred_label, preferred_path, rel_path) = first_existing.unwrap_or_else(|| {
        (
            "templates".to_owned(),
            workspace_root.join("templates"),
            PathBuf::from("templates"),
        )
    });
    Ok(ResolvedRoots {
        existing,
        preferred_label,
        preferred_path,
        rel_path,
    })
}

fn is_markdown_template_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

fn strip_template_ext(rel: &str) -> String {
    if let Some(stem) = rel
        .strip_suffix(".markdown")
        .or_else(|| rel.strip_suffix(".MARKDOWN"))
        .or_else(|| rel.strip_suffix(".md"))
        .or_else(|| rel.strip_suffix(".MD"))
    {
        stem.to_owned()
    } else if let Some((head, ext)) = rel.rsplit_once('.')
        && (ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
    {
        head.to_owned()
    } else {
        rel.to_owned()
    }
}

/// Scan resolved workspace template folders for Markdown template files.
///
/// Bounded by depth, file count, and file size; skips symlinks and hidden entries inside
/// the template root while still allowing `.templates/` itself as a root.
pub(crate) fn scan_templates(
    workspace_root: &Path,
    configured: Option<&str>,
) -> Result<TemplateScan, String> {
    let roots = resolve_scan_roots(workspace_root, configured)?;
    let mut entries = Vec::new();
    let mut skipped = 0usize;
    let mut truncated = false;

    'roots: for (root_label, root_dir) in &roots.existing {
        let mut stack: Vec<(PathBuf, usize)> = vec![(root_dir.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            let read_dir = match plinth_backend::fs::read_dir(&dir) {
                Ok(iter) => iter,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            let mut children = Vec::new();
            for item in read_dir {
                match item {
                    Ok(entry) => children.push(entry),
                    Err(_) => skipped += 1,
                }
            }
            children.sort_by_key(|e| e.name.to_string_lossy().to_lowercase());
            for child in children {
                let name_str = child.name.to_string_lossy();
                if name_str.starts_with('.') {
                    continue;
                }
                let path = child.path();
                let Ok(meta) = plinth_backend::fs::symlink_metadata(&path) else {
                    skipped += 1;
                    continue;
                };
                if meta.is_symlink() {
                    skipped += 1;
                    continue;
                }
                if meta.is_dir() {
                    if depth < MAX_TEMPLATE_DEPTH {
                        stack.push((path, depth + 1));
                    } else {
                        truncated = true;
                    }
                    continue;
                }
                if !meta.is_file() || !is_markdown_template_file(&path) {
                    continue;
                }
                if meta.len > MAX_TEMPLATE_BYTES {
                    skipped += 1;
                    continue;
                }
                if entries.len() >= MAX_TEMPLATE_FILES {
                    truncated = true;
                    break 'roots;
                }
                let Ok(rel_to_root) = path.strip_prefix(root_dir) else {
                    skipped += 1;
                    continue;
                };
                let rel_inner = path_to_slash(rel_to_root);
                let name = strip_template_ext(&rel_inner);
                let rel_path = format!("{root_label}/{rel_inner}");
                entries.push(TemplateEntry {
                    name,
                    rel_path,
                    path,
                });
            }
        }
    }

    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.rel_path.to_lowercase().cmp(&b.rel_path.to_lowercase()))
    });

    Ok(TemplateScan {
        entries,
        folder_label: roots.preferred_label,
        preferred_path: roots.preferred_path,
        skipped,
        truncated,
    })
}

/// Day of week using Sakamoto's algorithm: `0` = Sunday, `1` = Monday, ..., `6` = Saturday.
fn day_of_week(year: i32, month: i32, day: i32) -> usize {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    if !(1..=12).contains(&month) {
        return 0;
    }
    let y = if month < 3 { year - 1 } else { year };
    let idx = (y + y / 4 - y / 100 + y / 400 + OFFSETS[(month - 1) as usize] + day).rem_euclid(7);
    idx as usize
}

/// Format a local `(year, month, day, hour, minute, second)` tuple with Moment.js-style tokens.
///
/// Supports `[escaped literal]` segments and tokens:
/// `YYYY`, `YY`, `MMMM`, `MMM`, `MM`, `M`, `DD`, `D`, `dddd`, `ddd`, `HH`, `H`, `hh`, `h`,
/// `mm`, `m`, `ss`, `s`, `A`, `a`.
pub(crate) fn format_datetime(now: (i32, i32, i32, i32, i32, i32), format: &str) -> String {
    const MONTHS_FULL: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const MONTHS_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const DAYS_FULL: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const DAYS_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

    let (year, month, day, hour, minute, second) = now;
    let month_idx = (month - 1).clamp(0, 11) as usize;
    let dow = day_of_week(year, month, day);
    let hour12 = match hour.rem_euclid(12) {
        0 => 12,
        h => h,
    };
    let is_pm = hour >= 12;

    let mut out = String::with_capacity(format.len() + 8);
    let bytes = format.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let start = i + 1;
            if let Some(rel_end) = format[start..].find(']') {
                out.push_str(&format[start..start + rel_end]);
                i = start + rel_end + 1;
                continue;
            }
            out.push('[');
            i += 1;
            continue;
        }
        let rest = &format[i..];
        let matched = if rest.starts_with("YYYY") {
            out.push_str(&format!("{year:04}"));
            4
        } else if rest.starts_with("YY") {
            out.push_str(&format!("{:02}", year.rem_euclid(100)));
            2
        } else if rest.starts_with("MMMM") {
            out.push_str(MONTHS_FULL[month_idx]);
            4
        } else if rest.starts_with("MMM") {
            out.push_str(MONTHS_SHORT[month_idx]);
            3
        } else if rest.starts_with("MM") {
            out.push_str(&format!("{month:02}"));
            2
        } else if rest.starts_with('M') {
            out.push_str(&format!("{month}"));
            1
        } else if rest.starts_with("DD") {
            out.push_str(&format!("{day:02}"));
            2
        } else if rest.starts_with('D') {
            out.push_str(&format!("{day}"));
            1
        } else if rest.starts_with("dddd") {
            out.push_str(DAYS_FULL[dow]);
            4
        } else if rest.starts_with("ddd") {
            out.push_str(DAYS_SHORT[dow]);
            3
        } else if rest.starts_with("HH") {
            out.push_str(&format!("{hour:02}"));
            2
        } else if rest.starts_with('H') {
            out.push_str(&format!("{hour}"));
            1
        } else if rest.starts_with("hh") {
            out.push_str(&format!("{hour12:02}"));
            2
        } else if rest.starts_with('h') {
            out.push_str(&format!("{hour12}"));
            1
        } else if rest.starts_with("mm") {
            out.push_str(&format!("{minute:02}"));
            2
        } else if rest.starts_with('m') {
            out.push_str(&format!("{minute}"));
            1
        } else if rest.starts_with("ss") {
            out.push_str(&format!("{second:02}"));
            2
        } else if rest.starts_with('s') {
            out.push_str(&format!("{second}"));
            1
        } else if rest.starts_with('A') {
            out.push_str(if is_pm { "PM" } else { "AM" });
            1
        } else if rest.starts_with('a') {
            out.push_str(if is_pm { "pm" } else { "am" });
            1
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            ch.len_utf8()
        };
        i += matched;
    }
    out
}

/// Expand static Obsidian-compatible template variables in a single non-recursive pass.
///
/// Supported placeholders: `{{title}}`, `{{date}}`, `{{date:<format>}}`, `{{time}}`,
/// `{{time:<format>}}`, `{{cursor}}`. Unknown placeholders are left verbatim.
pub(crate) fn expand_template(raw: &str, ctx: &TemplateContext<'_>) -> ExpandedTemplate {
    let mut out = String::with_capacity(raw.len());
    let mut cursor_byte = None;
    let mut rest = raw;

    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            out.push_str(&rest[open..]);
            return ExpandedTemplate {
                text: out,
                cursor_byte,
            };
        };
        let expr = after_open[..close].trim();
        if expr == "title" {
            out.push_str(ctx.title);
        } else if expr == "date" {
            out.push_str(&format_datetime(ctx.now, ctx.date_format));
        } else if let Some(fmt) = expr.strip_prefix("date:") {
            let fmt = fmt.trim();
            let chosen = if fmt.is_empty() { ctx.date_format } else { fmt };
            out.push_str(&format_datetime(ctx.now, chosen));
        } else if expr == "time" {
            out.push_str(&format_datetime(ctx.now, ctx.time_format));
        } else if let Some(fmt) = expr.strip_prefix("time:") {
            let fmt = fmt.trim();
            let chosen = if fmt.is_empty() { ctx.time_format } else { fmt };
            out.push_str(&format_datetime(ctx.now, chosen));
        } else if expr == "cursor" {
            if cursor_byte.is_none() {
                cursor_byte = Some(out.len());
            }
        } else {
            out.push_str("{{");
            out.push_str(&after_open[..close]);
            out.push_str("}}");
        }
        rest = &after_open[close + 2..];
    }
    out.push_str(rest);
    ExpandedTemplate {
        text: out,
        cursor_byte,
    }
}

fn sanitize_template_stem(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "template".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn read_template_file_safe(workspace_root: &Path, path: &Path) -> Result<String, String> {
    let root_canon =
        plinth_config::files::canonicalize(workspace_root).map_err(|e| e.to_string())?;
    let meta = plinth_backend::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.is_symlink() || !meta.is_file() {
        return Err(t!("workspace-template-read-invalid").to_owned());
    }
    canonical_inside(&root_canon, path)?;
    if meta.len > MAX_TEMPLATE_BYTES {
        return Err(t!("workspace-template-too-large").to_owned());
    }
    plinth_backend::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// Normalize line endings in `expanded.text` to CRLF (`crlf == true`) or LF (`crlf == false`),
/// remapping `cursor_byte` accurately across multi-byte UTF-8 text.
fn normalize_expanded_eol(expanded: &ExpandedTemplate, crlf: bool) -> ExpandedTemplate {
    let eol = if crlf { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(expanded.text.len() + 8);
    let mut cursor_byte = None;
    let bytes = expanded.text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if cursor_byte.is_none() && expanded.cursor_byte == Some(i) {
            cursor_byte = Some(out.len());
        }
        if bytes[i] == b'\r' {
            out.push_str(eol);
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                if cursor_byte.is_none() && expanded.cursor_byte == Some(i + 1) {
                    cursor_byte = Some(out.len());
                }
                i += 2;
            } else {
                i += 1;
            }
        } else if bytes[i] == b'\n' {
            out.push_str(eol);
            i += 1;
        } else {
            let ch = expanded.text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    if cursor_byte.is_none() && expanded.cursor_byte == Some(bytes.len()) {
        cursor_byte = Some(out.len());
    }
    ExpandedTemplate {
        text: out,
        cursor_byte,
    }
}

fn byte_to_char_clamped(rope: &ropey::Rope, byte: usize) -> usize {
    let clamped = byte.min(rope.len_bytes());
    let mut at = clamped;
    while at > 0 && !is_rope_char_boundary(rope, at) {
        at -= 1;
    }
    rope.byte_to_char(at)
}

fn is_rope_char_boundary(rope: &ropey::Rope, byte: usize) -> bool {
    rope.try_byte_to_char(byte).is_ok()
}

fn build_scan_warning(skipped: usize, truncated: bool) -> Option<String> {
    if truncated && skipped > 0 {
        Some(t!("workspace-template-scan-incomplete", skipped = skipped))
    } else if truncated {
        Some(t!("workspace-template-scan-truncated").to_owned())
    } else if skipped > 0 {
        Some(t!("workspace-template-scan-skipped", skipped = skipped))
    } else {
        None
    }
}

impl App {
    /// Effective date format for templates and `/date` (`files.templateDateFormat` or `YYYY-MM-DD`).
    pub(in crate::app) fn effective_date_format(&self) -> &str {
        self.config
            .template_date_format
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_DATE_FORMAT)
    }

    /// Effective time format for templates and Insert Current Time (`files.templateTimeFormat` or `HH:mm`).
    pub(in crate::app) fn effective_time_format(&self) -> &str {
        self.config
            .template_time_format
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_TIME_FORMAT)
    }

    /// Workspace root used for templates (sidebar active root or editor root).
    pub(in crate::app) fn template_workspace_root(&self) -> Option<&Path> {
        self.sidebar_root().or_else(|| self.editor.root())
    }

    /// Copying a note needs readable source, even in live preview or when locked.
    pub(in crate::app) fn template_source(&self) -> Result<&plinth_editor::Document, &'static str> {
        let doc = self
            .editor
            .active()
            .ok_or_else(|| t!("workspace-template-no-active-doc"))?;
        (doc.edits_text() && !doc.is_pending() && doc.text().rope().is_some())
            .then_some(doc)
            .ok_or_else(|| t!("workspace-template-readonly-doc"))
    }

    pub(in crate::app) fn template_insert_target(
        &self,
    ) -> Result<&plinth_editor::Document, &'static str> {
        let doc = self.template_source()?;
        doc.readonly_reason()
            .is_none()
            .then_some(doc)
            .ok_or_else(|| t!("workspace-template-readonly-doc"))
    }

    /// Check availability and scan before a slash command consumes its trigger.
    pub(in crate::app) fn prepare_template_picker(
        &mut self,
        action: TemplatePickerAction,
    ) -> Option<TemplatePicker> {
        if matches!(action, TemplatePickerAction::Insert)
            && let Err(reason) = self.template_insert_target()
        {
            self.flash(reason);
            return None;
        }
        let Some(root) = self.template_workspace_root() else {
            self.flash(t!("workspace-template-no-workspace"));
            return None;
        };
        let scan = match scan_templates(root, self.config.templates_folder.as_deref()) {
            Ok(scan) => scan,
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("workspace-template-scan-failed", error = error),
                );
                return None;
            }
        };
        Some(TemplatePicker {
            action,
            entries: scan.entries,
            folder_label: scan.folder_label,
            warning: build_scan_warning(scan.skipped, scan.truncated),
        })
    }

    pub(in crate::app) fn open_template_picker(&mut self, action: TemplatePickerAction) {
        if let Some(picker) = self.prepare_template_picker(action) {
            self.show_template_picker(picker);
        }
    }

    pub(in crate::app) fn show_template_picker(&mut self, picker: TemplatePicker) {
        if let Some(msg) = &picker.warning {
            self.flash(msg.clone());
        }
        self.enter_picker(PickerMode::Templates(Box::new(picker)));
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    /// Re-filter the template picker rows against the current query.
    pub(in crate::app) fn template_picker_refresh(&mut self) {
        use crate::app::input::palette::{needle, rate};

        let Some(payload) = self.overlays.picker.template_picker() else {
            self.overlays.picker.hits.clear();
            return;
        };
        if payload.entries.is_empty() {
            self.overlays.picker.hits.clear();
            self.overlays.picker.selected = 0;
            self.overlays.picker.scroll = 0.0;
            return;
        }
        let query = needle(self.overlays.picker.input.text());
        if query.is_empty() {
            self.overlays.picker.hits = (0..payload.entries.len()).collect();
        } else {
            let mut ranked: Vec<_> = payload
                .entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let best = [entry.name.as_str(), entry.rel_path.as_str()]
                        .into_iter()
                        .filter_map(|text| rate(&query, text))
                        .min()?;
                    Some((best, index))
                })
                .collect();
            ranked.sort_by_key(|&(score, index)| (score, index));
            self.overlays.picker.hits = ranked.into_iter().map(|(_, index)| index).collect();
        }
        if self.overlays.picker.hits.is_empty() {
            self.overlays.picker.selected = 0;
        } else {
            self.overlays.picker.selected = self
                .overlays
                .picker
                .selected
                .min(self.overlays.picker.hits.len() - 1);
        }
        self.overlays.picker.scroll = 0.0;
    }

    /// Matched character indices inside a template row's name and relative path for highlighting.
    pub(crate) fn template_matched(&self, row_index: usize) -> (Vec<usize>, Vec<usize>) {
        use crate::app::input::palette::{matched, needle};

        let query = needle(self.overlays.picker.input.text());
        if query.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let Some(&hit) = self.overlays.picker.hits.get(row_index) else {
            return (Vec::new(), Vec::new());
        };
        let Some(entry) = self
            .overlays
            .picker
            .template_picker()
            .and_then(|p| p.entries.get(hit))
        else {
            return (Vec::new(), Vec::new());
        };
        (
            matched(&query, &entry.name),
            matched(&query, &entry.rel_path),
        )
    }

    /// Confirm the currently selected row in the template picker.
    pub(in crate::app) fn template_picker_accept(&mut self) {
        let Some(payload) = self.overlays.picker.template_picker().cloned() else {
            self.close_picker();
            return;
        };
        if payload.entries.is_empty() && self.overlays.picker.input.text().trim().is_empty() {
            self.close_picker();
            self.open_templates_folder();
            return;
        }
        let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(entry) = payload.entries.get(idx).cloned() else {
            return;
        };
        self.close_picker();
        match payload.action {
            TemplatePickerAction::NewNote { target_dir } => {
                self.create_note_from_template(&entry, target_dir);
            }
            TemplatePickerAction::Insert => {
                self.insert_template_into_active(&entry);
            }
        }
    }

    /// Create a new note in the workspace from `entry` without overwriting existing files.
    pub(in crate::app) fn create_note_from_template(
        &mut self,
        entry: &TemplateEntry,
        target_dir: Option<PathBuf>,
    ) -> Option<PathBuf> {
        let Some(workspace_root) = self.template_workspace_root().map(Path::to_path_buf) else {
            self.flash(t!("workspace-template-no-workspace"));
            return None;
        };
        let raw = match read_template_file_safe(&workspace_root, &entry.path) {
            Ok(text) => text,
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("workspace-template-read-failed", error = error),
                );
                return None;
            }
        };
        let preferred_dir = target_dir
            .or_else(|| {
                self.editor
                    .active()
                    .and_then(|d| d.path.as_deref())
                    .and_then(Path::parent)
                    .map(Path::to_path_buf)
            })
            .unwrap_or_else(|| workspace_root.clone());
        let root = self
            .workspace_folder_of(&preferred_dir)
            .unwrap_or(workspace_root);
        let default_ext = self.default_file_extension().dot_ext();
        let ext = if default_ext == ".txt" {
            ".md"
        } else {
            default_ext
        };
        let base_stem = Path::new(&entry.name)
            .file_name()
            .and_then(|s| s.to_str())
            .map(sanitize_template_stem)
            .unwrap_or_else(|| "template".to_owned());
        let now = crate::system::local_time();
        let date_format = self.effective_date_format().to_owned();
        let time_format = self.effective_time_format().to_owned();
        let use_crlf = self.config.default_line_ending == Some(plinth_config::DefaultEol::CrLf);

        let created = super::note_io::with_write_locks([root.as_path()], || {
            let root_canon = plinth_config::files::canonicalize(&root)?;
            let dir_canon = plinth_config::files::canonicalize(&preferred_dir)?;
            if !dir_canon.starts_with(&root_canon) {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            for n in 1..=1000 {
                let stem = if n == 1 {
                    base_stem.clone()
                } else {
                    format!("{base_stem} {n}")
                };
                let filename = format!("{stem}{ext}");
                let expanded = normalize_expanded_eol(
                    &expand_template(
                        &raw,
                        &TemplateContext {
                            title: &stem,
                            now,
                            date_format: &date_format,
                            time_format: &time_format,
                        },
                    ),
                    use_crlf,
                );
                match plinth_editor::create_at(
                    &root_canon,
                    &dir_canon,
                    &filename,
                    EntryKind::File,
                    expanded.text.as_bytes(),
                ) {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Ok(path) => return Ok((path, expanded)),
                    Err(error) => return Err(error),
                }
            }
            Err(io::Error::from(io::ErrorKind::AlreadyExists))
        });

        match created {
            Ok((path, expanded)) => {
                if let Some(ws) = &mut self.editor.workspace {
                    ws.created(&path);
                }
                self.picker_touched(vec![path.clone()]);
                self.note_links_changed(false, std::slice::from_ref(&path));
                let cursor_byte = expanded.cursor_byte.or_else(|| {
                    plinth_preview::markdown::properties::source_range(&expanded.text).map(|r| {
                        // Place caret on the first body line after closing front matter (and optional blank line).
                        let after = r.end;
                        let mut pos = expanded.text[after..]
                            .find('\n')
                            .map_or(expanded.text.len(), |n| {
                                (after + n + 1).min(expanded.text.len())
                            });
                        if let Some(rest) = expanded.text.get(pos..) {
                            if rest.starts_with("\r\n") {
                                pos += 2;
                            } else if rest.starts_with('\n') {
                                pos += 1;
                            }
                        }
                        pos.min(expanded.text.len())
                    })
                });
                let created_path = path.clone();
                self.open_then_with(
                    &path,
                    super::files::OpenTabOptions::force_new_tab(true),
                    move |app| {
                        let matches_created = app.editor.active().is_some_and(|doc| {
                            doc.path.as_deref() == Some(created_path.as_path())
                                && !doc.is_dirty()
                                && doc.selection.is_empty()
                                && doc.selection.head == 0
                        });
                        if !matches_created {
                            return;
                        }
                        if let Some(doc) = app.editor.active_mut()
                            && let Some(rope) = doc.text().rope()
                            && let Some(byte) = cursor_byte
                        {
                            let ch = byte_to_char_clamped(rope, byte);
                            doc.selection = plinth_core::Selection::point(ch);
                            doc.goal_cell = None;
                        }
                        if app.markdown_live() {
                            app.start_live_editing();
                            app.reset_blink();
                        }
                        app.focus = crate::app::Focus::Editor;
                        app.request_redraw();
                    },
                );
                Some(path)
            }
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!(
                        "workspace-template-create-failed",
                        error = error.to_string()
                    ),
                );
                None
            }
        }
    }

    /// Insert `entry` into the active editable document at the cursor, smartly merging YAML
    /// front matter for Markdown documents inside a single atomic undo transaction.
    pub(in crate::app) fn insert_template_into_active(&mut self, entry: &TemplateEntry) -> bool {
        let Some(workspace_root) = self.template_workspace_root() else {
            self.flash(t!("workspace-template-no-workspace"));
            return false;
        };
        let raw = match read_template_file_safe(workspace_root, &entry.path) {
            Ok(text) => text,
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("workspace-template-read-failed", error = error),
                );
                return false;
            }
        };
        self.insert_template_content(&raw)
    }

    /// Workspace and plugin templates must each pass their own file checks before expansion.
    fn insert_template_content(&mut self, raw: &str) -> bool {
        let Some(doc) = self.editor.active() else {
            self.flash(t!("workspace-template-no-active-doc"));
            return false;
        };
        let title = doc
            .path
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|s| s.to_str())
            .or(doc.title.as_deref())
            .unwrap_or_default();
        let expanded = expand_template(
            raw,
            &TemplateContext {
                title,
                now: crate::system::local_time(),
                date_format: self.effective_date_format(),
                time_format: self.effective_time_format(),
            },
        );
        self.apply_expanded_template(&expanded)
    }

    // Plan against the original rope. The header delta is applied only when forming the transaction.
    fn template_body_at_caret(
        &self,
        body: String,
        cursor: Option<usize>,
    ) -> Option<(String, usize)> {
        use plinth_richtext::commands;

        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        let cursor = cursor.unwrap_or(body.len());
        if self.markdown_live() {
            if self.virtual_tail_active() {
                let (_, prefix) = commands::plan_open_paragraph_below_body(rope, doc.selection)?;
                let mut text = if doc.line_ending == plinth_core::LineEnding::CrLf {
                    prefix.replace('\n', "\r\n")
                } else {
                    prefix
                };
                let offset = text.chars().count() + body.get(..cursor)?.chars().count();
                text.push_str(&body);
                return Some((text, offset));
            }
            if let Some(cell) = self.selected_missing_cell() {
                let plan = cell.insert_at(rope, &body, cursor);
                return Some((plan.insert, plan.selection.head - plan.replace.start));
            }
            if let Some(leaf) = self.live_leaf().filter(|leaf| leaf.table) {
                let (text, at) =
                    commands::plan_table_paste_at(rope, Some(&leaf), doc.selection, &body, cursor)?;
                let offset = text[..at].chars().count();
                return Some((text, offset));
            }
            if self.active_table_selection().is_some() {
                return None;
            }
        }
        let offset = body.get(..cursor)?.chars().count();
        Some((body, offset))
    }

    fn apply_expanded_template(&mut self, expanded: &ExpandedTemplate) -> bool {
        if self.markdown_live() {
            self.parse_markdown_inline();
        }
        let doc = match self.template_insert_target() {
            Ok(doc) => doc,
            Err(reason) => {
                self.flash(reason);
                return false;
            }
        };
        let is_markdown = doc.preview_kind() == Some(PreviewKind::Markdown);
        let is_crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let expanded = normalize_expanded_eol(expanded, is_crlf);
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let doc_lines_before = rope.len_lines();
        let doc_text = rope.to_string();
        let sel_from = doc.selection.from().min(rope.len_chars());
        let sel_to = doc.selection.to().min(rope.len_chars());
        use plinth_preview::markdown::properties::{self, TemplateInsertion};

        let merge = if is_markdown {
            match properties::plan_template_insertion(&doc_text, &expanded.text) {
                TemplateInsertion::Merge(merge) => Some(merge),
                TemplateInsertion::Plain => None,
                TemplateInsertion::Unsafe => {
                    self.notify(NoticeKind::Error, t!("workspace-template-merge-failed"));
                    return false;
                }
            }
        } else {
            None
        };
        let mut changes = Vec::with_capacity(2);
        let (body, cursor, start, end, delta) = if let Some(merge) = merge {
            let range = merge.front_matter_range;
            let fm_start = byte_to_char_clamped(rope, range.start);
            let fm_end = byte_to_char_clamped(rope, range.end);
            let delta =
                merge.front_matter_text.chars().count() as isize - (fm_end - fm_start) as isize;
            if doc_text[range.clone()] != merge.front_matter_text {
                changes.push(Change {
                    start: fm_start,
                    removed: doc_text[range].to_owned(),
                    inserted: merge.front_matter_text,
                });
            }
            let cursor = expanded
                .cursor_byte
                .and_then(|at| at.checked_sub(merge.body_start_in_template));
            (
                merge.body,
                cursor,
                sel_from.max(fm_end),
                sel_to.max(fm_end),
                delta,
            )
        } else {
            (expanded.text, expanded.cursor_byte, sel_from, sel_to, 0)
        };

        let after = if body.trim_start_matches('\u{feff}').trim().is_empty() {
            // A properties-only template must not turn a selection into a deletion.
            if changes.is_empty() {
                self.flash(t!("workspace-template-no-change"));
                return false;
            }
            let shift = |at: usize| {
                if at >= start {
                    at.saturating_add_signed(delta)
                } else {
                    at.min(start.saturating_add_signed(delta))
                }
            };
            Selection::new(shift(doc.selection.anchor), shift(doc.selection.head))
        } else {
            let Some((inserted, offset)) = self.template_body_at_caret(body, cursor) else {
                self.flash(t!("workspace-template-invalid-position"));
                return false;
            };
            let at = start.saturating_add_signed(delta);
            changes.push(Change {
                start: at,
                removed: rope.slice(start..end).to_string(),
                inserted,
            });
            Selection::point(at + offset)
        };

        // One undo restores both the original YAML and the entire selection, including direction.
        let tx = Transaction::new(changes, doc.selection, after, EditKind::Other);
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        if let Err(reason) = doc.apply_planned_edit([tx], []) {
            self.notify(NoticeKind::Error, reason);
            return false;
        }
        let doc_lines_changed = doc
            .text()
            .rope()
            .is_some_and(|r| r.len_lines() != doc_lines_before);
        self.clear_table_selection_overlay();
        self.finish_live_edit();
        if doc_lines_changed {
            self.relayout();
        }
        self.focus = crate::app::Focus::Editor;
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// Insert the current local date using `files.templateDateFormat`.
    pub(in crate::app) fn insert_current_date(&mut self) -> bool {
        let formatted = format_datetime(crate::system::local_time(), self.effective_date_format());
        self.insert_formatted_stamp(&formatted)
    }

    /// Insert the current local time using `files.templateTimeFormat`.
    pub(in crate::app) fn insert_current_time(&mut self) -> bool {
        let formatted = format_datetime(crate::system::local_time(), self.effective_time_format());
        self.insert_formatted_stamp(&formatted)
    }

    fn insert_formatted_stamp(&mut self, text: &str) -> bool {
        self.apply_expanded_template(&ExpandedTemplate {
            text: text.to_owned(),
            cursor_byte: None,
        })
    }

    /// Save a copy of the active document into the resolved templates folder without overwriting.
    pub(in crate::app) fn save_active_as_template(&mut self) -> Option<PathBuf> {
        let Some(root) = self.template_workspace_root().map(Path::to_path_buf) else {
            self.flash(t!("workspace-template-no-workspace"));
            return None;
        };
        let (stem, content) = {
            let doc = match self.template_source() {
                Ok(doc) => doc,
                Err(reason) => {
                    self.flash(reason);
                    return None;
                }
            };
            let rope = doc.text().rope()?;
            let stem = doc
                .path
                .as_deref()
                .and_then(Path::file_stem)
                .and_then(|s| s.to_str())
                .map(sanitize_template_stem)
                .unwrap_or_else(|| {
                    sanitize_template_stem(doc.title.as_deref().unwrap_or("template"))
                });
            (stem, rope.to_string())
        };
        let roots = match resolve_scan_roots(&root, self.config.templates_folder.as_deref()) {
            Ok(roots) => roots,
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("workspace-template-scan-failed", error = error),
                );
                return None;
            }
        };
        let saved = super::note_io::with_write_locks([root.as_path()], || {
            let root_canon = plinth_config::files::canonicalize(&root)?;
            let dir_canon = ensure_dir_inside_workspace(&root_canon, &roots.rel_path)?;
            for n in 1..=1000 {
                let filename = if n == 1 {
                    format!("{stem}.md")
                } else {
                    format!("{stem} {n}.md")
                };
                match plinth_editor::create_at(
                    &root_canon,
                    &dir_canon,
                    &filename,
                    EntryKind::File,
                    content.as_bytes(),
                ) {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    result => return result,
                }
            }
            Err(io::Error::from(io::ErrorKind::AlreadyExists))
        });
        match saved {
            Ok(path) => {
                if let Some(ws) = &mut self.editor.workspace {
                    ws.created(&path);
                }
                self.picker_touched(vec![path.clone()]);
                let rel = path
                    .strip_prefix(&root)
                    .map(path_to_slash)
                    .unwrap_or_else(|_| path.display().to_string());
                self.flash_done(t!("workspace-template-saved", path = rel));
                Some(path)
            }
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("workspace-template-save-failed", error = error.to_string()),
                );
                None
            }
        }
    }

    /// Ensure the resolved templates folder exists and reveal it in the system file manager.
    pub(in crate::app) fn open_templates_folder(&mut self) {
        let Some(root) = self.template_workspace_root().map(Path::to_path_buf) else {
            self.flash(t!("workspace-template-no-workspace"));
            return;
        };
        let roots = match resolve_scan_roots(&root, self.config.templates_folder.as_deref()) {
            Ok(roots) => roots,
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("workspace-template-scan-failed", error = error),
                );
                return;
            }
        };
        let existed = plinth_backend::fs::exists(&roots.preferred_path);
        if !existed {
            let create = super::note_io::with_write_locks([root.as_path()], || {
                let root_canon = plinth_config::files::canonicalize(&root)?;
                ensure_dir_inside_workspace(&root_canon, &roots.rel_path)
            });
            match create {
                Ok(dir) => {
                    if let Some(ws) = &mut self.editor.workspace {
                        ws.created(&dir);
                    }
                    self.flash_done(t!(
                        "workspace-template-folder-created",
                        path = roots.preferred_label.clone()
                    ));
                }
                Err(error) => {
                    self.notify(
                        NoticeKind::Error,
                        t!(
                            "workspace-template-folder-create-failed",
                            error = error.to_string()
                        ),
                    );
                    return;
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.reveal_in_file_manager(&roots.preferred_path);
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.flash(t!(
                "workspace-template-folder-ready",
                path = roots.preferred_label
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_datetime_supports_moment_tokens_and_escapes() {
        // 2026-12-25 is a Friday.
        let fri_pm = (2026, 12, 25, 14, 5, 9);
        assert_eq!(format_datetime(fri_pm, "YYYY-MM-DD"), "2026-12-25");
        assert_eq!(format_datetime(fri_pm, "YY/M/D"), "26/12/25");
        assert_eq!(
            format_datetime(fri_pm, "MMMM MMM dddd ddd"),
            "December Dec Friday Fri"
        );
        assert_eq!(format_datetime(fri_pm, "HH:mm:ss"), "14:05:09");
        assert_eq!(format_datetime(fri_pm, "H:m:s"), "14:5:9");
        assert_eq!(
            format_datetime(fri_pm, "hh:mm A / h:mm a"),
            "02:05 PM / 2:05 pm"
        );
        assert_eq!(
            format_datetime(fri_pm, "[Date:] YYYY-MM-DD [at] HH:mm"),
            "Date: 2026-12-25 at 14:05"
        );

        let midnight = (2026, 1, 4, 0, 0, 0); // Sunday
        assert_eq!(format_datetime(midnight, "dddd hh:mm A"), "Sunday 12:00 AM");
        let noon = (2026, 1, 5, 12, 30, 0); // Monday
        assert_eq!(format_datetime(noon, "ddd hh:mm A"), "Mon 12:30 PM");
    }

    #[test]
    fn expand_template_handles_all_vars_cursor_unknowns_and_no_recursion() {
        let now = (2026, 12, 25, 9, 7, 30);
        let raw = "# {{title}}\nDate: {{date}}\nCustom: {{date:YYYY/MM/DD}}\nTime: {{time}}\nT2: {{time:hh:mm A}}\nBody: {{cursor}}\nKeep: {{unknown}}\nSecond: {{cursor}}";
        let out = expand_template(
            raw,
            &TemplateContext {
                title: "Notes about {{date}}",
                now,
                date_format: "YYYY-MM-DD",
                time_format: "HH:mm",
            },
        );
        assert_eq!(
            out.text,
            "# Notes about {{date}}\nDate: 2026-12-25\nCustom: 2026/12/25\nTime: 09:07\nT2: 09:07 AM\nBody: \nKeep: {{unknown}}\nSecond: "
        );
        let cursor = out.cursor_byte.expect("cursor offset");
        assert_eq!(&out.text[cursor..cursor + 1], "\n");
        assert_eq!(out.text[..cursor].lines().last().unwrap(), "Body: ");
    }

    #[test]
    fn validate_templates_folder_rejects_escapes_and_accepts_relative_paths() {
        assert_eq!(validate_templates_folder("").unwrap(), None);
        assert_eq!(validate_templates_folder("   ").unwrap(), None);
        assert_eq!(
            validate_templates_folder("templates").unwrap(),
            Some(PathBuf::from("templates"))
        );
        assert_eq!(
            validate_templates_folder(".templates").unwrap(),
            Some(PathBuf::from(".templates"))
        );
        assert_eq!(
            validate_templates_folder("./meta\\templates/").unwrap(),
            Some(PathBuf::from("meta/templates"))
        );
        assert_eq!(
            validate_templates_folder("/etc/passwd").unwrap_err(),
            TemplateFolderError::Absolute
        );
        assert_eq!(
            validate_templates_folder("C:\\templates").unwrap_err(),
            TemplateFolderError::Absolute
        );
        assert_eq!(
            validate_templates_folder("../outside").unwrap_err(),
            TemplateFolderError::ParentTraversal
        );
        assert_eq!(
            validate_templates_folder("a/../../outside").unwrap_err(),
            TemplateFolderError::ParentTraversal
        );
        assert_eq!(
            validate_templates_folder("bad\0dir").unwrap_err(),
            TemplateFolderError::NullByte
        );
    }

    #[test]
    fn scan_templates_supports_legacy_dot_templates_and_custom_dirs() {
        let dir = std::env::temp_dir().join(format!(
            "plinth-templates-scan-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".templates")).unwrap();
        std::fs::write(dir.join(".templates/daily.md"), "# {{title}}").unwrap();
        std::fs::write(dir.join(".templates/.hidden.md"), "ignore").unwrap();
        std::fs::write(dir.join(".templates/notes.txt"), "ignore").unwrap();

        let scan = scan_templates(&dir, None).unwrap();
        assert_eq!(scan.folder_label, ".templates");
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.entries[0].name, "daily");
        assert_eq!(scan.entries[0].rel_path, ".templates/daily.md");

        // Adding `templates/` scans both without losing `.templates/`.
        std::fs::create_dir_all(dir.join("templates/work")).unwrap();
        std::fs::write(dir.join("templates/work/weekly.markdown"), "# Weekly").unwrap();
        let both = scan_templates(&dir, None).unwrap();
        assert_eq!(both.folder_label, ".templates");
        assert_eq!(
            both.entries
                .iter()
                .map(|e| e.rel_path.as_str())
                .collect::<Vec<_>>(),
            [".templates/daily.md", "templates/work/weekly.markdown"]
        );

        // The stack visits z first. Hitting its depth limit cannot hide a sibling or a second root.
        std::fs::create_dir_all(dir.join(".templates/a")).unwrap();
        std::fs::write(dir.join(".templates/a/note.md"), "# Note").unwrap();
        let deep = dir
            .join(".templates/z")
            .join("x/".repeat(MAX_TEMPLATE_DEPTH));
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("hidden.md"), "too deep").unwrap();
        let partial = scan_templates(&dir, None).unwrap();
        assert!(partial.truncated);
        assert_eq!(
            partial
                .entries
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
            ["a/note", "daily", "work/weekly"]
        );

        // Explicit folder scopes strictly to configured path.
        let custom = scan_templates(&dir, Some("templates")).unwrap();
        assert_eq!(custom.folder_label, "templates");
        assert_eq!(custom.entries.len(), 1);
        assert_eq!(custom.entries[0].name, "work/weekly");

        // Non-directory configured path reports error clearly.
        std::fs::write(dir.join("plain-file"), "x").unwrap();
        assert!(scan_templates(&dir, Some("plain-file")).is_err());

        // Oversized file is skipped and reported.
        let big = vec![b'a'; (MAX_TEMPLATE_BYTES + 10) as usize];
        std::fs::write(dir.join("templates/huge.md"), big).unwrap();
        let with_big = scan_templates(&dir, Some("templates")).unwrap();
        assert_eq!(with_big.entries.len(), 1);
        assert_eq!(with_big.skipped, 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_expanded_eol_remaps_cursor_accurately() {
        let input = ExpandedTemplate {
            text: "标题\n正文\n".to_owned(),
            cursor_byte: Some("标题\n".len()),
        };
        let to_crlf = normalize_expanded_eol(&input, true);
        assert_eq!(to_crlf.text, "标题\r\n正文\r\n");
        assert_eq!(to_crlf.cursor_byte, Some("标题\r\n".len()));

        let to_lf = normalize_expanded_eol(&to_crlf, false);
        assert_eq!(to_lf.text, "标题\n正文\n");
        assert_eq!(to_lf.cursor_byte, Some("标题\n".len()));

        // Cursor at end of string stays at end of string.
        let end_cursor = ExpandedTemplate {
            text: "a\nb".to_owned(),
            cursor_byte: Some(3),
        };
        assert_eq!(
            normalize_expanded_eol(&end_cursor, true).cursor_byte,
            Some(4)
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlink_ancestor_cannot_create_template_dir_outside_workspace() {
        let base = std::env::temp_dir().join(format!(
            "plinth-templates-symlink-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let ws = base.join("ws");
        let outside = base.join("outside");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, ws.join("escape")).unwrap();

        assert!(resolve_scan_roots(&ws, Some("escape/sub")).is_err());
        let ws_canon = plinth_config::files::canonicalize(&ws).unwrap();
        assert!(ensure_dir_inside_workspace(&ws_canon, Path::new("escape/sub")).is_err());
        assert!(
            !outside.join("sub").exists(),
            "must never create directory outside workspace via symlink ancestor"
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
