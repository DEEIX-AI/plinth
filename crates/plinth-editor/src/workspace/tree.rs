//! 工作区文件树 [`Workspace`]：按需读取目录并缓存，展开和折叠不再访问磁盘。
//!
//! 同时提供目录读取（[`list_dir`]）、自然排序（[`natural_cmp`]），以及新建、改名、移动、
//! 复制文件和目录的操作。

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use ignore::WalkBuilder;
use plinth_i18n::t;

use super::excludes::Excludes;
use crate::tools::copying::Copying;

/// 文件树里一项的类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// 目录，可以展开。
    Dir,
    /// 文件，不能展开。
    File,
}

/// 文件树里可见的一行。
///
/// 行不另存路径和名字，而是指向目录缓存里那一项：通过 [`Deref`](std::ops::Deref) 到
/// [`DirEntry`]，`entry.path`、`entry.name`、`entry.kind` 读的就是缓存中的值。这样每次重新拍平
/// 只复制一个引用计数，不再为每个可见行分配路径和名字；克隆一行（文件树收起动画保存子行时）
/// 同样只增加引用计数。缓存中的目录被重新读取后，旧行仍然持有旧的列表，内容保持拍平时的样子。
#[derive(Clone)]
pub struct Entry {
    /// 这一行所在目录的缓存列表。
    siblings: Rc<[DirEntry]>,
    /// 这一行在 `siblings` 中的下标。
    index: usize,
    /// 缩进层级，根目录的直接子项为 0。
    pub depth: usize,
    /// 目录是否已展开；文件行总是 `false`。
    pub expanded: bool,
    /// 所在目录对应行的下标；根目录的直接子项为 `None`。
    pub parent: Option<usize>,
    /// 这一行之后第一个不在它下面的可见行的下标：`index + 1..end` 是它展开后的全部子孙。
    pub end: usize,
    /// Whether this note file is pinned to the top of its folder.
    pub pinned: bool,
    /// 合并显示在这一行的连续目录，从最上一级到这一行本身；没有合并时为 `None`。
    ///
    /// 这一行的路径、名字和展开状态都是最下一级目录的。
    chain: Option<Rc<[PathBuf]>>,
}

impl Entry {
    /// 合并显示在这一行的连续目录，从最上一级到这一行本身；没有合并时为空。
    pub fn chain(&self) -> &[PathBuf] {
        self.chain.as_deref().unwrap_or_default()
    }

    /// 这一行显示的名字：合并的目录按 `/` 连接，没有合并时就是名字本身。
    pub fn label(&self) -> Cow<'_, str> {
        match self.chain() {
            [] => Cow::Borrowed(&self.name),
            chain => {
                let names: Vec<_> = chain.iter().map(|path| segment_name(path)).collect();
                Cow::Owned(names.join("/"))
            }
        }
    }
}

/// 返回路径最后一段的显示名。
pub fn segment_name(path: &Path) -> Cow<'_, str> {
    path.file_name()
        .map_or(Cow::Borrowed(""), |name| name.to_string_lossy())
}

impl std::ops::Deref for Entry {
    type Target = DirEntry;

    fn deref(&self) -> &DirEntry {
        &self.siblings[self.index]
    }
}

impl std::fmt::Debug for Entry {
    /// 只输出这一行本身，不输出整个目录列表。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("path", &self.path)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("depth", &self.depth)
            .field("expanded", &self.expanded)
            .finish()
    }
}

/// 目录里的一项，由 [`list_dir`] 读出。
#[derive(Debug, Clone)]
pub struct DirEntry {
    /// 绝对路径。
    pub path: PathBuf,
    /// 文件名（不含路径）。
    pub name: String,
    /// 这一项的类别：目录或文件。
    pub kind: EntryKind,
    /// 是否为符号链接；类别按它指向的对象给出。
    pub symlink: bool,
    metadata: std::cell::OnceCell<Option<plinth_backend::fs::Metadata>>,
}

impl DirEntry {
    /// Read metadata once per listing when needed for display or ordering.
    pub fn metadata(&self) -> Option<plinth_backend::fs::Metadata> {
        *self
            .metadata
            .get_or_init(|| plinth_backend::fs::metadata(&self.path).ok())
    }
}

/// 一个打开的工作区：目录树、展开状态和目录缓存。
///
/// 目录内容按需读取并缓存在 `children` 里，展开和折叠只重新拍平可见行，不再访问磁盘。
pub struct Workspace {
    /// 根目录（规范化后的绝对路径）。
    pub root: PathBuf,
    /// 显示名，标题栏和状态栏使用：根目录的名字，或用户起的名字（见 [`Workspace::set_alias`]）。
    pub name: String,
    /// 根目录的名字，没有起名时的显示名。
    own_name: String,
    /// 用户给这组目录起的名字。
    alias: Option<String>,
    /// 附加的文件夹（规范化后的绝对路径），按添加的顺序；见 [`Workspace::add_folder`]。
    extra: Vec<PathBuf>,
    /// 选中行在 [`Self::rows`] 中的下标（从 0 起）。
    ///
    /// 多选时是当前行：键盘从这里移动，新建项的位置由它决定；它本身可能不在选区里（⌘ 单击取消
    /// 选中的那一行）。
    ///
    /// 只读；改选中用 [`Self::select`] 等方法，它们同时维护多选。
    pub selected: Option<usize>,
    /// 多选时选中的各项（绝对路径）；为空时只有 [`Self::selected`] 那一行算选中。
    marked: HashSet<PathBuf>,
    /// 按 ⇧ 扩展选区的起点（绝对路径）。
    anchor: Option<PathBuf>,
    /// 选中行合并显示的目录中选中的那一级；选中最下一级或选中行没有合并时为 `None`。
    segment: Option<PathBuf>,
    /// 是否把连续的单子目录合并显示为一行。
    compact: bool,
    visibility: super::visibility::VisibilityRules,
    #[cfg(not(target_arch = "wasm32"))]
    gitignore_matchers: std::cell::RefCell<Option<Vec<(PathBuf, ignore::IncrementalIgnore)>>>,
    excludes: Excludes,
    reverse_name_order: bool,
    sort_by_modified: bool,
    sort_by_created: bool,
    manual_sort: bool,
    manual_orders: HashMap<PathBuf, Vec<String>>,
    /// Pinned file paths floated above unpinned files in their parent folders.
    pinned: HashSet<PathBuf>,
    /// 已展开的目录（绝对路径）。
    expanded: HashSet<PathBuf>,
    /// 读过的目录内容，已排序。
    children: HashMap<PathBuf, Rc<[DirEntry]>>,
    /// 需要显示、但当前线程不能等待读取的目录（见 [`Workspace::take_missing`]）。
    missing: Missing,
    /// 按展开状态拍平后的可见行。
    rows: Vec<Entry>,
}

