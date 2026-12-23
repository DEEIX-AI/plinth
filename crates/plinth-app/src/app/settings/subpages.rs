//! 设置浮层的二级详情页（字体链、导出预设、同步通道）统一状态机与进出生命周期。

use super::*;

/// 当前正在浏览的设置二级详情页（互斥，同一时间至多打开一个）。
#[derive(Debug)]
pub enum ActiveSubpage {
    Images {
        entry: Setting,
        return_scroll: f32,
    },
    Detail {
        entry: Setting,
        return_scroll: f32,
    },
    /// 「外观 → 字体」二级页面。
    Font(Box<FontSubpageState>),
    /// 「外观 → 主题工作室」二级页面。
    ThemeStudio(Box<theme_studio::ThemeStudioState>),
    /// 「导入与导出 › 导出预设管理」二级页面。
    Export(export_subpage::ExportSubpageState),
    /// 「同步 › 同步通道配置」二级页面。
    Sync(sync_subpage::SyncSubpageState),
}

impl ActiveSubpage {
    fn exit_meta(&self) -> (f32, Option<Setting>, Setting) {
        match self {
            Self::Images {
                entry,
                return_scroll,
            }
            | Self::Detail {
                entry,
                return_scroll,
            } => (*return_scroll, None, *entry),
            Self::Font(sub) => (sub.return_scroll, sub.return_selected, sub.setting),
            Self::ThemeStudio(sub) => {
                (sub.return_scroll, sub.return_selected, Setting::ThemeStudio)
            }
            Self::Export(sub) => (sub.return_scroll, None, Setting::ExportPresetsManager),
            Self::Sync(sub) => (
                sub.return_scroll,
                sub.return_selected,
                Setting::SyncProfileForm,
            ),
        }
    }
}

impl SettingsState {
    /// 当前是否打开了「外观 → 字体」二级页面。
    pub(crate) fn font_subpage(&self) -> Option<&FontSubpageState> {
        match &self.subpage {
            Some(ActiveSubpage::Font(sub)) => Some(sub),
            _ => None,
        }
    }

    /// 当前是否打开了「外观 → 主题工作室」二级页面。
    pub(crate) fn theme_studio(&self) -> Option<&theme_studio::ThemeStudioState> {
        match &self.subpage {
            Some(ActiveSubpage::ThemeStudio(sub)) => Some(sub),
            _ => None,
        }
    }

    /// 可变借用「外观 → 主题工作室」二级页面状态。
    pub(crate) fn theme_studio_mut(&mut self) -> Option<&mut theme_studio::ThemeStudioState> {
        match &mut self.subpage {
            Some(ActiveSubpage::ThemeStudio(sub)) => Some(sub),
            _ => None,
        }
    }

    /// 可变借用「外观 → 字体」二级页面状态。
    pub(crate) fn font_subpage_mut(&mut self) -> Option<&mut FontSubpageState> {
        match &mut self.subpage {
            Some(ActiveSubpage::Font(sub)) => Some(sub),
            _ => None,
        }
    }

    /// 当前是否打开了「导入与导出 › 导出预设管理」二级页面。
    pub(crate) fn export_subpage(&self) -> Option<&export_subpage::ExportSubpageState> {
        match &self.subpage {
            Some(ActiveSubpage::Export(sub)) => Some(sub),
            _ => None,
        }
    }

    /// 可变借用「导入与导出 › 导出预设管理」二级页面状态。
    pub(crate) fn export_subpage_mut(&mut self) -> Option<&mut export_subpage::ExportSubpageState> {
        match &mut self.subpage {
            Some(ActiveSubpage::Export(sub)) => Some(sub),
            _ => None,
        }
    }

    /// 当前是否打开了「同步 › 同步通道配置」二级页面。
    pub(crate) fn sync_subpage(&self) -> Option<&sync_subpage::SyncSubpageState> {
        match &self.subpage {
            Some(ActiveSubpage::Sync(sub)) => Some(sub),
            _ => None,
        }
    }

    /// 可变借用「同步 › 同步通道配置」二级页面状态。
    pub(crate) fn sync_subpage_mut(&mut self) -> Option<&mut sync_subpage::SyncSubpageState> {
        match &mut self.subpage {
            Some(ActiveSubpage::Sync(sub)) => Some(sub),
            _ => None,
        }
    }
}

impl App {
    /// 清除所有二级详情页状态。
    pub(super) fn clear_settings_subpages(&mut self) {
        self.cancel_image_picker();
        let suspended = self.settings.search_origin.take().and_then(|s| s.subpage);
        match self.settings.subpage.take().or(suspended) {
            Some(ActiveSubpage::Font(font)) => {
                if let Some(renderer) = &mut self.frame.renderer {
                    renderer.clear_preview_fonts();
                }
                if font.return_studio.is_some() {
                    self.clear_theme_preview();
                }
            }
            Some(ActiveSubpage::Images { entry, .. }) => {
                self.settings.image_draft = None;
                if self.settings.selected.image_parent().is_some() {
                    self.settings.selected = entry;
                }
            }
            Some(ActiveSubpage::ThemeStudio(_)) => self.clear_theme_preview(),
            _ => {}
        }
    }

