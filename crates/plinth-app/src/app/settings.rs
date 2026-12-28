//! 设置浮层的状态和操作，改动立刻生效并写回配置文件。
//!
//! [`SettingsState`] 保存选中的分类、页内滚动位置和正在编辑的控件；改动先更新运行时状态，
//! 再写回 [`plinth_config::Config`]。关闭浮层时先离开输入框。

mod actions;
mod adopt;
mod card;
mod colors;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod events;
pub(crate) mod export_subpage;
pub(crate) mod extensions;
mod fields;
mod images;
#[cfg(target_os = "macos")]
pub(super) mod quick_look;
pub(in crate::app) use fields::FontSizeTarget;
pub(crate) use fields::ZOOM_STEPS;
pub(crate) mod font_subpage;
mod language;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use language::LanguageInstall;
mod menus;
mod modified;
mod navigation;
pub(crate) mod preview;
mod quick_fonts;
mod segmented;
pub(super) mod shortcuts;
mod store;
mod subpages;
mod sync_folders;
#[cfg(feature = "experimental-modules")]
pub(crate) mod sync_subpage;
pub(crate) mod theme_studio;
pub(crate) mod themes;
mod toggles;
mod typography;

pub use font_subpage::{FontFacet, FontFilter, FontSubpageState, FontTab, missing_count};
pub(crate) use store::Store;
pub use subpages::ActiveSubpage;
pub use theme_studio::{ThemeStudioPart, ThemeStudioState};

/// Update-check, update-state, and update-channel events routed through [`UserEvent`].
#[derive(Debug)]
pub enum UpdateEvent {
    /// macOS application menu requested a manual update check.
    #[cfg(target_os = "macos")]
    CheckForUpdates,
    /// User confirmed switching the update channel.
    ConfirmChannel(plinth_config::UpdateChannel),
    /// macOS detected a release rollback that requires manual installation.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    ManualPrompt(String),
    /// Open the official releases page for manual download.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "called only on macOS")
    )]
    OpenReleases,
}

impl From<UpdateEvent> for UserEvent {
    fn from(event: UpdateEvent) -> Self {
        Self::Update(event)
    }
}

impl App {
    pub(in crate::app) fn handle_update_event(&mut self, event: UpdateEvent) {
        match event {
            #[cfg(target_os = "macos")]
            UpdateEvent::CheckForUpdates => self.check_updates_from_menu(),
            UpdateEvent::ConfirmChannel(channel) => self.apply_update_channel(channel),
            UpdateEvent::ManualPrompt(version) => {
                self.show_action_confirm(
                    &t!("settings-update-manual-rollback-title", version = version),
                    t!("settings-update-manual-rollback-detail"),
                    t!("settings-update-manual-rollback-btn"),
                    |ok| ok.then_some(UserEvent::Update(UpdateEvent::OpenReleases)),
                );
            }
            UpdateEvent::OpenReleases => {
                if let Err(e) = crate::system::open_url(crate::release_notes::RELEASES) {
                    self.flash(t!(
                        "preview-markdown-link-open-failed",
                        error = e.to_string()
                    ));
                }
            }
        }
    }
}

use plinth_i18n::t;

use super::input::context_menu::{MenuTarget, menu_below};
use super::*;
use crate::keymap::{self, Os, Stroke};
use crate::layout::{KeyRows, KeysLayout, SettingsMeasure, SettingsView};

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShellCommandStatus {
    #[default]
    Unavailable,
    NotInstalled,
    Installed,
}

#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn probe_shell_command_status() -> ShellCommandStatus {
    match crate::shell_command::placement() {
        Some(placement) if crate::shell_command::is_installed(&placement) => {
            ShellCommandStatus::Installed
        }
        Some(_) => ShellCommandStatus::NotInstalled,
        None => ShellCommandStatus::Unavailable,
    }
}

#[cfg(target_os = "macos")]
pub use crate::macos::DefaultMarkdownStatus;

#[cfg(not(target_os = "macos"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultMarkdownStatus {
    Default,
    #[default]
    Available,
    #[allow(dead_code, reason = "retained for cross-platform or future callers")]
    Unavailable,
}

/// Persistent per-user registries loaded outside `config.json`.
pub(crate) struct Registries {
    /// Export preset registry (`export-presets.json`).
    pub(crate) export_presets: plinth_config::ExportPresets,
    /// Per-folder remote sync profile registry (`sync-profiles.json`).
    #[cfg(feature = "experimental-modules")]
    pub(crate) sync_profiles: plinth_config::sync::SyncProfiles,
    /// Private workspace registry (`workspaces.json`: managed & in-place mounted workspaces).
    pub(crate) workspaces: plinth_config::WorkspaceRegistry,
}

/// 暂存搜索前的页面，避免隐藏的详情页继续处理键盘事件。
#[derive(Debug)]
struct SearchOrigin {
    nav_scroll: f32,
    nav_expanded: u32,
    selected: Setting,
    scroll: f32,
    subpage: Option<ActiveSubpage>,
}