/// 尚未读取的目录：拍平时遇到的记入 `wanted`，交给后台读取后移入 `requested`，读好后移除。
#[derive(Default)]
struct Missing {
    wanted: Vec<PathBuf>,
    requested: HashSet<PathBuf>,
    /// 展开时未能读取的目录：读好后继续展开它下面连续的单子目录（见 `expand_chain`）。
    chains: HashSet<PathBuf>,
    /// 要选中、但所在目录尚未读好的路径（见 [`Workspace::reveal`]）。
    reveal: Option<PathBuf>,
}

impl Missing {
    /// 记下要交给后台读取的目录 `dir`；已记下或已交出的不重复。
    fn want(&mut self, dir: PathBuf) {
        if !self.requested.contains(&dir) && !self.wanted.contains(&dir) {
            self.wanted.push(dir);
        }
    }
}

/// 递归展开最多展开的目录数（个，经验值）：再多的行也无法浏览，读取也会明显卡住界面。
pub const EXPAND_DIRS: usize = 1000;

/// 递归展开最多查看的目录项数（个，经验值）：放着大量文件的目录不拖慢界面。
const EXPAND_ENTRIES: usize = 50_000;

/// 文件树默认不显示的系统项。快速打开和搜索始终跳过这些名字。
pub(crate) const HIDDEN: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    ".idea",
    ".DS_Store",
    "__pycache__",
    ".mypy_cache",
    ".pytest_cache",
];

/// 仅控制文件树。搜索索引和其他文件列表不继承显示系统目录的选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiddenEntries {
    /// 隐藏点文件和系统项。
    Hide,
    /// 允许普通点文件，仍过滤系统项。
    DotFiles,
    /// 允许所有文件名，包括系统目录。
    All,
}

impl HiddenEntries {
    pub(super) fn hides(self, name: &str) -> bool {
        self != Self::All
            && (HIDDEN.contains(&name) || (self == Self::Hide && name.starts_with('.')))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn tree_walker(self, dir: &Path) -> WalkBuilder {
        if self == Self::All {
            let mut walk = WalkBuilder::new(dir);
            walk.standard_filters(false).follow_links(false);
            walk
        } else {
            let mut walk = walker(dir);
            walk.hidden(self == Self::Hide);
            walk
        }
    }
}

/// 返回遍历工作区目录的配置，快速打开的文件索引和全局搜索共用，两者看到的文件相同。
///
/// 遵守各级 `.gitignore`、`.ignore` 和全局的忽略规则，不进入指向目录的符号链接，跳过
/// [`HIDDEN`] 中的名字；指向文件的符号链接是否收录由 [`is_listed_file`] 判断。
///
/// 在版本库内时 `.gitignore` 只到版本库的根目录为止，与 Git 相同，上级目录的规则不影响版本库。
/// 不在版本库内时 `.gitignore` 同样生效：下载的源码包也不会列出 `node_modules` 这类目录。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn walker(dir: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(dir);
    // `hidden(false)` 关闭 `ignore` 对以 `.` 开头的名字的过滤：`.github`、`.editorconfig`
    // 照常收录，工作区元数据和 [`HIDDEN`] 中的名字始终跳过。
    builder
        .hidden(false)
        .parents(true)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(in_repository(dir))
        .follow_links(false)
        .filter_entry(|entry| {
            !plinth_backend::is_workspace_metadata(entry.path())
                && !HIDDEN.contains(&entry.file_name().to_string_lossy().as_ref())
        });
    builder
}

/// 同 [`walker`]，但不遵守忽略规则，仍跳过工作区元数据和 [`HIDDEN`] 中的名字。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn walker_with_ignored(dir: &Path) -> WalkBuilder {
    let mut builder = walker(dir);
    builder
        .parents(false)
        .ignore(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false);
    builder
}

/// `dir` 或它的某一级上级目录是否是版本库的根目录。
#[cfg(not(target_arch = "wasm32"))]
fn in_repository(dir: &Path) -> bool {
    dir.ancestors().any(|dir| {
        plinth_backend::fs::exists(dir.join(".git")) || plinth_backend::fs::exists(dir.join(".jj"))
    })
}

pub(crate) use plinth_search::is_listed_file;

impl Workspace {
    /// 打开目录作为工作区，只读取顶层，返回就绪的文件树。
    ///
    /// # Errors
    ///
    /// 目录不存在、没有读权限，或读取顶层目录失败时返回对应的 `std::io::Error`。
    pub fn open(root: &Path) -> io::Result<Self> {
        let root = plinth_config::files::canonicalize(root)?;
        let name = root.file_name().map_or_else(
            || root.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );

        // 顶层读取失败不能当成空目录，否则切换时会关闭旧工作区。远程目录仍由后台读取。
        let children = match ops::read_entries(&root, true) {
            Ok(entries) => HashMap::from([(root.clone(), Rc::from(entries))]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => HashMap::new(),
            Err(e) => return Err(e),
        };
        let mut workspace = Workspace {
            root: root.clone(),
            own_name: name.clone(),
            name,
            alias: None,
            extra: Vec::new(),
            selected: None,
            marked: HashSet::new(),
            anchor: None,
            segment: None,
            compact: true,
            visibility: super::visibility::VisibilityRules::default(),
            #[cfg(not(target_arch = "wasm32"))]
            gitignore_matchers: std::cell::RefCell::new(None),
            excludes: Excludes::default(),
            reverse_name_order: false,
            sort_by_modified: false,
            sort_by_created: false,
            manual_sort: false,
            manual_orders: HashMap::new(),
            pinned: HashSet::new(),
            expanded: HashSet::from([root]),
            children,
            missing: Missing::default(),
            rows: Vec::new(),
        };
        workspace.rebuild();
        Ok(workspace)
    }

    /// 使用已缓存的目录内容切换隐藏项，不重新扫描工作区。
    pub fn set_hidden_entries(&mut self, mode: HiddenEntries) {
        if self.visibility.hidden_entries != mode {
            self.visibility.hidden_entries = mode;
            self.rebuild();
        }
    }

    /// 一次性更新文件树的可见性规则（隐藏项、`.gitignore` 联动、格式类别、白名单与自定义扩展名）。
    pub fn set_visibility_rules(&mut self, rules: super::visibility::VisibilityRules) {
        let rules = rules.normalize();
        if self.visibility != rules {
            if self.visibility.respect_gitignore != rules.respect_gitignore {
                self.invalidate_gitignore();
            }
            self.visibility = rules;
            self.rebuild();
        }
    }

    pub(super) fn invalidate_gitignore(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.gitignore_matchers.borrow_mut() = None;
        }
    }

