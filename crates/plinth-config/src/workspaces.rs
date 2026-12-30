//! Private workspace registry (`workspaces.json`) and first-run managed workspace seeding.
//!
//! Stores Plinth's managed and mounted workspaces in Plinth's own application state directory.
//! Mounted local folders are indexed in-place without cloning files, creating symlinks, or
//! writing `.plinth/` metadata directories inside external user folders.

use std::path::{Path, PathBuf};

use crate::files::{canonicalize, state_dir};
use crate::json::Json;

/// Schema version for `workspaces.json`.
pub const WORKSPACES_SCHEMA_VERSION: u32 = 1;

/// Origin / ownership model of a registered workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceKind {
    /// Workspace created and managed inside Plinth's application workspace root.
    Managed,
    /// Existing local or cloud-synced user folder referenced in-place without copying.
    Mounted,
}

impl WorkspaceKind {
    /// Serialized string identifier used inside `workspaces.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::Mounted => "mounted",
        }
    }

    fn parse(raw: &str) -> Self {
        match raw {
            "managed" => Self::Managed,
            _ => Self::Mounted,
        }
    }
}

/// Metadata for a single managed or mounted workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceEntry {
    /// Stable workspace identifier.
    pub id: String,
    /// Human-readable workspace label.
    pub name: String,
    /// Local directory path for this workspace.
    pub path: PathBuf,
    /// Whether this workspace is Plinth-managed or mounted in-place.
    pub kind: WorkspaceKind,
    /// Relative paths pinned to the top of the workspace file tree (stored privately here).
    pub pinned_files: Vec<String>,
    /// Unix timestamp (seconds) of the last time this workspace was opened.
    pub last_opened: u64,
}

/// Private registry persisted at `<state_dir>/workspaces.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRegistry {
    /// Registry schema version.
    pub version: u32,
    /// Identifier of the most recently active workspace.
    pub active: Option<String>,
    /// Registered workspaces ordered most-recent-first.
    pub workspaces: Vec<WorkspaceEntry>,
}

impl Default for WorkspaceRegistry {
    fn default() -> Self {
        Self {
            version: WORKSPACES_SCHEMA_VERSION,
            active: None,
            workspaces: Vec::new(),
        }
    }
}

/// Returns the private registry file path (`<state_dir>/workspaces.json`).
pub fn workspaces_path() -> Option<PathBuf> {
    let dir = state_dir()?;
    Some(dir.join("workspaces.json"))
}

/// Returns the root folder where Plinth-managed workspaces live (`<state_dir>/workspaces`).
pub fn managed_workspaces_root() -> Option<PathBuf> {
    let dir = state_dir()?;
    Some(dir.join("workspaces"))
}

/// Returns whether the active locale starts with Chinese (`zh`).
pub fn locale_is_chinese() -> bool {
    plinth_i18n::locale() == plinth_i18n::Locale::ZhCn
}

