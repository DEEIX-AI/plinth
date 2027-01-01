//! 草稿备份与热退出。即使关闭热退出，仍会在后台备份未保存的修改，供异常退出后恢复。
//!
//! 开启热退出时，退出前会复核草稿。只有确认当前版本可恢复的文档才能跳过保存询问。
//! 关闭标签、切换或关闭目录仍走各自的确认流程。

use std::collections::{HashMap, HashSet};
use std::sync::mpsc;

use plinth_config::{Session, Tab};
use plinth_editor::backup::{self, Backups, Snapshot};
use plinth_editor::{Bookmarks, Document};

use super::*;

/// 待写批次的基础延迟。定时后继续输入不会推迟这一批。
const BACKUP_DELAY: Duration = Duration::from_secs(1);

/// 批次中最大的文档不超过此大小时，只等基础延迟。
const BACKUP_SMALL: usize = 4 << 20;

/// 超过 [`BACKUP_SMALL`] 的部分每增加这么多字节，多等一秒。
const BACKUP_BYTES_PER_SECOND: usize = 8 << 20;

/// 单批备份的调度延迟上限。上一批写完后才开始计时，写入和失败重试还需要额外时间。
const BACKUP_MAX_DELAY: Duration = Duration::from_secs(30);

/// 备份会写出整份内容。按批次中最大的文档延长等待，避免频繁重写大文件。
fn backup_delay(bytes: usize) -> Duration {
    let over = bytes.saturating_sub(BACKUP_SMALL);
    let extra = Duration::from_secs_f64(over as f64 / BACKUP_BYTES_PER_SECOND as f64);
    (BACKUP_DELAY + extra).min(BACKUP_MAX_DELAY)
}

/// 写完才接受新位置。通道中断或写入失败时，旧副本及其归属仍然有效。
pub(crate) struct BackupJob {
    results: mpsc::Receiver<Vec<(DocumentId, String)>>,
    pending: Vec<(DocumentId, Written)>,
}

/// 热退出备份的运行状态。
#[derive(Default)]
pub struct BackupState {
    /// 存放备份的目录（状态文件旁边的 `backups` 目录）。
    ///
    /// 基准测量和测试中为 `None`：不备份，退出时仍然询问。
    pub root: Option<PathBuf>,
    /// 各文档已写入的备份。
    written: HashMap<DocumentId, Written>,
    /// 未命名文档的备份文件名。
    names: HashMap<DocumentId, String>,
    /// 有待写、待删的备份时，统一处理的时刻。
    due: Option<Instant>,
    /// 后台正在写的一批备份；写完后返回写入失败的文档及原因。
    pub(crate) job: Option<BackupJob>,
    /// 是否已经提示过写入失败，避免每秒重复提示。
    warned: bool,
    /// 退出过程中已备份好的文档，其备份留到下次启动时恢复。
    ///
    /// 其余文档的备份在询问保存与否之后删除。
    kept: Option<HashSet<DocumentId>>,
    /// 当前占用的备份目录及其锁：（目录，锁）。
    ///
    /// 锁为 `None` 表示该目录已被另一个 plinth 进程打开：本进程不读、不写、不删那里的备份，
    /// 退出时仍然询问。
    lock: Option<(PathBuf, Option<backup::Lock>)>,
    /// 恢复来的其他单文件窗口的槽位，汇入当前槽位或确认放弃之前仍需独占。
    orphan_locks: Vec<backup::Lock>,
}

/// 待写入的快照与仅在写入成功后才能删除的旧副本。
type BackupPlan = (
    Vec<(DocumentId, Written, Snapshot)>,
    Vec<(DocumentId, PathBuf)>,
);

/// 一个文档已写入的备份。
struct Written {
    /// 备份文件。
    file: PathBuf,
    /// 写入时文档对应的文件；未命名文档为 `None`。
    ///
    /// 备份文件名由该路径算出，路径变了（另存为、改名）时就要换到新的备份文件。
    source: Option<PathBuf>,
    /// 保存编码可以独立于正文修订号变化。
    version: Option<(u64, plinth_editor::Encoding)>,
    /// 写入的头（光标位置、标签序号等，见 [`Snapshot::header`]）；启动时恢复的备份为 `None`。
    header: Option<String>,
}

impl Written {
    /// 这份备份是否仍是 `doc` 在备份目录 `dir` 中的最新备份：版本号、文档路径和所在目录都没变。
    ///
    /// 只比较已有的值，不计算备份文件名的哈希，也不分配内存，每次事件之后都可以调用。
    fn current(&self, doc: &Document, dir: &Path) -> bool {
        self.version == Some((doc.revision, doc.encoding)) && self.owns(doc, dir)
    }