    /// Hides matching relative paths without changing the cached directory listings.
    pub fn set_excludes(&mut self, patterns: &[String]) {
        if self.excludes.set(patterns) {
            self.rebuild();
        }
    }

    /// 仅在文件树显示受支持（可编辑或可预览）的文件；变化时重建可见行。
    pub fn set_supported_only(&mut self, supported_only: bool) {
        if self.visibility.supported_only != supported_only {
            self.visibility.supported_only = supported_only;
            self.rebuild();
        }
    }

    /// Reverse the natural name order within directories and within files.
    pub fn set_reverse_name_order(&mut self, reverse: bool) {
        if self.reverse_name_order != reverse {
            self.reverse_name_order = reverse;
            self.rebuild();
        }
    }

    /// Sort files in each folder from most recently modified to oldest.
    pub fn set_sort_by_modified(&mut self, modified: bool) {
        if self.sort_by_modified != modified || (modified && self.sort_by_created) {
            self.sort_by_modified = modified;
            if modified {
                self.sort_by_created = false;
            }
            self.rebuild();
        }
    }

    /// Sort files in each folder from most recently created to oldest (falling back to modified time).
    pub fn set_sort_by_created(&mut self, created: bool) {
        if self.sort_by_created != created || (created && self.sort_by_modified) {
            self.sort_by_created = created;
            if created {
                self.sort_by_modified = false;
            }
            self.rebuild();
        }
    }

    /// Enable or disable manual item ordering per folder.
    pub fn set_manual_sort(&mut self, manual: bool) {
        if self.manual_sort != manual {
            self.manual_sort = manual;
            self.rebuild();
        }
    }

    /// Replace all persisted per-directory manual item orders.
    pub fn set_manual_orders(&mut self, orders: HashMap<PathBuf, Vec<String>>) {
        if self.manual_orders != orders {
            self.manual_orders = orders;
            if self.manual_sort {
                self.rebuild();
            }
        }
    }

    /// Set the manual order for a single directory `dir` and rebuild if active.
    pub fn set_dir_manual_order(&mut self, dir: PathBuf, order: Vec<String>) {
        if self.manual_orders.get(&dir) != Some(&order) {
            self.manual_orders.insert(dir, order);
            if self.manual_sort {
                self.rebuild();
            }
        }
    }

    /// Return the configured manual order for `dir` when present.
    pub fn manual_order(&self, dir: &Path) -> Option<&[String]> {
        self.manual_orders.get(dir).map(Vec::as_slice)
    }

    /// Replace all persisted pinned note paths and rebuild the tree.
    pub fn set_pinned_notes(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        let next: HashSet<PathBuf> = paths.into_iter().collect();
        if self.pinned != next {
            self.pinned = next;
            self.rebuild();
        }
    }

    /// Return all pinned note paths sorted deterministically for session persistence.
    pub fn pinned_notes(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self.pinned.iter().cloned().collect();
        paths.sort();
        paths
    }

    /// Return whether `path` is currently pinned in the tree.
    pub fn is_pinned_note(&self, path: &Path) -> bool {
        self.pinned.contains(path)
    }

    /// Pin or unpin `path` in the file tree, returning whether the set changed.
    pub fn set_note_pinned(&mut self, path: PathBuf, pinned: bool) -> bool {
        let changed = if pinned {
            self.pinned.insert(path)
        } else {
            self.pinned.remove(&path)
        };
        if changed {
            self.rebuild();
        }
        changed
    }

    /// Remove any pinned notes matching `remove_if`, returning whether any were removed.
    pub fn prune_pinned_notes(&mut self, mut remove_if: impl FnMut(&Path) -> bool) -> bool {
        let before = self.pinned.len();
        self.pinned.retain(|path| !remove_if(path));
        let changed = self.pinned.len() != before;
        if changed {
            self.rebuild();
        }
        changed
    }

    /// Relocate any pinned note paths under `from` to `to`, rebuilding the tree when changed.
    pub fn relocate_pinned_notes(&mut self, from: &Path, to: &Path) -> bool {
        let changed = self.relocate_pinned_paths(from, to);
        if changed {
            self.rebuild();
        }
        changed
    }

    fn relocate_pinned_paths(&mut self, from: &Path, to: &Path) -> bool {
        let moved_pins: Vec<PathBuf> = self
            .pinned
            .iter()
            .filter(|p| p.starts_with(from))
            .cloned()
            .collect();
        if moved_pins.is_empty() {
            return false;
        }
        for old in moved_pins {
            self.pinned.remove(&old);
            if let Ok(rest) = old.strip_prefix(from) {
                let next = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
                self.pinned.insert(next);
            }
        }
        true
    }

    /// 返回文件树当前可见的行（按显示顺序）。
    pub fn rows(&self) -> &[Entry] {
        &self.rows
    }

    /// 设置是否把连续的单子目录合并显示为一行。
    pub fn set_compact(&mut self, compact: bool) {
        if self.compact != compact {
            self.compact = compact;
            self.rebuild();
        }
    }

    /// 显示路径 `path` 的行的下标（合并显示时也算）；不在可见行里（没展开到那里、不在工作区里）
    /// 时返回 `None`。
    ///
    /// 按路径的各级逐层往下找，每层跳过不是 `path` 上级的兄弟连同其子孙（`Entry::end`），耗时与
    /// 层数和每层的项数有关，与整棵树的行数无关：拖动时每帧都要找放置目标所在的行。
    pub fn row_of(&self, path: &Path) -> Option<usize> {
        let (mut i, mut end) = (0, self.rows.len());
        while i < end {
            let entry = &self.rows[i];
            if entry.path == path || entry.chain().iter().any(|p| p == path) {
                return Some(i);
            }
            if entry.expanded && path.starts_with(&entry.path) {
                (i, end) = (i + 1, entry.end);
            } else {
                i = entry.end.max(i + 1);
            }
        }
        None
    }

    /// 切换第 `index` 行的展开状态；文件行和越界下标不做任何事。
    pub fn toggle(&mut self, index: usize) {
        let Some(entry) = self.rows.get(index) else {
            return;
        };

        if entry.kind != EntryKind::Dir {
            return;
        }

        let path = entry.path.clone();

        if !self.expanded.remove(&path) {
            self.expand_chain(path);
        }

        self.rebuild();
    }

