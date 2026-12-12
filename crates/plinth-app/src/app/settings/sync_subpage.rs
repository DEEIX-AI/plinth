//! 「同步 › 同步通道配置」二级页面状态、互斥校验与表单写回逻辑。

use std::path::{Path, PathBuf};

use plinth_config::sync::{FolderSyncProfile, SyncChannelKind};
use plinth_i18n::t;

use crate::app::{App, Focus, NoticeKind};
use crate::layout::Setting;

/// 「同步通道配置」二级页面状态（面向当前打开工作区）。
#[derive(Debug, Clone, PartialEq)]
pub struct SyncSubpageState {
    /// 返回入口页时恢复的滚动位置。
    pub return_scroll: f32,
    /// 返回入口页时恢复选中的设置项。
    pub return_selected: Option<Setting>,
    /// 当前编辑对应的工作区根目录；无打开文件夹时为 `None`。
    pub workspace_root: Option<PathBuf>,
    /// 若当前工作区已处于系统云盘客户端托管之下，记录禁止叠加内置同步的说明文案。
    pub cloud_blocked_reason: Option<String>,
    /// 表单草稿，点击「保存配置」后正式写入 `SyncProfiles`。
    pub draft: FolderSyncProfile,
}

fn default_draft(root: Option<&Path>) -> FolderSyncProfile {
    FolderSyncProfile {
        folder: root.map_or_else(PathBuf::new, Path::to_path_buf),
        channel: SyncChannelKind::GitLocal,
        enabled: false,
        remote_url: String::new(),
        bucket_or_repo: String::new(),
        prefix_or_branch: "main".to_owned(),
        region: "auto".to_owned(),
        e2ee_enabled: false,
        last_synced_unix: None,
    }
}

impl App {
    /// 打开「同步 › 同步通道配置」二级页面。
    pub(crate) fn open_sync_subpage(&mut self) {
        self.overlays.context_menu = None;
        self.settings_leave_field();
        let return_scroll = self.settings.scroll;
        let return_selected = Some(self.settings.selected);
        let workspace_root = self
            .workspace_config_root()
            .or_else(|| self.editor.root())
            .map(Path::to_path_buf);
        let cloud_blocked_reason = workspace_root
            .as_deref()
            .and_then(|root| crate::app::sync::validate_sync_binding(root).err());
        let draft = workspace_root
            .as_deref()
            .and_then(|root| self.sync_profiles.for_folder(root).cloned())
            .unwrap_or_else(|| default_draft(workspace_root.as_deref()));

        self.settings.scroll = 0.0;
        self.settings.hover = None;
        self.settings.keyboard = false;
        self.settings.error = None;
        self.settings.sync_subpage = Some(SyncSubpageState {
            return_scroll,
            return_selected,
            workspace_root,
            cloud_blocked_reason,
            draft,
        });
        self.settings.selected = Setting::SyncFormEnabled;
        self.focus = Focus::Settings;
        self.ime.field_preedit.clear();
        self.request_redraw();
    }

    /// 关闭「同步通道配置」二级页面并恢复入口页滚动与选中状态。
    pub(crate) fn close_sync_subpage(&mut self) -> bool {
        let Some(state) = self.settings.sync_subpage.take() else {
            return false;
        };
        self.settings_leave_field();
        self.settings.scroll = state.return_scroll;
        self.settings.selected = state.return_selected.unwrap_or(Setting::SyncProfileForm);
        self.settings.hover = None;
        self.settings.keyboard = false;
        self.settings.error = None;
        self.focus = Focus::Settings;
        self.ime.field_preedit.clear();
        self.request_redraw();
        true
    }

    /// 当前「同步通道配置」表单是否允许修改并保存（需打开本地工作区且未被系统云盘托管）。
    pub(crate) fn sync_form_can_edit(&self) -> bool {
        self.settings
            .sync_subpage
            .as_ref()
            .is_some_and(|sub| sub.workspace_root.is_some() && sub.cloud_blocked_reason.is_none())
    }

    /// 当前工作区在 `sync-profiles.json` 中是否已保存绑定记录。
    pub(crate) fn sync_form_has_saved_profile(&self) -> bool {
        self.settings
            .sync_subpage
            .as_ref()
            .and_then(|sub| sub.workspace_root.as_deref())
            .is_some_and(|root| self.sync_profiles.for_folder(root).is_some())
    }

