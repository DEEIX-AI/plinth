//! 监视已打开的目录：其他程序新建、删除、改名或改写文件时，增量更新界面。
//!
//! 受影响的部分包括文件树、`⌘P` 面板的文件表、已打开的文档，以及全局搜索结果中涉及的文件。
//! 各部分只处理变化涉及的路径，不需要切换窗口，也不需要重新遍历整个目录。
//!
//! 收到系统通知后立即唤醒界面，但等待 [`SETTLE`] 之后才处理：切换分支、解压、格式化整个
//! 项目等操作产生的密集改动合并为一批，只更新一次。

use std::sync::mpsc;
use web_time::{Duration, Instant};

use plinth_editor::{
    AutoMergeOutcome, Changes, DirListing, DiskChange, DiskRead, DiskSync, DiskTaken, EncodingRead,
    Watcher,
};

use super::*;
use crate::app::tickets::Tickets;

/// 收到文件变化通知后到开始处理之前的等待时间。
///
/// 取 100 ms（经验值）：该值越大，合并的连续通知越多，界面反映变化的时间越晚。
const SETTLE: Duration = Duration::from_millis(100);

/// 后台返回的一次结果：文档、读取代号、结果。
type ReadBack = (DocumentId, u64, DiskBack);

/// 后台对一个文档完成的一步磁盘检查。
pub(crate) enum DiskBack {
    /// 后台读取的元数据与可选的内容指纹。改名后丢弃旧路径的检查结果。
    Checked(
        PathBuf,
        Option<plinth_editor::DiskProbe>,
        plinth_editor::DiskCheck,
    ),
    /// 读到的文件内容（末尾追加的部分或整个文件），交给 `Document::apply_reread`。
    Read(DiskRead),
    /// 按用户选择的编码读到的文件内容，交给 `Document::finish_reopen_with_encoding`。
    Reencoded(EncodingRead),
    /// 「使用磁盘版本」读到的内容和比较结果，交给 `Document::finish_take_disk_version`。
    Taken(
        DiskTaken,
        Option<plinth_editor::SavedCopy>,
        Option<crate::app::diff::ReviewTab>,
    ),
}

/// 在后台检查、重读被其他程序修改过的文件。
///
/// 界面线程不访问磁盘：网络盘、外接硬盘刚唤醒时，读取元数据都可能阻塞很久；整个重读（读文件、
/// 解码、建 rope）和读取末尾追加的大段内容都与文件大小成正比。先在后台读元数据，界面线程据此
/// 判断文件没有变化、存在冲突还是需要读取；需要读取时再交给后台，读好之后核对文档期间没有变化
/// 才换上。
pub(crate) struct Rereads {
    /// 各文档最近一次发出的检查或重读：同一个文件连续被修改时只采用最后一次。
    pub(in crate::app) tickets: Tickets<DocumentId>,
    /// 各文档最近一次由用户发起的读取：「通过编码重新打开」和「使用磁盘版本」。
    ///
    /// 与 `tickets` 分开：确认框关闭后窗口重新获得焦点，会对所有文档发出检查，共用读取代号时
    /// 这次检查会使用户发起的读取作废。
    pub(in crate::app) reencodes: Tickets<DocumentId>,
    /// 后台检查、重读结果的通道：发送端交给工作线程，接收端由界面线程轮询。
    pub(in crate::app) results: (mpsc::Sender<ReadBack>, mpsc::Receiver<ReadBack>),
}

impl Default for Rereads {
    fn default() -> Self {
        Self {
            tickets: Tickets::default(),
            reencodes: Tickets::default(),
            results: mpsc::channel(),
        }
    }
}

/// 后台重读的一批目录：各目录的读取代号（按读取顺序）与目录内容。
type ScanBack = (Vec<u64>, DirListing);