    /// 展开第 `index` 行的目录和它下面的各级目录；文件行和越界下标不做任何事。
    ///
    /// 遵守忽略规则，不进入符号链接，也不展开文件树中不显示的名字；这一行本身被忽略时只展开
    /// 一层。返回是否因目录太多只展开了一部分（见 [`EXPAND_DIRS`]）。
    pub fn expand_recursively(&mut self, index: usize) -> bool {
        self.expand_within(index, EXPAND_DIRS, EXPAND_ENTRIES)
    }

    /// 同 [`Self::expand_recursively`]，上限是目录数 `dirs` 和目录项数 `entries`。
    fn expand_within(&mut self, index: usize, dirs: usize, entries: usize) -> bool {
        let Some(entry) = self.rows.get(index).filter(|e| e.kind == EntryKind::Dir) else {
            return false;
        };
        let path = entry.path.clone();
        #[cfg(not(target_arch = "wasm32"))]
        if plinth_backend::is_remote(&path) {
            let (found, limited) = super::listing::descend(&path, dirs, entries);
            self.expanded.insert(path);
            self.expanded.extend(found);
            self.rebuild();
            return limited;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let listed = path.parent().is_some_and(|parent| {
                self.visibility
                    .hidden_entries
                    .tree_walker(parent)
                    .max_depth(Some(1))
                    .build()
                    .filter_map(Result::ok)
                    .any(|e| e.path() == path)
            });
            if !listed {
                self.expand_chain(path);
                self.rebuild();
                return false;
            }
        }
        let (mut dirs_left, mut entries_left) = (dirs, entries);
        let limited = self.collect_expanded_subdirs(&path, &mut dirs_left, &mut entries_left);
        self.rebuild();
        limited
    }