    /// 返回「同步通道配置」首行展示的工作区与托管状态摘要。
    pub(crate) fn sync_form_workspace_label(&self) -> String {
        let Some(sub) = &self.settings.sync_subpage else {
            return t!("settings-sync-demo-no-workspace").to_owned();
        };
        let Some(root) = sub.workspace_root.as_deref() else {
            return t!("settings-sync-demo-no-workspace").to_owned();
        };
        let name = root
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| root.display().to_string());
        if sub.cloud_blocked_reason.is_some() {
            let provider = crate::system::detect_sync_provider(root).label();
            t!(
                "settings-sync-form-workspace-cloud",
                name = name,
                provider = provider
            )
        } else {
            name
        }
    }

    /// 修改草稿中的通道启用开关。
    pub(crate) fn set_sync_form_enabled(&mut self, on: bool) {
        if !self.sync_form_can_edit() {
            return;
        }
        if let Some(sub) = &mut self.settings.sync_subpage {
            sub.draft.enabled = on;
            self.request_redraw();
        }
    }

    /// 修改草稿中的远端同步通道类型。
    pub(crate) fn set_sync_form_channel(&mut self, channel: SyncChannelKind) {
        if !self.sync_form_can_edit() {
            return;
        }
        if let Some(sub) = &mut self.settings.sync_subpage {
            sub.draft.channel = channel;
            self.request_redraw();
        }
    }

    /// 修改草稿中的客户端 E2EE 加密开关。
    pub(crate) fn set_sync_form_e2ee(&mut self, on: bool) {
        if !self.sync_form_can_edit() {
            return;
        }
        if let Some(sub) = &mut self.settings.sync_subpage {
            sub.draft.e2ee_enabled = on;
            self.request_redraw();
        }
    }

    /// 将当前表单草稿持久化到 `sync-profiles.json`。
    pub(crate) fn sync_form_save(&mut self) {
        let Some(sub) = &self.settings.sync_subpage else {
            return;
        };
        if let Some(reason) = &sub.cloud_blocked_reason {
            self.notify(NoticeKind::Warning, reason.clone());
            return;
        }
        let Some(root) = sub.workspace_root.as_deref() else {
            return;
        };
        let mut profile = sub.draft.clone();
        profile.folder = root.to_path_buf();
        self.sync_profiles.upsert(profile);
        self.persist_sync_profiles();
        self.flash_done(t!("settings-sync-form-saved"));
        self.request_redraw();
    }

    /// 移除当前工作区的远端同步绑定并保存。
    pub(crate) fn sync_form_remove(&mut self) {
        let Some(root) = self
            .settings
            .sync_subpage
            .as_ref()
            .and_then(|sub| sub.workspace_root.clone())
        else {
            return;
        };
        if self.sync_profiles.remove(&root) {
            if let Some(sub) = &mut self.settings.sync_subpage {
                sub.draft = default_draft(Some(&root));
            }
            self.persist_sync_profiles();
            self.flash_done(t!("settings-sync-form-removed"));
            self.request_redraw();
        }
    }

    fn persist_sync_profiles(&mut self) {
        #[cfg(all(not(target_arch = "wasm32"), not(test)))]
        if let Some(path) = plinth_config::sync::sync_profiles_path()
            && let Err(error) = self.sync_profiles.save_to(&path)
        {
            self.notify(
                NoticeKind::Error,
                t!("sync-failed", error = error.to_string()),
            );
        }
    }

    /// 返回通用二级页文本框的当前存储值和占位符。
    pub(crate) fn detail_subpage_field_display(
        &self,
        setting: Setting,
    ) -> (Option<String>, &'static str) {
        let non_empty = |value: &str| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        match setting {
            Setting::ExportSubpageName => (
                self.settings
                    .export_subpage
                    .as_ref()
                    .map(|_| self.export_subpage_preset().name.clone()),
                t!("settings-export-subpage-name-placeholder"),
            ),
            Setting::SyncFormRemoteUrl => (
                self.settings
                    .sync_subpage
                    .as_ref()
                    .and_then(|sub| non_empty(&sub.draft.remote_url)),
                t!("settings-sync-form-remote-url-placeholder"),
            ),
            Setting::SyncFormBucketOrRepo => (
                self.settings
                    .sync_subpage
                    .as_ref()
                    .and_then(|sub| non_empty(&sub.draft.bucket_or_repo)),
                t!("settings-sync-form-bucket-placeholder"),
            ),
            Setting::SyncFormPrefixOrBranch => (
                self.settings
                    .sync_subpage
                    .as_ref()
                    .and_then(|sub| non_empty(&sub.draft.prefix_or_branch)),
                t!("settings-sync-form-prefix-placeholder"),
            ),
            Setting::SyncFormRegion => (
                self.settings
                    .sync_subpage
                    .as_ref()
                    .and_then(|sub| non_empty(&sub.draft.region)),
                t!("settings-sync-form-region-placeholder"),
            ),
            _ => (None, ""),
        }
    }

    /// 开始编辑通用二级页文本框时读取初始文本。
    pub(crate) fn detail_subpage_field_raw(&self, setting: Setting) -> Option<String> {
        match setting {
            Setting::ExportSubpageName => self
                .settings
                .export_subpage
                .as_ref()
                .map(|_| self.export_subpage_preset().name.clone()),
            Setting::SyncFormRemoteUrl => self
                .settings
                .sync_subpage
                .as_ref()
                .map(|sub| sub.draft.remote_url.clone()),
            Setting::SyncFormBucketOrRepo => self
                .settings
                .sync_subpage
                .as_ref()
                .map(|sub| sub.draft.bucket_or_repo.clone()),
            Setting::SyncFormPrefixOrBranch => self
                .settings
                .sync_subpage
                .as_ref()
                .map(|sub| sub.draft.prefix_or_branch.clone()),
            Setting::SyncFormRegion => self
                .settings
                .sync_subpage
                .as_ref()
                .map(|sub| sub.draft.region.clone()),
            _ => None,
        }
    }

    /// 提交通用二级页文本框中的新值并退出编辑态。
    pub(crate) fn commit_detail_subpage_field(
        &mut self,
        setting: Setting,
        value: Option<String>,
    ) -> bool {
        match setting {
            Setting::ExportSubpageName => {
                self.set_export_subpage_name(value);
                self.finish_setting_edit();
                true
            }
            Setting::SyncFormRemoteUrl
            | Setting::SyncFormBucketOrRepo
            | Setting::SyncFormPrefixOrBranch
            | Setting::SyncFormRegion => {
                if let Some(sub) = &mut self.settings.sync_subpage {
                    let text = value.unwrap_or_default();
                    match setting {
                        Setting::SyncFormRemoteUrl => sub.draft.remote_url = text,
                        Setting::SyncFormBucketOrRepo => sub.draft.bucket_or_repo = text,
                        Setting::SyncFormPrefixOrBranch => sub.draft.prefix_or_branch = text,
                        Setting::SyncFormRegion => sub.draft.region = text,
                        _ => {}
                    }
                }
                self.finish_setting_edit();
                self.request_redraw();
                true
            }
            _ => false,
        }
    }
}
