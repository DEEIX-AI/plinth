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

use std::path::{Path, PathBuf};

#[cfg(not(target_arch = "wasm32"))]
use plinth_config::sync::{
    CredentialStore, FolderSyncProfile, SyncChannelKind, SyncCredentials, SyncSummary,
    e2ee::derive_master_key, sync_workspace,
};
use plinth_i18n::t;

#[cfg(not(target_arch = "wasm32"))]
use crate::app::NoticeKind;
use crate::app::{App, UserEvent};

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
        profile: FolderSyncProfile,
        result: Result<SyncSummary, String>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
struct RemoteSyncJob {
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
                root,
                state_dir,
                policy,
                profile,
                cred,
                key,
            } = *job;
            let result: Result<SyncSummary, String> = match profile.channel {
                SyncChannelKind::S3 => {
                    s3::S3Store::from_profile(&profile, &cred).and_then(|store| {
                        sync_workspace(&root, &state_dir, &store, key.as_ref(), policy)
                    })
                }
                SyncChannelKind::WebDav => webdav::WebDavStore::from_profile(&profile, &cred)
                    .and_then(|store| {
                        sync_workspace(&root, &state_dir, &store, key.as_ref(), policy)
                    }),
                SyncChannelKind::GithubApi => github::GithubApiStore::from_profile(&profile, &cred)
                    .and_then(|store| {
                        sync_workspace(&root, &state_dir, &store, key.as_ref(), policy)
                    }),
                SyncChannelKind::GitLocal => unreachable!(),
            };
            SyncOutcome {
                root,
                kind: SyncOutcomeKind::Remote { profile, result },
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
/// 目录受系统云盘客户端托管时返回互斥禁止提示。
pub(crate) fn validate_sync_binding(path: &Path) -> Result<(), String> {
    let provider = crate::system::detect_sync_provider(path);
    if provider.is_system_managed() {
        return Err(t!("sync-double-sync-blocked", provider = provider.label()));
    }
    Ok(())
}

impl App {
    /// 打开或生成 `<config_dir>/sync-profiles.json` 供用户配置 S3 / `WebDAV` / GitHub 同步绑定。
    pub(crate) fn open_sync_profiles_file(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            self.flash(t!("sync-web-unsupported"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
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
    }

    /// 对当前打开的工作区执行一轮同步（尊重系统云盘互斥拦截与 E2EE 配置）。
    pub(crate) fn sync_active_workspace(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            self.flash(t!("sync-web-unsupported"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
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
                    let Some(state_dir) =
                        plinth_config::state_path().and_then(|p| p.parent().map(Path::to_path_buf))
                    else {
                        self.notify(NoticeKind::Error, t!("sync-profiles-unavailable"));
                        return;
                    };
                    let policy = self.config.sync_conflict_policy.unwrap_or_default();
                    SyncJob::Remote(Box::new(RemoteSyncJob {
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
        self.tasks.syncing = false;
        let same_root = self.editor.root() == Some(outcome.root.as_path());
        match outcome.kind {
            SyncOutcomeKind::Git(Ok(msg)) => {
                self.flash(msg);
                if same_root {
                    self.after_workspace_sync();
                }
            }
            SyncOutcomeKind::Git(Err(error)) => {
                self.notify(NoticeKind::Error, t!("sync-failed", error = error));
            }
            SyncOutcomeKind::Remote {
                mut profile,
                result: Ok(summary),
            } => {
                profile.last_synced_unix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|d| d.as_secs());
                self.sync_profiles.upsert(profile);
                if let Some(path) = plinth_config::sync::sync_profiles_path() {
                    let _ = self.sync_profiles.save_to(&path);
                }
                self.report_sync_summary(&summary);
                if same_root {
                    self.after_workspace_sync();
                }
            }
            SyncOutcomeKind::Remote {
                result: Err(error), ..
            } => {
                self.notify(NoticeKind::Error, t!("sync-failed", error = error));
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn after_workspace_sync(&mut self) {
        self.check_disk();
        if let Some(ws) = self.editor.workspace.as_mut() {
            ws.refresh();
        }
        if self.library_shown() {
            self.refresh_library();
        }
        self.request_redraw();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn report_sync_summary(&mut self, summary: &SyncSummary) {
        let up = summary.uploaded.to_string();
        let down = summary.downloaded.to_string();
        let merged = summary.merged.to_string();
        if summary.conflicts > 0 || !summary.case_collisions.is_empty() {
            let conflicts = summary.conflicts.to_string();
            let collisions = summary.case_collisions.len().to_string();
            self.notify(
                NoticeKind::Warning,
                t!(
                    "sync-done-warnings",
                    up = up.as_str(),
                    down = down.as_str(),
                    merged = merged.as_str(),
                    conflicts = conflicts.as_str(),
                    collisions = collisions.as_str()
                ),
            );
        } else {
            self.flash(t!(
                "sync-done",
                up = up.as_str(),
                down = down.as_str(),
                merged = merged.as_str()
            ));
        }
    }
}