    fn owns(&self, doc: &Document, dir: &Path) -> bool {
        self.source == doc.path && self.file.parent() == Some(dir)
    }
}

/// 按现场重新打开标签、恢复未保存的内容之后，需要交给界面记录的信息。
#[derive(Default)]
pub(crate) struct Restored {
    /// 已恢复的文档及其备份文件。
    backups: Vec<(DocumentId, Written)>,
    text_scrolls: Vec<(DocumentId, (f64, f32))>,
    markdown_views: HashMap<DocumentId, (f32, bool)>,
    /// 磁盘上的文件在此期间被其他程序修改过的文档名。
    conflicts: Vec<String>,
    /// 正文读取或校验失败，保留在本机供手动查看。
    unreadable: Vec<PathBuf>,
    /// 占用的备份目录及其锁（见 `BackupState::lock`）。
    lock: Option<(PathBuf, Option<backup::Lock>)>,
    /// 恢复来的其他单文件窗口的槽位，汇入当前槽位或确认放弃之前仍需独占。
    orphan_locks: Vec<backup::Lock>,
}

/// 按现场恢复窗格：`opened` 是现场中各标签打开成的文档。
fn restore_panes(
    editor: &mut Editor,
    panes: &plinth_config::SessionPanes,
    opened: &[Option<DocumentId>],
) {
    use plinth_editor::panes::{PaneId, PaneTabs};
    let tabs = (panes.panes.iter().enumerate())
        .map(|(i, pane)| {
            let mut ids: Vec<DocumentId> = Vec::new();
            for id in pane
                .tabs
                .iter()
                .filter_map(|&t| opened.get(t).copied().flatten())
            {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            PaneTabs {
                id: PaneId(i as u32),
                tabs: ids,
                active: pane.active.and_then(|t| opened.get(t).copied().flatten()),
            }
        })
        .collect();
    let tree = crate::app::workspace::panes::pane_tree(&panes.tree);
    editor.restore_panes(tree, tabs);
    editor.focus_pane(PaneId(panes.focused as u32));
}

/// 按上次的现场恢复标签，并把备份中未保存的内容放回文档。
///
/// 标签按原来的顺序重新打开，激活当时的标签，文件树展开到该文件所在的层级；现场中没有记录
/// 的备份（进程中止前来不及记录现场）也会恢复，排在已记录的标签之后。`root` 为备份目录，
/// 为 `None` 时只打开标签；现场中已不存在的文件跳过，除非它还有未保存的内容。
#[cfg(test)]
pub(crate) fn restore_tabs(
    editor: &mut Editor,
    session: Option<&Session>,
    root: Option<&Path>,
) -> Restored {
    restore_tabs_with(editor, session, root, true)
}

/// 按上次的现场恢复标签；`restore_saved_files` 为 `false` 时只恢复存在未保存备份的文档与无路径草稿。
pub(crate) fn restore_tabs_with(
    editor: &mut Editor,
    session: Option<&Session>,
    root: Option<&Path>,
    restore_saved_files: bool,
) -> Restored {
    let backups = root.map(|root| Backups::new(root, editor.root()));
    // 各槽位共用一个重试期限，避免单个窗口的等待随槽位数累加。
    let deadline = Instant::now() + RESTORE_LOCK_WAIT;
    let remaining = || deadline.saturating_duration_since(Instant::now());
    let lock = backups
        .as_ref()
        .map(|b| (b.dir().to_owned(), b.lock_within(remaining())));
    // 目录被另一个 plinth 进程打开时，那里的备份仍由该进程使用，不恢复。
    let mut unreadable = Vec::new();
    let mut saved = match (&backups, &lock) {
        (Some(backups), Some((_, Some(_)))) => backups.read_for_restore(&mut unreadable),
        _ => Vec::new(),
    };
    // 写回当前槽位前，旧备份仍可能被清理，不能让其他窗口先复用相同文件名。
    let mut orphan_locks = Vec::new();
    // 没打开目录时，其他无目录窗口槽位里没有人占用的备份（上次异常中止时留下的）一并恢复。
    if editor.root().is_none()
        && let (Some(root), Some((_, Some(_)))) = (root, &lock)
    {
        for slot in 1..backup::FOLDERLESS_SLOTS {
            let orphan = Backups::folderless(root, slot);
            if plinth_backend::fs::is_dir(orphan.dir())
                && let Some(held) = orphan.lock_within(remaining())
            {
                let drafts = orphan.read_for_restore(&mut unreadable);
                if !drafts.is_empty() {
                    orphan_locks.push(held);
                    saved.extend(drafts);
                }
            }
        }
    }
    let mut restored = Restored {
        lock,
        orphan_locks,
        unreadable,
        ..Default::default()
    };
    // 指定文件启动时，后台恢复的其他草稿不能抢走已打开文件的焦点。
    let mut active = editor
        .active()
        .filter(|_| session.is_none())
        .map(|doc| doc.id);
    // 先恢复书签和折叠的块，之后打开各文件时由文件自行取用。
    if let Some(session) = session {
        let bookmarks = session
            .bookmarks
            .iter()
            .map(|(path, lines)| (path.clone(), Bookmarks::from_lines(lines.clone())))
            .collect();
        let folds = session.folds.iter().cloned().collect();
        editor.restore_marks(bookmarks, folds);
    }

    // 读取失败的草稿不能替代磁盘上的文件。
    let mut put_back = |editor: &mut Editor, backup: backup::Backup| -> Option<usize> {
        let Some((index, conflict)) = editor.restore_backup(&backup) else {
            restored.unreadable.push(backup.preserve_unreadable());
            return None;
        };
        let doc = &editor.documents[index];
        if conflict {
            restored.conflicts.push(doc.name().into_owned());
        }
        let written = Written {
            file: backup.file,
            source: backup.path,
            version: Some((doc.revision, doc.encoding)),
            header: None,
        };
        restored.backups.push((doc.id, written));
        Some(index)
    };

    let active_tab = session.and_then(|s| s.active);
    let mut opened = Vec::new();
    for (i, tab) in session.map_or(&[][..], |s| &s.tabs).iter().enumerate() {
        let index = match tab {
            Tab::File(path) => take(&mut saved, |b| b.path.as_deref() == Some(path.as_path()))
                .and_then(|backup| put_back(editor, backup))
                .or_else(|| {
                    (restore_saved_files && plinth_backend::fs::is_file(path))
                        .then(|| editor.open_pending(path))
                }),
            Tab::Untitled(name) => take(&mut saved, |b| {
                b.path.is_none() && b.file.file_name().is_some_and(|n| *n == **name)
            })
            .and_then(|backup| put_back(editor, backup)),
        };
        if active_tab == Some(i) {
            active = index.map(|i| editor.documents[i].id);
        }
        opened.push(index.map(|i| editor.documents[i].id));
    }
    for backup in saved {
        put_back(editor, backup);
    }
    if let Some(session) = session {
        let encodings: std::collections::HashMap<_, _> = session
            .encodings
            .iter()
            .filter_map(|(path, key)| {
                Some((path.as_path(), plinth_editor::Encoding::from_key(key)?))
            })
            .collect();
        let text_scrolls: std::collections::HashMap<_, _> = session
            .text_scrolls
            .iter()
            .map(|(path, position)| (path.as_path(), *position))
            .collect();
        for doc in &mut editor.documents {
            if let Some(position) = doc.path.as_deref().and_then(|path| text_scrolls.get(path)) {
                restored.text_scrolls.push((doc.id, *position));
            }
            let encoding = doc
                .path
                .as_deref()
                .and_then(|path| encodings.get(path))
                .copied();
            doc.keep_chosen(encoding);
        }
    }
    editor.set_all_locked(session.is_some_and(|session| session.readonly_all));
    for path in session.iter().flat_map(|session| &session.readonly) {
        let at = |doc: &&mut Document| doc.path.as_deref() == Some(path.as_path());
        if let Some(doc) = editor.documents.iter_mut().find(at) {
            doc.set_locked(true);
        }
    }
    if let Some(session) = session {
        for (&slot, &view) in &session.markdown_views {
            if let Some(Some(id)) = opened.get(slot) {
                restored.markdown_views.insert(*id, view);
            }
        }
        for &slot in &session.readonly_drafts {
            if let Some(Some(id)) = opened.get(slot)
                && let Some(doc) = editor.document_mut(*id)
            {
                doc.set_locked(true);
            }
        }
        for &slot in &session.pinned_tabs {
            if let Some(Some(id)) = opened.get(slot)
                && let Some(doc) = editor.document_mut(*id)
            {
                doc.set_pinned(true);
            }
        }
    }

    // 当时的当前标签已不存在时，改为最后一个标签（它可能还没读）。
    editor.active = active
        .and_then(|id| editor.index_of(id))
        .or(editor.documents.len().checked_sub(1));
    if restore_saved_files && let Some(panes) = session.and_then(|s| s.panes.as_ref()) {
        restore_panes(editor, panes, &opened);
    }
    let shown = editor.tab_count();
    let mut pinned_target = 0;
    for i in 0..shown {
        if editor.documents[i].is_pinned() {
            if i != pinned_target {
                editor.move_document(i, pinned_target);
            }
            pinned_target += 1;
        }
    }
    if let (Some(session), Some(workspace)) = (session, &mut editor.workspace) {
        workspace.restore_expanded_folders(&session.expanded_folders);
    }
    let current = editor.active().and_then(|d| d.path.clone());
    if let (Some(file), Some(workspace)) = (current, &mut editor.workspace) {
        if session.is_some() {
            // Restoring a tab must not undo a deliberate collapse of its parent.
            workspace.select(workspace.row_of(&file));
        } else {
            workspace.reveal(&file);
        }
    }
    restored
}

/// 启动时恢复上次的现场：同 [`restore_tabs_with`]，并立即读取当前标签，使第一帧即显示其内容。
pub(crate) fn restore_at_launch(
    editor: &mut Editor,
    session: Option<&Session>,
    root: Option<&Path>,
) -> Restored {
    restore_at_launch_with(editor, session, root, true)
}

/// 启动时恢复现场，并按 `restore_saved_files` 控制是否重新打开已保存的文件标签。
pub(crate) fn restore_at_launch_with(
    editor: &mut Editor,
    session: Option<&Session>,
    root: Option<&Path>,
    restore_saved_files: bool,
) -> Restored {
    let restored = restore_tabs_with(editor, session, root, restore_saved_files);
    editor.load_active();
    restored
}

/// 恢复标签时等待备份锁的最长时间。
///
/// 只在遇到回收中的空锁或本进程启动的外部程序时等待（见 `Backups::lock_within`）。子进程在 fork 之后、
/// exec 之前持有锁文件的描述符，通常不到 1 毫秒，系统负载很高时测得超过 200 毫秒。取 5 秒
/// 作为上限，远高于测得的最长占用；目录由另一个 plinth 进程使用时不等待。
const RESTORE_LOCK_WAIT: Duration = Duration::from_secs(5);

/// 移除并返回 `items` 中第一个满足 `wanted` 的元素；没有时返回 `None`。
fn take<T>(items: &mut Vec<T>, wanted: impl Fn(&T) -> bool) -> Option<T> {
    let index = items.iter().position(wanted)?;
    Some(items.remove(index))
}

impl App {
    /// 返回当前目录（没有打开目录时为空窗口）的备份位置。
    ///
    /// 目录改变时改为占用新目录的备份锁。没有备份目录，或另一个 plinth 进程占用该目录时返回
    /// `None`，该目录暂不备份；之后每次到写备份的时刻再试一次，对方退出后由本进程接手。
    /// 加锁要建目录、打开锁文件，只在真正要写备份时调用。
    fn backups(&mut self) -> Option<Backups> {
        let root = self.backup.root.clone()?;
        if self.editor.root().is_none() {
            return self.folderless_backups(&root);
        }
        let backups = Backups::new(&root, self.editor.root());
        match &self.backup.lock {
            Some((dir, held)) if dir == backups.dir() => {
                if held.is_none()
                    && let Some(lock) = backups.lock()
                {
                    self.adopt_lock((backups.dir().to_owned(), Some(lock)));
                }
            }
            _ => {
                let lock = (backups.dir().to_owned(), backups.lock());
                self.adopt_lock(lock);
            }
        }
        self.backup.lock.as_ref()?.1.as_ref()?;
        Some(backups)
    }

    /// 没有打开目录时的备份位置：沿用已占用的槽位，否则取第一个能加锁的槽位（见
    /// [`Backups::folderless`]）。同时开着的几个无目录窗口各用各的，槽位全被占用时返回 `None`。
    fn folderless_backups(&mut self, root: &Path) -> Option<Backups> {
        if let Some(slot) = self.held_folderless_slot(root) {
            return Some(Backups::folderless(root, slot));
        }
        for slot in 0..backup::FOLDERLESS_SLOTS {
            let backups = Backups::folderless(root, slot);
            if let Some(lock) = backups.lock() {
                self.adopt_lock((backups.dir().to_owned(), Some(lock)));
                return Some(backups);
            }
        }
        self.adopt_lock((Backups::folderless(root, 0).dir().to_owned(), None));
        None
    }

    /// 本窗口已经持有锁的无目录备份槽位。
    fn held_folderless_slot(&self, root: &Path) -> Option<usize> {
        let (dir, Some(_)) = self.backup.lock.as_ref()? else {
            return None;
        };
        (0..backup::FOLDERLESS_SLOTS).find(|&slot| Backups::folderless(root, slot).dir() == dir)
    }

    /// 当前写备份用的目录：没打开目录时是已占用的槽位，其余同 [`Backups::new`]。
    fn backup_dir(&self, root: &Path) -> PathBuf {
        if self.editor.root().is_none()
            && let Some(slot) = self.held_folderless_slot(root)
        {
            return Backups::folderless(root, slot).dir().to_owned();
        }
        Backups::new(root, self.editor.root()).dir().to_owned()
    }

    /// 记录占用备份目录的锁；打开的目录没有取到锁（`lock.1` 为 `None`）时提示用户。
    ///
    /// 没打开目录的窗口各用一个槽位（见 [`App::folderless_backups`]），槽位都被占用时只是不备份
    /// 未命名的新文件，不提示：「目录已在另一个窗口中打开」的提示是错误的。
    fn adopt_lock(&mut self, lock: (PathBuf, Option<backup::Lock>)) {
        if lock.1.is_none() && self.editor.root().is_some() {
            self.notify(
                NoticeKind::Warning,
                plinth_i18n::t!("workspace-backup-locked"),
            );
        }
        self.backup.lock = Some(lock);
    }

    /// 记录刚恢复的文档已有备份，不需要立即重写；对磁盘上的文件在此期间被修改过的文档，提示用户。
    pub(crate) fn adopt_restored(&mut self, restored: Restored) {
        self.restore_sidebar_choices();
        self.restore_markdown_views(&restored.markdown_views);
        // Explicit launch targets can be opened after the saved tabs have been restored.
        for index in 0..self.editor.documents.len() {
            self.restore_file_lock(index);
        }
        self.disk.loads.text_scrolls.extend(
            restored
                .text_scrolls
                .into_iter()
                .filter(|(id, _)| self.editor.index_of(*id).is_some()),
        );
        if let Some(lock) = restored.lock {
            self.adopt_lock(lock);
            self.backup.orphan_locks = restored.orphan_locks;
        }
        for (id, written) in restored.backups {
            let Some(doc) = self.editor.document(id) else {
                continue;
            };
            // 有路径的备份若恢复为未命名副本，下一次备份要分配新名称，不能复用原文件的哈希名。
            if doc.path.is_none()
                && written.source.is_none()
                && let Some(name) = written.file.file_name()
            {
                self.backup
                    .names
                    .insert(id, name.to_string_lossy().into_owned());
            }
            self.backup.written.insert(id, written);
        }
        let mut warnings = Vec::new();
        if !restored.unreadable.is_empty() {
            let paths = restored
                .unreadable
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(plinth_i18n::t!("workspace-list-separator"));
            warnings.push(plinth_i18n::t!(
                "workspace-backup-unreadable",
                paths = paths
            ));
        }
        if !restored.conflicts.is_empty() {
            let names: Vec<String> = restored
                .conflicts
                .iter()
                .map(|n| plinth_i18n::t!("workspace-quoted-name", name = n.as_str()))
                .collect();
            let names = names.join(plinth_i18n::t!("workspace-list-separator"));
            warnings.push(plinth_i18n::t!("workspace-disk-conflicts", names = names));
        }
        if !warnings.is_empty() {
            self.notify(NoticeKind::Warning, warnings.join(" "));
        }
    }

    /// 一份文档的备份只能覆盖当前窗口已接管的文件。新获得锁时，原窗口的草稿可能仍在。
    fn plan_snapshot(&mut self, backups: &Backups, index: usize) -> Option<(Written, Snapshot)> {
        let doc = &self.editor.documents[index];
        let name = if doc.path.is_none() {
            self.backup
                .names
                .entry(doc.id)
                .or_insert_with(backup::untitled_name)
                .as_str()
        } else {
            ""
        };
        let mut snapshot = backups.snapshot(doc, name, index)?;
        if let Some(old) = self
            .backup
            .written
            .get(&doc.id)
            .filter(|w| w.owns(doc, backups.dir()))
        {
            snapshot.file.clone_from(&old.file);
        } else {
            snapshot.reserve_new();
        }
        let planned = Written {
            file: snapshot.file.clone(),
            source: doc.path.clone(),
            version: Some((doc.revision, doc.encoding)),
            header: Some(snapshot.header().to_owned()),
        };
        Some((planned, snapshot))
    }

    /// 后台仅处理变化的文档，退出前则逐一验证当前稿。
    fn backup_plan(&mut self, force: bool) -> BackupPlan {
        let mut writes = Vec::new();
        let mut removes = Vec::new();
        let Some(backups) = self.backups() else {
            return (writes, removes);
        };

        for index in 0..self.editor.documents.len() {
            let doc = &self.editor.documents[index];
            let id = doc.id;
            if !Backups::wanted(doc) {
                if let Some(old) = self.backup.written.remove(&id) {
                    removes.push((id, old.file));
                }
                continue;
            }
            if self.closing.quit_requested && self.closing.discarded(doc) {
                continue;
            }
            if !force
                && self
                    .backup
                    .written
                    .get(&id)
                    .is_some_and(|w| w.current(doc, backups.dir()))
            {
                continue;
            }
            let Some((planned, snapshot)) = self.plan_snapshot(&backups, index) else {
                continue;
            };
            if let Some(old) = self.backup.written.get(&id)
                && old.file != planned.file
            {
                removes.push((id, old.file.clone()));
            }
            writes.push((id, planned, snapshot));
        }

        // 已关闭的标签：删除其备份，并清除名称记录。
        let open: HashSet<DocumentId> = self.editor.documents.iter().map(|d| d.id).collect();
        let closed: Vec<DocumentId> = self
            .backup
            .written
            .keys()
            .filter(|id| !open.contains(id))
            .copied()
            .collect();
        for id in closed {
            if let Some(old) = self.backup.written.remove(&id) {
                removes.push((id, old.file));
            }
            self.backup.names.remove(&id);
        }
        (writes, removes)
    }

    /// 是否有待写或待删的备份。
    ///
    /// 每次事件之后都会调用，只比较版本号、文档路径和备份目录（见 [`Written::current`]），不加锁、
    /// 不碰磁盘。备份目录被另一个 plinth 进程占用时同样按此判断：到了写的时刻 [`App::backup_plan`]
    /// 再试着加锁，取不到就什么也不写。
    pub(super) fn backup_pending(&self) -> bool {
        let Some(root) = self.backup.root.as_deref() else {
            return false;
        };
        let backups = self.backup_dir(root);
        let mut tracked = 0;
        let changed = self.editor.documents.iter().any(|doc| {
            let wanted = Backups::wanted(doc);
            match self.backup.written.get(&doc.id) {
                None => wanted,
                Some(written) => {
                    tracked += 1;
                    !wanted || !written.current(doc, &backups)
                }
            }
        });
        // 文档的标识各不相同：有备份的文档少于备份记录，说明已关闭标签的备份尚未删除。
        changed || tracked < self.backup.written.len()
    }

    /// 待写的备份里最大的那份内容的字节数（等多久再写按它算，见 [`backup_delay`]）。
    fn largest_pending_backup(&self) -> usize {
        self.editor
            .documents
            .iter()
            .filter(|doc| Backups::wanted(doc))
            .filter(|doc| {
                self.backup
                    .written
                    .get(&doc.id)
                    .is_none_or(|written| written.version != Some((doc.revision, doc.encoding)))
            })
            .filter_map(|doc| doc.text().rope().map(|rope| rope.len_bytes()))
            .max()
            .unwrap_or(0)
    }

    /// 事件循环空闲时调用：文档修改后等待一段时间（[`backup_delay`]，内容越大等待越久），再在后台
    /// 写备份。
    ///
    /// 返回下一次需要调用的时刻；无需再调用时返回 `None`。
    pub(crate) fn backup_tick(&mut self, now: Instant) -> Option<Instant> {
        self.collect_backups(false);
        // 已经提出退出请求时，备份已在退出流程中写好，不再改动。
        if self.closing.quit_requested {
            return None;
        }
        if !self.backup_pending() {
            self.backup.due = None;
            return None;
        }
        // 后台仍在写上一批：写完时 `BackgroundJob::BackedUp` 唤醒界面，收下结果以后再来这里。
        if self.backup.job.is_some() {
            return None;
        }
        let delay = backup_delay(self.largest_pending_backup());
        let due = *self.backup.due.get_or_insert(now + delay);
        if now < due {
            return Some(due);
        }
        self.backup.due = None;

        let (writes, removes) = self.backup_plan(false);
        if writes.is_empty() && removes.is_empty() {
            return None;
        }
        let (send, results) = mpsc::channel();
        let (pending, writes): (Vec<_>, Vec<_>) = writes
            .into_iter()
            .map(|(id, planned, snapshot)| ((id, planned), (id, snapshot)))
            .unzip();
        self.backup.job = Some(BackupJob { results, pending });
        self.spawn_then(BackgroundJob::BackedUp, move || {
            let _ = send.send(write_backups(writes, removes));
        });
        None
    }

    /// 收取后台写完的一批备份的结果；`wait` 为 `true` 时阻塞等待写完。
    ///
    /// 写入失败的文档下次重写，并在第一次失败时提示用户。
    pub(crate) fn collect_backups(&mut self, wait: bool) {
        let Some(job) = self.backup.job.take() else {
            return;
        };
        let failed = if wait {
            job.results.recv().ok()
        } else {
            match job.results.try_recv() {
                Ok(failed) => Some(failed),
                Err(mpsc::TryRecvError::Empty) => {
                    self.backup.job = Some(job);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => None,
            }
        };
        let failed = failed.unwrap_or_else(|| {
            job.pending
                .iter()
                .map(|(id, _)| {
                    (
                        *id,
                        plinth_i18n::t!("workspace-backup-interrupted").to_string(),
                    )
                })
                .collect()
        });
        for (id, planned) in job.pending {
            if !failed.iter().any(|(failed, _)| *failed == id) {
                self.backup.written.insert(id, planned);
            }
        }
        self.finish_backup_batch(failed);
    }

    /// 整批写回并清理完毕后释放旧槽位。失败的文档留待下次重写，只在第一次失败时提示。
    fn finish_backup_batch(&mut self, failed: Vec<(DocumentId, String)>) {
        let Some((_, reason)) = failed.first().cloned() else {
            self.backup.orphan_locks.clear();
            return;
        };
        for (id, _) in &failed {
            if let Some(old) = self.backup.written.get_mut(id) {
                old.version = None;
            }
        }
        if !self.backup.warned {
            self.backup.warned = true;
            self.notify(
                NoticeKind::Error,
                plinth_i18n::t!("workspace-backup-failed", error = reason),
            );
        }
    }

    /// 保存原件失败时，尽可能在返回用户前保住最新稿，不等下一次定时器。
    /// 此时只处理这篇文档，其他标签的备份和确认状态不变。
    pub(in crate::app) fn back_up_after_save_error(&mut self, id: DocumentId) -> Option<String> {
        if self.backup.root.is_none() || !self.editor.document(id).is_some_and(Backups::wanted) {
            return None;
        }
        self.collect_backups(true);
        let Some(backups) = self.backups() else {
            return Some(plinth_i18n::t!("workspace-backup-unavailable").to_string());
        };
        let (planned, snapshot) = self.plan_snapshot(&backups, self.editor.index_of(id)?)?;
        if let Err(error) = snapshot.write() {
            return Some(plinth_i18n::t!(
                "workspace-backup-failed",
                error = error.to_string()
            ));
        }
        if let Some(old) = self.backup.written.insert(id, planned)
            && old.file != snapshot.file
        {
            let _ = backup::remove(&old.file);
        }
        None
    }

    /// 仅持锁且当前版本已确认写入时，系统退出才可跳过询问。
    ///
    /// 只看内存里的状态，不碰磁盘；每处理完一批事件都调用。
    pub(crate) fn kept_on_quit(&self, doc: &plinth_editor::Document) -> bool {
        self.config.hot_exit != Some(false)
            && self.backup.job.is_none()
            && self.draft_backed_up(doc)
    }

    /// 已收到当前版本的写入回执。关闭热退出仍会写草稿，不能据此宣称已保存原件。
    pub(in crate::app) fn draft_backed_up(&self, doc: &Document) -> bool {
        self.backup.root.is_some()
            && Backups::wanted(doc)
            && self.backup.lock.as_ref().is_some_and(|(dir, lock)| {
                lock.is_some()
                    && self
                        .backup
                        .written
                        .get(&doc.id)
                        .is_some_and(|w| w.current(doc, dir))
            })
    }

    /// 退出前等后台写完。开启热退出时，校验已有副本，同步补写过期、缺失或损坏的草稿。
    ///
    /// 返回已备份、退出时无需再询问的文档。没有备份目录，或关闭了热退出时返回空集合，
    /// 所有未保存的文档仍然询问。
    pub(super) fn back_up_for_quit(&mut self) -> HashSet<DocumentId> {
        self.collect_backups(true);
        if self.config.hot_exit == Some(false) {
            self.backup.kept = Some(HashSet::new());
            return HashSet::new();
        }
        let (writes, removes) = self.backup_plan(true);
        let mut done = HashSet::new();
        let mut failed = Vec::new();
        for (id, mut planned, mut snapshot) in writes {
            let current = self.backup.written.get(&id).is_some_and(|old| {
                old.file == planned.file
                    && old.version == planned.version
                    && old.header == planned.header
            });
            if current {
                if snapshot.verify().is_ok() {
                    done.insert(id);
                    continue;
                }
                // 系统退出可能已无法再弹框。旧文件保留供恢复，另写一份完整稿。
                snapshot.reserve_new();
                planned.file.clone_from(&snapshot.file);
            }
            match snapshot.write() {
                Ok(()) => {
                    done.insert(id);
                    self.backup.written.insert(id, planned);
                }
                Err(e) => failed.push((id, e.to_string())),
            }
        }
        let wrote: Vec<&Path> = self
            .backup
            .written
            .values()
            .map(|w| w.file.as_path())
            .collect();
        remove_stale(removes, &wrote, &failed);
        self.finish_backup_batch(failed);
        self.backup.kept = Some(done.clone());
        done
    }

    /// 确认退出时调用（询问过的文档都已保存或放弃）：删除除 `kept` 之外的所有备份。
    ///
    /// `kept` 中的备份留到下次启动时恢复。
    pub(super) fn quit_backups(&mut self) {
        let mut kept = self.backup.kept.take().unwrap_or_default();
        for choice in &self.closing.quit_discard {
            if self
                .editor
                .document(choice.id)
                .is_some_and(|doc| choice.matches(doc))
            {
                kept.remove(&choice.id);
            }
        }
        let gone: Vec<DocumentId> = self
            .backup
            .written
            .keys()
            .filter(|id| !kept.contains(id))
            .copied()
            .collect();
        for id in gone {
            if let Some(old) = self.backup.written.remove(&id) {
                let _ = backup::remove(&old.file);
            }
        }
    }

    /// 把已写好的备份交给磁盘保管，同时放开备份目录的锁。
    ///
    /// 本进程不再记着这些备份，之后关闭标签时不会删除，以后打开该目录时由 `restore_tabs` 读回；
    /// 锁放开以后，在本进程中重新打开该目录时也能再取到锁。在已记下现场、准备关闭所有标签时
    /// 调用（macOS 上关闭窗口）。
    pub(super) fn leave_backups_on_disk(&mut self) {
        self.collect_backups(true);
        self.backup.written.clear();
        self.backup.names.clear();
        self.backup.kept = None;
        self.backup.due = None;
        self.release_folder_lock();
    }

    /// 关闭目录（询问过的文档都已保存或放弃）、放开备份锁之前调用：在仍持有锁时删除该目录
    /// 已写的全部备份，并清掉备份记录。
    ///
    /// 不清的话，之后的 `backup_tick` 会在不持有锁时去删旧目录的备份；在这之前退出的话，下次
    /// 打开该目录还会把选了「不保存」的内容恢复出来。
    pub(super) fn discard_folder_backups(&mut self) {
        self.collect_backups(true);
        self.backup.kept = None;
        self.quit_backups();
        self.leave_backups_on_disk();
    }

    /// 放开目录的备份锁。
    ///
    /// 关闭目录、关闭窗口时调用。如果保留锁，之后在本窗口重新打开该目录时自己的锁就无法取得
    /// （`flock` 在同一个进程里也互斥），会提示「已在另一个 plinth 窗口中打开」，上次的备份也
    /// 不恢复。
    pub(in crate::app) fn release_folder_lock(&mut self) {
        self.backup.lock = None;
        self.backup.orphan_locks.clear();
    }

    /// 返回 `doc` 在现场中的记录方式；不需要记录时返回 `None`。
    ///
    /// 有路径的文档记录路径（文件已不在磁盘上但仍有未保存内容的也记录）；从未保存过的新文档
    /// 只有存在备份时才记录为未命名标签。
    pub(in crate::app) fn session_tab(&self, doc: &plinth_editor::Document) -> Option<Tab> {
        let written = self.backup.written.get(&doc.id);
        match &doc.path {
            Some(path) if written.is_some() || plinth_backend::fs::is_file(path) => {
                Some(Tab::File(path.clone()))
            }
            Some(_) => None,
            None => Some(Tab::Untitled(
                written?.file.file_name()?.to_str()?.to_owned(),
            )),
        }
    }
}

/// 先写入 `writes` 中的备份，再删除 `removes` 中过时的备份文件（见 [`remove_stale`]），返回
/// 写入失败的文档及原因。
///
/// 先写后删：路径变化（另存为、改名）的文档在两步之间中止时，新旧两份备份都保留在磁盘上。
/// 在后台线程中调用。
fn write_backups(
    writes: Vec<(DocumentId, Snapshot)>,
    removes: Vec<(DocumentId, PathBuf)>,
) -> Vec<(DocumentId, String)> {
    let failed: Vec<(DocumentId, String)> = writes
        .iter()
        .filter_map(|(id, snapshot)| snapshot.write().err().map(|e| (*id, e.to_string())))
        .collect();
    let wrote: Vec<&Path> = writes.iter().map(|(_, s)| s.file.as_path()).collect();
    remove_stale(removes, &wrote, &failed);
    failed
}

/// 删除过时的备份文件 `removes`，跳过以下两种：
///
/// - 文件就是刚写的备份之一（`wrote`）：关闭的标签和新打开的标签对应同一个
///   文件时，删掉的是新写的备份。
/// - 所属文档这一次写新备份失败（`failed`）：旧备份是该文档仅有的备份。
fn remove_stale(
    removes: Vec<(DocumentId, PathBuf)>,
    wrote: &[&Path],
    failed: &[(DocumentId, String)],
) {
    for (id, file) in removes {
        if wrote.contains(&file.as_path()) || failed.iter().any(|(f, _)| *f == id) {
            continue;
        }
        let _ = backup::remove(&file);
    }
}

#[cfg(test)]
mod tests;