/// 设置浮层的状态。
#[derive(Debug, Default)]
pub struct SettingsState {
    pub(crate) modified: modified::Modified,
    /// 内部编辑器用例显式开启，普通用例始终遵守当前构建的可见性。
    #[cfg(test)]
    pub(crate) test_theme_tools: bool,
    /// This App hosts the separate settings window rather than an editor.
    pub(crate) standalone: bool,
    /// Scope changes stay in settings until Apply, including confirmed text edits.
    pub(crate) image_draft: Option<images::ImageFolderDraft>,
    #[cfg(not(target_arch = "wasm32"))]
    image_picker: Option<Box<images::ImagePicker>>,
    pub(crate) host_expanded: bool,
    pub(crate) image_location_edit: Option<plinth_editor::paste::ImageLocation>,
    /// Workspace context synced from the active window; the settings window owns no documents.
    pub(crate) image_preview_root: Option<PathBuf>,
    pub(crate) project: (Option<PathBuf>, Option<PathBuf>),
    /// 浮层是否打开。
    ///
    /// 打开时覆盖整个窗口，键盘和鼠标都先交给浮层。
    pub open: bool,
    /// 当前选中的设置项，由键盘上下键或鼠标点击选中；右侧显示的是该设置项所在的那一页。
    pub selected: Setting,
    /// 是否用键盘移动过选中项。
    ///
    /// 只有此时才给选中的那一行铺底色，使用鼠标时不显示。
    pub keyboard: bool,
    /// 正在编辑字体名、数字或命令时，对应的设置项和输入框的当前内容。
    pub editing: Option<(Setting, TextField)>,
    /// 开始编辑前的字体设置；按 `Esc` 或关闭浮层时退回该值。
    pub editing_original: Option<String>,
    /// 字体名无法识别等错误：出错的设置项和原因，原因用错误色写在该行输入框的左侧。
    ///
    /// 离开输入框后，输入退回原值，原因仍留在该行，换页、再次编辑或关闭浮层时清除。
    pub error: Option<(Setting, String)>,
    /// 当前页内容的纵向滚动位置（逻辑像素），换页时回到顶部。
    pub scroll: f32,
    /// 左侧分类栏展开子分组的独立纵向滚动位置。
    pub nav_scroll: f32,
    /// 左侧分类栏中已展开子分组的页面位图（默认 `0`，全部折叠，切页不自动展开/收起）。
    pub nav_expanded: u32,
    /// 鼠标悬停的部件。
    pub hover: Option<SettingsPart>,
    /// 分类栏顶部的搜索框：按设置项的分类、分组、名称和说明搜索，不为空白时正文换成搜索结果。
    pub search: TextField,
    /// 首次输入前的选中项和滚动位置。取消搜索时恢复，确认跳转时丢弃。
    search_origin: Option<Box<SearchOrigin>>,
    pub extension_query: TextField,
    /// 快捷键页的搜索框：按命令名或按键搜索。
    pub keys_query: TextField,
    /// 是否正在录制按键：按下的键写入搜索框，不执行。
    pub recording: bool,
    /// 搜索框中的内容是否为录制的按键（按键搜索，而不是按名称搜索）。
    pub keys_recorded: bool,
    /// 「快捷键」页中正在修改的一行。
    pub(crate) key_edit: Option<shortcuts::KeyEdit>,
    /// 「快捷键」页中一行展开、收起的过渡：同时收起的另一行和时钟；展开的是 `key_edit` 的一行。
    pub key_slide: Option<(Option<keymap::Action>, super::animation::Clock)>,
    /// 用户主动打开的写作示例，与真实编辑缓冲区隔离。
    pub(crate) preview: Option<preview::WritingPreview>,
    /// 鼠标所在分组、标题和待触发的预览时刻。
    pub(crate) preview_hover: preview::PreviewHover,
    /// 当前行的键盘焦点是否在预览入口。
    pub(crate) preview_focus: bool,
    /// 浮层正在出现（`true`）或消失（`false`）的动画：出现时遮罩淡入，卡片整张淡入、从 95%
    /// 放大到原大；消失时整张淡出、略微缩小。
    ///
    /// 消失期间 `open` 已经是 `false`，键盘和鼠标已经交回主界面，此时仍需绘制最后一帧。
    pub motion: Option<(bool, super::animation::Clock)>,
    /// 分段控件切换以后，凸起的那一段从上一个段下标（`usize`）滑过去。
    pub segment_slide: Option<(Setting, usize, super::animation::Clock)>,
    /// 「随机主题」临时预览状态。
    pub(crate) theme_mixer: themes::ThemeMixerState,
    pub(crate) colorway_preview: Option<(String, crate::layout::settings::themes::ColorwayAction)>,
    /// 刚切换的开关（`Setting`）：圆钮滑到另一侧，底色渐变到新状态的颜色。
    pub switch_slide: Option<(Setting, super::animation::Clock)>,
    /// 动画与滚动复用的帧快照，字段私有，统一经方法失效。
    pub(crate) snapshots: card::CardSnapshots,
    /// 最近一次滚动或拖动的时刻；两者都未进行时为 `None`。
    pub scrolled_at: Option<Instant>,
    /// 卡片相对窗口中央的偏移（逻辑像素），拖动标题行时改变；窗口存在期间保留，再次打开时
    /// 卡片仍在原处。
    pub offset: (f32, f32),
    /// macOS 默认 Markdown 文档打开方式的当前状态。
    pub default_markdown_status: DefaultMarkdownStatus,
    /// CLI 符号链接安装状态缓存（避免每帧绘制查文件系统）。
    #[cfg(not(target_arch = "wasm32"))]
    pub shell_command_status: ShellCommandStatus,
    settings_probe_request: u64,
    font_probe_request: u64,
    font_refresh_request: u64,
    #[cfg(target_os = "macos")]
    quick_look_request: u64,
    /// 「关于」页「小隙」徽标的弹跳眨眼动效时钟。
    pub about_mascot_hop: Option<super::animation::Clock>,
    /// 当前活跃的设置二级详情页（字体、导出预设或同步配置，互斥）。
    pub subpage: Option<ActiveSubpage>,
}

const _: () = assert!(SettingsPage::ALL.len() <= u32::BITS as usize);

impl SettingsState {
    pub fn is_nav_expanded(&self, page: SettingsPage) -> bool {
        (self.nav_expanded & (1u32 << (page as u32))) != 0
    }

    pub fn toggle_nav_expanded(&mut self, page: SettingsPage) {
        self.nav_expanded ^= 1u32 << (page as u32);
    }
}

/// 设置浮层出现、消失的动画用的两张快照：动画开头画一次，途中每帧直接拿来用。
#[derive(Debug)]
pub struct DialogCache {
    /// 浮层底下的整个窗口（主界面，不含浮层）。
    pub base: plinth_render::Snapshot,
    /// 画好的卡片：原大、不透明，不含阴影。
    pub card: plinth_render::Snapshot,
}

/// 毛玻璃透明度的 5 档离散刻度（浅色默认 80%，深色默认 60%）。
pub(crate) const SIDEBAR_TRANSPARENCY_STOPS: [u8; 5] = [20, 40, 60, 80, 100];

