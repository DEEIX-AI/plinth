//! 快速打开（⌘P）的文件索引和模糊匹配。
//!
//! [`FileIndex`] 在后台线程中遍历工作区，把相对路径存入紧凑的文件表，并按目录中的变化增量更新；
//! [`FileIndex::search`] 对标题、拼音和显式路径分别打分。

mod fuzzy;
mod scan;

pub use fuzzy::{MatchKind, MatchRank, QuickLetters, QuickQuery};
use scan::*;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::background;
#[cfg(not(target_arch = "wasm32"))]
use crate::workspace::tree::walker;
use crate::workspace::tree::{HIDDEN, folder_prefixes, is_listed_file};
use crate::workspace::watch::Changes;

/// 按匹配质量排序的文件表下标。
pub type RankedFiles = Vec<(MatchRank, usize)>;

/// 索引收录的最大文件数（个，经验值）。
///
/// 文件再多用户也无法逐个浏览，而且打分要遍历整张文件表。
pub const MAX_FILES: usize = 200_000;
/// 结果列表显示的最大条数（条）。
pub const MAX_RESULTS: usize = 200;
/// 单个查询词的最大长度（字符，经验值）；超过时截去多余的部分，正常输入不会达到。
const MAX_QUERY_CHARS: usize = 128;
/// 后台忙碌时最多暂存的变化路径数（个），与目录监视一批变化的上限（`watch::MAX_PATHS`）相同。
///
/// 超过该值时不再逐个记录，改为后台完成后整个重新遍历。
const MAX_QUEUED: usize = 4096;
/// 按工作量逐步增加线程池中的参与者，避免小目录的调度开销。
const FILES_PER_WORKER: usize = 1024;
/// 打分使用的最大线程数（个，经验值）。
///
/// 查询的开销主要在遍历文件表上，线程再多也不会明显变快，反而增加每次查询的调度开销。
const MAX_THREADS: usize = 8;

/// 一个被索引的文件，文本借用自文件表。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexedFile<'a> {
    /// 相对工作区根目录的路径，分隔符统一是 `/`。
    pub path: &'a str,
    /// 文件名（路径最后一段）。
    pub name: &'a str,
}

/// 整张文件表：所有路径首尾相接存放在一个字符串里。
///
/// 路径、范围、文件名偏移和字符索引均连续存储，无需为每个文件单独分配字符串。
#[derive(Debug, Default)]
struct Files {
    /// 整体遍历后交给索引更新的附加目录前缀。
    labels: Option<Arc<[(String, PathBuf)]>>,
    /// 任一远端目录遍历失败时不发布不完整的表。
    remote_failed: bool,
    /// 所有相对路径（以 `/` 分隔），每个文件一条，按 [`path_order`] 排序。
    paths: Packed,
    /// 与 `paths` 一一对应：文件名在路径中的起始字节偏移。
    names: Vec<u32>,
    /// 每 64 条路径共用一组字符位图，在查找前筛掉必然不匹配的文件。
    letters: fuzzy::LetterIndex,
    /// 文件太多、只收录了浅层目录时，收录的层数（从 1 起）；全部收录时为 `None`。
    layers: Option<usize>,
    /// 遍历过的目录（相对路径，不含根目录）。
    ///
    /// 被忽略的、因太深而未收录的目录不在其中，
    /// 这些目录内的变化与文件表无关。
    dirs: DirSet,
}

/// 一组字符串首尾相接存放在一个 `String` 里，每条记下字节范围。
///
/// 遍历目录时用它收集路径：20 万个路径只占两块内存，而不是 20 万个各自分配的 `String`。大量
/// 小块内存即使用完释放，macOS 的分配器也不会还给系统，进程占用的内存会一直停在高位。
#[derive(Debug, Default, Clone)]
struct Packed {
    text: String,
    /// 每条在 `text` 中的（起始，结束）字节偏移。
    spans: Vec<(u32, u32)>,
}

impl Packed {
    /// 按两块内存的容量上限（`text` 的字节数、条数）创建。
    fn with_capacity(bytes: usize, len: usize) -> Packed {
        Packed {
            text: String::with_capacity(bytes),
            spans: Vec::with_capacity(len),
        }
    }