    /// 返回当前打开的通用二级详情页入口设置项。
    pub(crate) fn detail_subpage_setting(&self) -> Option<Setting> {
        match &self.settings.subpage {
            Some(ActiveSubpage::Images { entry, .. } | ActiveSubpage::Detail { entry, .. }) => {
                Some(*entry)
            }
            Some(ActiveSubpage::Export(_)) => Some(Setting::ExportPresetsManager),
            Some(ActiveSubpage::Sync(_)) => Some(Setting::SyncProfileForm),
            Some(ActiveSubpage::Font(_)) | Some(ActiveSubpage::ThemeStudio(_)) | None => None,
        }
    }

    /// 打开通用分组二级详情页（状态栏、动效、高级与诊断等）。
    pub(crate) fn open_detail_subpage(&mut self, entry: Setting) {
        if !entry.opens_detail_subpage() {
            return;
        }
        if entry.opens_image_subpage() {
            self.open_image_subpage(entry);
            return;
        }
        self.prepare_settings_subpage(entry);
        let return_scroll = self.settings.scroll;
        self.enter_settings_subpage(
            ActiveSubpage::Detail {
                entry,
                return_scroll,
            },
            entry,
        );
    }

    /// 退出当前打开的任意设置二级详情页。
    pub(crate) fn close_settings_subpage(&mut self) -> bool {
        self.exit_settings_subpage()
    }

    /// 从搜索结果打开详情页时，先定位到真实入口，再记录返回位置。
    pub(super) fn prepare_settings_subpage(&mut self, entry: Setting) {
        self.overlays.context_menu = None;
        self.settings_leave_field();
        if self.settings_searching() {
            self.settings_open_result(entry);
        }
    }

    /// 统一的进入设置二级页前序/收尾清理。
    pub(super) fn enter_settings_subpage(&mut self, subpage: ActiveSubpage, selected: Setting) {
        if matches!(self.settings.subpage, Some(ActiveSubpage::Font(_)))
            && !matches!(subpage, ActiveSubpage::Font(_))
            && let Some(renderer) = &mut self.frame.renderer
        {
            renderer.clear_preview_fonts();
        }
        self.settings.scroll = 0.0;
        self.settings.hover = None;
        self.settings.keyboard = false;
        self.settings.error = None;
        self.settings.subpage = Some(subpage);
        self.settings.selected = selected;
        self.focus = Focus::Settings;
        self.ime.field_preedit.clear();
        self.request_redraw();
    }

    /// 统一的退出设置二级页并恢复入口滚动位置与选中项。
    pub(super) fn exit_settings_subpage(&mut self) -> bool {
        self.cancel_image_picker();
        let Some(mut state) = self.settings.subpage.take() else {
            return false;
        };
        if let ActiveSubpage::Font(ref mut font_sub) = state
            && let Some(studio) = font_sub.return_studio.take()
        {
            if let Some(renderer) = &mut self.frame.renderer {
                renderer.clear_preview_fonts();
            }
            self.settings.subpage = Some(ActiveSubpage::ThemeStudio(studio));
            self.settings.scroll = font_sub.return_scroll;
            self.settings.selected = Setting::ThemeStudio;
            self.settings.hover = None;
            self.settings.keyboard = false;
            self.settings.error = None;
            self.focus = Focus::Settings;
            self.ime.field_preedit.clear();
            self.theme_studio_sync_preview(true);
            return true;
        }
        let is_font = matches!(state, ActiveSubpage::Font(_));
        if is_font && let Some(renderer) = &mut self.frame.renderer {
            renderer.clear_preview_fonts();
        }
        let is_studio = matches!(state, ActiveSubpage::ThemeStudio(_));
        if is_studio {
            self.clear_theme_preview();
        }
        if !is_font && !is_studio {
            self.settings_leave_field();
        }
        if matches!(state, ActiveSubpage::Images { .. }) {
            self.settings.image_draft = None;
        }
        let (return_scroll, return_selected, fallback) = state.exit_meta();
        self.settings.scroll = return_scroll;
        self.settings.selected = return_selected.unwrap_or(fallback);
        self.settings.hover = None;
        if !is_font {
            self.settings.keyboard = matches!(state, ActiveSubpage::Export(_));
            self.settings.error = None;
        }
        self.focus = Focus::Settings;
        self.ime.field_preedit.clear();
        self.request_redraw();
        true
    }

    /// 返回通用二级页文本框的当前存储值和占位符。
    pub(crate) fn detail_subpage_field_display(
        &self,
        setting: Setting,
    ) -> (Option<String>, &'static str) {
        if setting == Setting::ExportSubpageName {
            return self.export_subpage_field_display();
        }
        self.sync_subpage_field_display(setting)
    }

    /// 开始编辑通用二级页文本框时读取初始文本。
    pub(crate) fn detail_subpage_field_raw(&self, setting: Setting) -> Option<String> {
        if setting == Setting::ExportSubpageName {
            return self.export_subpage_field_raw();
        }
        self.sync_subpage_field_raw(setting)
    }

    /// 提交通用二级页文本框中的新值并退出编辑态。
    pub(crate) fn commit_detail_subpage_field(
        &mut self,
        setting: Setting,
        value: Option<String>,
    ) -> bool {
        if setting == Setting::ExportSubpageName {
            return self.commit_export_subpage_name(value);
        }
        self.commit_sync_subpage_field(setting, value)
    }
}