    /// Walk `dir` within the remaining `dirs_left` and `entries_left` budgets, marking
    /// subdirectories as expanded. Returns `true` if traversal was truncated by either budget.
    fn collect_expanded_subdirs(
        &mut self,
        dir: &Path,
        dirs_left: &mut usize,
        entries_left: &mut usize,
    ) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if plinth_backend::is_remote(dir) {
                let (found, limited) = super::listing::descend(dir, *dirs_left, *entries_left);
                *dirs_left = dirs_left.saturating_sub(found.len());
                *entries_left = entries_left.saturating_sub(found.len());
                self.expanded.extend(found);
                return limited;
            }
            let mut walk = self.visibility.hidden_entries.tree_walker(dir);
            walk.sort_by_file_name(|a, b| a.cmp(b));
            for item in walk.build().filter_map(Result::ok) {
                if *entries_left == 0 {
                    return true;
                }
                *entries_left -= 1;
                if item.file_type().is_some_and(|kind| kind.is_dir()) {
                    if *dirs_left == 0 {
                        return true;
                    }
                    *dirs_left -= 1;
                    self.expanded.insert(item.into_path());
                }
            }
            false
        }
        #[cfg(target_arch = "wasm32")]
        {
            let mut stack = vec![dir.to_path_buf()];
            while let Some(current) = stack.pop() {
                if *entries_left == 0 || *dirs_left == 0 {
                    return true;
                }
                *dirs_left -= 1;
                self.expanded.insert(current.clone());
                let Ok(items) = plinth_backend::fs::read_dir(&current) else {
                    continue;
                };
                for item in items.flatten() {
                    if *entries_left == 0 {
                        return true;
                    }
                    *entries_left -= 1;
                    let Some(name) = item.name.to_str() else {
                        continue;
                    };
                    if self.visibility.hidden_entries.hides(name) {
                        continue;
                    }
                    if item.kind.is_dir() {
                        stack.push(item.path());
                    }
                }
            }
            false
        }
    }

    /// 收起第 `index` 行的目录和它下面的各级目录，不访问磁盘；文件行和越界下标不做任何事。
    pub fn collapse_recursively(&mut self, index: usize) {
        let Some(entry) = self.rows.get(index).filter(|e| e.kind == EntryKind::Dir) else {
            return;
        };
        let path = entry.path.clone();
        self.expanded.retain(|p| !p.starts_with(&path));
        self.rebuild();
    }

    /// 展开目录 `path`；合并显示时，连同它下面连续的单子目录一起展开，一次就能看到最下一级的内容。
    fn expand_chain(&mut self, mut path: PathBuf) {
        while self.compact {
            let children = cached_children(&mut self.children, &mut self.missing, &path);
            if !self.children.contains_key(&path) {
                self.missing.chains.insert(path.clone());
            }
            let Some(only) = sole_folder(&children, &|entry| self.entry_visible(entry)) else {
                break;
            };
            let next = children[only].path.clone();
            self.expanded.insert(path);
            path = next;
        }
        self.expanded.insert(path);
    }

    /// 展开 `path` 的所有上级目录并选中它，使其在树中可见；`path` 不在工作区内时不做任何事。
    pub fn reveal(&mut self, path: &Path) {
        if self.expand_to(path) {
            self.select_revealed(path);
        }
    }

    fn expand_to(&mut self, path: &Path) -> bool {
        let Some(folder) = self.folder_of(path).map(Path::to_path_buf) else {
            return false;
        };
        let Ok(relative) = path.strip_prefix(&folder) else {
            return false;
        };
        if relative.components().any(|part| {
            self.visibility
                .hidden_entries
                .hides(&part.as_os_str().to_string_lossy())
        }) {
            return false;
        }
        // 文件夹自己的一行收起着时先展开。
        self.expanded.insert(folder.clone());
        let mut current = folder;

        for component in relative.parent().into_iter().flat_map(Path::components) {
            current.push(component);
            self.expanded.insert(current.clone());
        }
        true
    }

    fn select_revealed(&mut self, path: &Path) {
        self.rebuild();
        match self.row_of(path) {
            Some(index) => self.select_segment(index, Some(path)),
            None => {
                self.select(None);
                // 它所在的目录还在等待后台读取：读好后再选中。
                if !self.missing.wanted.is_empty() || !self.missing.requested.is_empty() {
                    self.missing.reveal = Some(path.to_path_buf());
                }
            }
        }
    }

    /// 重新读取全部已缓存的目录，已不是目录的展开项被移除。
    ///
    /// 选中的行尽量保持不变。
    ///
    /// 就在调用的线程上读；界面线程上用 [`Workspace::scan`] 把读交给后台。
    pub fn refresh(&mut self) {
        self.invalidate_gitignore();
        let listing = self.scan(None).run();
        self.apply_scan(listing);
    }

    /// 通知 `paths` 在磁盘上发生了变化（被其他程序新建、删除或改名），返回文件树是否随之变化。
    ///
    /// 只重新读取已缓存且受影响的目录，见 [`Workspace::scan`]、[`Workspace::apply_scan`]。
    pub fn refresh_paths(&mut self, paths: &[PathBuf]) -> bool {
        let ignore_changed = paths.iter().any(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| matches!(n, ".gitignore" | ".ignore" | "exclude"))
        });
        if ignore_changed {
            self.invalidate_gitignore();
        }
        let listing = self.scan(Some(paths)).run();
        let changed = self.apply_scan(listing);
        if ignore_changed && self.visibility.respect_gitignore {
            self.rebuild();
            return true;
        }
        changed
    }

    /// 只记录可见的展开目录。紧凑行中间的目录也必须展开才能还原这条链。
    pub fn expanded_folders(&self) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        for row in &self.rows {
            if !row.expanded && row.chain().is_empty() {
                continue;
            }
            let paths = if row.chain().is_empty() {
                std::slice::from_ref(&row.path)
            } else {
                row.chain()
            };
            for path in paths {
                if self.expanded.contains(path) && path != &self.root && !self.extra.contains(path)
                {
                    folders.push(path.clone());
                }
            }
        }
        folders
    }

    /// 只恢复本工作区内的路径，沿用文件树按需读取子目录的逻辑。
    pub fn restore_expanded_folders(&mut self, folders: &[PathBuf]) {
        let before = self.expanded.len();
        for path in folders.iter().take(EXPAND_DIRS) {
            if self.folder_of(path).is_some()
                && !path
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
            {
                self.expanded.insert(path.clone());
            }
        }
        if self.expanded.len() != before {
            self.rebuild();
            // 展开过的本地目录已有缓存。跳过已删除或已改为文件的路径，保留等待读取的远端目录。
            self.expanded.retain(|path| {
                self.children.contains_key(path)
                    || path == &self.root
                    || self.extra.contains(path)
                    || plinth_backend::is_remote(path)
            });
        }
    }

    /// 工作区根目录或附加文件夹下是否还有展开的目录。
    pub fn has_expanded_subfolders(&self) -> bool {
        self.expanded
            .iter()
            .any(|path| path != &self.root && !self.extra.contains(path))
    }

    /// 折叠全部目录，只保留根目录和附加的文件夹展开。
    pub fn collapse_all(&mut self) {
        let (root, extra) = (&self.root, &self.extra);
        self.expanded.retain(|p| p == root || extra.contains(p));
        self.rebuild();
    }

    /// 展开工作区根目录与附加目录下的各级目录，超出上限时停止（见 [`EXPAND_DIRS`]）。
    pub fn expand_all(&mut self) -> bool {
        let roots: Vec<PathBuf> = std::iter::once(self.root.clone())
            .chain(self.extra.iter().cloned())
            .collect();
        let (mut dirs_left, mut entries_left) = (EXPAND_DIRS, EXPAND_ENTRIES);
        let mut limited = false;
        for root in roots {
            if self.collect_expanded_subdirs(&root, &mut dirs_left, &mut entries_left) {
                limited = true;
                break;
            }
        }
        self.rebuild();
        limited
    }

    /// 返回选中的行；没有选中或下标越界时返回 `None`。
    ///
    /// 多选时是当前行。
    pub fn selected_entry(&self) -> Option<&Entry> {
        self.selected.and_then(|i| self.rows.get(i))
    }

    /// 只选中第 `index` 行（`None` 为都不选中），清掉多选；这一行也是之后按 ⇧ 扩展选区的起点。
    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&i| i < self.rows.len());
        self.marked.clear();
        self.segment = None;
        self.anchor = self.selected_entry().map(|e| e.path.clone());
    }

    /// 只选中第 `index` 行，以及这一行合并显示的目录中的 `path`；`path` 为 `None` 或不在其中时
    /// 选中这一行本身。
    pub fn select_segment(&mut self, index: usize, path: Option<&Path>) {
        self.select(Some(index));
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let inner = path.filter(|&p| p != entry.path && entry.chain().iter().any(|c| c == p));
        self.segment = inner.map(Path::to_path_buf);
    }

    /// 选中行合并显示的目录中选中的那一级；选中最下一级或选中行没有合并时为 `None`。
    pub fn segment(&self) -> Option<&Path> {
        self.segment.as_deref()
    }

    /// 当前行实际指向的路径：合并显示时是选中的那一级目录；没有选中时为 `None`。
    pub fn current_path(&self) -> Option<&Path> {
        self.segment
            .as_deref()
            .or_else(|| self.selected_entry().map(|e| e.path.as_path()))
    }

    /// 把第 `index` 行加入或移出选区（⌘ 单击）；这一行成为当前行和扩展选区的起点。
    ///
    /// 选区因此变空时改为不选中。
    pub fn toggle_selected(&mut self, index: usize) {
        let Some(path) = self.rows.get(index).map(|e| e.path.clone()) else {
            return;
        };
        self.segment = None;
        if self.marked.is_empty()
            && let Some(current) = self.selected_entry()
        {
            self.marked.insert(current.path.clone());
        }
        if !self.marked.remove(&path) {
            self.marked.insert(path.clone());
        }
        if self.marked.is_empty() {
            self.select(None);
            return;
        }
        self.selected = Some(index);
        self.anchor = Some(path);
    }

    /// 选中从扩展选区的起点到第 `index` 行之间的各行（⇧ 单击、⇧↑↓），代替原来的选区；
    /// 第 `index` 行成为当前行，起点不变。
    ///
    /// 没有起点时从当前行起，也没有当前行时只选这一行。
    pub fn select_range(&mut self, index: usize) {
        if index >= self.rows.len() {
            return;
        }
        self.segment = None;
        let from = self
            .anchor
            .as_ref()
            .and_then(|a| self.rows.iter().position(|e| e.path == *a))
            .or(self.selected)
            .unwrap_or(index);
        let (lo, hi) = (from.min(index), from.max(index));
        self.marked = self.rows[lo..=hi].iter().map(|e| e.path.clone()).collect();
        self.anchor = Some(self.rows[from].path.clone());
        self.selected = Some(index);
    }

    /// 选中所有可见的行；当前行不变（没有时为第一行）。
    pub fn select_all(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.segment = None;
        self.marked = self.rows.iter().map(|e| e.path.clone()).collect();
        self.selected = self.selected.or(Some(0));
    }

    /// 选中 `paths` 里看得见的各项（一次移动了几项以后）；第一项成为当前行。
    ///
    /// 都看不见时不改选中。
    pub fn select_paths(&mut self, paths: &[PathBuf]) {
        let Some(first) = paths
            .iter()
            .find_map(|p| self.rows.iter().position(|e| e.path == *p))
        else {
            return;
        };
        self.select(Some(first));
        if paths.len() > 1 {
            let visible: HashSet<&Path> = self.rows.iter().map(|e| e.path.as_path()).collect();
            self.marked = paths
                .iter()
                .filter(|p| visible.contains(p.as_path()))
                .cloned()
                .collect();
        }
    }

    /// 第 `index` 行是否选中。
    pub fn is_selected(&self, index: usize) -> bool {
        if self.marked.is_empty() {
            return self.selected == Some(index);
        }
        self.rows
            .get(index)
            .is_some_and(|e| self.marked.contains(&e.path))
    }

    /// 是否选中了不止一项。
    pub fn multi_selected(&self) -> bool {
        self.marked.len() > 1
    }

    /// 返回选中的各项的路径，按显示顺序；没有选中时为空。
    pub fn selection(&self) -> Vec<PathBuf> {
        if self.marked.is_empty() {
            return self
                .current_path()
                .map(Path::to_path_buf)
                .into_iter()
                .collect();
        }
        self.rows
            .iter()
            .filter(|e| self.marked.contains(&e.path))
            .map(|e| e.path.clone())
            .collect()
    }

    /// 同 [`Self::selection`]，但去掉上级目录也选中了的项：删除、移动、复制时只需处理上级目录。
    pub fn selection_roots(&self) -> Vec<PathBuf> {
        let all = self.selection();
        // 按路径的各段排序后，目录下的项紧跟在目录之后：一遍就能认出上级目录也选中了的项，
        // 不必两两比较（全选上万项时是平方级）。
        let mut sorted: Vec<&PathBuf> = all.iter().collect();
        sorted.sort_unstable();
        let mut roots = std::collections::HashSet::new();
        let mut last: Option<&PathBuf> = None;
        for path in sorted {
            if last.is_some_and(|root| path.starts_with(root)) {
                continue;
            }
            roots.insert(path);
            last = Some(path);
        }
        all.iter().filter(|p| roots.contains(p)).cloned().collect()
    }

    /// 返回新建文件或目录的默认位置：选中目录时为该目录，选中文件时为其所在目录，
    /// 没有选中时为根目录。
    pub fn target_dir(&self) -> PathBuf {
        if let Some(segment) = &self.segment {
            return segment.clone();
        }
        match self.selected_entry() {
            Some(e) if e.kind == EntryKind::Dir => e.path.clone(),
            Some(e) => e
                .path
                .parent()
                .map_or_else(|| self.root.clone(), Path::to_path_buf),
            None => self.root.clone(),
        }
    }

    /// 在 `dir` 中新建文件或目录（`name` 可以含 `/`，一次创建多级目录），刷新文件树并选中新建项。
    ///
    /// 返回新路径；目标已存在时返回错误，不覆盖。
    ///
    /// # Errors
    ///
    /// 名称无效或越出工作区时返回 `InvalidInput`，已存在时返回 `AlreadyExists`，创建失败时
    /// 返回对应的 `std::io::Error`。
    pub fn create(&mut self, dir: &Path, name: &str, kind: EntryKind) -> io::Result<PathBuf> {
        self.create_entry(dir, name, kind, &[])
    }

    /// 在 `dir` 中新建内容为 `contents` 的文件，其余与 [`Workspace::create`] 相同（粘贴文本、
    /// 图片为新文件时使用）。
    ///
    /// # Errors
    ///
    /// 与 [`Workspace::create`] 相同；写入失败时删除写了一半的文件。
    pub fn create_file(&mut self, dir: &Path, name: &str, contents: &[u8]) -> io::Result<PathBuf> {
        self.create_entry(dir, name, EntryKind::File, contents)
    }

    /// 新建文件（内容为 `contents`）或目录，见 [`Workspace::create`]。
    fn create_entry(
        &mut self,
        dir: &Path,
        name: &str,
        kind: EntryKind,
        contents: &[u8],
    ) -> io::Result<PathBuf> {
        let path = create_at(self.folder_or_root(dir), dir, name, kind, contents)?;
        self.created(&path);
        Ok(path)
    }

    /// 在磁盘上新建了 `path` 之后更新文件树：重新读取，展开到它所在的位置并选中它。
    pub fn created(&mut self, path: &Path) {
        self.refresh();
        self.reveal(path);
    }

    /// 把 `path` 改名为同一目录下的 `name`，返回新路径。
    ///
    /// 已展开的子目录改名后仍然展开，改完选中新的一行；只改大小写同样可行，不区分大小写的文件系统上
    /// 新名字「已经存在」的正是它自己。
    ///
    /// # Errors
    ///
    /// 名称无效时返回 `InvalidInput`，目标已被其他项占用时返回 `AlreadyExists`。
    pub fn rename(&mut self, path: &Path, name: &str) -> io::Result<PathBuf> {
        self.refuse_folder(path)?;
        let target = rename_at(self.folder_or_root(path), path, name)?;
        if target != path {
            self.relocated(path, &target);
        }
        Ok(target)
    }

    /// 把 `path` 移动到目录 `dir` 中，名字不变，返回新路径；`path` 可以在工作区外。
    ///
    /// 已展开的子目录移动后仍然展开，树会展开到新位置并选中它；`path` 已在该目录中时不做任何事。
    ///
    /// # Errors
    ///
    /// 移动工作区根目录、`dir` 不在工作区内、移入自身内部时返回 `InvalidInput`，目标已存在时返回
    /// `AlreadyExists`。
    pub fn move_into(&mut self, path: &Path, dir: &Path) -> io::Result<PathBuf> {
        self.refuse_folder(path)?;
        let target = move_at(self.folder_or_root(dir), path, dir)?;
        if target != path {
            self.relocated(path, &target);
        }
        Ok(target)
    }

    /// 把文件或目录 `source` 复制进工作区里的目录 `dir`（见 [`copy_entry`]），刷新文件树，展开到
    /// 副本所在位置并选中它，返回副本的路径。
    ///
    /// # Errors
    ///
    /// 同 [`copy_entry`]。
    pub fn copy_into(&mut self, source: &Path, dir: &Path) -> io::Result<PathBuf> {
        let target = copy_entry(self.folder_or_root(dir), source, dir, &Copying::default())?;
        self.created(&target);
        Ok(target)
    }

    /// 在 `from` 已于磁盘上移动到 `to` 之后更新文件树：展开状态随之迁移，重新读取树，
    /// 展开到新位置并选中它。
    pub fn relocated(&mut self, from: &Path, to: &Path) {
        self.relocated_many([(from, to)]);
    }

    /// 依次迁移已移动项的展开状态和固定笔记，只重读一次目录，选中最后一个可显示的目标。
    pub fn relocated_many<'a>(&mut self, moves: impl IntoIterator<Item = (&'a Path, &'a Path)>) {
        let mut changed = false;
        let mut reveal = None;
        for (from, to) in moves {
            self.relocate_tree_paths(from, to);
            if self.expand_to(to) {
                reveal = Some(to);
            }
            changed = true;
        }
        if changed {
            self.refresh();
        }
        if let Some(path) = reveal {
            self.select_revealed(path);
        }
    }

    fn relocate_tree_paths(&mut self, from: &Path, to: &Path) {
        let moved: Vec<PathBuf> = self
            .expanded
            .iter()
            .filter(|p| p.starts_with(from))
            .cloned()
            .collect();
        for old in moved {
            self.expanded.remove(&old);
            if let Ok(rest) = old.strip_prefix(from) {
                self.expanded.insert(to.join(rest));
            }
        }
        self.relocate_pinned_paths(from, to);
    }

    fn is_gitignored(&self, folder: &Path, relative: &Path, is_dir: bool) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.visibility.respect_gitignore || plinth_backend::is_remote(folder) {
                return false;
            }
            let mut slot = self.gitignore_matchers.borrow_mut();
            let matchers = slot.get_or_insert_with(|| {
                std::iter::once(&self.root)
                    .chain(self.extra.iter())
                    .filter(|dir| !plinth_backend::is_remote(dir))
                    .filter_map(|dir| {
                        let matcher = walker(dir).build_matchers().into_iter().next()?;
                        Some((dir.clone(), matcher))
                    })
                    .collect()
            });
            matchers
                .iter_mut()
                .find(|(dir, _)| dir == folder)
                .is_some_and(|(_, matcher)| matcher.matched(relative, is_dir).is_ignore())
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (folder, relative, is_dir);
            false
        }
    }

    fn entry_visible(&self, entry: &DirEntry) -> bool {
        super::visibility::visible_entry(
            entry,
            &self.visibility,
            &self.excludes,
            &self.root,
            &self.extra,
            |folder, relative, is_dir| self.is_gitignored(folder, relative, is_dir),
        )
    }

    /// 按展开状态重新拍平可见行。
    ///
    /// 选中项保持不变；选中项被折叠隐藏时，改为选中最近的可见上级目录。
    /// 多选中不再可见的项移出选区。
    fn rebuild(&mut self) {
        let selected = self.current_path().map(Path::to_path_buf);
        let mut rows = Vec::with_capacity(self.rows.len());
        // 有附加的文件夹时最上一层是各个文件夹，否则直接是根目录的内容。
        let top = match self.folder_rows() {
            Some(folders) => (folders, false),
            None => {
                let children = cached_children(&mut self.children, &mut self.missing, &self.root);
                (children, self.compact)
            }
        };
        let top_dir = top.0.first().and_then(|_| {
            // Only apply root directory manual ordering when extra folders aren't wrapping root.
            self.extra.is_empty().then_some(self.root.as_path())
        });
        let visibility = &self.visibility;
        let excludes = &self.excludes;
        let root = &self.root;
        let extra = &self.extra;
        #[cfg(not(target_arch = "wasm32"))]
        let mut gitignore_slot = self.gitignore_matchers.borrow_mut();
        #[cfg(not(target_arch = "wasm32"))]
        let gitignore_matchers = if visibility.respect_gitignore {
            Some(gitignore_slot.get_or_insert_with(|| {
                std::iter::once(root)
                    .chain(extra.iter())
                    .filter(|dir| !plinth_backend::is_remote(dir))
                    .filter_map(|dir| {
                        let matcher = walker(dir).build_matchers().into_iter().next()?;
                        Some((dir.clone(), matcher))
                    })
                    .collect()
            }))
        } else {
            None
        };
        #[cfg(not(target_arch = "wasm32"))]
        let gitignore_cell = std::cell::RefCell::new(gitignore_matchers);
        flatten(
            &mut self.children,
            &mut self.missing,
            &self.expanded,
            TreeDisplay {
                compact: self.compact,
                merge: top.1,
                reverse: self.reverse_name_order,
                modified: self.sort_by_modified,
                created: self.sort_by_created,
                manual: self.manual_sort.then_some(&self.manual_orders),
                pinned: &self.pinned,
                visible: &|entry| {
                    super::visibility::visible_entry(
                        entry,
                        visibility,
                        excludes,
                        root,
                        extra,
                        |folder, relative, is_dir| {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                let mut slot = gitignore_cell.borrow_mut();
                                slot.as_deref_mut().is_some_and(|matchers| {
                                    matchers
                                        .iter_mut()
                                        .find(|(dir, _)| dir == folder)
                                        .is_some_and(|(_, matcher)| {
                                            matcher.matched(relative, is_dir).is_ignore()
                                        })
                                })
                            }
                            #[cfg(target_arch = "wasm32")]
                            {
                                let _ = (folder, relative, is_dir);
                                false
                            }
                        },
                    )
                },
            },
            top_dir,
            top.0,
            None,
            &mut rows,
        );
        self.rows = rows;
        self.selected = selected.as_ref().and_then(|path| {
            self.rows.iter().rposition(|e| {
                path.starts_with(&e.path) || e.chain().iter().any(|member| member == path)
            })
        });
        // 选中的目录仍合并在这一行时继续选中它；已有自己的一行或已不存在时选中这一行。
        self.segment = self.selected_entry().and_then(|entry| {
            let path = selected.as_ref()?;
            (*path != entry.path && entry.chain().contains(path)).then(|| path.clone())
        });
        // 折叠或删除后看不见的项不再算选中。
        if !self.marked.is_empty() {
            let visible: HashSet<&Path> = self.rows.iter().map(|e| e.path.as_path()).collect();
            self.marked.retain(|p| visible.contains(p.as_path()));
        }
    }
}