    fn push(&mut self, s: &str) {
        let start = self.text.len() as u32;
        self.text.push_str(s);
        self.spans.push((start, self.text.len() as u32));
    }

    fn len(&self) -> usize {
        self.spans.len()
    }

    /// 返回现有内容加上 `added` 全部字符串后的总字节数，用于合并时预留容量。
    fn merged_bytes(&self, added: &[String]) -> usize {
        self.text.len() + added.iter().map(String::len).sum::<usize>()
    }

    fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    fn get(&self, index: usize) -> &str {
        let (start, end) = self.spans[index];
        &self.text[start as usize..end as usize]
    }

    fn iter(&self) -> impl Iterator<Item = &str> {
        self.spans
            .iter()
            .map(|&(start, end)| &self.text[start as usize..end as usize])
    }

    /// 只留前 `len` 条。
    fn truncate(&mut self, len: usize) {
        if let Some(&(start, _)) = self.spans.get(len) {
            self.text.truncate(start as usize);
            self.spans.truncate(len);
        }
    }

    /// 在按 `f` 的顺序排好的各条中二分查找，返回值同 [`slice::binary_search_by`]。
    fn binary_search_by(
        &self,
        mut f: impl FnMut(&str) -> std::cmp::Ordering,
    ) -> Result<usize, usize> {
        self.spans
            .binary_search_by(|&(start, end)| f(&self.text[start as usize..end as usize]))
    }

    fn shrink_to_fit(&mut self) {
        self.text.shrink_to_fit();
        self.spans.shrink_to_fit();
    }
}

impl<'a> FromIterator<&'a str> for Packed {
    fn from_iter<I: IntoIterator<Item = &'a str>>(iter: I) -> Self {
        let mut packed = Packed::default();
        for s in iter {
            packed.push(s);
        }
        packed
    }
}

/// 遍历过的目录（相对路径）：按字节序排好、去重后放在一个 [`Packed`] 里，用二分查找判断是否在其中。
#[derive(Debug, Default)]
struct DirSet(Packed);

impl DirSet {
    fn new<'a>(dirs: impl IntoIterator<Item = &'a str>) -> DirSet {
        let mut list: Vec<&str> = dirs.into_iter().collect();
        list.sort_unstable();
        list.dedup();
        let mut packed = Packed::with_capacity(list.iter().map(|d| d.len()).sum(), list.len());
        for dir in list {
            packed.push(dir);
        }
        DirSet(packed)
    }

    fn contains(&self, dir: &str) -> bool {
        self.0.binary_search_by(|item| item.cmp(dir)).is_ok()
    }

    fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter()
    }
}

impl Files {
    /// 把 `paths` 按 [`path_order`] 排序，只留前 `limit` 个，放进文件表。
    ///
    /// 排序后，不输入查询时列出的结果整齐，按路径查找某个文件也可以二分。只给下标排序，不为每个
    /// 路径另外生成小写形式：那样要多出 20 万个小块内存。
    fn sorted(paths: &Packed, limit: usize) -> Files {
        let mut order: Vec<u32> = (0..paths.len() as u32).collect();
        order.sort_unstable_by(|&a, &b| path_order(paths.get(a as usize), paths.get(b as usize)));
        // 先截断再分配：第 1 层的文件数就超过 `limit` 时，文件表只按收录的文件占用内存，而不是
        // 按列出的全部。
        order.truncate(limit);

        let bytes = order.iter().map(|&i| paths.get(i as usize).len()).sum();
        let mut files = Files::with_capacity(bytes, order.len());
        for index in order {
            files.push(paths.get(index as usize));
        }
        files
    }

    /// 按容量上限（路径的总字节数、文件数）创建空表。
    fn with_capacity(bytes: usize, len: usize) -> Files {
        Files {
            paths: Packed::with_capacity(bytes, len),
            names: Vec::with_capacity(len),
            letters: fuzzy::LetterIndex::with_capacity(len),
            ..Files::default()
        }
    }

    fn push(&mut self, path: &str) {
        let offset = path.rfind('/').map_or(0, |i| i + 1);
        self.letters.push(self.names.len(), path, offset);
        self.names.push(offset as u32);
        self.paths.push(path);
    }