/// Generates localized initial `Welcome.md` content for a newly seeded managed workspace.
pub fn welcome_markdown(zh: bool) -> &'static str {
    if zh {
        "# 欢迎来到 Plinth\n\n\
这是 Plinth 为你准备的默认**个人工作区**——所有笔记都是干净的本地 `.md` 纯文本文件，绝不锁定在专有数据库中。\n\n\
## 快速上手\n\n\
- `⌘P`：统一命令面板（搜索文档、命令与设置，支持拼音首字母，如 `zt` / `sz`）\n\
- `⌘\\`：收起或展开侧边栏（收起时鼠标悬停窗口最左缘 `5px` 可自动滑出预览）\n\
- `⌘,`：打开设置与**工作区管理**（可直接打开电脑上的任意文件夹，不复制、不创建隐藏目录）\n\n\
## 即时预览与排版示例\n\n\
- [x] 原生 Rust CPU 光栅化渲染引擎（macOS 基于 IOSurface），极速冷启动与低内存占用\n\
- [ ] 点击这一行前的复选框，直接体验所见即所得实时编辑\n\
- [ ] 在左上角工作区菜单中选择「打开文件夹…」直接接入你现有的笔记目录\n\n\
> [!TIP] 纯文本单一真相源\n\
> 你可以在 Plinth 中使用行内数学公式 $E = mc^2$、表格与代码块，所有语法都会忠实保存在标准 Markdown 原文中。\n\n\
| 能力 | Plinth 原生体验 |\n\
| --- | --- |\n\
| 存储底座 | 100% 本地纯文本 Markdown，无专有格式污染 |\n\
| 本地目录 | 直接打开原文件，不复制、不建软链接、不留隐藏配置 |\n\
| 光标渲染 | 指数平滑滑行硬件光标，极低功耗 |\n\n\
```rust\n\
fn hello_plinth() {\n\
    println!(\"Fast, calm, plain-text Markdown.\");\n\
}\n\
```\n\n\
桌面版默认发送使用统计，包括随机安装标识、版本、系统信息和启动耗时区间，不含笔记正文。可在「设置 → 关于 → 隐私」关闭「使用体验改进」。\n"
    } else {
        "# Welcome to Plinth\n\n\
This is your default **Personal Workspace** in Plinth. Every note lives as a clean local `.md` plain-text file with zero vendor lock-in.\n\n\
## Quick Start\n\n\
- `⌘P` / `Ctrl+P`: Unified palette across files, commands, and settings (supports Pinyin initials too)\n\
- `⌘\\` / `Ctrl+B`: Toggle the sidebar (when collapsed, hover the left `5px` window edge to auto-peek)\n\
- `⌘,` / `Ctrl+,`: Open Settings › **Workspaces** to switch workspaces or open existing folders directly\n\n\
## Live Markdown Tryout\n\n\
- [x] Native Rust CPU rasterizer (`IOSurface` on macOS) with instant cold start and low memory\n\
- [ ] Click this checkbox or edit any heading to experience seamless WYSIWYG Markdown\n\
- [ ] Use the top workspace switcher to choose **Open Folder…** at any time\n\n\
> [!TIP] Plain-Text Single Source of Truth\n\
> Inline math like $E = mc^2$, callouts, tables, and code blocks are stored directly as clean, portable Markdown.\n\n\
| Capability | Plinth Design |\n\
| --- | --- |\n\
| Storage | 100% local plain-text Markdown, zero proprietary database |\n\
| Local Folders | Opened directly in place: no copying, no symlinks, no hidden clutter |\n\
| Caret Motion | Smooth exponential gliding hardware caret with low idle power |\n\n\
```rust\n\
fn hello_plinth() {\n\
    println!(\"Fast, calm, plain-text Markdown.\");\n\
}\n\
```\n\n\
By default, the desktop app sends usage reports with a random installation ID, version, system details and startup time range. Reports exclude note content. Turn off **Help Improve Plinth** in **Settings → About → Privacy**.\n"
    }
}

