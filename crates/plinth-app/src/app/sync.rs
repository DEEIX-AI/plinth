//! 工作区 BYOS / Git / E2EE 多端同步编排与系统云盘互斥守卫。

#[cfg(not(target_arch = "wasm32"))]
mod curl;
#[cfg(not(target_arch = "wasm32"))]
mod git;
#[cfg(not(target_arch = "wasm32"))]
mod github;
#[cfg(not(target_arch = "wasm32"))]
mod s3;
#[cfg(not(target_arch = "wasm32"))]
mod webdav;

use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use plinth_config::sync::{
    CredentialStore, FolderSyncProfile, SyncChannelKind, SyncCredentials, SyncSummary,
    e2ee::derive_master_key, engine::sync_workspace_guarded,
};
use plinth_i18n::t;

use crate::app::App;
#[cfg(not(target_arch = "wasm32"))]
use crate::app::{NoticeKind, UserEvent};

/// 后台工作区同步完成后的结果。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(crate) struct SyncOutcome {
    root: PathBuf,
    kind: SyncOutcomeKind,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
enum SyncOutcomeKind {
    Git(Result<String, String>),
    Remote {
        guard: std::sync::Weak<SyncGuard>,
        result: Result<SyncSummary, String>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct SyncGuard {
    profile: FolderSyncProfile,
    // 一旦在本轮看过未保存的内容，即使随后撤销或关闭标签，也需下一轮重新扫描。
    drafts: std::sync::Mutex<SyncDrafts>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct SyncDrafts {
    paths: std::collections::HashSet<PathBuf>,
    instances: std::collections::HashSet<String>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SyncDrafts {
    fn remember(&mut self, path: &Path) {
        if self.paths.contains(path) {
            return;
        }
        self.paths.insert(path.to_owned());
        // 本轮保留首次遇到的实例。即使原路径被移走，硬链接仍可能引用这份稿件。
        if !plinth_backend::is_remote(path)
            && let Ok(Some(id)) = plinth_config::files::instance_id(path)
        {
            self.instances.insert(id);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl SyncGuard {
    fn allows(&self, path: &Path) -> bool {
        let Ok(drafts) = self.drafts.lock() else {
            return false;
        };
        if drafts.paths.contains(path) {
            return false;
        }
        if drafts.instances.is_empty() || plinth_backend::is_remote(path) {
            return true;
        }
        // 后台查询文件身份时不阻塞界面登记新稿。
        drop(drafts);
        let id = match plinth_config::files::instance_id(path) {
            Ok(id) => id,
            Err(e) if plinth_backend::fs::is_absent(&e) => None,
            Err(_) => return false,
        };
        self.drafts.lock().is_ok_and(|drafts| {
            !drafts.paths.contains(path) && id.is_none_or(|id| !drafts.instances.contains(&id))
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct RemoteSyncJob {
    guard: std::sync::Weak<SyncGuard>,
    root: PathBuf,
    state_dir: PathBuf,
    policy: plinth_config::SyncConflictPolicy,
    profile: FolderSyncProfile,
    cred: SyncCredentials,
    key: Option<[u8; 32]>,
}

#[cfg(not(target_arch = "wasm32"))]
enum SyncJob {
    Git { root: PathBuf },
    Remote(Box<RemoteSyncJob>),
}

#[cfg(not(target_arch = "wasm32"))]
fn run_sync_job(job: SyncJob) -> SyncOutcome {
    match job {
        SyncJob::Git { root } => SyncOutcome {
            kind: SyncOutcomeKind::Git(git::sync_git_repo(&root)),
            root,
        },
        SyncJob::Remote(job) => {
            let RemoteSyncJob {
                guard,
                root,
                state_dir,
                policy,
                profile,
                cred,
                key,
            } = *job;
            let allowed = |path: &Path| guard.upgrade().is_some_and(|g| g.allows(path));
            let sync = |store: &dyn plinth_config::sync::RemoteStore| {
                sync_workspace_guarded(&root, &state_dir, store, key.as_ref(), policy, &allowed)
            };
            let result: Result<SyncSummary, String> = match profile.channel {
                SyncChannelKind::S3 => {
                    s3::S3Store::from_profile(&profile, &cred).and_then(|store| sync(&store))
                }
                SyncChannelKind::WebDav => webdav::WebDavStore::from_profile(&profile, &cred)
                    .and_then(|store| sync(&store)),
                SyncChannelKind::GithubApi => github::GithubApiStore::from_profile(&profile, &cred)
                    .and_then(|store| sync(&store)),
                SyncChannelKind::GitLocal => unreachable!(),
            };
            SyncOutcome {
                root,
                kind: SyncOutcomeKind::Remote { guard, result },
            }
        }
    }
}

/// 强制校验本地路径 `path` 是否允许绑定内置远端同步：
/// 一旦检测到目录已处于 iCloud / `OneDrive` / Dropbox / Google Drive 等系统云盘客户端托管之下，
/// 硬性拦截并返回面向用户的解释原因，严防双重同步互咬。
///
/// # Errors
///
/// 目录受系统云盘托管或与私有恢复数据重叠时返回原因。
pub(crate) fn validate_sync_binding(path: &Path) -> Result<(), String> {
    if plinth_config::files::state_dir()
        .is_some_and(|state| plinth_config::files::overlaps_private_state(path, &state))
    {
        return Err(t!("sync-private-state-blocked").to_owned());
    }
    let provider = crate::system::detect_sync_provider(path);
    if provider.is_system_managed() {
        return Err(t!("sync-double-sync-blocked", provider = provider.label()));
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn validate_git_binding(root: &Path) -> Result<(), String> {
    validate_sync_binding(root)?;
    if !git::is_git_repo(root) {
        return Err(t!("sync-git-root-required").to_owned());
    }
    Ok(())
}

impl App {
    /// 打开或生成 `<config_dir>/sync-profiles.json` 供用户配置 S3 / `WebDAV` / GitHub 同步绑定。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_sync_profiles_file(&mut self) {
        let Some(path) = plinth_config::sync::sync_profiles_path() else {
            self.notify(NoticeKind::Error, t!("sync-profiles-unavailable"));
            return;
        };
        if !plinth_backend::fs::exists(&path)
            && let Err(error) = self.sync_profiles.save_to(&path)
        {
            self.notify(
                NoticeKind::Error,
                t!("sync-failed", error = error.to_string()),
            );
            return;
        }
        if self.settings.standalone {
            self.link
                .shared
                .request(crate::plinth::Request::SettingsOpenFile(path));
        } else {
            self.close_settings();
            self.open_path(&path);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn sync_drafts(&self) -> impl Iterator<Item = &Path> {
        self.editor
            .documents
            .iter()
            .filter(|d| d.is_dirty() || d.is_pending() || self.disk.saves.running.contains(&d.id))
            .filter_map(|d| d.path.as_deref())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn begin_remote_sync(&mut self, profile: &FolderSyncProfile) -> std::sync::Weak<SyncGuard> {
        let mut drafts = SyncDrafts::default();
        for path in self.sync_drafts() {
            drafts.remember(path);
        }
        let guard = std::sync::Arc::new(SyncGuard {
            profile: profile.clone(),
            drafts: std::sync::Mutex::new(drafts),
        });
        let worker = std::sync::Arc::downgrade(&guard);
        self.tasks.sync_guard = Some(guard);
        worker
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn refresh_sync_guard(&mut self) {
        let Some(guard) = &self.tasks.sync_guard else {
            return;
        };
        if self.editor.root() != Some(&guard.profile.folder)
            || !self.sync_profiles.profiles.contains(&guard.profile)
        {
            self.tasks.sync_guard = None;
            return;
        }
        if let Ok(mut drafts) = guard.drafts.lock() {
            for path in self.sync_drafts() {
                drafts.remember(path);
            }
        }
    }

    /// 对当前打开的工作区执行一轮同步（尊重系统云盘互斥拦截与 E2EE 配置）。
    pub(crate) fn sync_active_workspace(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            self.flash(t!("sync-web-unsupported"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.tasks.cleaning_recovery {
                self.flash(t!("settings-recovery-busy"));
                return;
            }
            if self.tasks.syncing {
                self.flash(t!("sync-in-progress"));
                return;
            }
            let Some(root) = self.editor.root().map(Path::to_path_buf) else {
                self.notify(NoticeKind::Warning, t!("sync-no-workspace"));
                return;
            };
            if let Err(reason) = validate_sync_binding(&root) {
                self.notify(NoticeKind::Warning, reason);
                return;
            }

            let pending = self
                .sync_drafts()
                .find(|p| p.starts_with(&root))
                .map(plinth_editor::display_name);
            if let Some(name) = pending {
                self.notify(NoticeKind::Warning, t!("sync-unsaved", name = name));
                return;
            }

            let job = if let Some(profile) = self.sync_profiles.for_folder(&root).cloned() {
                if !profile.enabled {
                    self.notify(NoticeKind::Warning, t!("sync-disabled"));
                    return;
                }
                if profile.channel == SyncChannelKind::GitLocal {
                    SyncJob::Git { root }
                } else {
                    let creds = CredentialStore::load();
                    let cred = creds.get(&root).cloned().unwrap_or_default();
                    let key = if profile.e2ee_enabled {
                        let Some(pass) = cred.e2ee_passphrase.as_deref().filter(|s| !s.is_empty())
                        else {
                            self.notify(NoticeKind::Warning, t!("sync-e2ee-passphrase-missing"));
                            return;
                        };
                        let salt = format!("plinth:{}", profile.bucket_or_repo);
                        Some(derive_master_key(pass, salt.as_bytes()))
                    } else {
                        None
                    };
                    let Some(state_dir) = plinth_config::files::state_dir() else {
                        self.notify(NoticeKind::Error, t!("sync-profiles-unavailable"));
                        return;
                    };
                    let policy = self.config.sync_conflict_policy.unwrap_or_default();
                    SyncJob::Remote(Box::new(RemoteSyncJob {
                        guard: self.begin_remote_sync(&profile),
                        root,
                        state_dir,
                        policy,
                        profile,
                        cred,
                        key,
                    }))
                }
            } else if git::is_git_repo(&root) {
                SyncJob::Git { root }
            } else {
                self.notify(NoticeKind::Warning, t!("sync-not-configured"));
                return;
            };

            if let Some(proxy) = self.link.proxy.clone() {
                self.tasks.syncing = true;
                self.flash(t!("sync-started"));
                plinth_editor::background::spawn_blocking(move || {
                    let outcome = run_sync_job(job);
                    let _ = proxy.send_event(UserEvent::SyncDone(Box::new(outcome)));
                });
            } else {
                self.finish_sync_workspace(run_sync_job(job));
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn finish_sync_workspace(&mut self, outcome: SyncOutcome) {
        if let SyncOutcomeKind::Remote { guard, .. } = &outcome.kind
            && let Some(current) = &self.tasks.sync_guard
            && !guard.ptr_eq(&std::sync::Arc::downgrade(current))
        {
            // 迟到的回执不能清掉下一轮的在途标记。
            return;
        }
        self.tasks.syncing = false;
        let active = self.tasks.sync_guard.take();
        if self.editor.root() != Some(outcome.root.as_path()) {
            return;
        }
        match outcome.kind {
            SyncOutcomeKind::Git(Ok(msg)) => {
                self.after_workspace_sync();
                self.flash(msg);
            }
            SyncOutcomeKind::Git(Err(error)) => {
                self.notify(NoticeKind::Error, t!("sync-failed", error = error));
            }
            SyncOutcomeKind::Remote { result, .. } => {
                // 部分成功后也可能发生错误，仍要核对已打开文档。
                self.after_workspace_sync();
                let Some(active) = active
                    .filter(|g| self.sync_profiles.for_folder(&outcome.root) == Some(&g.profile))
                else {
                    self.notify(NoticeKind::Warning, t!("sync-expired"));
                    return;
                };
                let summary = match result {
                    Ok(summary) => summary,
                    Err(error) => {
                        self.notify(NoticeKind::Error, t!("sync-failed", error = error));
                        return;
                    }
                };
                if summary.complete() && !self.record_sync_time(active.profile.clone()) {
                    self.notify(NoticeKind::Warning, t!("sync-expired"));
                    return;
                }
                self.report_sync_summary(&summary);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn record_sync_time(&mut self, mut profile: FolderSyncProfile) -> bool {
        profile.last_synced_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs());
        let mut next = self.sync_profiles.clone();
        next.upsert(profile);
        if let Some(path) = plinth_config::sync::sync_profiles_path() {
            // 设置页或另一窗口可能已修改同一文件，过期结果不得覆盖。
            let saved = plinth_config::files::write_atomic_bytes_if(
                &path,
                next.to_json().as_bytes(),
                || plinth_config::sync::SyncProfiles::load() == self.sync_profiles,
            );
            if !matches!(saved, Ok(true)) {
                return false;
            }
        }
        self.sync_profiles = next;
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn after_workspace_sync(&mut self) {
        if let Some(root) = self.editor.root().map(Path::to_owned) {
            self.sync_documents(Some(&[root]));
        }
        self.files_changed_under_results();
        if let Some(ws) = self.editor.workspace.as_mut() {
            ws.refresh();
        }
        self.request_redraw();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn report_sync_summary(&mut self, summary: &SyncSummary) {
        let up = summary.uploaded.to_string();
        let down = summary.downloaded.to_string();
        let merged = summary.merged.to_string();
        let mut message = if !summary.complete() {
            t!(
                "sync-pending",
                up = up.as_str(),
                down = down.as_str(),
                merged = merged.as_str(),
                pending = summary.pending.len(),
                placeholders = summary.skipped_placeholders,
                collisions = summary.case_collisions.len(),
                conflicts = summary.conflicts
            )
        } else if summary.conflicts > 0 {
            t!(
                "sync-done-warnings",
                up = up.as_str(),
                down = down.as_str(),
                merged = merged.as_str(),
                conflicts = summary.conflicts,
                collisions = summary.case_collisions.len()
            )
        } else {
            t!(
                "sync-done",
                up = up.as_str(),
                down = down.as_str(),
                merged = merged.as_str()
            )
        };
        if summary.deleted_local + summary.deleted_remote > 0 {
            message.push_str(&format!(
                "\n{}",
                t!(
                    "sync-deleted",
                    local = summary.deleted_local,
                    remote = summary.deleted_remote
                )
            ));
        }
        for detail in summary.pending.iter().chain(&summary.case_collisions) {
            message.push('\n');
            message.push_str(detail);
        }
        if !summary.complete() || summary.conflicts > 0 || summary.deleted_local > 0 {
            for path in &summary.recovery {
                message.push_str(&format!(
                    "\n{}",
                    t!("sync-recovery", path = path.display().to_string())
                ));
            }
            self.notify(NoticeKind::Warning, message);
        } else {
            self.flash(message);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn profile(root: &Path) -> FolderSyncProfile {
        FolderSyncProfile {
            folder: root.to_owned(),
            channel: SyncChannelKind::WebDav,
            enabled: true,
            remote_url: String::new(),
            bucket_or_repo: String::new(),
            prefix_or_branch: String::new(),
            region: String::new(),
            e2ee_enabled: false,
            last_synced_unix: None,
        }
    }

    #[test]
    fn io_closeout_dataset_identity_uses_the_effective_destination() {
        use plinth_config::sync::RemoteStore;

        let mut target = profile(Path::new("notes"));
        target.remote_url = "https://example.invalid/".into();
        let mut cred = SyncCredentials {
            username: Some("account".into()),
            password: Some("old".into()),
            token: Some("token".into()),
            access_key: Some("id".into()),
            secret_key: Some("key".into()),
            ..Default::default()
        };
        let webdav = |p: &FolderSyncProfile, c: &SyncCredentials| {
            webdav::WebDavStore::from_profile(p, c)
                .unwrap()
                .dataset_id()
                .unwrap()
        };
        let original = webdav(&target, &cred);
        cred.password = Some("new".into());
        target.last_synced_unix = Some(123);
        assert_eq!(webdav(&target, &cred), original);
        cred.username = Some("other".into());
        assert_ne!(webdav(&target, &cred), original);

        let git = |p: &FolderSyncProfile, c: &SyncCredentials| {
            github::GithubApiStore::from_profile(p, c)
                .unwrap()
                .dataset_id()
                .unwrap()
        };
        target.bucket_or_repo = "owner/notes".into();
        let repo = git(&target, &cred);
        target.prefix_or_branch = "main".into();
        cred.token = Some("rotated".into());
        assert_eq!(git(&target, &cred), repo);
        target.prefix_or_branch = "team".into();
        assert_ne!(git(&target, &cred), repo);

        target.bucket_or_repo = "notes".into();
        let s3 = |p: &FolderSyncProfile, c: &SyncCredentials| {
            s3::S3Store::from_profile(p, c)
                .unwrap()
                .dataset_id()
                .unwrap()
        };
        let bucket = s3(&target, &cred);
        target.prefix_or_branch = "/team/".into();
        cred.secret_key = Some("rotated".into());
        assert_eq!(s3(&target, &cred), bucket);
        target.prefix_or_branch = "personal".into();
        assert_ne!(s3(&target, &cred), bucket);
    }

    #[test]
    fn consistency_unsaved_document_is_identified_before_starting_sync() {
        let root = crate::app::snapshot::sample_folder("sync-dirty");
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        app.config.auto_save = Some(plinth_config::AutoSave::Off);
        let note = root.join("draft.md");
        std::fs::write(&note, "original").unwrap();
        app.open_path(&note);
        app.run(plinth_editor::Command::Insert("dirty".into()));
        app.sync_active_workspace();
        assert_eq!(app.notice.kind, NoticeKind::Warning);
        assert!(
            app.notice
                .text
                .as_deref()
                .is_some_and(|s| s.contains("draft.md"))
        );
        assert!(app.editor.active().unwrap().is_dirty());
        assert_eq!(std::fs::read(note).unwrap(), b"original");
    }

    #[test]
    fn consistency_old_outcome_cannot_enable_a_disabled_profile() {
        let root = crate::app::snapshot::sample_folder("sync-stale");
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        let root = app.editor.root().unwrap().to_path_buf();
        let profile = profile(&root);
        let guard = app.begin_remote_sync(&profile);
        let mut latest = profile.clone();
        latest.enabled = false;
        app.sync_profiles.upsert(latest.clone());
        app.finish_sync_workspace(SyncOutcome {
            root: root.clone(),
            kind: SyncOutcomeKind::Remote {
                guard,
                result: Ok(SyncSummary::default()),
            },
        });
        assert_eq!(app.sync_profiles.for_folder(&root), Some(&latest));
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn publication_a_draft_also_blocks_writes_through_hard_links() {
        let root = crate::app::snapshot::sample_folder("sync-hardlink");
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        let root = app.editor.root().unwrap().to_owned();
        let note = root.join("draft.md");
        let alias = root.join("alias.md");
        let sibling = root.join("sibling.md");
        std::fs::write(&note, "before").unwrap();
        std::fs::hard_link(&note, &alias).unwrap();
        std::fs::write(&sibling, "before").unwrap();
        app.open_path(&note);
        app.config.auto_save = Some(plinth_config::AutoSave::Off);
        let profile = profile(&root);
        app.sync_profiles.upsert(profile.clone());
        let guard = app.begin_remote_sync(&profile).upgrade().unwrap();
        assert!(guard.allows(&alias));
        app.run(plinth_editor::Command::Insert("draft".into()));
        assert!(!guard.allows(&note));
        assert!(!guard.allows(&alias));
        assert!(guard.allows(&sibling));
        std::fs::remove_file(&note).unwrap();
        assert!(!guard.allows(&alias));
    }

    #[test]
    fn consistency_draft_created_during_sync_expires_only_its_own_download() {
        let root = crate::app::snapshot::sample_folder("sync-inflight");
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        let root = app.editor.root().unwrap().to_owned();
        let note = root.join("draft.md");
        std::fs::write(&note, "before").unwrap();
        app.open_path(&note);
        app.config.auto_save = Some(plinth_config::AutoSave::Off);
        let profile = profile(&root);
        app.sync_profiles.upsert(profile.clone());
        let guard = app.begin_remote_sync(&profile);
        app.request_redraw();
        assert!(guard.upgrade().unwrap().allows(&note));
        app.run(plinth_editor::Command::Insert("new".into()));
        // 还未绘制下一帧，后台就必须能看到保护。撤销不能使本轮旧扫描重新生效。
        assert!(!guard.upgrade().unwrap().allows(&note));
        app.run(plinth_editor::Command::Undo);
        assert!(!app.editor.active().unwrap().is_dirty());
        assert!(!guard.upgrade().unwrap().allows(&note));
        assert!(guard.upgrade().unwrap().allows(&root.join("other.md")));
        app.sync_profiles.remove(&root);
        app.request_redraw();
        assert!(guard.upgrade().is_none());
    }

    #[test]
    fn convergence_switched_root_never_accepts_an_old_success() {
        let root = crate::app::snapshot::sample_folder("sync-old-root");
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        let root = app.editor.root().unwrap().to_owned();
        let profile = profile(&root);
        app.sync_profiles.upsert(profile.clone());
        let guard = app.begin_remote_sync(&profile);
        app.open_path(&crate::app::snapshot::sample_folder("sync-new-root"));
        assert_ne!(app.editor.root(), Some(root.as_path()));
        let previous = app.notice.text.clone();
        app.finish_sync_workspace(SyncOutcome {
            root: root.clone(),
            kind: SyncOutcomeKind::Remote {
                guard,
                result: Ok(SyncSummary::default()),
            },
        });
        assert_eq!(app.sync_profiles.for_folder(&root), Some(&profile));
        assert_eq!(app.notice.text, previous);
    }

    #[test]
    fn consistency_partial_sync_cannot_claim_the_entire_workspace_is_current() {
        let root = crate::app::snapshot::sample_folder("sync-partial");
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        let root = app.editor.root().unwrap().to_path_buf();
        let profile = profile(&root);
        app.sync_profiles.upsert(profile.clone());
        let guard = app.begin_remote_sync(&profile);
        let summary = SyncSummary {
            downloaded: 1,
            pending: vec!["pending.md".into()],
            ..SyncSummary::default()
        };
        app.finish_sync_workspace(SyncOutcome {
            root: root.clone(),
            kind: SyncOutcomeKind::Remote {
                guard,
                result: Ok(summary),
            },
        });
        assert_eq!(app.notice.kind, NoticeKind::Warning);
        assert!(
            app.notice
                .text
                .as_deref()
                .is_some_and(|s| s.contains("pending.md"))
        );
        assert_eq!(app.sync_profiles.for_folder(&root), Some(&profile));
    }
}