    fn len(&self) -> usize {
        self.paths.len()
    }

    fn get(&self, index: usize) -> Option<IndexedFile<'_>> {
        let name = *self.names.get(index)?;
        let path = self.paths.get(index);
        Some(IndexedFile {
            path,
            name: &path[name as usize..],
        })
    }

    /// 返回相对路径 `relative`（`/` 分隔）在表中的下标；不在表中时返回 `None`。
    fn position(&self, relative: &str) -> Option<usize> {
        self.paths
            .binary_search_by(|path| path_order(path, relative))
            .ok()
    }

    /// 是否遍历过目录 `dir`（相对路径；根目录 `""` 总是遍历过）。
    fn walked(&self, dir: &str) -> bool {
        dir.is_empty() || self.dirs.contains(dir)
    }
}

/// 后台每完成一项工作时调用的回调，用来唤醒界面线程。
type Wake = Arc<dyn Fn() + Send + Sync>;

/// 后台要做的事。
enum Job {
    /// 遍历整个目录并重建文件表。
    Walk,
    /// 按这些发生变化的路径更新文件表。
    Patch(Vec<PathBuf>),
}

/// 随 [`FileIndex`] 丢弃自动置位取消标志，避免后台目录遍历在索引销毁后继续空转。
struct CancelGuard(Arc<AtomicBool>);

impl Drop for CancelGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// 快速打开的文件索引。
#[derive(Default)]
pub struct FileIndex {
    remote_failed: bool,
    root: Option<PathBuf>,
    /// 一并收录的附加目录：文件表中的路径前缀（其下的路径以它加 `/` 开头）和目录。
    extra: Arc<[(String, PathBuf)]>,
    /// 后台更新时先取得可变引用再修改，改好后整张表替换。
    files: Arc<Files>,
    match_count: Option<usize>,
    excludes: super::excludes::Excludes,
    rules: super::visibility::VisibilityRules,
    /// 后台线程检查该标志，决定是否提前结束（换了工作区、关闭窗口、重新遍历或销毁索引时置位）。
    cancel: Option<CancelGuard>,
    /// 后台送回已建好、已更新的文件表的通道；表没有变化时送回 `None`。
    receiver: Option<Receiver<Option<Files>>>,
    /// 后台忙碌时收到的变化，后台完成后再处理。
    queued: Vec<PathBuf>,
    /// 后台忙碌时收到的变化超过 [`MAX_QUEUED`]：不再逐个记录，后台完成后整个重新遍历。
    rewalk: bool,
    /// 后台每完成一项工作调用一次，唤醒界面线程来取结果。
    wake: Option<Wake>,
}

impl FileIndex {
    /// 开始为 `root` 建索引。
    ///
    /// 索引先为空；后台遍历完目录后把文件表放进通道，界面线程在 [`FileIndex::poll`] 中取出。
    /// 后台每完成一项工作（建好、按变化更新好）调用一次 `wake`，唤醒事件循环。
    pub fn spawn(root: &Path, wake: impl Fn() + Send + Sync + 'static) -> FileIndex {
        FileIndex::spawn_with(root, &[], wake)
    }

    /// 开始为 `root` 和附加的目录 `extra` 建索引，其余同 [`FileIndex::spawn`]。
    ///
    /// 附加的目录中的文件的路径以该目录的名字开头；与根目录下的同名项冲突时加上上级目录的名字。
    pub fn spawn_with(
        root: &Path,
        extra: &[PathBuf],
        wake: impl Fn() + Send + Sync + 'static,
    ) -> FileIndex {
        let mut index = FileIndex {
            root: Some(root.to_path_buf()),
            extra: extra_labels(root, extra),
            wake: Some(Arc::new(wake)),
            ..FileIndex::default()
        };
        index.start(Job::Walk);
        index
    }

    /// 在当前线程同步建索引（测试用）。
    pub fn collect_now(root: &Path) -> FileIndex {
        FileIndex::collect_now_with(root, &[])
    }