/// Sanitizes a workspace display name into a safe single-segment directory name.
pub fn sanitize_workspace_dir_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ' || c == '-');
    if trimmed.is_empty() {
        "workspace".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Returns minimal localized starter Markdown for a user-created named workspace.
pub fn starter_markdown(name: &str, zh: bool) -> String {
    if zh {
        format!(
            "# {name}\n\n\
这是一个纯文本 Markdown 工作区——所有笔记都直接保存为本地 `.md` 文件。\n\n\
- 按 `⌘N` / `Ctrl+N` 新建文档，按 `⌘P` / `Ctrl+P` 快速跳转文档、命令或设置\n\
- 目录、双向链接与实时预览会随着你的笔记自动同步\n"
        )
    } else {
        format!(
            "# {name}\n\n\
This is a plain-text Markdown workspace — every note is saved directly as a local `.md` file.\n\n\
- Press `⌘N` / `Ctrl+N` to create a note, or `⌘P` / `Ctrl+P` to jump to files, commands, or settings\n\
- Outline headings, backlinks, and live formatting update automatically as you write\n"
        )
    }
}

/// Creates a managed workspace folder at `dir`, seeds a localized `Welcome.md` if empty, and returns its entry.
///
/// # Errors
///
/// Returns an I/O error if `dir` cannot be created or `Welcome.md` cannot be written.
pub fn bootstrap_managed_workspace(
    dir: &Path,
    name: &str,
    zh: bool,
) -> std::io::Result<WorkspaceEntry> {
    bootstrap_with_note(dir, name, welcome_markdown(zh))
}

/// Creates a named managed workspace folder at `dir`, seeds a minimal starter `Welcome.md` if empty, and returns its entry.
///
/// # Errors
///
/// Returns an I/O error if `dir` cannot be created or `Welcome.md` cannot be written.
pub fn bootstrap_named_workspace(
    dir: &Path,
    name: &str,
    zh: bool,
) -> std::io::Result<WorkspaceEntry> {
    bootstrap_with_note(dir, name, &starter_markdown(name, zh))
}

fn bootstrap_with_note(
    dir: &Path,
    name: &str,
    starter_note: &str,
) -> std::io::Result<WorkspaceEntry> {
    std::fs::create_dir_all(dir)?;
    let canon = canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let has_markdown = std::fs::read_dir(&canon).ok().is_some_and(|entries| {
        entries.flatten().any(|entry| {
            entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        })
    });
    if !has_markdown {
        let welcome = canon.join("Welcome.md");
        if !welcome.exists() {
            std::fs::write(&welcome, starter_note)?;
        }
    }
    let id = workspace_id_for(&canon);
    Ok(WorkspaceEntry {
        id,
        name: name.to_owned(),
        path: canon,
        kind: WorkspaceKind::Managed,
        pinned_files: Vec::new(),
        last_opened: now_unix_secs(),
    })
}

impl WorkspaceRegistry {
    /// Loads the registry from `workspaces_path()`, returning an empty registry if missing or unreadable.
    pub fn load() -> Self {
        let Some(path) = workspaces_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    /// Saves the registry to `workspaces_path()`.
    pub fn save(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = workspaces_path() {
            let _ = self.save_to(&path);
        }
    }

    /// Reads and parses a registry file from `path`.
    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let Some(json) = Json::parse(&raw) else {
            return Self::default();
        };
        parse_registry(&json).unwrap_or_default()
    }

    /// Atomically persists the registry to `path`.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if the parent directory cannot be created or the file cannot be written.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        crate::files::write_atomic(path, &to_json(self).write(0))
    }

    /// Looks up a registered workspace by path (resolving canonical equality when available).
    pub fn find_by_path(&self, path: &Path) -> Option<&WorkspaceEntry> {
        let canon = canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.workspaces
            .iter()
            .find(|w| w.path == path || w.path == canon)
    }

    fn find_index_by_path(&self, path: &Path) -> Option<usize> {
        let canon = canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.workspaces
            .iter()
            .position(|w| w.path == path || w.path == canon)
    }

    /// Returns whether `path` belongs to a Plinth-managed workspace.
    pub fn is_managed(&self, path: &Path) -> bool {
        self.find_by_path(path)
            .is_some_and(|w| w.kind == WorkspaceKind::Managed)
    }

    /// Registers `path` as a `Mounted` workspace if not already present, touching `last_opened`.
    pub fn ensure_mounted(&mut self, path: &Path) -> &WorkspaceEntry {
        let canon = canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let now = now_unix_secs();
        if let Some(idx) = self.find_index_by_path(&canon) {
            self.workspaces[idx].last_opened = now;
            return &self.workspaces[idx];
        }
        let name = canon
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("Workspace")
            .to_owned();
        let entry = WorkspaceEntry {
            id: workspace_id_for(&canon),
            name,
            path: canon,
            kind: WorkspaceKind::Mounted,
            pinned_files: Vec::new(),
            last_opened: now,
        };
        self.workspaces.push(entry);
        let idx = self.workspaces.len() - 1;
        &self.workspaces[idx]
    }

    /// Registers or updates a `Managed` workspace entry.
    pub fn upsert_managed(&mut self, entry: WorkspaceEntry) {
        if let Some(idx) = self.find_index_by_path(&entry.path) {
            self.workspaces[idx].name = entry.name;
            self.workspaces[idx].kind = WorkspaceKind::Managed;
            self.workspaces[idx].last_opened = entry.last_opened;
        } else {
            self.workspaces.insert(0, entry);
        }
    }

    /// Marks the workspace at `path` as active and promotes it to the front.
    pub fn mark_active(&mut self, path: &Path) {
        let canon = canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let now = now_unix_secs();
        if let Some(idx) = self.find_index_by_path(&canon) {
            let mut entry = self.workspaces.remove(idx);
            entry.last_opened = now;
            self.active = Some(entry.id.clone());
            self.workspaces.insert(0, entry);
        }
    }

    /// Renames a registered workspace by path, returning `true` when updated.
    pub fn rename_by_path(&mut self, path: &Path, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Some(idx) = self.find_index_by_path(path) else {
            return false;
        };
        if self.workspaces[idx].name == trimmed {
            return false;
        }
        self.workspaces[idx].name = trimmed.to_owned();
        true
    }

    /// Removes a workspace registration by path without touching any files on disk.
    pub fn remove_by_path(&mut self, path: &Path) -> bool {
        let Some(idx) = self.find_index_by_path(path) else {
            return false;
        };
        let removed = self.workspaces.remove(idx);
        if self.active.as_deref() == Some(removed.id.as_str()) {
            self.active = self.workspaces.first().map(|w| w.id.clone());
        }
        true
    }

    /// Toggles a private workspace pin for `rel_path` (relative to `root`). Returns new pinned state.
    pub fn toggle_pin(&mut self, root: &Path, rel_path: &str) -> bool {
        let idx = match self.find_index_by_path(root) {
            Some(i) => i,
            None => {
                self.ensure_mounted(root);
                self.find_index_by_path(root).unwrap_or(0)
            }
        };
        let pins = &mut self.workspaces[idx].pinned_files;
        if let Some(pos) = pins.iter().position(|p| p == rel_path) {
            pins.remove(pos);
            false
        } else {
            pins.push(rel_path.to_owned());
            true
        }
    }

    /// Replaces the private workspace pin list for `root`.
    pub fn set_pins(&mut self, root: &Path, pins: Vec<String>) {
        if let Some(idx) = self.find_index_by_path(root) {
            self.workspaces[idx].pinned_files = pins;
        }
    }

    /// Returns whether `rel_path` is pinned inside the workspace at `root`.
    pub fn is_pinned(&self, root: &Path, rel_path: &str) -> bool {
        self.find_by_path(root)
            .is_some_and(|w| w.pinned_files.iter().any(|p| p == rel_path))
    }

    /// Returns pinned relative paths recorded for `root`.
    pub fn pinned_for(&self, root: &Path) -> &[String] {
        self.find_by_path(root)
            .map_or(&[], |w| w.pinned_files.as_slice())
    }
}

