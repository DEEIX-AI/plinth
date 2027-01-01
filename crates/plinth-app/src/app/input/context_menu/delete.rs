//! 删除时先固定路径、所属目录和实际去向，确认框和后台任务共用同一份计划。

use super::*;
use plinth_backend::fs;
use plinth_config::TrashDestination::{self, Permanent, SystemTrash, WorkspaceTrash};
use std::collections::BTreeMap;
use std::io;
use std::path::Component;
use std::sync::Arc;

/// 文件删除流程送回事件循环的事件。
#[derive(Debug)]
pub enum DeleteEvent {
    /// 已读取待删除条目的版本，可以请求确认。
    PlanReady(Result<DeletePlan, (PathBuf, io::Error)>),
    /// 已确认的删除计划，以及是否继续询问。
    Confirmed {
        /// 已确认的删除计划。
        plan: DeletePlan,
        /// 是否继续询问。
        ask: AskAgain,
    },
    /// 后台删除或移入废纸篓完成。
    Finished(Box<TrashOutcome>),
}

impl From<DeleteEvent> for UserEvent {
    fn from(event: DeleteEvent) -> Self {
        Self::Delete(event)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct DeletePlan {
    location: Option<Box<DeleteLocation>>,
    entries: Vec<DeleteEntry>,
    drafts: Vec<(DocumentId, u64, PathBuf)>,
    destination: TrashDestination,
}

#[derive(Debug, Clone)]
struct DeleteEntry {
    root: PathBuf,
    path: PathBuf,
    confirmed: Option<Arc<DeleteSnapshot>>,
}

/// 文件夹时间不反映已有子文件的编辑。按路径对整棵树复核，不跟随链接或下载占位文件。
#[derive(Debug, PartialEq, Eq)]
struct DeleteSnapshot {
    folder: bool,
    versions: BTreeMap<PathBuf, DeleteVersion>,
}

impl DeleteSnapshot {
    fn read(path: &Path) -> io::Result<Self> {
        let mut remaining = vec![path.to_owned()];
        let mut versions = BTreeMap::new();
        while let Some(item) = remaining.pop() {
            let meta = fs::symlink_metadata(&item)?;
            if meta.is_dir() && !meta.cloud_placeholder {
                for child in fs::read_dir(&item)? {
                    remaining.push(child?.path());
                }
            }
            let version = DeleteVersion::read(&item, meta)?;
            versions.insert(item, version);
        }
        Ok(Self {
            folder: versions[path].kind.is_dir(),
            versions,
        })
    }
}

/// 硬链接数变化不影响其他已确认的条目。
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeleteVersion {
    kind: fs::Kind,
    id: Option<String>,
    created: Option<fs::Stamp>,
    modified: Option<fs::Stamp>,
    len: u64,
    revision: Option<plinth_editor::FileRevision>,
    placeholder: bool,
}

impl DeleteVersion {
    fn read(path: &Path, meta: fs::Metadata) -> io::Result<Self> {
        let revision = (meta.is_file() && !meta.cloud_placeholder)
            .then(|| plinth_editor::FileRevision::read_at(path, meta))
            .transpose()?;
        let id = if let Some(unix) = meta.unix {
            Some(format!("{}:{}", unix.dev, unix.ino))
        } else if !plinth_backend::is_remote(path) && !meta.is_symlink() {
            plinth_backend::local::instance_id(path)?
        } else {
            None
        };
        Ok(Self {
            kind: meta.kind,
            id,
            created: meta.created,
            modified: meta.modified,
            len: meta.len,
            revision,
            placeholder: meta.cloud_placeholder,
        })
    }
}

// Capture paths before a watcher can remove the row. A flat row index can
// point into the next directory by the time deletion completes.
#[derive(Debug, Clone)]
struct DeleteLocation {
    root: PathBuf,
    selection: Vec<PathBuf>,
    candidates: Vec<PathBuf>,
    scroll: f32,
}

impl DeletePlan {
    fn capture(mut self) -> Result<Self, (PathBuf, io::Error)> {
        for entry in &mut self.entries {
            let version = check_parent(&entry.root, &entry.path)
                .and_then(|()| DeleteSnapshot::read(&entry.path))
                .map_err(|error| (entry.path.clone(), error))?;
            entry.confirmed = Some(Arc::new(version));
        }
        Ok(self)
    }

    fn still_owned_by(&self, app: &App) -> bool {
        app.editor.workspace.as_ref().is_some_and(|workspace| {
            self.entries
                .iter()
                .all(|entry| workspace.folder_of(&entry.path) == Some(entry.root.as_path()))
        })
    }
}

#[derive(Debug)]
pub(crate) struct TrashOutcome {
    location: Option<DeleteLocation>,
    targets: Vec<(PathBuf, PathBuf)>,
    results: Vec<io::Result<()>>,
    destination: TrashDestination,
}

/// 允许删除符号链接本身，但不沿着目录链接删除其他目录的内容。
fn check_parent(root: &Path, path: &Path) -> io::Result<()> {
    let mut parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    loop {
        if !fs::symlink_metadata(parent)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        if parent == root {
            return Ok(());
        }
        parent = parent.parent().ok_or(io::ErrorKind::InvalidInput)?;
    }
}

impl App {
    pub(in crate::app) fn ask_delete(&mut self, path: &Path) {
        self.ask_delete_all(vec![path.to_path_buf()], false);
    }

    fn delete_drafts(&self) -> Vec<(DocumentId, u64, PathBuf)> {
        self.editor
            .documents
            .iter()
            .filter(|doc| doc.is_dirty() || doc.is_pending())
            .filter_map(|doc| Some((doc.id, doc.revision, doc.path.clone()?)))
            .collect()
    }

    fn delete_plan(
        &mut self,
        paths: Vec<PathBuf>,
        mut destination: TrashDestination,
    ) -> Option<DeletePlan> {
        let workspace = self.editor.workspace.as_ref()?;
        let mut entries = Vec::new();
        let mut in_trash = 0;
        for path in paths {
            let Some(root) = workspace.folder_of(&path) else {
                continue;
            };
            let rel = path.strip_prefix(root).ok()?;
            if rel.as_os_str().is_empty()
                || !rel.components().all(|c| matches!(c, Component::Normal(_)))
            {
                continue;
            }
            if rel.starts_with(".trash") {
                in_trash += 1;
            }
            entries.push(DeleteEntry {
                root: root.to_owned(),
                path,
                confirmed: None,
            });
        }
        if entries.is_empty() {
            return None;
        }
        if destination == WorkspaceTrash && in_trash != 0 {
            if in_trash != entries.len() {
                self.notify(NoticeKind::Warning, t!("common-trash-mixed"));
                return None;
            }
            destination = Permanent;
        }
        let location = if self.focus == Focus::Tree {
            let rows = workspace.rows();
            let deleting: std::collections::HashSet<_> = entries.iter().map(|e| &e.path).collect();
            let affected = |row: &plinth_editor::Entry| {
                deleting.contains(&row.path) || row.chain().iter().any(|p| deleting.contains(p))
            };
            rows.iter().position(affected).map(|index| {
                let parent = rows[index].parent;
                let sibling = |row: &&plinth_editor::Entry| row.parent == parent && !affected(row);
                let next = rows[index + 1..].iter().find(sibling);
                let previous = rows[..index].iter().rev().find(sibling);
                let candidates = [next, previous]
                    .into_iter()
                    .flatten()
                    .map(|row| row.chain().first().unwrap_or(&row.path).clone())
                    .chain(parent.map(|i| rows[i].path.clone()))
                    .collect();
                DeleteLocation {
                    root: workspace.root.clone(),
                    selection: workspace.selection(),
                    candidates,
                    scroll: self.panels.tree.scroll,
                }
            })
        } else {
            None
        };
        Some(DeletePlan {
            location: location.map(Box::new),
            drafts: self.delete_drafts(),
            entries,
            destination,
        })
    }

    pub(in crate::app) fn ask_delete_all(&mut self, paths: Vec<PathBuf>, permanent: bool) {
        let destination = if permanent {
            Permanent
        } else {
            self.trash_destination()
        };
        let Some(plan) = self.delete_plan(paths, destination) else {
            return;
        };
        if plan.destination == Permanent || self.confirm_delete_on() {
            if self.tasks.preparing_delete {
                self.flash(t!("common-trash-in-progress"));
                return;
            }
            // 读取身份独立于执行删除，不能清除上一批仍在使用的删除标记。
            self.tasks.preparing_delete = true;
            if let Some(proxy) = self.link.proxy.clone() {
                plinth_editor::background::spawn_blocking(move || {
                    let _ = proxy.send_event(DeleteEvent::PlanReady(plan.capture()).into());
                });
            } else {
                self.delete_plan_ready(plan.capture());
            }
        } else {
            self.execute_delete(plan);
        }
    }

    pub(in crate::app) fn handle_delete_event(&mut self, event: DeleteEvent) {
        match event {
            DeleteEvent::PlanReady(result) => self.delete_plan_ready(result),
            DeleteEvent::Confirmed { plan, ask } => {
                self.confirm_delete(plan, ask.suppress_future());
            }
            DeleteEvent::Finished(outcome) => self.finish_delete_entries(*outcome),
        }
    }

    fn delete_plan_ready(&mut self, result: Result<DeletePlan, (PathBuf, io::Error)>) {
        self.tasks.preparing_delete = false;
        match result {
            Ok(plan) if plan.still_owned_by(self) => self.show_delete_prompt(plan),
            Ok(_) => self.notify(NoticeKind::Warning, t!("common-trash-workspace-changed")),
            Err((path, error)) => self.notify(
                NoticeKind::Error,
                t!(
                    "common-trash-delete-failed",
                    name = plinth_editor::display_name(&path),
                    error = error.to_string()
                ),
            ),
        }
    }

    fn show_delete_prompt(&mut self, plan: DeletePlan) {
        let (message, detail, button) = self.delete_prompt(&plan);
        self.show_confirm_optional_remember(
            &message,
            &detail,
            &button,
            plan.destination != Permanent,
            move |ok, never| {
                ok.then(|| {
                    DeleteEvent::Confirmed {
                        plan: plan.clone(),
                        ask: AskAgain::from_dont_ask(never),
                    }
                    .into()
                })
            },
        );
    }

    fn confirm_delete(&mut self, plan: DeletePlan, never_ask: bool) {
        if plan.destination != Permanent && never_ask {
            self.config.confirm_delete = Some(false);
            self.save_config();
        }
        self.execute_delete(plan);
    }

    fn delete_prompt(&self, plan: &DeletePlan) -> (String, String, String) {
        let permanent = plan.destination == Permanent;
        let workspace_trash = plan.destination == WorkspaceTrash;
        let message = match plan.entries.as_slice() {
            [entry] => {
                let name = plinth_editor::display_name(&entry.path);
                let folder = entry
                    .confirmed
                    .as_ref()
                    .map_or_else(|| self.is_folder(&entry.path), |snapshot| snapshot.folder);
                match (folder, permanent, workspace_trash) {
                    (true, true, _) => {
                        plinth_i18n::trusted!("common-delete-confirm-folder", name = name)
                    }
                    (false, true, _) => {
                        plinth_i18n::trusted!("common-delete-confirm-item", name = name)
                    }
                    (true, false, true) => {
                        plinth_i18n::trusted!("common-trash-workspace-confirm-folder", name = name)
                    }
                    (false, false, true) => {
                        plinth_i18n::trusted!("common-trash-workspace-confirm-item", name = name)
                    }
                    (true, false, false) => {
                        plinth_i18n::trusted!("common-trash-confirm-folder", name = name)
                    }
                    (false, false, false) => {
                        plinth_i18n::trusted!("common-trash-confirm-item", name = name)
                    }
                }
            }
            many if permanent => {
                plinth_i18n::trusted!("common-delete-confirm-items", count = many.len())
            }
            many if workspace_trash => {
                plinth_i18n::trusted!("common-trash-workspace-confirm-items", count = many.len())
            }
            many => plinth_i18n::trusted!("common-trash-confirm-items", count = many.len()),
        };
        let (detail, button) = if permanent {
            (
                plinth_i18n::trusted!("common-delete-confirm-detail"),
                plinth_i18n::trusted!("common-delete-button"),
            )
        } else if workspace_trash {
            (
                plinth_i18n::trusted!("common-trash-workspace-confirm-detail"),
                plinth_i18n::trusted!("common-trash-workspace-move"),
            )
        } else {
            (
                plinth_i18n::trusted!("common-trash-confirm-detail"),
                plinth_i18n::trusted!("common-trash-move"),
            )
        };
        (message, detail.to_string(), button.to_string())
    }

    fn execute_delete(&mut self, plan: DeletePlan) {
        if self.tasks.deleting {
            self.flash(t!("common-trash-in-progress"));
            return;
        }
        self.wait_for_saves();
        if !plan.still_owned_by(self) {
            self.notify(NoticeKind::Warning, t!("common-trash-workspace-changed"));
            return;
        }
        // 已确认移入回收站的旧稿件可留在标签中。新稿、变化的稿件和永久删除必须先处理。
        let drafts: Vec<_> = self
            .delete_drafts()
            .into_iter()
            .filter(|draft| plan.destination == Permanent || !plan.drafts.contains(draft))
            .map(|(_, _, path)| path)
            .collect();
        let trash = self.trash;
        let run = move || {
            let destination = plan.destination;
            let mut targets = Vec::new();
            let mut results = Vec::new();
            let mut groups = std::collections::BTreeMap::<_, Vec<_>>::new();
            for entry in plan.entries {
                groups
                    .entry(entry.root)
                    .or_default()
                    .push((entry.path, entry.confirmed));
            }
            for (root, paths) in groups {
                let lock =
                    crate::app::workspace::note_io::acquire_workspace_write_lock(Some(&root));
                for (path, confirmed) in paths {
                    let canonical = plinth_editor::canonical_path(&path);
                    let result = lock
                        .as_ref()
                        .map_err(|error| io::Error::other(error.clone()))
                        .and_then(|_| check_parent(&root, &path))
                        .and_then(|()| {
                            if drafts.iter().any(|draft| {
                                draft.starts_with(&path) || draft.starts_with(&canonical)
                            }) {
                                return Err(io::Error::other(t!("common-trash-unsaved")));
                            }
                            if let Some(expected) = confirmed
                                && *expected != DeleteSnapshot::read(&path)?
                            {
                                return Err(io::Error::other(t!("common-trash-item-changed")));
                            }
                            Ok(())
                        })
                        .and_then(|()| match destination {
                            Permanent => fs::remove_all(&path),
                            WorkspaceTrash => {
                                crate::app::workspace::link_rewrite::move_to_workspace_trash(
                                    &root, &path,
                                )
                            }
                            SystemTrash => trash(&path),
                        });
                    targets.push((path, canonical));
                    results.push(result);
                }
            }
            TrashOutcome {
                location: plan.location.map(|location| *location),
                targets,
                results,
                destination,
            }
        };
        if let Some(proxy) = self.link.proxy.clone() {
            self.tasks.deleting = true;
            plinth_editor::background::spawn_blocking(move || {
                let outcome = run();
                let _ = proxy.send_event(DeleteEvent::Finished(Box::new(outcome)).into());
            });
        } else {
            self.finish_delete_entries(run());
        }
    }

    fn finish_delete_entries(&mut self, outcome: TrashOutcome) {
        self.tasks.deleting = false;
        self.entries_deleted(
            outcome.targets,
            outcome.results,
            outcome.destination,
            outcome.location,
        );
    }

    /// 删除完成：关闭对应的标签，更新文件树并提示；`results` 是 `paths` 中各项的结果。
    fn entries_deleted(
        &mut self,
        paths: Vec<(PathBuf, PathBuf)>,
        results: Vec<std::io::Result<()>>,
        destination: TrashDestination,
        location: Option<DeleteLocation>,
    ) {
        let total = paths.len();
        let mut deleted = Vec::new();
        let mut deleted_orig = Vec::new();
        for ((path, canonical), result) in paths.into_iter().zip(results) {
            match result {
                Ok(()) => {
                    deleted_orig.push(path.clone());
                    deleted.push((path, canonical));
                }
                Err(e) => {
                    let name = plinth_editor::display_name(&path);
                    let error = e.to_string();
                    self.notify(
                        NoticeKind::Error,
                        t!("common-trash-delete-failed", name = name, error = error),
                    );
                }
            }
        }
        if deleted.is_empty() {
            return;
        }

        let location = location.filter(|loc| {
            self.focus == Focus::Tree
                && self.editor.workspace.as_ref().is_some_and(|ws| {
                    let current = ws.selection();
                    ws.root == loc.root
                        && (current == loc.selection
                            || (current.is_empty()
                                && loc.selection.iter().all(|path| ws.row_of(path).is_none())))
                        && self.panels.tree.scroll == loc.scroll
                        && loc.selection.iter().any(|p| deleted_orig.contains(p))
                })
        });
        let reopen_home = self.writing_workspace()
            && self.editor.root().is_some()
            && self.editor.documents.iter().any(|d| {
                !d.is_dirty()
                    && d.path.as_ref().is_some_and(|p| {
                        deleted
                            .iter()
                            .any(|(q, c)| p.starts_with(q) || p.starts_with(c))
                    })
            });
        let ids: Vec<DocumentId> = self
            .editor
            .documents
            .iter()
            .filter(|d| {
                !d.is_dirty()
                    && d.path.as_ref().is_some_and(|p| {
                        deleted
                            .iter()
                            .any(|(q, c)| p.starts_with(q) || p.starts_with(c))
                    })
            })
            .map(|d| d.id)
            .collect();
        let was_deleted = |path: &PathBuf| {
            deleted
                .iter()
                .any(|(orig, canon)| path.starts_with(orig) || path.starts_with(canon))
        };
        if self.state.readonly_files.iter().any(was_deleted) {
            self.update_preference(|state| {
                let removed: Vec<_> = state
                    .readonly_files
                    .iter()
                    .filter(|p| was_deleted(p))
                    .cloned()
                    .collect();
                for path in removed {
                    state.set_file_readonly(path, false);
                }
            });
        }
        self.close_documents(&ids);
        if reopen_home && self.editor.documents.is_empty() {
            self.ensure_default_home_tab();
        }

        // 选中原位置上的下一行，便于继续用 `⌘⌫` 连续删除。
        let mut pruned_pins = false;
        if let Some(ws) = &mut self.editor.workspace {
            pruned_pins = ws.prune_pinned_notes(|pin| {
                deleted
                    .iter()
                    .any(|(orig, canon)| pin.starts_with(orig) || pin.starts_with(canon))
            });
            ws.refresh_paths(&deleted_orig);
            if let Some(location) = location {
                let next = location.candidates.iter().find_map(|path| ws.row_of(path));
                ws.select(next);
                self.focus = Focus::Tree;
                self.panels.tree.scroll = location.scroll;
                self.panels.tree.motion = None;
            }
            self.clamp_tree_scroll();
        }
        if pruned_pins {
            self.invalidate_flat_notes();
            self.remember_session();
        }

        let message = match deleted_orig.as_slice() {
            [path] if destination == Permanent => t!(
                "common-deleted-item",
                name = plinth_editor::display_name(path)
            ),
            paths if destination == WorkspaceTrash => {
                t!("common-trash-workspace-moved", count = paths.len())
            }
            [path] => {
                let name = plinth_editor::display_name(path);
                t!("common-trash-moved-item", name = name)
            }
            many if destination == Permanent => t!("common-deleted-items", count = many.len()),
            many => t!("common-trash-moved-items", count = many.len()),
        };
        self.picker_touched(deleted_orig);
        self.files_changed_under_results();
        // 隐藏状态栏时，成功消息也走通知，不能覆盖需要重新确认的删除错误。
        if deleted.len() == total || self.status_bar_shown() {
            self.flash(message);
        }
        self.relayout();
        self.request_redraw();
    }
}