    /// 在当前线程同步为 `root` 和附加的目录 `extra` 建索引（测试用）。
    pub fn collect_now_with(root: &Path, extra: &[PathBuf]) -> FileIndex {
        let cancel = AtomicBool::new(false);
        let extra = extra_labels(root, extra);
        let files = collect_all(root, &extra, MAX_FILES, &cancel);
        FileIndex {
            root: Some(root.to_path_buf()),
            extra,
            remote_failed: files.remote_failed,
            files: Arc::new(files),
            ..FileIndex::default()
        }
    }

    /// 文件表是否正是为 `root` 和附加的目录 `extra` 建的。
    pub fn covers(&self, root: &Path, extra: &[PathBuf]) -> bool {
        self.root.as_deref() == Some(root) && self.extra.iter().map(|(_, folder)| folder).eq(extra)
    }

    /// 把 `job` 交给后台线程执行，并取消正在进行的任务。
    ///
    /// 调用方只在上一项任务完成，或需要整个重新遍历时才调用。
    fn start(&mut self, job: Job) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.cancel();
        // 断线期间可能漏掉变更，恢复后必须重新遍历。
        let job = if self.remote_failed { Job::Walk } else { job };
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::channel();
        let worker_cancel = Arc::clone(&cancel);
        let base = Arc::clone(&self.files);
        let extra = Arc::clone(&self.extra);
        let wake = self.wake.clone();

        background::spawn(move || {
            let files = match job {
                Job::Walk => {
                    // 标签和文件表一起发布，失败时旧表的路径仍对应原来的目录。
                    let folders: Vec<PathBuf> = extra.iter().map(|(_, f)| f.clone()).collect();
                    let labels = extra_labels(&root, &folders);
                    let mut files = collect_all(&root, &labels, MAX_FILES, &worker_cancel);
                    files.labels = Some(labels);
                    Some(files)
                }
                Job::Patch(paths) => patch(&root, &base, &paths, &worker_cancel),
            };
            // 发送失败说明界面一侧已不再需要结果，直接退出。
            if !worker_cancel.load(Ordering::Relaxed)
                && sender.send(files).is_ok()
                && let Some(wake) = wake
            {
                wake();
            }
        });