impl App {
    /// 从设置页在编辑器中打开指定文件；独立设置窗口下转发给主窗口。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn open_file_from_settings(&mut self, path: std::path::PathBuf) {
        if self.settings.standalone {
            self.link
                .shared
                .request(crate::plinth::Request::SettingsOpenFile(path));
        } else {
            self.close_settings();
            self.open_path(&path);
        }
    }

    /// 打开设置浮层；已经打开时不处理。
    ///
    /// 每次打开都从第一页的顶部开始。
    pub(crate) fn open_settings(&mut self) {
        self.open_settings_page(None);
    }

    /// Open or raise the single native window; offscreen Apps can still exercise the settings view.
    pub(crate) fn open_settings_page(&mut self, page: Option<SettingsPage>) {
        self.open_settings_target(crate::plinth::SettingsTarget::Page(page));
    }

    pub(crate) fn open_settings_target(&mut self, target: crate::plinth::SettingsTarget) {
        use crate::plinth::SettingsTarget;

        if let Some(key) = self.link.key
            && self.link.proxy.is_some()
            && !self.settings.standalone
        {
            self.link
                .shared
                .request(crate::plinth::Request::OpenSettings(key, target));
            return;
        }
        self.show_settings();
        match target {
            SettingsTarget::Page(Some(page)) => self.settings_show_page(page),
            SettingsTarget::Page(None) => {}
            SettingsTarget::Item(setting) => self.settings_open_result(setting),
        }
    }

    fn show_settings(&mut self) {
        if self.settings.open {
            return;
        }

        // 先关闭其他浮层和菜单：设置浮层位于最上层，不与它们同时显示。
        if self.overlays.picker.open {
            self.close_picker();
        }
        self.close_form_dialog();
        self.finish_name_input();

        self.settings.open = true;
        self.settings.modified = Default::default();
        self.settings.motion = (!self.settings.standalone)
            .then(|| self.clock(super::animation::DIALOG_IN))
            .flatten()
            .map(|clock| (true, clock));
        self.settings.snapshots.invalidate_motion();
        self.settings.scroll = 0.0;
        self.settings.selected = Setting::default();
        self.settings.search.set_text("");
        self.settings.error = None;
        self.clear_settings_subpages();
        self.settings.keyboard = false;
        self.settings.hover = None;
        self.clear_writing_preview();
        self.schedule_system_probes();
        self.schedule_broken_font_check(SettingsPage::default());
        // 列出字体要读取字体文件，先在后台读好，打开字体菜单时不必等待；「默认 Shell」菜单中的
        // shell 同样在后台检测。
        #[cfg(not(target_arch = "wasm32"))]
        if !plinth_render::installed_fonts_cached() {
            plinth_editor::background::spawn_blocking(|| {
                let _ = plinth_render::installed_fonts();
            });
        }
        #[cfg(target_arch = "wasm32")]
        let _ = plinth_render::installed_fonts();
        self.detect_terminal_shells();
        self.focus = Focus::Settings;
        self.set_hover(Hover::None);
        self.request_redraw();
    }

    /// 关闭设置浮层。
    ///
    /// 正在编辑的字体名按 `Esc` 处理：没有按回车确认就不生效。
    pub(crate) fn close_settings(&mut self) {
        if !self.settings.open {
            return;
        }

        self.preview_colorway(None);
        self.dismiss_popup();
        self.settings_cancel_field();
        self.settings.image_draft = None;
        if self.settings.selected == Setting::ImageWorkspaceOverride {
            self.settings.selected = Setting::ImageLocation;
        }
        self.cancel_key_edit();
        self.clear_theme_preview();
        if matches!(
            self.pointer.drag,
            Drag::Settings(SettingsDrag::Slider { dirty: true, .. })
        ) {
            self.save_config();
        }
        if self.settings_dragging()
            || matches!(
                self.pointer.drag,
                Drag::Settings(SettingsDrag::SidebarTransparency { .. })
                    | Drag::Settings(SettingsDrag::Slider { .. })
            )
        {
            self.pointer.drag = Drag::None;
        }
        self.settings.open = false;
        self.settings.settings_probe_request = self.settings.settings_probe_request.wrapping_add(1);
        self.settings.font_probe_request = self.settings.font_probe_request.wrapping_add(1);
        #[cfg(target_os = "macos")]
        {
            self.settings.quick_look_request = self.settings.quick_look_request.wrapping_add(1);
        }
        self.settings.motion = (!self.settings.standalone)
            .then(|| self.clock(super::animation::DIALOG_OUT))
            .flatten()
            .map(|clock| (false, clock));
        self.settings.snapshots.invalidate_all();
        self.settings.scrolled_at = None;
        self.settings.segment_slide = None;
        self.settings.switch_slide = None;
        self.settings.error = None;
        self.clear_settings_subpages();
        if let Some(renderer) = &mut self.frame.renderer {
            renderer.clear_preview_fonts();
        }
        self.settings.hover = None;
        self.clear_writing_preview();
        self.ime.field_preedit.clear();

        self.set_recording(false);
        if matches!(
            self.focus,
            Focus::Settings
                | Focus::Setting
                | Focus::ExtensionSearch
                | Focus::KeySearch
                | Focus::SettingsSearch
                | Focus::FontSearch
                | Focus::FontSample
                | Focus::ThemeStudioField
                | Focus::ThemeStudioSource
        ) {
            self.focus = Focus::Editor;
        }

        if self.settings.standalone {
            self.hide_window();
        } else {
            self.request_redraw();
        }
    }

    pub(crate) fn dragged_sidebar_transparency(&self) -> Option<u8> {
        match self.pointer.drag {
            Drag::Settings(SettingsDrag::SidebarTransparency { value, .. })
                if self.settings.open && self.sidebar_vibrancy_on() =>
            {
                Some(value)
            }
            _ => None,
        }
    }

    pub(crate) fn slider_dragging(&self, setting: Setting) -> bool {
        match self.pointer.drag {
            Drag::Settings(SettingsDrag::SidebarTransparency { .. }) => {
                setting == Setting::SidebarTransparency
            }
            Drag::Settings(SettingsDrag::Slider { setting: s, .. }) => s == setting,
            _ => false,
        }
    }

    /// 没有手动指定时，深色主题多留一层底色，保持浅色文字的对比度。
    pub(crate) fn sidebar_transparency(&self) -> u8 {
        let preview = if self.settings.open {
            self.dragged_sidebar_transparency()
        } else {
            self.link.shared.sidebar_transparency_preview.get()
        };
        preview
            .or(self.config.ui_sidebar_transparency)
            .unwrap_or(if self.palette.dark { 60 } else { 80 })
            .min(100)
    }

    /// 返回与当前毛玻璃透明度最接近的 5 档刻度索引（`0..=4`）。
    pub(crate) fn sidebar_transparency_step(&self) -> usize {
        let current = self.sidebar_transparency();
        SIDEBAR_TRANSPARENCY_STOPS
            .iter()
            .enumerate()
            .min_by_key(|&(_, &stop)| current.abs_diff(stop))
            .map_or(0, |(idx, _)| idx)
    }

    /// 返回当前毛玻璃透明度刻度在 `0.0..=1.0` 轨道上的归一化位置。
    pub(crate) fn sidebar_transparency_fraction(&self) -> f32 {
        self.sidebar_transparency_step() as f32 / (SIDEBAR_TRANSPARENCY_STOPS.len() - 1) as f32
    }

    pub(super) fn drag_sidebar_transparency(&mut self, track: Rect, x: f32) {
        let fraction = ((x - track.x) / track.w).clamp(0.0, 1.0);
        let step = (fraction * (SIDEBAR_TRANSPARENCY_STOPS.len() - 1) as f32).round() as usize;
        let value = SIDEBAR_TRANSPARENCY_STOPS[step];
        let drag = Drag::Settings(SettingsDrag::SidebarTransparency { track, value });
        if self.pointer.drag != drag {
            self.pointer.drag = drag;
            self.settings.snapshots.invalidate_scroll();
            self.request_redraw();
        }
    }

    pub(super) fn set_sidebar_transparency(&mut self, value: Option<u8>) {
        if !self.sidebar_vibrancy_on() || self.config.ui_sidebar_transparency == value {
            return;
        }
        // 只点了一下当前滑块时，保持原本随主题变化的默认值。
        if value == Some(self.sidebar_transparency()) {
            return;
        }
        self.config.ui_sidebar_transparency = value;
        self.save_config();
        self.request_redraw();
    }

    /// 返回设置浮层中窗口坐标 (`x`, `y`) 处的部件。
    ///
    /// 先判断上一帧绘制出的「安装方法…」链接，再判断布局中的部件。滚动到标题之下而不可见的
    /// 链接不可点击。
    pub(super) fn settings_part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        self.settings_part_in(&self.settings_layout(), x, y)
    }

    pub(super) fn settings_part_in(
        &self,
        layout: &SettingsLayout,
        x: f32,
        y: f32,
    ) -> Option<SettingsPart> {
        if let Some(preview) = &self.settings.preview
            && let Some(panel) = layout.preview(preview.setting)
            && panel.contains(x, y)
        {
            return Some(SettingsPart::PreviewBody);
        }
        if self.settings.modified.previewing() {
            return layout.part_at(x, y).filter(|part| {
                matches!(
                    part,
                    SettingsPart::Modified | SettingsPart::ConfirmReset | SettingsPart::Close
                )
            });
        }
        if layout.body.contains(x, y)
            && let Some(row) = layout
                .rows
                .iter()
                .find(|row| y >= row.row.y && y < row.row.bottom())
        {
            for workspace in [false, true] {
                if self
                    .reset_rect(row, workspace)
                    .is_some_and(|r| r.contains(x, y))
                {
                    return Some(SettingsPart::ResetOne(row.setting, workspace));
                }
            }
        }
        if layout.modified {
            return layout.part_at(x, y);
        }
        if layout.page == SettingsPage::Keys
            && !layout.searching
            && let Some(part) = self.keys_part_at(layout, x, y)
        {
            return Some(part);
        }
        if layout.page == SettingsPage::Extensions
            && !layout.searching
            && layout.body.contains(x, y)
        {
            return self.hits.extensions_parts.at(x, y).copied();
        }
        if layout.page == SettingsPage::About && !layout.searching && layout.body.contains(x, y) {
            return self.hits.settings_parts.at(x, y).copied();
        }
        match self
            .hits
            .settings_parts
            .at(x, y)
            .copied()
            .or_else(|| layout.part_at(x, y))?
        {
            #[cfg(not(target_arch = "wasm32"))]
            SettingsPart::Plugin(_) if self.plugin_transfer_active() => None,
            // 已折叠的设置仍可搜索。点击结果中的控件也回到样式选择，避免暗中修改配置。
            SettingsPart::Switch(s) | SettingsPart::Action(s)
                if layout.searching && !s.visible_in_status_mode(self.status_bar_mode()) =>
            {
                Some(SettingsPart::Result(s))
            }
            // 版本号和链接只有文字那一块可点，与悬停底色一致。
            part @ (SettingsPart::Copy(setting) | SettingsPart::Link(setting)) => {
                let area = self.settings_value_area(layout, setting)?;
                area.contains(x, y).then_some(part)
            }
            SettingsPart::Action(Setting::ImageBase(_)) if self.restoring_image_location() => None,
            SettingsPart::Action(Setting::WorkspaceConfig)
                if self.settings_workspace_config().is_none() =>
            {
                None
            }
            SettingsPart::Switch(s) | SettingsPart::Segment(s, _) | SettingsPart::Action(s)
                if self.workspace_controls_attachment(s) =>
            {
                None
            }
            #[cfg(feature = "experimental-modules")]
            SettingsPart::Field(s) | SettingsPart::Switch(s) | SettingsPart::Segment(s, _)
                if s.is_sync_form_input() && !self.sync_form_can_edit() =>
            {
                None
            }
            // 不支持应用内更新时不显示「检查更新」按钮。
            SettingsPart::Action(Setting::Updates) if !self.updates_supported() => None,
            SettingsPart::Action(Setting::DefaultMarkdownApp)
                if self.settings.default_markdown_status != DefaultMarkdownStatus::Available =>
            {
                None
            }
            #[cfg(not(target_arch = "wasm32"))]
            SettingsPart::Action(Setting::Desktop(crate::layout::DesktopSetting::ShellCommand))
                if self.settings.shell_command_status == ShellCommandStatus::Unavailable =>
            {
                None
            }
            SettingsPart::Action(setting) if setting.control() == SettingControl::Button => self
                .settings_button_spec(setting)
                .filter(|spec| spec.enabled)
                .map(|_| SettingsPart::Action(setting)),
            SettingsPart::SidebarTransparency if !self.sidebar_vibrancy_on() => None,
            SettingsPart::Decrease(setting) if self.setting_value(setting).1 => None,
            SettingsPart::Increase(setting) if self.setting_value(setting).2 => None,
            SettingsPart::MotionReset if self.motion_is_default() => None,
            SettingsPart::Switch(Setting::Motion(_)) if !self.animations_on() => None,
            SettingsPart::StatusBarReset if self.status_bar_is_default() => None,
            part => Some(part),
        }
    }

    /// 返回「关于」页中版本号或链接 `setting` 实际占的区域（悬停底色和点击范围）；不在布局
    /// `layout` 中时返回 `None`。
    pub(in crate::app) fn settings_value_area(
        &self,
        layout: &SettingsLayout,
        setting: Setting,
    ) -> Option<Rect> {
        let row = layout.row(setting)?;
        let measure = |text: &str| {
            (self.frame.renderer.as_ref())
                .map_or(0.0, |r| r.measure(FontKind::Ui, self.fonts.ui, text))
        };
        let text = self.settings_copy_text(setting)?;
        let content = measure(&text) + crate::layout::LINK_ICON_W;
        Some(crate::layout::value_area(row.control, content))
    }

    /// 返回 `SettingControl::CopyValue` 行右侧展示的动态摘要文本。
    pub(crate) fn settings_copy_text(&self, setting: Setting) -> Option<String> {
        match setting {
            Setting::ImageSavePreview
                if matches!(self.settings.error, Some((Setting::ImageLocation, _))) =>
            {
                None
            }
            Setting::ImageSavePreview | Setting::ImageLinkPreview => self.image_example(setting),
            Setting::SyncStatusOverview => Some(self.sync_status_summary_label()),
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormWorkspace => Some(self.sync_form_workspace_label()),
            _ => crate::layout::about_value(setting),
        }
    }

    /// 返回「当前同步与云盘状态概览」的单行状态摘要。
    pub(crate) fn sync_status_summary_label(&self) -> String {
        #[cfg(not(target_arch = "wasm32"))]
        let count = self.sync_folder_items().len();
        #[cfg(target_arch = "wasm32")]
        let count = 0usize;
        if let Some(root) = self.effective_active_workspace_root() {
            let provider = crate::system::detect_sync_provider(root).label();
            t!(
                "settings-sync-status-active",
                provider = provider,
                count = count
            )
        } else {
            t!("settings-sync-status-none", count = count)
        }
    }

    /// 是否支持应用内更新：不支持时「通用」页只写明原因，不显示「检查更新」按钮。
    pub(crate) fn updates_supported(&self) -> bool {
        use crate::plinth::UpdateState;
        !matches!(*self.link.shared.update_state.borrow(), UpdateState::Off)
    }

    /// 打开「关于」页的链接 `setting`：更新日志在阅读标签中打开，其余的在浏览器中打开，打不开
    /// 时在状态栏说明原因。
    pub(in crate::app) fn settings_open_link(&mut self, setting: Setting) {
        self.settings.selected = setting;
        if setting == Setting::ReleaseNotes {
            return self.settings_open_release_notes();
        }
        let Some(url) = crate::layout::about_link(setting) else {
            return;
        };
        if let Err(e) = crate::system::open_url(&url) {
            self.flash(t!("settings-link-open-failed", error = e.to_string()));
        }
    }

    pub(in crate::app) fn settings_about_action(&mut self, action: crate::layout::AboutAction) {
        use crate::layout::AboutAction;
        match action {
            AboutAction::Logo => {
                self.settings.about_mascot_hop = self.clock(std::time::Duration::from_millis(420));
                self.request_redraw();
            }
            AboutAction::Version => {
                self.settings.about_mascot_hop = self.clock(std::time::Duration::from_millis(360));
                self.settings_copy_value(Setting::Version);
            }
            AboutAction::CheckUpdates => self.settings_check_updates(),
            AboutAction::Website => self.settings_open_link(Setting::Website),
            AboutAction::ReleaseNotes => self.settings_open_link(Setting::ReleaseNotes),
            AboutAction::Documentation => self.settings_open_link(Setting::Documentation),
            AboutAction::GitHub => {
                if let Err(e) = crate::system::open_url(crate::layout::github_url()) {
                    self.flash(t!("settings-link-open-failed", error = e.to_string()));
                }
            }
            AboutAction::Feedback => {
                if let Err(e) = crate::system::open_url(crate::layout::feedback_url()) {
                    self.flash(t!("settings-link-open-failed", error = e.to_string()));
                }
            }
            AboutAction::Privacy => {
                if let Err(e) = crate::system::open_url(crate::layout::privacy_url()) {
                    self.flash(t!("settings-link-open-failed", error = e.to_string()));
                }
            }
            AboutAction::License => {
                if let Err(e) = crate::system::open_url(crate::layout::license_url()) {
                    self.flash(t!("settings-link-open-failed", error = e.to_string()));
                }
            }
            AboutAction::Contact => {
                let email = crate::layout::contact_email();
                self.set_clipboard(email.to_owned(), false);
                self.flash_done(t!("settings-about-contact-copied", email = email));
            }
            AboutAction::Winc => {
                if let Err(e) = crate::system::open_url(crate::layout::winc_url()) {
                    self.flash(t!("settings-link-open-failed", error = e.to_string()));
                }
            }
            AboutAction::Diagnostics => {
                let summary = self.diagnostics_summary();
                self.set_clipboard(summary, false);
                self.flash_done(t!("settings-diagnostics-copied"));
            }
        }
    }

    /// 返回设置浮层当前帧的几何布局，绘制、悬停和点击共用同一份。
    ///
    /// 说明文字和下拉触发器用渲染器量宽度；绘制期间渲染器不在 `App` 中，绘制时改用
    /// [`Self::settings_layout_with`]，以同一份字形缓存量出相同的结果。
    pub(crate) fn settings_layout(&self) -> SettingsLayout {
        let renderer = self.frame.renderer.as_ref();
        self.settings_layout_with(&mut |style, size, text| {
            renderer.map_or(0.0, |r| r.measure_faux(FontKind::Ui, style, size, text))
        })
    }

    /// 同 [`Self::settings_layout`]，文字的宽度由 `measure` 给出。
    pub(crate) fn settings_layout_with(
        &self,
        measure: &mut dyn FnMut(plinth_render::Faux, f32, &str) -> f32,
    ) -> SettingsLayout {
        let page = self.settings.selected.page().unwrap_or_default();
        // 搜索结果只显示匹配的设置项，不绘制工作区卡片。
        let sync_folders = if cfg!(not(target_arch = "wasm32"))
            && page == SettingsPage::Workspaces
            && !self.settings_searching()
        {
            self.sync_folder_items()
        } else {
            Vec::new()
        };
        let font_subpage = self.settings.font_subpage();
        let theme_studio = self.settings.theme_studio();
        let font_catalog = self.filtered_catalog_indices();
        let font_chain_len = font_subpage.map_or(0, |_| self.active_font_chain().len());
        let font_subpage_title = font_subpage
            .and_then(|sub| sub.studio_slot)
            .map(|slot| theme_studio::font_slot_labels()[slot]);
        let about_update_label = self.updates_supported().then(|| {
            self.settings_update_action()
                .unwrap_or_else(|| t!("settings-check-now"))
        });
        let filtered = self
            .settings
            .modified
            .active
            .then(|| self.modified_sections());
        let dual = filtered
            .as_ref()
            .map(|_| self.project_preferences_for_layout());
        let view = SettingsView {
            filtered: filtered.as_deref(),
            modified_page: self.settings.modified.page,
            reset_preview: self.settings.modified.previewing(),
            can_undo: self.settings.modified.undo_label().is_some(),
            dual: dual.as_deref().unwrap_or_default(),
            page,
            query: self.settings.search.text(),
            keys_query_non_empty: !self.settings.keys_query.text().is_empty(),
            has_custom_shortcuts: !self.config.shortcuts.is_empty(),
            terminal: self
                .motion
                .module_fx
                .terminal
                .share(self.terminal_enabled()),
            modules: self.settings_modules(),
            show_image_folder: self.show_image_folder(),
            image_upload: self.config.markdown_image_upload == Some(true),
            host_expanded: self.settings.host_expanded,
            image_host: if self.config.markdown_image_upload == Some(true) {
                self.host_summary()
            } else {
                Default::default()
            },
            image_location: self.image_location(),
            image_override: self.image_workspace_override(),
            image_draft: self.settings.image_draft.is_some(),
            image_workspace: self.workspace_config_root().is_some(),
            editing: self.settings.editing.as_ref().map(|(s, _)| *s),
            scroll: self.settings.scroll,
            nav_scroll: self.settings.nav_scroll,
            nav_expanded: self.settings.nav_expanded,
            offset: self.settings.offset,
            theme_mixer_active: self.settings.theme_mixer.recipe.is_some(),
            sync_folders: &sync_folders,
            font_subpage,
            font_subpage_title,
            theme_studio: theme_studio.map(|sub| (sub, &self.theme.active)),
            detail_subpage: self.detail_subpage_setting(),
            font_chain_len,
            font_catalog_indices: &font_catalog,
            status_bar_mode: self.status_bar_mode(),
            body_supports_light: self.body_supports_light(),
            about_update_label,
        };
        let mut measure = |item: SettingsMeasure<'_>| match item {
            SettingsMeasure::SmallText(text) => {
                measure(Default::default(), self.fonts.ui_small, text)
            }
            SettingsMeasure::UiText(text) => measure(Default::default(), self.fonts.ui, text),
            SettingsMeasure::Title(text) => {
                measure(crate::layout::settings::MEDIUM, self.fonts.ui, text)
            }
            SettingsMeasure::Popup(setting) => measure(
                Default::default(),
                self.fonts.ui,
                &self.settings_popup_label(setting),
            ),
            SettingsMeasure::Button(setting) => {
                self.settings_button_spec(setting).map_or(0.0, |spec| {
                    measure(Default::default(), self.fonts.ui, spec.label)
                })
            }
        };
        if self.settings.standalone {
            // macOS draws the native buttons over the content. Keep their clearance
            // constant in window points even when Plinth's UI zoom changes.
            let chrome = if cfg!(target_os = "macos") {
                30.0 / self.zoom()
            } else {
                0.0
            };
            SettingsLayout::compute_window(self.layout.window, chrome, &view, &mut measure)
        } else {
            SettingsLayout::compute(self.layout.window, &view, &mut measure)
        }
    }

    pub(in crate::app) fn refresh_shell_command_status(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.settings.shell_command_status = probe_shell_command_status();
        }
    }

    pub(super) fn schedule_system_probes(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(proxy) = self.link.proxy.clone() {
                self.settings.settings_probe_request =
                    self.settings.settings_probe_request.wrapping_add(1);
                let request = self.settings.settings_probe_request;
                plinth_editor::background::spawn_blocking(move || {
                    #[cfg(all(target_os = "macos", not(test)))]
                    let default_markdown = crate::macos::default_markdown_status();
                    #[cfg(not(all(target_os = "macos", not(test))))]
                    let default_markdown = DefaultMarkdownStatus::default();
                    let shell_command = probe_shell_command_status();
                    let _ = proxy.send_event(
                        SettingsEvent::SystemProbes {
                            request,
                            default_markdown,
                            shell_command,
                        }
                        .into(),
                    );
                });
                return;
            }
            #[cfg(all(target_os = "macos", not(test)))]
            {
                self.settings.default_markdown_status = crate::macos::default_markdown_status();
            }
            self.settings.shell_command_status = probe_shell_command_status();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn finish_system_probes(
        &mut self,
        request: u64,
        default_markdown: DefaultMarkdownStatus,
        shell_command: ShellCommandStatus,
    ) {
        if !self.settings.open || request != self.settings.settings_probe_request {
            return;
        }
        let changed = self.settings.default_markdown_status != default_markdown
            || self.settings.shell_command_status != shell_command;
        self.settings.default_markdown_status = default_markdown;
        self.settings.shell_command_status = shell_command;
        if changed {
            self.request_redraw();
        }
    }

    pub(super) fn bump_font_probe(&mut self) {
        self.settings.font_probe_request = self.settings.font_probe_request.wrapping_add(1);
    }

    pub(super) fn schedule_broken_font_check(&mut self, page: SettingsPage) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(proxy) = self.link.proxy.clone() {
            self.settings.font_probe_request = self.settings.font_probe_request.wrapping_add(1);
            let request = self.settings.font_probe_request;
            let entries = self.page_font_entries(page);
            if entries.is_empty() {
                return;
            }
            plinth_editor::background::spawn_blocking(move || {
                let error = entries.iter().find_map(|(_, display, value)| {
                    fields::font_error(value).map(|err| (*display, err))
                });
                let snapshot = entries
                    .into_iter()
                    .map(|(source, _, value)| (source, value))
                    .collect();
                let _ = proxy.send_event(
                    SettingsEvent::BrokenFontChecked {
                        request,
                        page,
                        error,
                        snapshot,
                    }
                    .into(),
                );
            });
            return;
        }
        self.settings.error = self.broken_font(page);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn finish_broken_font_checked(
        &mut self,
        request: u64,
        page: SettingsPage,
        error: Option<(Setting, String)>,
        snapshot: Vec<(Setting, Option<String>)>,
    ) {
        if !self.settings.open
            || request != self.settings.font_probe_request
            || self.settings.selected.page() != Some(page)
            || self.settings.editing.is_some()
            || self.settings.error.is_some()
        {
            return;
        }
        if snapshot
            .iter()
            .any(|(setting, expected)| self.font_value(*setting) != expected)
        {
            return;
        }
        if let Some(error) = error {
            self.settings.error = Some(error);
            self.request_redraw();
        }
    }

    /// 是否在显示搜索结果：分类栏顶部的搜索框不为空白。
    pub(crate) fn settings_searching(&self) -> bool {
        self.settings.modified.active || !self.settings.search.text().trim().is_empty()
    }

    /// 返回「默认文件位置」设置菜单中列出的候选目录（常用文件夹 + 当前配置但未在列表中的目录）。
    pub(crate) fn default_file_location_options(&self) -> Vec<(String, PathBuf)> {
        let mut options = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let push_unique = |options: &mut Vec<(String, PathBuf)>,
                           seen: &mut std::collections::HashSet<PathBuf>,
                           name: String,
                           path: PathBuf| {
            let key = plinth_config::files::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen.insert(key) {
                options.push((name, path));
            }
        };
        for item in self.sync_folder_items() {
            push_unique(&mut options, &mut seen, item.name, item.path);
        }
        if let Some(raw) = self
            .config
            .default_file_location
            .as_deref()
            .filter(|p| !p.trim().is_empty())
        {
            let path = PathBuf::from(raw);
            let name = plinth_editor::display_name(&path).into_owned();
            push_unique(&mut options, &mut seen, name, path);
        }
        options
    }

    pub(in crate::app) fn set_startup_behavior(&mut self, choice: plinth_config::StartupBehavior) {
        self.config.startup_behavior = Some(choice);
        self.config.restore_folder = None;
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn set_default_file_location(&mut self, path: Option<PathBuf>) {
        self.config.default_file_location = path.map(|path| {
            let path = plinth_config::files::canonicalize(&path).unwrap_or(path);
            path.to_string_lossy().into_owned()
        });
        self.save_config();
        self.request_redraw();
    }

    /// 标准桌面构建的开发者模式控制性能面板和排版标尺，不开放完整的实验性主题工作室。
    fn theme_tools_enabled(&self) -> bool {
        #[cfg(test)]
        if self.settings.test_theme_tools {
            return true;
        }
        cfg!(feature = "experimental-modules") && self.config.ui_developer_mode == Some(true)
    }

    /// 返回当前设置页各功能模块的启用状态。
    pub(crate) fn settings_modules(&self) -> crate::layout::Modules {
        let has_options =
            |kind| self.theme.preview.is_none() && self.theme.active.options.labels(kind).len() > 0;
        let mut theme_groups = [None; 8];
        if self.theme.preview.is_none() {
            for (i, group) in self
                .theme
                .active
                .options
                .groups()
                .iter()
                .take(8)
                .enumerate()
            {
                theme_groups[i] = Some(matches!(
                    group.kind,
                    plinth_theme::ThemeOptionGroupKind::Toggle { .. }
                ));
            }
        }
        crate::layout::Modules {
            terminal: self.terminal_enabled(),
            theme_tools: self.theme_tools_enabled(),
            theme_colorways: self.colorway_strips(),
            icon_packs: self.icon_pack_count() > 0,
            theme_rhythms: has_options(plinth_theme::ThemeOption::Rhythm),
            theme_groups,
            editable_theme: self.theme.preview.is_none()
                && (self.active_theme_is_builtin() || self.active_theme_source_path().is_some()),
            sidebar_vibrancy: self.sidebar_vibrancy_on(),
            extensions: self.extensions_enabled(),
            updates: self.updates_supported(),
            update_channels: self.update_channels_switchable(),
        }
    }

    fn update_channels_switchable(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            crate::macos::has_both_update_channels()
        }
        #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
        {
            crate::updates::has_both_channels()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// 返回快捷键页当前帧的几何布局，内容按搜索框中的文字筛选。
    #[cfg(test)]
    pub(crate) fn keys_layout(&self) -> KeysLayout {
        self.keys_layout_for(&self.settings_layout())
    }

    /// 使用已计算的设置布局，绘制和命中沿用同一套几何。
    pub(crate) fn keys_layout_for(&self, layout: &SettingsLayout) -> KeysLayout {
        let open = self
            .settings
            .key_edit
            .as_ref()
            .filter(|edit| edit.pending.is_some())
            .map(|edit| edit.action);
        let (closing, t) = match self.settings.key_slide {
            Some((closing, clock)) => (closing, clock.progress()),
            None => (None, 1.0),
        };
        self.keys_layout_with(layout, KeyRows { open, closing, t })
    }

    /// 返回快捷键页各行高度按 `rows` 计算时的几何布局。
    fn keys_layout_with(&self, layout: &SettingsLayout, rows: KeyRows) -> KeysLayout {
        let query = self.settings.keys_query.text();
        let recorded = self.settings.keys_recorded;
        let terminal_on = self.terminal_enabled();
        let keep = |row: &keymap::Row| {
            let module_ok = match row.action.module() {
                Some(crate::keymap::Module::Terminal) => terminal_on,
                None => true,
            };
            row.action.available_in_build()
                && module_ok
                && keymap::row_matches(row, query, Os::CURRENT, recorded)
        };
        let body = layout.body;
        let header = layout.keys_header;
        let scroll = self.settings.scroll;
        let layout = KeysLayout::compute(body, header, keymap::current_rows(), keep, rows, scroll);
        // 收起一行后列表变短，滚动量超出范围时内容贴住底部。
        let max = layout.max_scroll();
        if scroll <= max {
            return layout;
        }
        KeysLayout::compute(body, header, keymap::current_rows(), keep, rows, max)
    }

    /// 录制按键时处理一次按键 `stroke`：写入搜索框。
    ///
    /// 最多记录两个按键（两步组合键），第三个按键重新开始记录。
    pub(super) fn record_stroke(&mut self, stroke: Stroke) {
        let label = stroke.label(Os::CURRENT);
        let field = &mut self.settings.keys_query;
        let text = if self.settings.keys_recorded && field.text().split(' ').count() == 1 {
            format!("{} {label}", field.text())
        } else {
            label
        };
        field.set_text(&text);
        field.set_caret(text.len(), false);
        self.settings.keys_recorded = true;
        self.settings.scroll = 0.0;
        self.request_redraw();
    }

    /// 开始（`on` 为 `true`）或停止录制按键。
    ///
    /// macOS 上菜单栏中带快捷键的菜单项（「设置…」的 ⌘,、「退出」的 ⌘Q 等）先于窗口收到按键；
    /// 录制期间暂停这些快捷键，按键照常送到窗口、写进搜索框。
    pub(in crate::app) fn set_recording(&mut self, on: bool) {
        if self.settings.recording == on {
            return;
        }
        self.settings.recording = on;
        // 没有窗口（测试中）时没有菜单栏，也不在主线程上。
        #[cfg(target_os = "macos")]
        if self.window.handle.is_some() {
            crate::macos::suspend_menu_shortcuts(on);
        }
    }

    /// 开始或停止录制按键；开始时清空搜索框。
    pub(super) fn toggle_recording(&mut self) {
        self.set_recording(!self.settings.recording);
        if self.settings.recording {
            self.settings.keys_query.set_text("");
            self.settings.keys_recorded = false;
            self.settings.scroll = 0.0;
        }
        self.focus = Focus::KeySearch;
        self.reset_blink();
        self.request_redraw();
    }

    /// 手动预检失败时只提示发起检查的窗口，已有模态框时保留原操作。
    pub(crate) fn show_update_failure(&mut self, reason: Option<&crate::web::Failure>) {
        let title = t!("settings-updates-failed-title");
        let detail = reason.map_or_else(
            || t!("settings-updates-failed").to_owned(),
            crate::web::Failure::message,
        );
        if !self.present_alert(
            title,
            &detail,
            vec![AlertButton::new(t!("common-close"))],
            None,
            |_, _| None,
        ) {
            self.notify(
                NoticeKind::Error,
                t!("settings-updates-failed-because", reason = detail),
            );
        }
    }

    /// 菜单请求可以加入正在进行的预检。已找到新版本时，检查命令也不应触发安装。
    pub(in crate::app) fn check_updates_from_menu(&mut self) {
        use crate::plinth::UpdateState;
        if self.can_check_updates()
            || matches!(
                *self.link.shared.update_state.borrow(),
                UpdateState::Checking
            )
        {
            self.request_update_check();
        } else {
            self.open_settings_page(Some(crate::layout::SettingsPage::General));
        }
    }

    pub(in crate::app) fn request_update_check(&self) {
        #[cfg(target_os = "macos")]
        crate::macos::check_for_updates(self.link.key);
        #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
        crate::updates::check(self.link.key);
    }

    /// 处理「通用」页「检查更新」项的点击：macOS 上由 Sparkle 弹出更新窗口，其他平台在后台
    /// 检查更新，结果显示在该页和状态栏上。
    ///
    /// 当前版本不检查更新，或正在检查、下载时忽略本次点击。
    pub(in crate::app) fn settings_check_updates(&mut self) {
        self.settings.selected = Setting::Updates;
        #[cfg(not(target_arch = "wasm32"))]
        if self.settings_update_action().is_some() {
            self.click_update();
            return;
        }
        if self.can_check_updates() {
            self.request_update_check();
        }
    }

    pub(crate) fn settings_update_action(&self) -> Option<&'static str> {
        use crate::plinth::UpdateState;
        match &*self.link.shared.update_state.borrow() {
            UpdateState::Ready(_) if self.link.shared.restart_after_update.get() => None,
            UpdateState::Ready(_) => Some(t!("workspace-status-update-restart")),
            #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
            UpdateState::Found(_) => Some(t!("workspace-status-update")),
            #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
            UpdateState::PrepareFailed(_) => Some(t!("workspace-status-update-retry")),
            _ => None,
        }
    }

    /// 是否可以检查更新：当前版本启用了更新检查，且没有正在检查、下载或已下载完成的更新。
    pub(crate) fn can_check_updates(&self) -> bool {
        use crate::plinth::UpdateState;
        #[cfg(target_os = "macos")]
        if !crate::macos::can_check_for_updates() {
            return false;
        }
        !matches!(
            *self.link.shared.update_state.borrow(),
            UpdateState::Off
                | UpdateState::Checking
                | UpdateState::Downloading(..)
                | UpdateState::Verifying(_)
                | UpdateState::Ready(_)
        )
    }

    /// 返回当前生效的更新通道：优先使用 `config.update_channel`，未配置时按构建版本推断。
    pub(crate) fn effective_update_channel(&self) -> plinth_config::UpdateChannel {
        #[cfg(target_os = "macos")]
        if let Some(channel) = crate::macos::locked_update_channel() {
            return channel;
        }
        self.config
            .effective_update_channel(plinth_version::VERSION)
    }

    /// 检查期间也可能关闭自动检查或切换通道，设置页和配置文件使用相同的撤销规则。
    pub(crate) fn sync_update_settings(&self) {
        let channel = self
            .config
            .effective_update_channel(plinth_version::VERSION);
        let automatic = self.config.update_auto_check != Some(false);
        #[cfg(target_os = "macos")]
        crate::macos::configure_updates(channel, automatic);
        #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
        crate::updates::configure(channel, automatic);
        #[cfg(target_arch = "wasm32")]
        let _ = (channel, automatic);
    }

    fn can_change_update_channel(&mut self, choice: plinth_config::UpdateChannel) -> bool {
        if self.effective_update_channel() == choice {
            return false;
        }
        if self.link.shared.restart_after_update.get()
            || matches!(
                *self.link.shared.update_state.borrow(),
                crate::plinth::UpdateState::Ready(_)
            ) && cfg!(target_os = "macos")
        {
            self.flash(t!("settings-update-channel-ready"));
            return false;
        }
        #[cfg(target_os = "macos")]
        if crate::macos::locked_update_channel().is_some() {
            self.flash(t!("settings-update-channel-busy"));
            return false;
        }
        true
    }

    /// 切换应用内更新通道（稳定版 / 测试版）：从测试版切回稳定版且有窗口时先明确提示本地笔记与设置将完整保留。
    pub(crate) fn set_update_channel(&mut self, choice: plinth_config::UpdateChannel) {
        if !self.can_change_update_channel(choice) {
            return;
        }
        if let Some((title, detail, button)) =
            update_channel_switch_confirmation(self.effective_update_channel(), choice)
            && self.window.handle.is_some()
        {
            self.show_action_confirm(title, detail, button, move |ok| {
                ok.then_some(UserEvent::Update(UpdateEvent::ConfirmChannel(choice)))
            });
            return;
        }
        self.apply_update_channel(choice);
    }

    /// 实际应用更新通道变更并写回配置。
    pub(in crate::app) fn apply_update_channel(&mut self, choice: plinth_config::UpdateChannel) {
        if !self.can_change_update_channel(choice) {
            return;
        }
        self.config.update_channel = Some(choice);
        *self.link.shared.update.borrow_mut() = None;
        self.sync_update_settings();
        self.save_config();
        self.request_redraw();
    }

    /// 将值 `setting`（版本号或当前同步状态概览）复制到剪贴板，并在状态栏提示。
    pub(in crate::app) fn settings_copy_value(&mut self, setting: Setting) {
        self.settings.selected = setting;
        if matches!(
            setting,
            Setting::ImageSavePreview | Setting::ImageLinkPreview | Setting::SyncFormWorkspace
        ) {
            if let Some(text) = self.settings_copy_text(setting)
                && self.set_clipboard(text, false)
            {
                self.flash_done(t!("settings-copied"));
            }
            return;
        }
        if setting == Setting::SyncStatusOverview {
            #[cfg(not(target_arch = "wasm32"))]
            let folders = self.sync_folder_items().len();
            #[cfg(target_arch = "wasm32")]
            let folders = 0usize;
            let workspace = self
                .effective_active_workspace_root()
                .map(|r| {
                    let provider = crate::system::detect_sync_provider(r).label();
                    format!("{} ({provider})", r.display())
                })
                .unwrap_or_else(|| t!("settings-sync-demo-no-workspace").to_owned());
            let policy = crate::layout::sync_conflict_policy_label(self.sync_conflict_policy());
            let summary =
                format!("workspace: {workspace} | folders: {folders} | conflictPolicy: {policy}");
            self.set_clipboard(summary, false);
            self.flash_done(t!("settings-sync-status-copied"));
            return;
        }
        let version = crate::layout::version_label();
        self.set_clipboard(version.clone(), false);
        self.flash(t!("settings-version-copied", version = version));
    }

    pub(super) fn apply_markdown_focus(&mut self, on: bool) {
        if self.settings.standalone {
            return;
        }
        if on {
            if self.panels.sidebar.visible {
                self.set_sidebar(false);
                self.panels.sidebar.focus_hidden = true;
            }
            self.close_right_sidebar_sheet();
            if self.panels.right_sidebar.visible || self.panels.right_sidebar.auto_hidden {
                self.set_right_sidebar(false);
                self.panels.right_sidebar.focus_hidden = true;
            }
            if matches!(
                self.focus,
                Focus::Tree | Focus::Outline | Focus::GlobalQuery
            ) {
                self.focus = Focus::Editor;
            }
        } else {
            if self.panels.sidebar.focus_hidden {
                self.panels.sidebar.focus_hidden = false;
                if self.layout.window.w == 0.0 || self.layout.window.w >= SIDEBAR_AUTO_HIDE_WIDTH {
                    self.set_sidebar(true);
                } else {
                    self.panels.sidebar.auto_hidden = true;
                }
            }
            if self.panels.right_sidebar.focus_hidden {
                self.panels.right_sidebar.focus_hidden = false;
                if self.layout.window.w == 0.0
                    || self.layout.window.w >= RIGHT_SIDEBAR_AUTO_HIDE_WIDTH
                {
                    self.set_right_sidebar(true);
                } else {
                    self.panels.right_sidebar.auto_hidden = true;
                }
            }
        }
    }
}

/// 仅在从 Beta 切回 Stable 时返回确认框文案（标题、详情、确认按钮），其余切换无需确认。
fn update_channel_switch_confirmation(
    current: plinth_config::UpdateChannel,
    next: plinth_config::UpdateChannel,
) -> Option<(&'static str, &'static str, &'static str)> {
    (current == plinth_config::UpdateChannel::Beta && next == plinth_config::UpdateChannel::Stable)
        .then(|| {
            (
                t!("settings-update-channel-stable-confirm"),
                t!("settings-update-channel-stable-confirm-detail"),
                t!("settings-update-channel-stable-confirm-btn"),
            )
        })
}

#[cfg(test)]
mod update_channel_tests {
    use super::*;
    use plinth_config::UpdateChannel;

    #[test]
    fn beta_to_stable_requires_confirmation_copy_while_other_transitions_do_not() {
        let (title, detail, button) =
            update_channel_switch_confirmation(UpdateChannel::Beta, UpdateChannel::Stable)
                .expect("Beta -> Stable should require confirmation");
        assert!(!title.trim().is_empty());
        assert!(!detail.trim().is_empty());
        assert!(!button.trim().is_empty());
        assert_eq!(
            update_channel_switch_confirmation(UpdateChannel::Stable, UpdateChannel::Beta),
            None
        );
        assert_eq!(
            update_channel_switch_confirmation(UpdateChannel::Stable, UpdateChannel::Stable),
            None
        );
        assert_eq!(
            update_channel_switch_confirmation(UpdateChannel::Beta, UpdateChannel::Beta),
            None
        );
    }

    #[test]
    fn a_channel_confirmation_cannot_replace_an_update_during_restart() {
        let mut app = App::new(
            plinth_editor::Editor::default(),
            None,
            crate::bench::Bench::off(),
            plinth_config::Config::default(),
        );
        app.config.update_channel = Some(UpdateChannel::Beta);
        *app.link.shared.update_state.borrow_mut() =
            crate::plinth::UpdateState::Ready("0.1.1".into());
        *app.link.shared.update.borrow_mut() = Some("0.1.1".into());
        app.link.shared.restart_after_update.set(true);
        app.apply_update_channel(UpdateChannel::Stable);
        assert_eq!(app.config.update_channel, Some(UpdateChannel::Beta));
        assert_eq!(app.link.shared.update.borrow().as_deref(), Some("0.1.1"));
    }

    #[test]
    fn headless_set_update_channel_switches_from_beta_to_stable() {
        let mut app = App::new(
            plinth_editor::Editor::default(),
            None,
            crate::bench::Bench::off(),
            plinth_config::Config::default(),
        );
        // 预发布构建默认使用 Beta。选择当前通道不应把推断值写成用户偏好。
        let default = UpdateChannel::for_version(plinth_version::VERSION);
        assert_eq!(app.effective_update_channel(), default);
        app.set_update_channel(default);
        assert_eq!(app.config.update_channel, None);

        // 明确从稳定通道开始，确保两种构建都会实际切换两次。
        app.config.update_channel = Some(UpdateChannel::Stable);
        assert_eq!(app.effective_update_channel(), UpdateChannel::Stable);
        app.set_update_channel(UpdateChannel::Beta);
        assert_eq!(app.config.update_channel, Some(UpdateChannel::Beta));
        assert_eq!(app.effective_update_channel(), UpdateChannel::Beta);

        app.set_update_channel(UpdateChannel::Stable);
        assert_eq!(app.config.update_channel, Some(UpdateChannel::Stable));
        assert_eq!(app.effective_update_channel(), UpdateChannel::Stable);
    }

    #[test]
    fn manual_rollback_prompt_uses_non_destructive_primary_button() {
        let mut app = App::new(
            plinth_editor::Editor::default(),
            None,
            crate::bench::Bench::off(),
            plinth_config::Config::default(),
        );
        app.handle_event(UserEvent::Update(UpdateEvent::ManualPrompt(
            "0.0.11".into(),
        )));
        let alert = app
            .overlays
            .alert
            .as_ref()
            .expect("manual rollback prompt should open in-app alert");
        assert!(!alert.buttons[0].destructive);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod update_failure_tests {
    use super::*;
    use crate::plinth::{Plinth, UpdateState};
    use crate::web::Failure;

    fn window() -> App {
        App::new(
            plinth_editor::Editor::default(),
            None,
            crate::bench::Bench::off(),
            plinth_config::Config::default(),
        )
    }

    #[test]
    fn update_check_manual_failure_only_alerts_the_requesting_window_once() {
        let mut app = Plinth::new(None, None);
        let first = app.add_detached(window());
        let second = app.add_detached(window());
        app.set_active(first);
        app.apply_update_state(UpdateState::check_failed(
            Failure::UpdateSignature,
            Some(second),
        ));
        assert!(app.app(first).overlays.alert.is_none());
        let alert = app.app(second).overlays.alert.take().unwrap();
        assert_eq!(alert.message, t!("settings-updates-failed-title"));
        assert_eq!(alert.detail, t!("settings-updates-signature"));
        assert_eq!(alert.buttons.len(), 1);
        assert!(!alert.buttons[0].destructive);
        let status = app.app(first).link.shared.update_state.borrow().clone();
        assert!(matches!(
            status,
            UpdateState::Failed {
                requester: None,
                ..
            }
        ));
        app.apply_update_state(status);
        assert!(app.app(second).overlays.alert.is_none());
        assert!(app.app(second).can_check_updates());
    }

    #[test]
    fn update_check_background_and_sparkle_failures_only_update_status() {
        let mut app = Plinth::new(None, None);
        let id = app.add_detached(window());
        for reason in [
            Some(Failure::UpdateSignature),
            Some(Failure::Network),
            Some(Failure::Server),
            Some(Failure::Invalid),
            None,
        ] {
            app.apply_update_state(UpdateState::Failed {
                reason: reason.clone(),
                requester: None,
            });
            let editor = app.app(id);
            assert!(editor.overlays.alert.is_none());
            assert!(editor.notice.text.is_none());
            assert!(editor.status.message.is_none());
            assert!(
                matches!(&*editor.link.shared.update_state.borrow(), UpdateState::Failed {reason:shown,..} if *shown==reason)
            );
        }
    }

    #[test]
    fn update_check_busy_window_preserves_the_existing_dialog() {
        let mut app = Plinth::new(None, None);
        let id = app.add_detached(window());
        let editor = app.app(id);
        editor.show_action_confirm("unsaved", "draft", "save", |_| None);
        app.apply_update_state(UpdateState::check_failed(Failure::Network, Some(id)));
        let editor = app.app(id);
        assert_eq!(editor.overlays.alert.as_ref().unwrap().message, "unsaved");
        assert_eq!(editor.notice.kind, NoticeKind::Error);
        assert!(
            editor
                .notice
                .text
                .as_ref()
                .unwrap()
                .contains(t!("net-network"))
        );
    }

    #[test]
    fn update_check_hides_transport_diagnostics_and_ignores_hidden_owners() {
        let mut app = Plinth::new(None, None);
        let id = app.add_detached(window());
        app.apply_update_state(UpdateState::check_failed(
            Failure::Other("https://user:secret@example.invalid/path".into()),
            Some(id),
        ));
        assert_eq!(
            app.app(id).overlays.alert.take().unwrap().detail,
            t!("settings-updates-failed")
        );
        app.app(id).window.hidden = true;
        app.apply_update_state(UpdateState::check_failed(Failure::Server, Some(id)));
        assert!(app.app(id).overlays.alert.is_none());
    }
}