/// 在后台重读的、文件树中被其他程序修改过的目录。
///
/// 界面线程只挑出需要读取的目录，读好后再换进缓存。
pub(crate) struct TreeScans {
    /// 各目录最近一次发出的重读：同一个目录连续被修改时只采用最后一次，不同目录互不影响。
    pub(in crate::app) tickets: Tickets<PathBuf>,
    /// 后台重读结果的通道：发送端交给工作线程，接收端由界面线程轮询。
    pub(in crate::app) results: (mpsc::Sender<ScanBack>, mpsc::Receiver<ScanBack>),
}

impl Default for TreeScans {
    fn default() -> Self {
        Self {
            tickets: Tickets::default(),
            results: mpsc::channel(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod review_watch {
    use super::*;

    /// Coalesce notifications that arrive during a slow cold scan into one more pass.
    #[derive(Default)]
    pub(crate) struct ReviewQueue {
        running: bool,
        pending: Changes,
        counts: crate::app::review::LineCounts,
        pub(in crate::app) report: Option<std::io::Result<crate::app::review::Snapshot>>,
    }

    impl App {
        pub(in crate::app) fn queue_review(&self, root: PathBuf, batch: Option<&Changes>) {
            if plinth_backend::is_remote(&root)
                || root.parent().is_none()
                || std::env::home_dir().as_ref() == Some(&root)
            {
                return;
            }
            let queue = self.history.review.clone();
            {
                let mut q = queue
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(batch) = batch {
                    q.pending.rescan |= batch.rescan;
                    q.pending.paths.extend_from_slice(&batch.paths);
                } else {
                    q.pending.rescan = true;
                }
                q.report = None;
                if q.running {
                    return;
                }
                q.running = true;
            }
            let cold = batch.is_none();
            let proxy = self.link.proxy.clone();
            let data = self.history.local_history_root.clone();
            plinth_editor::background::spawn(move || {
                use plinth_config::review::{DEFAULT_QUOTA, ReviewStore};
                let store = match data {
                    Some(data) => ReviewStore::open_at(&data, &root),
                    None => ReviewStore::open(&root),
                };
                let mut retried = false;
                loop {
                    let (batch, mut counts) = {
                        let mut q = queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        (
                            std::mem::take(&mut q.pending),
                            std::mem::take(&mut q.counts),
                        )
                    };
                    let mut paths = batch.paths;
                    if batch.rescan {
                        // Full walk plus explicit file invalidations in the same batch.
                        paths.push(root.clone());
                    }
                    let report = match &store {
                        Ok(store) => crate::app::review::Snapshot::scan_cached(
                            store,
                            Some(&paths),
                            &mut counts,
                        ),
                        Err(err) => Err(std::io::Error::from(err.kind())),
                    };
                    let mut q = queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    q.counts = counts;
                    if report.is_err() {
                        // Preserve explicit invalidations (including same-stamp edits).
                        // Bound retries so a permanently unreadable file cannot spin.
                        let incoming = !q.pending.is_empty();
                        q.pending.paths.extend(paths);
                        q.pending.paths.sort();
                        q.pending.paths.dedup();
                        q.pending.rescan |= batch.rescan;
                        if incoming || !retried {
                            retried = true;
                            drop(q);
                            std::thread::sleep(std::time::Duration::from_millis(35));
                            continue;
                        }
                    } else if !q.pending.is_empty() {
                        retried = false;
                        continue;
                    }
                    q.report = Some(report);
                    if let Some(proxy) = &proxy {
                        let _ = proxy.send_event(UserEvent::Background(BackgroundJob::ReviewReady));
                    }
                    q.running = false;
                    break;
                }
                if (cold || plinth_config::review::maintenance_due())
                    && let Ok(store) = store
                {
                    let _ = store.gc(DEFAULT_QUOTA);
                }
            });
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod review_watch {
    use super::*;

    #[derive(Default)]
    pub(crate) struct ReviewQueue;

    impl App {
        pub(in crate::app) fn queue_review(&self, _root: PathBuf, _batch: Option<&Changes>) {}
    }
}

pub(crate) use review_watch::ReviewQueue;

impl App {
    /// 开始监视已打开的目录；目录改变时改为监视新目录。
    ///
    /// 没有事件循环（测试中）时不监视，测试直接把变化传给 [`App::apply_changes`]。
    pub(in crate::app) fn watch_folder(&mut self) {
        let root = self.editor.root().map(Path::to_path_buf);
        // The first report may still be in flight when the window resumes.
        // Keep its queue if the watcher already belongs to this root.
        if let Some(watcher) = &self.disk.watcher
            && Some(watcher.root()) == root.as_deref()
        {
            return;
        }
        self.reset_review_for_root(root.as_deref());
        if root.is_none() && self.disk.watcher.is_none() {
            return;
        }
        self.disk.watcher = None;
        self.disk.changes_due = None;
        // 换了目录或关闭了目录：原来附加的目录不再监视。
        self.watch_extra_folders();
        let (Some(root), Some(proxy)) = (root, self.link.proxy.clone()) else {
            return;
        };
        // 监视启动失败（例如超出系统允许的监视数量）时 `watcher` 为 `None`，
        // 由 `check_disk` 在窗口重新获得焦点时检查文档并重读文件树。
        self.disk.watcher = Watcher::start(&root, move || {
            let _ = proxy.send_event(BackgroundJob::FilesChanged.into());
        })
        .ok();
        self.queue_review(root, None);
        self.index_folder();
    }

    /// 记录系统发来的目录变化通知，并在 [`SETTLE`] 之后统一处理。
    ///
    /// 已有等待中的批次时不重新计时。
    pub(in crate::app) fn files_changed(&mut self) {
        if self.disk.changes_due.is_none() {
            self.disk.changes_due = Some(Instant::now() + SETTLE);
        }
    }

    /// 到达处理时间后处理已累积的变化，返回下一次需要检查的时刻；没有待处理的批次时返回 `None`。
    pub(in crate::app) fn changes_tick(&mut self, now: Instant) -> Option<Instant> {
        self.sync_single_watch();
        let due = self.disk.changes_due?;
        if now < due {
            return Some(due);
        }
        self.disk.changes_due = None;
        self.poll_single_watch();
        self.preview.markdown.links.clear();
        if self.disk.watcher.as_ref().is_some_and(Watcher::take_limit) {
            let name = self.editor.root().map(plinth_editor::display_name);
            let name = name.as_deref().unwrap_or_default();
            self.notify(
                NoticeKind::Warning,
                plinth_i18n::t!("workspace-watch-limit", name = name),
            );
        }
        if let Some(changes) = self.disk.watcher.as_ref().map(Watcher::take) {
            // A branch tip can change with no visible document paths.
            if let Some(root) = self.editor.root() {
                self.queue_review(root.to_owned(), Some(&changes));
            }
            self.apply_changes(changes);
        }
        let limited: Vec<PathBuf> = (self.disk.extra_watchers.iter())
            .filter(|watcher| watcher.take_limit())
            .map(|watcher| watcher.root().to_path_buf())
            .collect();
        for folder in limited {
            let name = plinth_editor::display_name(&folder);
            self.notify(
                NoticeKind::Warning,
                plinth_i18n::t!("workspace-watch-limit", name = name),
            );
        }
        let extra: Vec<Changes> = self.disk.extra_watchers.iter().map(Watcher::take).collect();
        for changes in extra {
            self.apply_changes(changes);
        }
        None
    }

    /// 使附加目录的监视与工作区一致：新添加的开始监视，已移除的停止。
    ///
    /// 没有事件循环（测试中）时不监视。监视启动失败的目录在窗口重新获得焦点时由 `check_disk`
    /// 检查。
    pub(in crate::app) fn watch_extra_folders(&mut self) {
        let folders = self.extra_folders();
        (self.disk.extra_watchers).retain(|watcher| folders.iter().any(|f| f == watcher.root()));
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        for folder in folders {
            if self.disk.extra_watchers.iter().any(|w| w.root() == folder) {
                continue;
            }
            let proxy = proxy.clone();
            let started = Watcher::start(&folder, move || {
                let _ = proxy.send_event(BackgroundJob::FilesChanged.into());
            });
            self.disk.extra_watchers.extend(started);
        }
    }

    /// 按 `changes` 更新界面。
    ///
    /// - 文件树：重读受影响的目录。
    /// - `⌘P` 面板：在后台更新文件表。
    /// - 已打开的文档：从磁盘重新读取；有未保存修改的文档提示冲突。
    /// - 全局搜索结果：重新搜索变化涉及的文件。
    pub(in crate::app) fn apply_changes(&mut self, changes: Changes) {
        if changes.is_empty() {
            return;
        }

        #[cfg(target_os = "macos")]
        self.panels
            .tree
            .cloud
            .invalidate((!changes.rescan).then_some(changes.paths.as_slice()));
        if let Some(ws) = self.sidebar_tree() {
            self.scan_tree(ws.scan((!changes.rescan).then_some(changes.paths.as_slice())));
        }

        self.note_links_changed(changes.rescan, &changes.paths);
        self.invalidate_flat_notes();
        self.property_types_changed(changes.rescan, &changes.paths);
        self.preview
            .base
            .invalidate_paths(changes.rescan, &changes.paths);
        self.notebook_search_changed(changes.rescan, &changes.paths);
        self.preview
            .markdown
            .images
            .evict_paths(changes.rescan, &changes.paths);
        self.sync_documents((!changes.rescan).then_some(changes.paths.as_slice()));
        if self.editor.root().is_some()
            && (changes.rescan
                || changes.paths.iter().any(|p| {
                    p.components()
                        .any(|c| c.as_os_str() == plinth_config::WORKSPACE_DIR)
                }))
        {
            self.refresh_project_markdown();
        }
        // 全局搜索只重搜变化涉及的文件：打开的目录较大（例如整个主目录）时，其他程序持续写入，
        // 每次都全部重搜的开销过大。只有系统报告丢失通知（`rescan`）时才全部重搜。
        if changes.rescan {
            self.files_changed_under_results();
        } else {
            self.results_touched(&changes.paths);
        }
        self.overlays.picker.index.apply(changes);

        self.relayout();
        self.clamp_scroll();
        self.request_redraw();
    }

    /// 原文档到冲突比较页的映射。只对打开了冲突比较的原文档额外核对字节。
    fn conflict_comparisons(&self) -> std::collections::HashMap<DocumentId, DocumentId> {
        self.editor
            .documents
            .iter()
            .filter_map(|tab| {
                let review = tab.diff.as_ref()?.conflict.as_ref()?;
                Some((review.source.id, tab.id))
            })
            .collect()
    }

    /// 同步指定路径的已打开文档；`None` 表示检查全部文档的元数据。
    ///
    /// 在后台读取元数据和必要的内容指纹（见 [`Rereads`]），读好后由 [`App::poll_rereads`] 判断：没有未保存修改
    /// 的文档在后台重新读取；有未保存修改的文档标记为冲突，当前文档由冲突卡片提示（见
    /// `conflict.rs`），其余标签在右上角提示一次。窗口重新获得焦点时，文件可能在未被监视的位置
    /// 被修改，因此对所有文档调用。
    pub(in crate::app) fn sync_documents(&mut self, paths: Option<&[PathBuf]>) {
        let mut checks = Vec::new();
        let comparisons = self.conflict_comparisons();
        let active = self.editor.active().map(|d| d.id);
        for doc in &self.editor.documents {
            // 正在后台保存的文档不同步：写出的文件来自本程序，保存完成后再检查
            // （见 `background_save.rs`）。
            let Some(path) = doc.path.as_ref().filter(|p| {
                paths.is_none_or(|list| list.iter().any(|changed| p.starts_with(changed)))
            }) else {
                continue;
            };
            if !self.disk.saves.running.contains(&doc.id) {
                let ticket = self.disk.rereads.tickets.issue(doc.id);
                // 精确通知只核验命中的文件。全量检查只核验前台文档，避免每次聚焦重读所有标签。
                let comparison = comparisons.get(&doc.id);
                let verify = paths.is_some()
                    || active == Some(doc.id)
                    || comparison.copied().is_some_and(|id| Some(id) == active);
                // Web 只使用虚拟文件系统，没有桌面端的远程主机路径。
                #[cfg(not(target_arch = "wasm32"))]
                let verify = verify && !plinth_backend::is_remote(path);
                let probe = if comparison.is_some() {
                    doc.review_probe()
                } else {
                    doc.disk_probe()
                };
                checks.push((doc.id, ticket, path.clone(), probe, verify));
            }
        }
        if checks.is_empty() {
            return;
        }
        let sender = self.disk.rereads.results.0.clone();
        self.spawn_then(BackgroundJob::Reread, move || {
            // 各文档的文件信息一次取回：远端路径由一次请求完成。
            let paths: Vec<&Path> = checks
                .iter()
                .map(|(_, _, path, _, _)| path.as_path())
                .collect();
            let found = plinth_backend::fs::symlink_metadata_many(&paths);
            // 同步工具替换原件时可能先删除或清空再写入，整批只等一次，不阻塞界面。
            #[cfg(not(target_arch = "wasm32"))]
            let found = {
                let mut found = found;
                let unsettled: Vec<_> = found
                    .iter()
                    .enumerate()
                    .filter_map(|(i, result)| {
                        let transient = match result {
                            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
                            Ok(info) => info.len == 0 && !info.cloud_placeholder,
                        };
                        (transient && checks[i].4 && checks[i].3.is_some()).then_some(i)
                    })
                    .collect();
                if !unsettled.is_empty() {
                    std::thread::sleep(SETTLE);
                    for i in unsettled {
                        found[i] = plinth_backend::fs::symlink_metadata(paths[i]);
                    }
                }
                found
            };
            for ((id, ticket, path, base, verify), metadata) in checks.into_iter().zip(found) {
                let check =
                    plinth_editor::DiskCheck::read(&path, metadata, base.filter(|_| verify));
                let _ = sender.send((id, ticket, DiskBack::Checked(path, base, check)));
            }
        });
    }

    /// 收取后台重读完成的目录（见 [`TreeScans`]）并换进文件树；之后又发出过重读的目录不换。
    pub(in crate::app) fn poll_tree_scans(&mut self) {
        let mut changed = false;
        while let Ok((tickets, mut listing)) = self.panels.tree.scans.results.1.try_recv() {
            let mut tickets = tickets.into_iter();
            let scans = &mut self.panels.tree.scans.tickets;
            listing.retain(|dir| tickets.next().is_some_and(|t| scans.redeem(dir, t)));
            if let Some(ws) = self.sidebar_tree_mut() {
                changed |= ws.apply_scan(listing);
            }
        }
        if changed {
            self.panels.tree.motion = None;
            self.clamp_tree_scroll();
            // 换入的目录中可能又露出尚未读取的目录，随重绘的请求一并读取。
            self.request_redraw();
        }
    }

    /// 在后台读取文件树中需要显示但尚未读取的目录（界面线程不等待远端的目录），读好后由
    /// [`App::poll_tree_scans`] 换入。
    pub(in crate::app) fn fetch_tree(&mut self) {
        let Some(scan) = self.sidebar_tree_mut().and_then(|ws| ws.take_missing()) else {
            return;
        };
        self.scan_tree(scan);
    }

    pub(super) fn scan_tree(&mut self, scan: plinth_editor::DirScan) {
        if scan.dirs().is_empty() {
            return;
        }
        let tickets = scan
            .dirs()
            .iter()
            .map(|dir| self.panels.tree.scans.tickets.issue(dir.clone()))
            .collect();
        let sender = self.panels.tree.scans.results.0.clone();
        self.spawn_then(BackgroundJob::TreeScanned, move || {
            let _ = sender.send((tickets, scan.run()));
        });
    }

    /// 收取后台检查、重读的结果（见 [`Rereads`]）。
    ///
    /// 只采用各文档最近一次发出的读取。读元数据后得知需要读取文件内容时再交给后台；读到的内容
    /// 换进文档，期间文档被编辑过（或者换了路径）就不换，改为再检查一次磁盘，此时有未保存修改的
    /// 文档会得出冲突。
    pub(in crate::app) fn poll_rereads(&mut self) {
        let mut report = DiskReport::default();
        let mut recheck = Vec::new();
        let mut rereads = Vec::new();
        let mut reencoded = Vec::new();
        let mut taken = Vec::new();
        let comparisons = self.conflict_comparisons();
        let active = self.editor.active().map(|d| d.id);
        let revision = self.editor.active().map(|doc| (doc.id, doc.revision));
        let auto_merge_conflict = self.config.sync_conflict_policy.unwrap_or_default()
            == plinth_config::SyncConflictPolicy::AutoMerge;

        while let Ok((id, ticket, back)) = self.disk.rereads.results.1.try_recv() {
            let tickets = match back {
                DiskBack::Reencoded(_) | DiskBack::Taken(..) => &mut self.disk.rereads.reencodes,
                _ => &mut self.disk.rereads.tickets,
            };
            if !tickets.redeem(&id, ticket)
                || self.disk.saves.running.contains(&id)
                || self.editor.document(id).is_none()
            {
                if let DiskBack::Taken(_, Some(copy), _) = back {
                    self.show_pending_copy(copy);
                }
                continue;
            }
            let Some(doc) = self.editor.document_mut(id) else {
                continue;
            };
            let read = match back {
                DiskBack::Checked(path, base, check) => {
                    if doc.path.as_ref() != Some(&path) {
                        continue;
                    }
                    // 后台检查期间一次同步保存也能更新基线，而编辑版本号可能不变。
                    let comparison = comparisons.get(&id).copied().filter(|_| doc.in_conflict());
                    let probe = if comparison.is_some() {
                        doc.review_probe()
                    } else {
                        doc.disk_probe()
                    };
                    if probe != base {
                        recheck.push(path);
                        continue;
                    }
                    let was_deleted = doc.is_deleted_on_disk();
                    let outdated =
                        comparison.filter(|_| base.is_some_and(|probe| check.differs_from(probe)));
                    let sync = doc.apply_disk_check(check);
                    report.marked |= was_deleted != doc.is_deleted_on_disk();
                    match sync {
                        DiskSync::Unavailable(error) => {
                            report
                                .failed
                                .push((id, doc.name().into_owned(), error.to_string()));
                        }
                        DiskSync::Reread(reread) => rereads.push((id, reread)),
                        DiskSync::Done(DiskChange::Reloaded) => {
                            report.reloaded.push(doc.name().into_owned());
                        }
                        DiskSync::Done(DiskChange::Conflict) => {
                            // 用户正在对这两份内容做决定，即使后来的写入变得可合并也不能替换草稿。
                            if auto_merge_conflict
                                && comparison.is_none()
                                && matches!(doc.try_auto_merge_disk(), Ok(AutoMergeOutcome::Merged))
                            {
                                report.changed = true;
                                report.auto_merged.push(doc.name().into_owned());
                            } else {
                                report.marked = true;
                                if active != Some(id)
                                    && comparison.is_none_or(|tab| active != Some(tab))
                                {
                                    report.conflicts.push(doc.name().into_owned());
                                }
                            }
                        }
                        DiskSync::Done(DiskChange::Deleted) => {
                            report.marked = true;
                            if active != Some(id) {
                                report.deleted.push(doc.name().into_owned());
                            }
                        }
                        DiskSync::Done(_) => {}
                    }
                    if let Some(tab) = outdated {
                        self.invalidate_comparison(tab);
                    }
                    continue;
                }
                DiskBack::Read(read) => read,
                DiskBack::Reencoded(read) => {
                    reencoded.push((id, read));
                    continue;
                }
                DiskBack::Taken(read, kept_copy, tab) => {
                    taken.push((id, read, kept_copy, tab));
                    continue;
                }
            };
            if !doc.accepts_reread(&read) {
                recheck.extend(doc.path.clone());
                continue;
            }
            // 光标在最后一行且没有选区时，文件末尾追加内容后光标跟随到新的末尾（跟随日志）；
            // 光标在其他位置时不移动。
            let at_end = doc.selection.is_empty()
                && doc.text().line_of(doc.selection.head) + 1 == doc.text().line_count();
            match doc.apply_reread(read) {
                Ok(DiskChange::Reloaded) => {
                    report.reloaded.push(doc.name().into_owned());
                }
                Ok(DiskChange::Appended) => {
                    report.changed = true;
                    if at_end {
                        doc.selection = Selection::point(doc.text().end_pos());
                        report.follow |= active == Some(id);
                    }
                }
                Err(error) => report
                    .failed
                    .push((id, doc.name().into_owned(), error.to_string())),
                Ok(_) => {}
            }
        }

        for (id, reread) in rereads {
            let ticket = self.disk.rereads.tickets.issue(id);
            let sender = self.disk.rereads.results.0.clone();
            self.spawn_then(BackgroundJob::Reread, move || {
                let _ = sender.send((id, ticket, DiskBack::Read(reread.read())));
            });
        }
        for (id, read) in reencoded {
            self.finish_reopen_with_encoding(id, read);
        }
        for (id, read, kept_copy, tab) in taken {
            if let Some(tab) = tab {
                self.finish_comparison(tab, id, read, kept_copy);
            } else {
                self.finish_take_disk_version(id, read, kept_copy);
            }
        }
        if self.editor.active().map(|doc| (doc.id, doc.revision)) != revision {
            use crate::app::Drag;
            if matches!(
                self.pointer.drag,
                Drag::Editor(EditorDrag::Select { .. })
                    | Drag::Editor(EditorDrag::SelectLine { .. })
                    | Drag::Editor(EditorDrag::Columns { .. })
                    | Drag::Editor(EditorDrag::AddSelect { .. })
                    | Drag::Markdown(MarkdownDrag::Text)
                    | Drag::Markdown(MarkdownDrag::Link { .. })
            ) {
                self.pointer.drag = Drag::None;
            }
        }
        self.report_disk(report);
        if !recheck.is_empty() {
            self.sync_documents(Some(&recheck));
        }
    }

    /// 按 `report` 重画、跟随到末尾，并提示重新加载或冲突的文档。
    fn report_disk(&mut self, report: DiskReport) {
        if !report.reloaded.is_empty() || report.marked || report.changed || report.follow {
            self.request_redraw();
            self.caches.sticky_cache = None;
        }
        if report.follow {
            self.relayout();
            self.ensure_caret_visible();
        }
        if !report.failed.is_empty() {
            let message = report
                .failed
                .iter()
                .map(|(_, name, error)| {
                    plinth_i18n::t!(
                        "editor-read-file-failed",
                        name = name.as_str(),
                        error = error.as_str()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let ids = report.failed.into_iter().map(|(id, _, _)| id).collect();
            self.notify_with(NoticeKind::Warning, message, NoticeAction::RetryDisk(ids));
        } else if !report.conflicts.is_empty() {
            let names: Vec<String> = report
                .conflicts
                .iter()
                .map(|n| plinth_i18n::t!("workspace-quoted-name", name = n.as_str()))
                .collect();
            let names = names.join(plinth_i18n::t!("workspace-list-separator"));
            self.notify(
                NoticeKind::Warning,
                plinth_i18n::t!("workspace-disk-conflicts", names = names),
            );
        } else if !report.deleted.is_empty() {
            let names: Vec<String> = report
                .deleted
                .iter()
                .map(|n| plinth_i18n::t!("workspace-quoted-name", name = n.as_str()))
                .collect();
            let names = names.join(plinth_i18n::t!("workspace-list-separator"));
            self.notify(
                NoticeKind::Warning,
                plinth_i18n::t!("workspace-deleted-tabs", names = names),
            );
        } else if !report.auto_merged.is_empty() {
            let names = report
                .auto_merged
                .join(plinth_i18n::t!("workspace-list-separator"));
            self.flash(plinth_i18n::t!(
                "editor-disk-conflict-auto-merged",
                names = names
            ));
        } else if !report.reloaded.is_empty() {
            let names = report
                .reloaded
                .join(plinth_i18n::t!("workspace-list-separator"));
            self.flash(plinth_i18n::t!("workspace-reloaded", names = names));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl App {
    /// 返回当前单文件窗口或冲突比较页需要额外监视的原稿路径；已被工作区监视器覆盖时返回 `None`。
    fn single_watch_path(&self) -> Option<&PathBuf> {
        let path = self.editor.active().and_then(|tab| {
            let source = match tab.diff.as_ref().and_then(|diff| diff.conflict.as_ref()) {
                Some(review) => self.editor.document(review.source.id)?,
                None if self.window.standalone_doc => tab,
                None => return None,
            };
            source.path.as_ref()
        });
        path.filter(|p| {
            !plinth_backend::is_remote(p)
                && !self
                    .disk
                    .watcher
                    .iter()
                    .chain(&self.disk.extra_watchers)
                    .any(|watcher| p.starts_with(watcher.root()))
        })
    }

    /// 单文件窗口没有工作区监视器。进入比较页后，继续监视原稿对应的路径。
    pub(in crate::app) fn watch_single_file(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        let path = self.single_watch_path();
        if self.disk.single_watch.as_ref().map(|(p, _)| p) != path {
            self.disk.single_watch = path.map(|p| (p.clone(), Watcher::start_file(p, wake).ok()));
        }
    }

    fn sync_single_watch(&mut self) {
        if self.disk.single_watch.as_ref().map(|(p, _)| p) != self.single_watch_path() {
            if self.single_watch_path().is_none() {
                self.disk.single_watch = None;
            } else if let Some(proxy) = self.link.proxy.clone() {
                self.watch_single_file(move || {
                    let _ = proxy.send_event(BackgroundJob::FilesChanged.into());
                });
            }
        }
    }

    fn poll_single_watch(&mut self) {
        if let Some((path, Some(watcher))) = &self.disk.single_watch
            && !watcher.take().is_empty()
        {
            let path = path.clone();
            self.sync_documents(Some(&[path]));
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    fn sync_single_watch(&mut self) {}
    fn poll_single_watch(&mut self) {}
}

/// 一批检查、重读结果中需要告知用户的内容。
#[derive(Default)]
struct DiskReport {
    /// 保留所有失败项，重试时仅检查这些仍打开的文档。
    failed: Vec<(DocumentId, String, String)>,
    /// 重新加载了的文档名。
    reloaded: Vec<String>,
    /// 非重叠修改已自动三方合并的文档名。
    auto_merged: Vec<String>,
    /// 标记为冲突的非当前文档名。
    conflicts: Vec<String>,
    /// 外部已从磁盘删除的非当前文档名。
    deleted: Vec<String>,
    /// 有文档标记为冲突或已删除（包括当前文档）。
    marked: bool,
    /// 有文档末尾接上了内容。
    changed: bool,
    /// 当前文档的光标跟随到了新的末尾。
    follow: bool,
}