/// 返回目录 `dir` 的内容；未缓存时先读取并写入 `cache`，无法读取的目录按空目录处理。
///
/// 当前线程不能等待读取时（界面线程上的远端目录）不写入缓存，把目录记入 `missing`，这次按空
/// 目录处理，读好后由 [`Workspace::apply_scan`] 换入。
fn cached_children(
    cache: &mut HashMap<PathBuf, Rc<[DirEntry]>>,
    missing: &mut Missing,
    dir: &Path,
) -> Rc<[DirEntry]> {
    if let Some(children) = cache.get(dir) {
        return Rc::clone(children);
    }
    let children: Rc<[DirEntry]> = match ops::read_entries(dir, true) {
        Ok(children) => children.into(),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
            missing.want(dir.to_path_buf());
            return Rc::from([]);
        }
        Err(_) => Rc::from([]),
    };
    cache.insert(dir.to_path_buf(), Rc::clone(&children));
    children
}

/// 返回可以和所在目录合并显示的子目录：目录的内容 `children` 只有一项，且是目录。
///
/// 指向目录的符号链接不合并，避免链接成环时无限展开。
fn sole_folder(children: &[DirEntry], visible: &dyn Fn(&DirEntry) -> bool) -> Option<usize> {
    let mut visible = children
        .iter()
        .enumerate()
        .filter(|(_, entry)| visible(entry));
    let (index, only) = visible.next()?;
    (only.kind == EntryKind::Dir && !only.symlink && visible.next().is_none()).then_some(index)
}