        self.cancel = Some(CancelGuard(cancel));
        self.receiver = Some(receiver);
    }

    /// 返回文件表所属的工作区根目录；没有索引时返回 `None`。
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// 返回文件表中的文件数（个）。
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// 上一次查询一共命中了几个文件，是截断到 [`MAX_RESULTS`] 条之前的数；查询为空或已清空时为
    /// `None`。
    pub fn matches(&self) -> Option<usize> {
        self.match_count
    }

    /// 文件表是否为空。
    pub fn is_empty(&self) -> bool {
        self.files.len() == 0
    }

    /// 取出后台的结果，并把暂存的变化交给后台处理；文件表被替换时返回 `true`，调用方据此
    /// 重新列出结果。
    pub fn poll(&mut self) -> bool {
        let Some(receiver) = &self.receiver else {
            return false;
        };

        let changed = match receiver.try_recv() {
            Ok(Some(files)) if files.remote_failed => {
                self.remote_failed = true;
                false
            }
            Ok(Some(mut files)) => {
                self.remote_failed = false;
                if let Some(labels) = files.labels.take() {
                    self.extra = labels;
                }
                self.files = Arc::new(files);
                self.match_count = None;
                true
            }
            Ok(None) => false,
            Err(TryRecvError::Empty) => return false,
            // 后台任务已被取消并退出，不会再有结果。
            Err(TryRecvError::Disconnected) => false,
        };
        self.receiver = None;

        if std::mem::take(&mut self.rewalk) {
            self.start(Job::Walk);
        } else if !self.queued.is_empty() {
            let mut paths = std::mem::take(&mut self.queued);
            paths.sort();
            paths.dedup();
            self.start(Job::Patch(paths));
        }
        changed
    }

    /// 处理目录中的变化（由 [`crate::Watcher`] 送来）：在后台按变化的路径更新文件表，不整个
    /// 重新遍历。
    ///
    /// 更新完成后与建好时一样唤醒界面来取。系统丢失通知（`changes.rescan`）时整个重新遍历。
    /// 没有根目录（还没有为任何目录建过索引）时什么也不做，下次使用时索引自然是新的。
    pub fn apply(&mut self, changes: Changes) {
        if self.root.is_none() {
            return;
        }
        // 附加的目录中的变化不逐个更新，整个重新遍历。
        // 根目录下与某个前缀同名的项变化时同样重新遍历，前缀随之重新确定。
        let root = self.root.clone().unwrap_or_default();
        let outside = |path: &PathBuf| {
            (self.extra.iter()).any(|(label, folder)| {
                path.starts_with(folder) || path.starts_with(root.join(label))
            })
        };
        if changes.rescan || changes.paths.iter().any(outside) {
            // 后台正在遍历或更新时不打断它，完成后再整个重新遍历：编译、安装依赖持续写入时每批
            // 变化都可能要求重新扫描，每次都从头开始时遍历永远无法完成，文件表一直是旧的。
            if self.receiver.is_some() {
                self.queued.clear();
                self.rewalk = true;
            } else {
                self.refresh();
            }
            return;
        }
        if changes.paths.is_empty() {
            return;
        }
        if self.receiver.is_some() {
            // 后台正在遍历或更新：等它完成后再处理这些变化，因为它开始之后发生的变化不一定被看到。
            // 遍历大目录需要数秒，期间持续有程序写文件（安装依赖、编译）时暂存的路径数会
            // 迅速超过 `MAX_QUEUED`，不如完成后整个重新遍历。
            if !self.rewalk {
                self.queued.extend(changes.paths);
                if self.queued.len() > MAX_QUEUED {
                    self.queued = Vec::new();
                    self.rewalk = true;
                }
            }
        } else {
            self.start(Job::Patch(changes.paths));
        }
    }

    /// 远端遍历失败时保留上一次的完整索引。重新连接后调用 [`Self::refresh`] 更新。
    pub fn remote_failed(&self) -> bool {
        self.remote_failed
    }

    /// 索引是否已经就绪（要么建好了，要么本来就不需要建）。
    pub fn is_ready(&self) -> bool {
        self.receiver.is_none()
    }

    /// Share immutable file data with a search worker without copying the live
    /// watcher, its queue or the cancellation guard.
    pub fn search_snapshot(&self) -> Self {
        Self {
            root: self.root.clone(),
            extra: Arc::clone(&self.extra),
            files: Arc::clone(&self.files),
            excludes: self.excludes.clone(),
            rules: self.rules.clone(),
            ..Self::default()
        }
    }

    /// A search result contains file indices valid only for this exact table and scope.
    pub fn same_search_snapshot(&self, snapshot: &Self) -> bool {
        Arc::ptr_eq(&self.files, &snapshot.files)
            && self.root == snapshot.root
            && self.extra == snapshot.extra
            && self.excludes.patterns == snapshot.excludes.patterns
            && self.rules == snapshot.rules
    }

    /// 停止后台任务（换了工作区或关闭窗口时调用）。
    pub fn cancel(&self) {
        if let Some(cancel) = &self.cancel {
            cancel.0.store(true, Ordering::Relaxed);
        }
    }

    /// 重新遍历目录。
    ///
    /// 新表建好之前仍使用旧的文件表，面板不会突然变空；暂存的变化不必再处理，重新遍历会包含它们。
    pub fn refresh(&mut self) {
        self.queued.clear();
        self.rewalk = false;
        self.start(Job::Walk);
    }

    /// 清空上一次查询的结果计数。
    pub fn forget_query(&mut self) {
        self.match_count = None;
    }

    /// Updates which indexed paths are offered when searching or reopening recent files.
    pub fn set_excludes(&mut self, patterns: &[String]) {
        if self.excludes.set(patterns) {
            self.forget_query();
        }
    }

    /// Updates visibility rules (hidden entries, format categories, whitelist/blacklist, custom extensions).
    pub fn set_visibility_rules(&mut self, rules: super::visibility::VisibilityRules) {
        let rules = rules.normalize();
        if self.rules != rules {
            self.rules = rules;
            self.forget_query();
        }
    }

    /// 检查来自打开的文档或文件树的工作区相对路径，复用索引的排除规则。
    pub fn is_excluded(&self, relative: &Path, directory: bool) -> bool {
        self.excludes.matches(relative, directory)
    }

    /// 文件存在于索引中且未被工作区排除或可见性规则隐藏。
    pub fn is_allowed(&self, index: usize) -> bool {
        if index >= self.len() {
            return false;
        }
        if self.excludes.patterns.is_empty() && !self.rules.needs_filter() {
            return true;
        }
        let Some(file) = self.files.get(index) else {
            return false;
        };
        let relative = self
            .extra
            .iter()
            .find_map(|(label, _)| file.path.strip_prefix(label)?.strip_prefix('/'))
            .unwrap_or(file.path);
        if !self.rules.allows_relative_path(relative) {
            return false;
        }
        !self.is_excluded(Path::new(relative), false)
    }

    /// 按查询打分排序，返回最多 [`MAX_RESULTS`] 条，每条是文件表下标。
    ///
    /// 查询为空时按路径顺序返回前 [`MAX_RESULTS`] 条：刚打开面板、还没输入时显示整齐的文件列表。
    pub fn search(&mut self, query: &str) -> Vec<usize> {
        if query.trim().is_empty() {
            self.forget_query();
            return (0..self.len())
                .filter(|&i| self.is_allowed(i))
                .take(MAX_RESULTS)
                .collect();
        }
        self.ranked(&QuickQuery::new(query), false, None)
            .into_iter()
            .map(|(_, i)| i)
            .collect()
    }

    /// 返回可与其他类型结果比较的排序键和文件下标。限定目录先于结果截断。
    pub fn ranked(
        &mut self,
        query: &QuickQuery,
        title_only: bool,
        scope: Option<&str>,
    ) -> RankedFiles {
        self.ranked_with_recent(query, title_only, scope, &[])
    }

    /// 同等相关的索引项按最近访问顺序排列。优先级必须在取前 `MAX_RESULTS` 项之前生效。
    pub fn ranked_with_recent(
        &mut self,
        query: &QuickQuery,
        title_only: bool,
        scope: Option<&str>,
        recent: &[usize],
    ) -> RankedFiles {
        self.ranked_partitions(query, title_only, scope, recent, |_| false)
            .0
    }

    /// Rank two file classes independently so one class cannot displace all
    /// candidates of the other before the caller merges in content matches.
    pub fn ranked_partitions(
        &mut self,
        query: &QuickQuery,
        title_only: bool,
        scope: Option<&str>,
        recent: &[usize],
        secondary: impl Fn(IndexedFile<'_>) -> bool,
    ) -> (RankedFiles, RankedFiles) {
        self.ranked_partitions_matching(
            query,
            title_only,
            scope,
            recent,
            |_, file| Some(secondary(file)),
            None::<fn(&Self, usize) -> bool>,
        )
    }

    /// Classify cheap matches first (primary, secondary, or None to skip).
    /// Apply the expensive predicate in rank order until each page is full.
    /// The match count still describes the text query before this extra filter.
    pub fn ranked_partitions_matching(
        &mut self,
        query: &QuickQuery,
        title_only: bool,
        scope: Option<&str>,
        recent: &[usize],
        secondary: impl Fn(usize, IndexedFile<'_>) -> Option<bool>,
        mut accept: Option<impl FnMut(&Self, usize) -> bool>,
    ) -> (RankedFiles, RankedFiles) {
        // 简拼和错字容错不保证追加字符后命中集递减，不能用上次的命中集过滤。
        let mut scored = fuzzy::score_all(&self.files, query, title_only, scope);
        if !self.excludes.patterns.is_empty() || self.rules.needs_filter() {
            scored.retain(|&(_, i)| self.is_allowed(i));
        }
        self.match_count = Some(scored.len());
        let priority: HashMap<_, _> = recent
            .iter()
            .enumerate()
            .map(|(pos, &i)| (i, pos))
            .collect();
        let recency = |i| priority.get(&i).copied().unwrap_or(usize::MAX);
        let order = |a: &(MatchRank, usize), b: &(MatchRank, usize)| {
            a.0.kind
                .cmp(&b.0.kind)
                .then_with(|| {
                    a.0.tie_break(recency(a.1))
                        .cmp(&b.0.tie_break(recency(b.1)))
                })
                .then_with(|| a.1.cmp(&b.1))
        };
        let mut other = Vec::new();
        scored.retain(|&hit| {
            match self
                .files
                .get(hit.1)
                .and_then(|file| secondary(hit.1, file))
            {
                Some(false) => true,
                Some(true) => {
                    other.push(hit);
                    false
                }
                None => false,
            }
        });
        for group in [&mut scored, &mut other] {
            let Some(accept) = &mut accept else {
                if group.len() > MAX_RESULTS {
                    group.select_nth_unstable_by(MAX_RESULTS - 1, order);
                    group.truncate(MAX_RESULTS);
                }
                group.sort_by(order);
                continue;
            };
            // Select the usual first page once. Only expand the search if a
            // candidate was rejected. Doubling avoids repeatedly partitioning
            // the entire tail for sparse matches.
            let mut kept = 0;
            let mut start = 0;
            let mut batch = MAX_RESULTS;
            while start < group.len() && kept < MAX_RESULTS {
                let end = (start + batch).min(group.len());
                if end < group.len() {
                    group[start..].select_nth_unstable_by(batch - 1, order);
                }
                group[start..end].sort_unstable_by(order);
                for i in start..end {
                    if accept(self, group[i].1) {
                        group[kept] = group[i];
                        kept += 1;
                        if kept == MAX_RESULTS {
                            break;
                        }
                    }
                }
                start = end;
                batch *= 2;
            }
            group.truncate(kept);
        }
        (scored, other)
    }

    /// 返回相对路径中需要高亮的字符位置，拼音匹配标出原汉字。
    pub fn matched(&self, query: &str, index: usize) -> Vec<usize> {
        self.files
            .get(index)
            .map_or_else(Vec::new, |file| fuzzy::matched(query, file))
    }

    /// 目录下可能存在的文件下标范围。路径按忽略大小写的顺序排列，
    /// 调用方仍需核对大小写、目录边界和当前排除规则。
    pub fn folder_range(&self, folder: &str) -> std::ops::Range<usize> {
        let lower_bound = |key: &str| {
            self.files
                .paths
                .binary_search_by(|p| path_order(p, key))
                .unwrap_or_else(|i| i)
        };
        // '/' 后的第一个字符是 '0'，两条边界包住所有带目录分隔符的路径。
        lower_bound(&format!("{folder}/"))..lower_bound(&format!("{folder}0"))
    }

    /// 返回绝对路径 `path` 在文件表中的下标；不在打开的目录里或不在表中时返回 `None`。
    pub fn position_of(&self, path: &Path) -> Option<usize> {
        let inside = |(label, folder): &(String, PathBuf)| {
            let relative = relative_path(path.strip_prefix(folder).ok()?)?;
            Some(format!("{label}/{relative}"))
        };
        let relative = match self.extra.iter().find_map(inside) {
            Some(relative) => relative,
            None => relative_path(path.strip_prefix(self.root.as_ref()?).ok()?)?,
        };
        self.files
            .position(&relative)
            .filter(|&i| self.is_allowed(i))
    }

    /// 返回文件表中第 `index` 个文件（[`FileIndex::search`] 返回的就是这种下标）；越界时
    /// 返回 `None`。
    pub fn file(&self, index: usize) -> Option<IndexedFile<'_>> {
        self.files.get(index)
    }

    /// 返回文件表中第 `index` 个文件的绝对路径；越界或没有根目录时返回 `None`。
    pub fn absolute(&self, index: usize) -> Option<PathBuf> {
        let root = self.root.as_ref()?;
        let file = self.files.get(index)?;
        let native = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
        let inside = |(label, folder): &(String, PathBuf)| {
            let rest = file.path.strip_prefix(label.as_str())?.strip_prefix('/')?;
            Some(folder.join(native(rest)))
        };
        Some((self.extra.iter().find_map(inside)).unwrap_or_else(|| root.join(native(file.path))))
    }
}

/// 返回各个附加目录在文件表中的路径前缀（见 [`folder_prefixes`]）和目录。
fn extra_labels(root: &Path, extra: &[PathBuf]) -> Arc<[(String, PathBuf)]> {
    let labels = folder_prefixes(root, extra);
    labels.into_iter().zip(extra.iter().cloned()).collect()
}

#[cfg(test)]
mod tests;