fn workspace_id_for(path: &Path) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in path.to_string_lossy().as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("ws-{hash:016x}")
}

fn now_unix_secs() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

fn parse_registry(json: &Json) -> Option<WorkspaceRegistry> {
    let obj = json.as_object()?;
    let version = obj
        .get("version")
        .and_then(Json::as_number)
        .map_or(WORKSPACES_SCHEMA_VERSION, |n| n as u32);
    let active = obj.get("active").and_then(Json::as_str).map(str::to_owned);
    let mut workspaces = Vec::new();
    if let Some(items) = obj.get("workspaces").and_then(Json::as_array) {
        for item in items {
            let Some(entry) = item.as_object() else {
                continue;
            };
            let Some(path) = entry.get("path").and_then(Json::as_str).map(PathBuf::from) else {
                continue;
            };
            let id = entry
                .get("id")
                .and_then(Json::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| workspace_id_for(&path));
            let name = entry
                .get("name")
                .and_then(Json::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Workspace")
                        .to_owned()
                });
            let kind = entry
                .get("kind")
                .and_then(Json::as_str)
                .map_or(WorkspaceKind::Mounted, WorkspaceKind::parse);
            let pinned_files = entry
                .get("pinnedFiles")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Json::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let last_opened = entry
                .get("lastOpened")
                .and_then(Json::as_number)
                .filter(|n| *n >= 0.0)
                .map_or(0, |n| n as u64);
            workspaces.push(WorkspaceEntry {
                id,
                name,
                path,
                kind,
                pinned_files,
                last_opened,
            });
        }
    }
    Some(WorkspaceRegistry {
        version,
        active,
        workspaces,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn to_json(registry: &WorkspaceRegistry) -> Json {
    let entries = registry
        .workspaces
        .iter()
        .map(|w| {
            Json::object(vec![
                ("id", Json::String(w.id.clone())),
                ("name", Json::String(w.name.clone())),
                ("path", Json::String(w.path.display().to_string())),
                ("kind", Json::String(w.kind.as_str().to_owned())),
                (
                    "pinnedFiles",
                    Json::Array(w.pinned_files.iter().cloned().map(Json::String).collect()),
                ),
                ("lastOpened", Json::Number(w.last_opened as f64)),
            ])
        })
        .collect();
    let mut fields = vec![
        ("version", Json::Number(registry.version as f64)),
        ("workspaces", Json::Array(entries)),
    ];
    if let Some(active) = &registry.active {
        fields.push(("active", Json::String(active.clone())));
    }
    Json::object(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_mounts_pins_and_unmounts_without_touching_external_folder() {
        let root = std::env::temp_dir().join(format!(
            "plinth-ws-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let external = root.join("external-vault");
        let reg_file = root.join("workspaces.json");
        std::fs::create_dir_all(&external).unwrap();
        std::fs::write(external.join("note.md"), "# Note\n").unwrap();

        let mut reg = WorkspaceRegistry::default();
        let kind = reg.ensure_mounted(&external).kind;
        assert_eq!(kind, WorkspaceKind::Mounted);
        reg.mark_active(&external);
        assert!(reg.toggle_pin(&external, "note.md"));
        assert!(reg.is_pinned(&external, "note.md"));
        reg.save_to(&reg_file).unwrap();

        // Reload roundtrip preserves entry, kind, and private pin without writing `.plinth/`.
        let mut reloaded = WorkspaceRegistry::load_from(&reg_file);
        assert_eq!(reloaded.workspaces.len(), 1);
        assert_eq!(reloaded.pinned_for(&external), ["note.md"]);
        assert!(!external.join(".plinth").exists());

        // Unmounting deletes only registry metadata, keeping disk files intact.
        assert!(reloaded.remove_by_path(&external));
        assert!(reloaded.workspaces.is_empty());
        assert!(external.join("note.md").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bootstrap_managed_workspace_seeds_localized_welcome_note() {
        let root = std::env::temp_dir().join(format!(
            "plinth-ws-personal-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let personal = root.join("personal");
        let entry = bootstrap_managed_workspace(&personal, "个人工作区", true).unwrap();
        assert_eq!(entry.kind, WorkspaceKind::Managed);
        let welcome = std::fs::read_to_string(personal.join("Welcome.md")).unwrap();
        assert!(welcome.contains("欢迎来到 Plinth"));
        assert!(welcome.contains("设置 → 关于 → 隐私"));
        assert!(!personal.join(".plinth").exists());

        let en_dir = root.join("personal-en");
        let _ = bootstrap_managed_workspace(&en_dir, "Personal", false).unwrap();
        let welcome_en = std::fs::read_to_string(en_dir.join("Welcome.md")).unwrap();
        assert!(welcome_en.contains("Welcome to Plinth"));
        assert!(welcome_en.contains("Settings → About → Privacy"));

        let slug = sanitize_workspace_dir_name("读书笔记 / Reading:01");
        assert_eq!(slug, "读书笔记 - Reading-01");
        let named_dir = root.join(&slug);
        let named_entry =
            bootstrap_named_workspace(&named_dir, "读书笔记 / Reading:01", true).unwrap();
        assert_eq!(named_entry.name, "读书笔记 / Reading:01");
        let starter = std::fs::read_to_string(named_dir.join("Welcome.md")).unwrap();
        assert!(starter.starts_with("# 读书笔记 / Reading:01"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