#[derive(Clone, Copy)]
struct TreeDisplay<'a> {
    compact: bool,
    merge: bool,
    reverse: bool,
    modified: bool,
    created: bool,
    manual: Option<&'a HashMap<PathBuf, Vec<String>>>,
    pinned: &'a HashSet<PathBuf>,
    visible: &'a dyn Fn(&DirEntry) -> bool,
}

/// 把同一目录中的各项 `children` 和其中已展开的部分按显示顺序追加到 `rows`；未缓存的目录先读取
/// 并写入 `cache`。
///
/// 展开的目录如果只有一项可见且也是目录，可以合并为一行。附加文件夹根目录不合并。
/// 收起的目录不读取内容，因此不会访问磁盘去判断能否合并。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
fn flatten(
    cache: &mut HashMap<PathBuf, Rc<[DirEntry]>>,
    missing: &mut Missing,
    expanded: &HashSet<PathBuf>,
    display: TreeDisplay<'_>,
    dir: Option<&Path>,
    children: Rc<[DirEntry]>,
    parent: Option<usize>,
    rows: &mut Vec<Entry>,
) {
    let TreeDisplay {
        compact,
        merge,
        reverse,
        modified,
        created,
        manual,
        pinned,
        visible,
    } = display;
    let depth = parent.map_or(0, |p| rows[p].depth + 1);

    // Manual order overrides default/modified order when active for this directory.
    let manual_sorted = manual.and_then(|orders| orders.get(dir?)).map(|order| {
        let mut rank: HashMap<&str, usize> = HashMap::with_capacity(order.len());
        for (pos, name) in order.iter().enumerate() {
            rank.entry(name.as_str()).or_insert(pos);
        }
        let mut indices: Vec<usize> = (0..children.len()).collect();
        indices.sort_by_key(|&i| {
            let name = children[i].name.as_str();
            rank.get(name).map_or((1usize, i), |&pos| (0usize, pos))
        });
        indices
    });

    let manual_active = manual_sorted.is_some();
    // Directories stay above files. Each group can be scanned backward without copying the cache.
    let base_sorted = if manual_active {
        manual_sorted
    } else if modified || created {
        let mut order: Vec<_> = (0..children.len()).collect();
        order.sort_by_cached_key(|&index| {
            let entry = &children[index];
            let date = (entry.kind == EntryKind::File)
                .then(|| {
                    entry.metadata().and_then(|info| {
                        if created {
                            info.created.or(info.modified)
                        } else {
                            info.modified
                        }
                    })
                })
                .flatten();
            (entry.kind == EntryKind::File, std::cmp::Reverse(date))
        });
        Some(order)
    } else {
        None
    };
    let has_pinned_entry =
        !pinned.is_empty() && children.iter().any(|entry| pinned.contains(&entry.path));
    let sorted = if has_pinned_entry {
        let mut order = base_sorted.unwrap_or_else(|| {
            if reverse {
                let folders = children.partition_point(|entry| entry.kind == EntryKind::Dir);
                (0..folders)
                    .rev()
                    .chain((folders..children.len()).rev())
                    .collect()
            } else {
                (0..children.len()).collect()
            }
        });
        order.sort_by_key(|&i| {
            let entry = &children[i];
            let is_pinned = pinned.contains(&entry.path);
            if manual_active {
                u8::from(!is_pinned)
            } else {
                match (entry.kind, is_pinned) {
                    (EntryKind::Dir, true) => 0u8,
                    (EntryKind::Dir, false) => 1u8,
                    (EntryKind::File, true) => 2u8,
                    (EntryKind::File, false) => 3u8,
                }
            }
        });
        Some(order)
    } else {
        base_sorted
    };
    let folders = if reverse && !modified && !created && sorted.is_none() {
        children.partition_point(|entry| entry.kind == EntryKind::Dir)
    } else {
        0
    };
    for slot in 0..children.len() {
        let index = if let Some(sorted) = &sorted {
            sorted[slot]
        } else if !reverse {
            slot
        } else if slot < folders {
            folders - 1 - slot
        } else {
            children.len() - 1 - (slot - folders)
        };
        if !visible(&children[index]) {
            continue;
        }
        let (mut siblings, mut at) = (Rc::clone(&children), index);
        let mut chain = vec![];
        while merge && siblings[at].kind == EntryKind::Dir && expanded.contains(&siblings[at].path)
        {
            let inner = cached_children(cache, missing, &siblings[at].path);
            let Some(only) = sole_folder(&inner, visible) else {
                break;
            };
            chain.push(siblings[at].path.clone());
            (siblings, at) = (inner, only);
        }
        let tail = siblings[at].path.clone();
        let kind = siblings[at].kind;
        let chain = (!chain.is_empty()).then(|| {
            chain.push(tail.clone());
            Rc::from(chain)
        });
        let open = kind == EntryKind::Dir && expanded.contains(&tail);
        let row = rows.len();
        rows.push(Entry {
            siblings,
            index: at,
            depth,
            expanded: open,
            parent,
            end: row + 1,
            pinned: pinned.contains(&tail),
            chain,
        });

        if open {
            let inner = cached_children(cache, missing, &tail);
            let display = TreeDisplay {
                merge: compact,
                ..display
            };
            flatten(
                cache,
                missing,
                expanded,
                display,
                Some(&tail),
                inner,
                Some(row),
                rows,
            );
            rows[row].end = rows.len();
        }
    }
}

/// 在工作区 `root` 里的目录 `dir` 中新建文件（内容为 `contents`）或目录 `name`，返回其路径；规则见
/// [`Workspace::create`]。
mod ops;
pub use ops::{copy_entry, create_at, list_dir, move_at, rename_at};

mod natural;
pub use natural::natural_cmp;

mod folders;
pub(crate) use folders::{folder_prefixes, labelled_path};
mod scan;
pub use scan::{DirListing, DirScan};

#[cfg(test)]
mod tests;
