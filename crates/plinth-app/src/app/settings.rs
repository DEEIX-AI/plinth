//! 设置浮层的状态和操作，改动立刻生效并写回配置文件。
//!
//! [`SettingsState`] 保存选中的分类、页内滚动位置和正在编辑的控件；改动先更新运行时状态，
//! 再写回 [`plinth_config::Config`]。关闭浮层时先离开输入框。

mod adopt;
pub(crate) mod agent_probe;
mod card;
pub(crate) mod export_subpage;
pub(crate) mod extensions;
pub(crate) mod font_subpage;
mod formatters;
pub(super) mod shortcuts;
mod store;
mod sync_folders;
pub(crate) mod sync_subpage;
pub(crate) mod themes;
mod toggles;
mod typography;

pub use font_subpage::{FontFilter, FontSubpageState};
pub(crate) use store::Store;

use std::ops::RangeInclusive;

use plinth_i18n::t;

use super::input::context_menu::{MenuTarget, menu_below};
use super::*;
use crate::keymap::{self, Os, Stroke};
use crate::layout::{KeyRows, KeysLayout, SettingsMeasure, SettingsView};

#[cfg(target_os = "macos")]
pub use crate::macos::DefaultMarkdownStatus;

#[cfg(not(target_os = "macos"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultMarkdownStatus {
    Default,
    #[default]
    Available,
    #[allow(dead_code)]
    Unavailable,
}

/// 设置浮层的状态。
#[derive(Debug, Default)]
pub struct SettingsState {
    /// This App hosts the separate settings window rather than an editor.
    pub(crate) standalone: bool,
    /// Workspace context synced from the active window; the settings window owns no documents.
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
    /// 鼠标悬停的部件。
    pub hover: Option<SettingsPart>,
    /// 分类栏顶部的搜索框：按设置项的分类、分组、名称和说明搜索，不为空白时正文换成搜索结果。
    pub search: TextField,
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
    /// 最近一次在「连接 Agent」页点复制的设置项及反馈对勾的截止时刻。
    pub copied: Option<(Setting, Instant)>,
    /// 本机 CLI Agent 与 Skill 环境只读探测缓存。
    pub(crate) agent_probe: agent_probe::AgentProbe,
    /// 「连接 Agent」页最近一次绘制时的内容总高度（逻辑像素），用于滚动条和最大滚动范围。
    pub agent_content_h: f32,
    /// 「扩展 (Beta)」页最近一次绘制时的内容总高度（逻辑像素）。
    pub extensions_content_h: f32,
    /// 设置卡片顶部交互演示动画的循环起点时刻。
    pub demo_epoch: Option<Instant>,
    /// 交互演示动画下次需要唤醒重绘的时刻。
    pub demo_next_wake: Option<Instant>,
    /// 测试中注入的演示固定时间偏移（毫秒）。
    #[cfg(test)]
    pub demo_elapsed_ms: Option<u64>,
    /// 浮层正在出现（`true`）或消失（`false`）的动画：出现时遮罩淡入，卡片整张淡入、从 95%
    /// 放大到原大；消失时整张淡出、略微缩小。
    ///
    /// 消失期间 `open` 已经是 `false`，键盘和鼠标已经交回主界面，此时仍需绘制最后一帧。
    pub motion: Option<(bool, super::animation::Clock)>,
    /// 分段控件切换以后，凸起的那一段从上一个段下标（`usize`）滑过去。
    pub segment_slide: Option<(Setting, usize, super::animation::Clock)>,
    /// 「随机主题」临时预览状态。
    pub(crate) theme_mixer: themes::ThemeMixerState,
    /// 刚切换的开关（`Setting`）：圆钮滑到另一侧，底色渐变到新状态的颜色。
    pub switch_slide: Option<(Setting, super::animation::Clock)>,
    /// 出现、消失动画用的快照，动画开头画一次存下来，动画结束就释放。
    pub cache: Option<DialogCache>,
    /// 设置页滚动或拖动期间保存的窗口画面（含遮罩），用于代替逐帧重绘浮层下方的界面。
    pub scroll_base: Option<plinth_render::Snapshot>,
    /// 最近一次滚动或拖动的时刻；两者都未进行时为 `None`。
    pub scrolled_at: Option<Instant>,
    /// 卡片相对窗口中央的偏移（逻辑像素），拖动标题行时改变；窗口存在期间保留，再次打开时
    /// 卡片仍在原处。
    pub offset: (f32, f32),
    /// macOS 默认 Markdown 文档打开方式的当前状态。
    pub default_markdown_status: DefaultMarkdownStatus,
    /// 「外观 → 字体」二级页面状态。
    pub font_subpage: Option<FontSubpageState>,
    /// 「导入与导出 › 导出预设管理」二级页面状态。
    pub export_subpage: Option<export_subpage::ExportSubpageState>,
    /// 「同步 › 同步通道配置」二级页面状态。
    pub sync_subpage: Option<sync_subpage::SyncSubpageState>,
}

/// 设置浮层出现、消失的动画用的两张快照：动画开头画一次，途中每帧直接拿来用。
#[derive(Debug)]
pub struct DialogCache {
    /// 浮层底下的整个窗口（主界面，不含浮层）。
    pub base: plinth_render::Snapshot,
    /// 画好的卡片：原大、不透明，不含阴影。
    pub card: plinth_render::Snapshot,
}

/// 返回字体设置值 `value` 不能用的原因；未设置或能用时返回 `None`。
fn font_error(value: &Option<String>) -> Option<String> {
    let (spec, name, error) = unusable_font(value)?;
    let name = name.as_str();
    Some(match (error, spec) {
        (FontError::NotFound, FontSpec::Name(_)) => t!("settings-font-not-installed", name = name),
        (FontError::NotFound, FontSpec::Path(_)) => t!("settings-font-file-not-found", name = name),
        (FontError::Unsupported, _) => t!("settings-font-unsupported", name = name),
    })
}

/// 界面缩放的档位（百分比）：快捷键依次经过。
///
/// 100% 附近每档 10%，便于微调；更大的倍数每档 25%，较少几次即可放大到上限。
pub(crate) const ZOOM_STEPS: [u16; 9] = [70, 80, 90, 100, 110, 125, 150, 175, 200];

/// 把 `value` 加 1（`up` 为 `true`）或减 1，结果限制在 `range` 之内。
pub(super) fn step(value: f32, up: bool, range: RangeInclusive<f32>) -> f32 {
    let next = if up { value + 1.0 } else { value - 1.0 };
    next.clamp(*range.start(), *range.end())
}

impl App {
    /// 打开设置浮层；已经打开时不处理。
    ///
    /// 每次打开都从第一页的顶部开始。
    pub(crate) fn open_settings(&mut self) {
        self.open_settings_page(None);
    }

    /// Open or raise the single native window; offscreen Apps can still exercise the settings view.
    pub(crate) fn open_settings_page(&mut self, page: Option<SettingsPage>) {
        if let Some(key) = self.link.key
            && self.link.proxy.is_some()
            && !self.settings.standalone
        {
            self.link
                .shared
                .request(crate::plinth::Request::OpenSettings(key, page));
            return;
        }
        self.show_settings();
        if let Some(page) = page {
            self.settings_show_page(page);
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
        self.settings.motion = (!self.settings.standalone)
            .then(|| self.clock(super::animation::DIALOG_IN))
            .flatten()
            .map(|clock| (true, clock));
        self.settings.cache = None;
        self.settings.scroll = 0.0;
        self.settings.selected = Setting::default();
        self.settings.search.set_text("");
        self.settings.error = self.broken_font(SettingsPage::default());
        self.clear_settings_subpages();
        self.settings.keyboard = false;
        self.settings.hover = None;
        self.reset_settings_demos();
        #[cfg(all(target_os = "macos", not(test)))]
        {
            self.settings.default_markdown_status = crate::macos::default_markdown_status();
        }
        // 列出字体要读取字体文件，先在后台读好，打开字体菜单时不必等待；「默认 Shell」菜单中的
        // shell 同样在后台检测。
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(plinth_render::installed_fonts);
        #[cfg(target_arch = "wasm32")]
        let _ = plinth_render::installed_fonts();
        self.detect_terminal_shells();
        self.focus = Focus::Settings;
        self.set_hover(Hover::None);
        self.request_redraw();
    }

    /// 清除所有二级详情页状态。
    fn clear_settings_subpages(&mut self) {
        self.settings.font_subpage = None;
        self.settings.export_subpage = None;
        self.settings.sync_subpage = None;
    }

    /// 返回当前打开的通用二级详情页入口设置项。
    pub(crate) fn detail_subpage_setting(&self) -> Option<Setting> {
        self.settings
            .export_subpage
            .as_ref()
            .map(|_| Setting::ExportPresetsManager)
            .or_else(|| {
                self.settings
                    .sync_subpage
                    .as_ref()
                    .map(|_| Setting::SyncProfileForm)
            })
    }

    /// 退出当前打开的任意设置二级详情页。
    pub(crate) fn close_settings_subpage(&mut self) -> bool {
        self.close_font_subpage() || self.close_export_subpage() || self.close_sync_subpage()
    }

    /// 刷新「连接 Agent」页缓存的本机 CLI Agent 与 Skill 安装状态。
    pub(crate) fn refresh_agent_probe(&mut self) {
        self.settings.agent_probe = agent_probe::probe_host();
        self.request_redraw();
    }

    /// 关闭设置浮层。
    ///
    /// 正在编辑的字体名按 `Esc` 处理：没有按回车确认就不生效。
    pub(crate) fn close_settings(&mut self) {
        if !self.settings.open {
            return;
        }

        self.settings_cancel_field();
        self.cancel_key_edit();
        self.clear_theme_preview();
        if self.settings_dragging() {
            self.pointer.drag = Drag::None;
        }
        self.settings.open = false;
        self.settings.motion = (!self.settings.standalone)
            .then(|| self.clock(super::animation::DIALOG_OUT))
            .flatten()
            .map(|clock| (false, clock));
        self.settings.cache = None;
        self.settings.scroll_base = None;
        self.settings.scrolled_at = None;
        self.settings.segment_slide = None;
        self.settings.switch_slide = None;
        self.settings.error = None;
        self.clear_settings_subpages();
        self.settings.hover = None;
        self.settings.copied = None;
        self.settings.demo_epoch = None;
        self.settings.demo_next_wake = None;
        self.ime.field_preedit.clear();

        self.set_recording(false);
        if matches!(
            self.focus,
            Focus::Settings
                | Focus::Setting
                | Focus::KeySearch
                | Focus::SettingsSearch
                | Focus::FontSearch
        ) {
            self.focus = Focus::Editor;
        }

        if self.settings.standalone {
            self.hide_window();
        } else {
            self.request_redraw();
        }
    }

    /// 返回设置浮层中窗口坐标 (`x`, `y`) 处的部件。
    ///
    /// 先判断上一帧绘制出的「安装方法…」链接，再判断布局中的部件。滚动到标题之下而不可见的
    /// 链接不可点击。
    pub(super) fn settings_part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        let layout = self.settings_layout();
        if layout.page == SettingsPage::Keys
            && !layout.searching
            && let Some(part) = self.keys_part_at(&layout, x, y)
        {
            return Some(part);
        }
        if layout.page == SettingsPage::Agent && !layout.searching && layout.body.contains(x, y) {
            return self.agent_layout(layout.body).part_at(x, y);
        }
        if layout.page == SettingsPage::Extensions
            && !layout.searching
            && layout.body.contains(x, y)
        {
            return self.extensions_layout(layout.body).part_at(x, y);
        }
        match layout.part_at(x, y)? {
            // 版本号和链接只有文字那一块可点，与悬停底色一致。
            part @ (SettingsPart::Copy(setting) | SettingsPart::Link(setting)) => {
                let area = self.settings_value_area(&layout, setting)?;
                area.contains(x, y).then_some(part)
            }
            SettingsPart::Action(Setting::WorkspaceConfig)
                if self.settings_workspace_config().is_none() =>
            {
                None
            }
            SettingsPart::Field(Setting::WorkspaceImageFolder)
                if self.workspace_config_root().is_none() =>
            {
                None
            }
            SettingsPart::Field(s) | SettingsPart::Switch(s) | SettingsPart::Segment(s, _)
                if s.is_sync_form_input() && !self.sync_form_can_edit() =>
            {
                None
            }
            // 不支持应用内更新时不显示「检查更新」按钮。
            SettingsPart::Action(Setting::Updates) if !self.updates_supported() => None,
            SettingsPart::Action(Setting::AgentInstallCli)
                if crate::shell_command::agent_cli_installed()
                    || crate::shell_command::bundled_agent_cli().is_none() =>
            {
                None
            }
            SettingsPart::Action(Setting::DefaultMarkdownApp)
                if self.settings.default_markdown_status != DefaultMarkdownStatus::Available =>
            {
                None
            }
            #[cfg(not(target_arch = "wasm32"))]
            SettingsPart::Action(Setting::ShellCommand)
                if crate::shell_command::placement().is_none() =>
            {
                None
            }
            SettingsPart::Action(setting) if setting.control() == SettingControl::Button => self
                .settings_button_spec(setting)
                .filter(|spec| spec.enabled)
                .map(|_| SettingsPart::Action(setting)),
            SettingsPart::Action(Setting::LightTheme) if self.theme_choice == ThemeChoice::Dark => {
                None
            }
            SettingsPart::Action(Setting::DarkTheme) if self.theme_choice == ThemeChoice::Light => {
                None
            }
            SettingsPart::Decrease(setting) if self.setting_value(setting).1 => None,
            SettingsPart::Increase(setting) if self.setting_value(setting).2 => None,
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
            Setting::SyncStatusOverview => Some(self.sync_status_summary_label()),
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
        if let Some(root) = self.editor.root() {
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

    /// 返回设置浮层当前帧的几何布局，绘制、悬停和点击共用同一份。
    ///
    /// 说明文字和下拉触发器用渲染器量宽度；绘制期间渲染器不在 `App` 中，绘制时改用
    /// [`Self::settings_layout_with`]，以同一份字形缓存量出相同的结果。
    pub(crate) fn settings_layout(&self) -> SettingsLayout {
        let renderer = self.frame.renderer.as_ref();
        self.settings_layout_with(&mut |size, text| {
            renderer.map_or(0.0, |r| r.measure(FontKind::Ui, size, text))
        })
    }

    /// 同 [`Self::settings_layout`]，文字的宽度由 `measure` 给出。
    pub(crate) fn settings_layout_with(
        &self,
        measure: &mut dyn FnMut(f32, &str) -> f32,
    ) -> SettingsLayout {
        let sync_folders = self.sync_folder_items();
        let font_subpage = self.settings.font_subpage.as_ref();
        let font_catalog = self.filtered_catalog_indices();
        let font_chain_len = font_subpage.map_or(0, |sub| self.font_chain_for(sub.setting).len());
        let view = SettingsView {
            page: self.settings.selected.page().unwrap_or_default(),
            query: self.settings.search.text(),
            keys_query_non_empty: !self.settings.keys_query.text().is_empty(),
            has_custom_shortcuts: !self.config.shortcuts.is_empty(),
            terminal: self
                .motion
                .module_fx
                .terminal
                .share(self.terminal_enabled()),
            agent: 1.0,
            extensions: 1.0,
            modules: self.settings_modules(),
            editing: self.settings.editing.as_ref().map(|(s, _)| *s),
            scroll: self.settings.scroll,
            offset: self.settings.offset,
            theme_mixer_active: self.settings.theme_mixer.recipe.is_some(),
            sync_folders: &sync_folders,
            font_subpage: font_subpage.map(|sub| sub.setting),
            detail_subpage: self.detail_subpage_setting(),
            font_chain_len,
            font_catalog_indices: &font_catalog,
            font_search_non_empty: font_subpage.is_some_and(|sub| !sub.search.text().is_empty()),
            font_custom_has_error: font_subpage.is_some_and(|sub| sub.custom_error.is_some()),
        };
        let mut measure = |item: SettingsMeasure<'_>| match item {
            SettingsMeasure::SmallText(text) => measure(self.fonts.ui_small, text),
            SettingsMeasure::UiText(text) => measure(self.fonts.ui, text),
            SettingsMeasure::Popup(setting) => {
                measure(self.fonts.ui, &self.settings_popup_label(setting))
            }
            SettingsMeasure::Button(setting) => self
                .settings_button_spec(setting)
                .map_or(0.0, |spec| measure(self.fonts.ui, spec.label)),
        };
        if self.settings.standalone {
            // macOS draws the native buttons over the content. Keep their clearance
            // constant in window points even when Minc's UI zoom changes.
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

    /// 是否在显示搜索结果：分类栏顶部的搜索框不为空白。
    pub(crate) fn settings_searching(&self) -> bool {
        !self.settings.search.text().trim().is_empty()
    }

    /// 返回交互演示横幅从当前循环起点起经过的毫秒数。
    pub(crate) fn settings_demo_elapsed_ms(&self) -> u64 {
        #[cfg(test)]
        if let Some(ms) = self.settings.demo_elapsed_ms {
            return ms;
        }
        self.settings
            .demo_epoch
            .map_or(0, |epoch| epoch.elapsed().as_millis() as u64)
    }

    /// 重置交互演示循环计时器（打开设置、切换分页或拨动联动开关时从第一拍重新播放）。
    pub(in crate::app) fn reset_settings_demos(&mut self) {
        self.settings.demo_epoch = Some(Instant::now());
        self.settings.demo_next_wake = None;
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

    /// 导出 PDF 默认纸张尺寸、Markdown Front Matter 等设置页弹出菜单。
    pub(crate) fn settings_modules(&self) -> crate::layout::Modules {
        crate::layout::Modules {
            terminal: self.terminal_enabled(),
        }
    }

    /// 返回键盘上下移动经过的设置项：搜索时为搜索结果，否则为各页的全部设置项。
    fn settings_items(&self) -> Vec<Setting> {
        let modules = self.settings_modules();
        if self.settings_searching() {
            Setting::found(self.settings.search.text(), modules)
        } else {
            Setting::all(modules)
        }
    }

    /// 把焦点移到分类栏顶部的搜索框，全选其中的文字。
    pub(super) fn focus_settings_search(&mut self) {
        self.settings_leave_field();
        self.clear_settings_subpages();
        self.set_recording(false);
        self.settings.search.select_all();
        self.focus = Focus::SettingsSearch;
        self.reset_blink();
        self.request_redraw();
    }

    /// 搜索框的内容变化后：结果从顶部显示，选中第一条结果；清空后回到选中项所在的页。
    pub(in crate::app) fn settings_search_changed(&mut self) {
        self.settings.scroll = 0.0;
        self.settings.keyboard = false;
        if let Some(&first) = self.settings_items().first()
            && self.settings_searching()
        {
            self.settings.selected = first;
        }
        self.request_redraw();
    }

    /// 从搜索框进入结果列表：键盘焦点回到浮层，选中第一条结果；没有结果时不处理。
    pub(super) fn settings_enter_results(&mut self) {
        let Some(&first) = self.settings_items().first() else {
            return;
        };
        self.settings.selected = first;
        self.settings.keyboard = true;
        self.focus = Focus::Settings;
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    pub(super) fn settings_open_result(&mut self, setting: Setting) {
        let Some(page) = setting.page() else { return };
        self.clear_settings_subpages();
        self.settings_show_page(page);
        self.settings.selected = setting;
        self.settings.keyboard = true;
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    /// 切换到 `page`，并选中该页的第一项。
    ///
    /// 正在编辑时先离开输入框（见 [`App::settings_leave_field`]）。进入快捷键页时，光标直接
    /// 位于搜索框中。
    pub(super) fn settings_show_page(&mut self, page: SettingsPage) {
        // 未列出的页（模块关闭后正在淡出的那一项）不切换过去。
        if !SettingsPage::listed(self.settings_modules()).any(|listed| listed == page) {
            return;
        }
        self.settings_leave_field();
        self.clear_settings_subpages();
        // 换页即离开搜索结果；选中的结果在该页时仍选中它。
        if self.settings_searching() {
            self.settings.search.set_text("");
            self.settings.scroll = 0.0;
        }
        if self.settings.selected.page() != Some(page) {
            self.settings.selected = page.first();
            self.settings.scroll = 0.0;
            self.settings.copied = None;
            self.settings.error = self.broken_font(page);
            self.reset_settings_demos();
        }
        self.set_recording(false);
        if page == SettingsPage::Agent && !self.settings.agent_probe.probed {
            self.refresh_agent_probe();
        }
        self.focus = if page == SettingsPage::Keys {
            Focus::KeySearch
        } else {
            Focus::Settings
        };
        self.reset_blink();
        self.request_redraw();
    }

    /// 返回快捷键页当前帧的几何布局，内容按搜索框中的文字筛选。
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
        let agent_on = self.agent_enabled();
        let keep = |row: &keymap::Row| {
            let module_ok = match row.action.module() {
                Some(crate::keymap::Module::Terminal) => terminal_on,
                Some(crate::keymap::Module::Agent) => agent_on,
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

    /// 上下移动选中项，`down` 为 `true` 时向下；到达首尾后停止。
    ///
    /// 正在编辑时先离开输入框（见 [`App::settings_leave_field`]）。
    pub(super) fn settings_move(&mut self, down: bool) {
        self.settings_leave_field();

        let all = self.settings_items();
        if all.is_empty() {
            return;
        }
        let position = all
            .iter()
            .position(|s| *s == self.settings.selected)
            .unwrap_or(0);
        let next = if down {
            (position + 1).min(all.len() - 1)
        } else {
            position.saturating_sub(1)
        };

        self.settings.keyboard = true;
        // 搜索结果在同一列中，跨页移动不回到顶部。
        if all[next].page() != self.settings.selected.page() && !self.settings_searching() {
            self.settings.scroll = 0.0;
            self.settings.error = all[next].page().and_then(|page| self.broken_font(page));
        }
        self.settings.selected = all[next];
        self.set_recording(false);
        self.focus = if all[next] == Setting::KeySearch && !self.settings_searching() {
            Focus::KeySearch
        } else {
            Focus::Settings
        };
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    /// 滚动设置页，使选中的设置项进入可见范围。
    fn settings_scroll_into_view(&mut self) {
        self.settings_scroll_setting_into_view(self.settings.selected);
    }

    /// 滚动设置页，使指定设置项进入可见范围。
    pub(in crate::app) fn settings_scroll_setting_into_view(&mut self, setting: Setting) {
        let layout = self.settings_layout();
        let (rect, max_scroll) = if layout.page == SettingsPage::Agent && !layout.searching {
            let agent = self.agent_layout(layout.body);
            let Some(&(rect, _)) = agent.parts.iter().find(|(_, part)| {
                matches!(*part, SettingsPart::Copy(s) | SettingsPart::Action(s) | SettingsPart::Link(s) | SettingsPart::Switch(s) if s == setting)
            }) else { return };
            (rect, agent.max_scroll())
        } else if layout.page == SettingsPage::Extensions && !layout.searching {
            let ext = self.extensions_layout(layout.body);
            let Some(&(rect, _)) = ext.parts.iter().find(|(_, part)| {
                matches!(*part, SettingsPart::Action(s) | SettingsPart::Switch(s) if s == setting)
            }) else {
                return;
            };
            (rect, ext.max_scroll())
        } else {
            let Some(row) = layout.row(setting) else {
                return;
            };
            (row.row, layout.max_scroll())
        };

        // 行的位置已减去滚动量，先换算回内容坐标再比较；上方多露出 `SETTINGS_GROUP_GAP`，
        // 使分组的上沿可见。
        let top = rect.y - layout.body.y + self.settings.scroll - SETTINGS_GROUP_GAP;
        let bottom = rect.bottom() - layout.body.y + self.settings.scroll;

        let scroll = scroll_to_show(self.settings.scroll, top, bottom, layout.body.h);
        self.settings.scroll = scroll.clamp(0.0, max_scroll);
    }

    /// 按滚轮增量 `dy`（逻辑像素）滚动当前页，滚动位置限制在有效范围内。
    pub(in crate::app) fn settings_scroll_by(&mut self, dy: f32) {
        let (_, max) = self.settings_scroll_area();
        // 列表收短后（如快捷键页收起一行）滚动量可能超出范围，从有效范围内的位置起算。
        self.settings.scroll = (self.settings.scroll.min(max) - dy).clamp(0.0, max);
        self.settings.scrolled_at = Some(Instant::now());
        self.request_redraw();
    }

    /// 返回「连接 Agent」卡片页的几何布局，供命中检测与滚动计算共用。
    pub(crate) fn agent_layout(&self, body: Rect) -> crate::layout::settings::agent::AgentLayout {
        let renderer = self.frame.renderer.as_ref();
        crate::layout::settings::agent::compute(self, body, &mut |font, size, text| {
            renderer.map_or(0.0, |r| r.measure(font, size, text))
        })
    }

    /// 当前设置页的滚动区域和最大滚动量：快捷键页为命令列表，其他页为正文。
    pub(in crate::app) fn settings_scroll_area(&self) -> (Rect, f32) {
        if self.settings.selected.page() == Some(SettingsPage::Keys) {
            let keys = self.keys_layout();
            (keys.list, keys.max_scroll())
        } else {
            let layout = self.settings_layout();
            if layout.page == SettingsPage::Agent && !layout.searching {
                return (layout.body, self.agent_layout(layout.body).max_scroll());
            }
            if layout.page == SettingsPage::Extensions && !layout.searching {
                return (
                    layout.body,
                    self.extensions_layout(layout.body).max_scroll(),
                );
            }
            if let Some(sub) = &layout.font_subpage_layout {
                return (sub.scroll_body, sub.max_scroll());
            }
            (layout.body, layout.max_scroll())
        }
    }

    /// 处理 `←` `→`（`forward` 为 `true` 时为 `→`）：数值减一或加一，分段控件左右移动。
    pub(super) fn settings_step(&mut self, forward: bool) {
        let setting = self.settings.selected;
        self.settings.keyboard = true;

        match setting.control() {
            SettingControl::Stepper => self.settings_adjust(setting, forward),
            SettingControl::Segmented => {
                let Some(labels) = setting.segmented_labels() else {
                    return;
                };
                let current = self.segmented_index(setting);
                // 到两端后停止，不绕回。
                let next = if forward {
                    (current + 1).min(labels.len().saturating_sub(1))
                } else {
                    current.saturating_sub(1)
                };
                self.set_segmented_choice(setting, next);
            }
            SettingControl::Switch => self.settings_set_switch(setting, forward),
            SettingControl::Font if forward => self.settings_open_menu(setting),
            SettingControl::Choice if forward && setting.opens_font_subpage() => {
                self.open_font_subpage(setting);
            }
            SettingControl::Font
            | SettingControl::Text
            | SettingControl::Command
            | SettingControl::Action
            | SettingControl::Choice
            | SettingControl::Search
            | SettingControl::CopyValue
            | SettingControl::Link
            | SettingControl::Button
            | SettingControl::Planned => {}
        }
    }

    /// 处理「通用」页「检查更新」项的点击：macOS 上由 Sparkle 弹出更新窗口，其他平台在后台
    /// 检查更新，结果显示在该页和状态栏上。
    ///
    /// 当前版本不检查更新，或正在检查、下载时忽略本次点击。
    pub(in crate::app) fn settings_check_updates(&mut self) {
        self.settings.selected = Setting::Updates;
        #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
        if self.settings_update_action().is_some() {
            self.click_update();
            return;
        }
        if self.can_check_updates() {
            #[cfg(target_os = "macos")]
            crate::macos::check_for_updates(true);
            #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
            crate::updates::check();
        }
    }

    pub(crate) fn settings_update_action(&self) -> Option<&'static str> {
        #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
        {
            use crate::plinth::UpdateState;
            match &*self.link.shared.update_state.borrow() {
                UpdateState::Found(_) => Some(t!("workspace-status-update")),
                UpdateState::Ready(_) => Some(t!("workspace-status-update-restart")),
                UpdateState::InstallFailed(_) => Some(t!("workspace-status-update-retry")),
                _ => None,
            }
        }
        #[cfg(any(target_os = "macos", target_arch = "wasm32"))]
        None
    }

    /// 是否可以检查更新：当前版本启用了更新检查，且没有正在检查、下载或已下载完成的更新。
    pub(crate) fn can_check_updates(&self) -> bool {
        use crate::plinth::UpdateState;
        !matches!(
            *self.link.shared.update_state.borrow(),
            UpdateState::Off
                | UpdateState::Checking
                | UpdateState::Downloading(..)
                | UpdateState::Ready(_)
        )
    }

    /// 将值 `setting`（版本号或当前同步状态概览）复制到剪贴板，并在状态栏提示。
    pub(in crate::app) fn settings_copy_value(&mut self, setting: Setting) {
        self.settings.selected = setting;
        if setting == Setting::SyncFormWorkspace {
            let text = self.sync_form_workspace_label();
            self.set_clipboard(text, false);
            self.flash_done(t!("settings-copied"));
            return;
        }
        if setting == Setting::SyncStatusOverview {
            #[cfg(not(target_arch = "wasm32"))]
            let folders = self.sync_folder_items().len();
            #[cfg(target_arch = "wasm32")]
            let folders = 0usize;
            let workspace = self
                .editor
                .root()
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

    /// 处理 `↩` 或空格：输入框进入编辑，开关切换，格式化命令、「添加语言…」「排除的语言」弹出菜单，
    /// 数值项和主题项向前一步（等同 `→`），版本号复制到剪贴板，链接在浏览器中打开，搜索项把焦点移到
    /// 搜索框。
    pub(super) fn settings_activate(&mut self) {
        self.settings.keyboard = true;
        let setting = self.settings.selected;

        match setting.control() {
            SettingControl::Font | SettingControl::Text => self.settings_start_editing(setting),
            SettingControl::Switch => self.settings_toggle(setting),
            SettingControl::Command
            | SettingControl::Action
            | SettingControl::Choice
            | SettingControl::Button => self.settings_open_menu(setting),
            SettingControl::CopyValue => self.settings_copy_value(setting),
            SettingControl::Link => self.settings_open_link(setting),
            SettingControl::Stepper | SettingControl::Segmented => self.settings_step(true),
            SettingControl::Search => self.focus = Focus::KeySearch,
            SettingControl::Planned => {}
        }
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
            if matches!(
                self.focus,
                Focus::Tree | Focus::Outline | Focus::GlobalQuery
            ) {
                self.focus = Focus::Editor;
            }
        } else if self.panels.sidebar.focus_hidden {
            self.panels.sidebar.focus_hidden = false;
            if self.layout.window.w == 0.0 || self.layout.window.w >= SIDEBAR_AUTO_HIDE_WIDTH {
                self.set_sidebar(true);
            } else {
                self.panels.sidebar.auto_hidden = true;
            }
        }
    }

    /// 开始编辑字体名、数字或命令：输入框中是当前的设置并全选，直接键入即替换。
    pub(super) fn settings_start_editing(&mut self, setting: Setting) {
        if matches!(&self.settings.editing, Some((s, _)) if *s == setting) {
            self.focus = Focus::Setting;
            return;
        }

        self.settings_leave_field();

        let current = match setting {
            Setting::MarkdownFontSize
            | Setting::LineHeight
            | Setting::LetterSpacing
            | Setting::ContentWidth
            | Setting::ParagraphSpacing => self.typography_field_text(setting),
            Setting::TerminalShell => self.config.terminal_shell.clone(),
            Setting::NetworkProxy => self.config.network_proxy.clone(),
            Setting::AccentColor => self.config.ui_accent_color.clone(),
            Setting::WorkspaceImageFolder => {
                if self.workspace_config_root().is_none() {
                    return;
                }
                self.panels.project_image_folder.clone()
            }
            setting if setting.is_sync_form_input() && !self.sync_form_can_edit() => return,
            Setting::ExportSubpageName
            | Setting::SyncFormRemoteUrl
            | Setting::SyncFormBucketOrRepo
            | Setting::SyncFormPrefixOrBranch
            | Setting::SyncFormRegion => self.detail_subpage_field_raw(setting),
            Setting::ImageFolder => self.config.markdown_image_folder.clone(),
            Setting::ImageName => self.config.markdown_image_name.clone(),
            Setting::FilesExclude => (!self.config.files_exclude.is_empty())
                .then(|| self.config.files_exclude.join(", ")),
            Setting::SpellCheckDictionary => self
                .config
                .markdown_spell_check_dictionary
                .as_ref()
                .filter(|v| !v.is_empty())
                .map(|v| v.join(", ")),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ExportPandocPath => self.config.export_pandoc_path.clone(),
            _ => self.font_setting(setting).clone(),
        };
        let mut field = TextField::default();
        field.set_text(current.as_deref().unwrap_or(""));
        field.select_all();

        self.settings.selected = setting;
        self.settings.editing = Some((setting, field));
        self.settings.editing_original = current;
        self.settings.error = None;
        self.focus = Focus::Setting;
        self.reset_blink();
        self.request_redraw();
    }

    /// 返回 `page` 上配置了但用不了的字体，以及原因；没有时返回 `None`。
    ///
    /// 这样的字体在启动时已改用默认字体，但设置中仍是原来的名字，因此在该行写明原因。
    fn broken_font(&self, page: SettingsPage) -> Option<(Setting, String)> {
        [
            Setting::UiFont,
            Setting::BodyFont,
            Setting::HeadingFont,
            Setting::CodeFont,
            Setting::EditorFont,
            Setting::TerminalFont,
        ]
        .into_iter()
        .filter(|setting| setting.page() == Some(page))
        .find_map(|setting| font_error(self.font_value(setting)).map(|error| (setting, error)))
    }

    /// 字体设置项 `setting` 在配置中的值：以逗号分隔的字体列表，未设置时为 `None`。
    pub(in crate::app) fn font_value(&self, setting: Setting) -> &Option<String> {
        match setting {
            Setting::UiFont => &self.config.ui_font,
            Setting::BodyFont => &self.config.markdown_body_font,
            Setting::HeadingFont => &self.config.markdown_heading_font,
            Setting::TerminalFont => &self.config.terminal_font,
            _ => &self.config.editor_font,
        }
    }

    fn font_setting(&mut self, setting: Setting) -> &mut Option<String> {
        match setting {
            Setting::UiFont => &mut self.config.ui_font,
            Setting::BodyFont => &mut self.config.markdown_body_font,
            Setting::HeadingFont => &mut self.config.markdown_heading_font,
            Setting::TerminalFont => &mut self.config.terminal_font,
            _ => &mut self.config.editor_font,
        }
    }

    /// 离开正在编辑的输入框：先提交；字体名不对时放弃本次输入，字体设置退回开始编辑前的值，
    /// 出错原因仍显示在该行。
    ///
    /// 换页、点击其他控件、按 `Tab` 时调用，不会因为名字不对而把用户困在输入框中；只有按 `↩`
    /// 提交时，名字不对才停留在输入框里。
    pub(super) fn settings_leave_field(&mut self) {
        if self.settings.editing.is_none() {
            return;
        }
        self.settings_commit_field();
        let error = self.settings.error.take();
        self.settings_cancel_field();
        self.settings.error = error;
    }

    /// 键入时只更新配置中的值，不改变正在使用的字体。
    ///
    /// 键入到一半的名字（例如 `Menl`）本来就找不到，每敲一个字符就换一次字体会使界面反复变化。
    /// 回车提交时才真正换字体。
    pub(super) fn settings_live_font(&mut self) {
        let Some((setting, field)) = self.settings.editing.as_ref() else {
            return;
        };

        let setting = *setting;
        if setting.control() != SettingControl::Font {
            return;
        }
        let text = field.text().trim().to_owned();
        *self.font_setting(setting) = (!text.is_empty()).then_some(text);
        self.settings.error = None;
    }

    /// 放弃编辑：字体设置退回开始编辑前的值（键入过程中配置已被改为中间状态）。
    ///
    /// 格式化命令在键入时不改配置，因此不需要退回。
    pub(super) fn settings_cancel_field(&mut self) {
        let Some((setting, _)) = self.settings.editing.take() else {
            return;
        };

        let original = self.settings.editing_original.take();
        if setting.control() == SettingControl::Font {
            *self.font_setting(setting) = original;
        }
        self.settings.error = None;

        if self.focus == Focus::Setting {
            self.focus = Focus::Settings;
        }

        self.request_redraw();
    }

    /// 提交正在编辑的字体名、数字或命令。
    pub(super) fn settings_commit_field(&mut self) {
        let Some((setting, field)) = self.settings.editing.as_ref() else {
            return;
        };
        let (setting, text) = (*setting, field.text().trim().to_owned());
        let value = (!text.is_empty()).then_some(text);

        if self.commit_typography_field(setting, value.as_deref()) {
            return;
        }
        match setting {
            Setting::WorkspaceImageFolder => {
                if let Some(root) = self.workspace_config_root().map(Path::to_path_buf)
                    && let Err(e) = Config::save_project_image_folder(&root, value.as_deref())
                {
                    self.settings.error = Some((setting, e.to_string()));
                    self.request_redraw();
                    return;
                }
                self.panels.project_image_folder = value;
                self.reset_settings_demos();
                self.settings.editing = None;
                self.settings.editing_original = None;
                self.settings.error = None;
                self.focus = Focus::Settings;
                self.request_redraw();
            }
            Setting::ImageFolder | Setting::ImageName => {
                if setting == Setting::ImageFolder {
                    self.config.markdown_image_folder = value;
                } else {
                    self.config.markdown_image_name = value;
                }
                self.reset_settings_demos();
                self.settings.editing = None;
                self.settings.editing_original = None;
                self.settings.error = None;
                self.focus = Focus::Settings;
                self.save_config();
                self.request_redraw();
            }
            Setting::FilesExclude => {
                self.config.files_exclude = value
                    .map(|raw| {
                        raw.split(',')
                            .map(|s| s.trim().to_owned())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                self.apply_file_filters();
                self.settings.editing = None;
                self.settings.editing_original = None;
                self.settings.error = None;
                self.focus = Focus::Settings;
                self.save_config();
                self.request_redraw();
            }
            Setting::SpellCheckDictionary => {
                let mut seen = std::collections::HashSet::new();
                let words: Vec<String> = value
                    .as_deref()
                    .unwrap_or("")
                    .split(|c: char| c == ',' || c == '，' || c.is_whitespace())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .filter(|s| seen.insert(s.to_ascii_lowercase()))
                    .map(str::to_owned)
                    .collect();
                self.config.markdown_spell_check_dictionary = (!words.is_empty()).then_some(words);
                self.preview.markdown.spell_cache.clear();
                self.preview.markdown.spell_deco_key = None;
                self.finish_setting_edit();
                self.save_config();
                self.request_redraw();
            }
            #[cfg(not(target_arch = "wasm32"))]
            Setting::ExportPandocPath => {
                self.config.export_pandoc_path = value;
                self.settings.editing = None;
                self.settings.editing_original = None;
                self.settings.error = None;
                self.focus = Focus::Settings;
                self.save_config();
                self.request_redraw();
            }
            Setting::ExportSubpageName
            | Setting::SyncFormRemoteUrl
            | Setting::SyncFormBucketOrRepo
            | Setting::SyncFormPrefixOrBranch
            | Setting::SyncFormRegion => {
                self.commit_detail_subpage_field(setting, value);
            }
            Setting::TerminalShell => {
                self.finish_setting_edit();
                self.set_terminal_shell(value);
            }
            Setting::AccentColor => match value {
                None => {
                    self.finish_setting_edit();
                    self.set_accent_color(None);
                }
                Some(raw) => {
                    let Some(color) = plinth_theme::parse_hex_rgb(&raw) else {
                        self.settings.error =
                            Some((setting, t!("settings-accent-color-invalid").to_owned()));
                        self.request_redraw();
                        return;
                    };
                    self.finish_setting_edit();
                    self.set_accent_color(Some(plinth_theme::format_hex_rgb(color)));
                }
            },
            Setting::NetworkProxy => match value {
                None => {
                    self.config.network_proxy = None;
                    self.config.system_proxy = None;
                    plinth_editor::proxy::set_proxy_mode(plinth_editor::proxy::ProxyMode::System);
                    self.finish_setting_edit();
                    self.save_config();
                }
                Some(raw) => {
                    if plinth_editor::proxy::validate_custom_proxy(&raw).is_none() {
                        self.settings.error =
                            Some((setting, t!("settings-network-proxy-invalid").to_owned()));
                        self.request_redraw();
                        return;
                    }
                    self.config.network_proxy = Some(raw.clone());
                    plinth_editor::proxy::set_proxy_mode(plinth_editor::proxy::ProxyMode::Custom(
                        raw,
                    ));
                    self.finish_setting_edit();
                    self.save_config();
                }
            },
            _ => self.settings_commit_font(setting, value),
        }
    }

    fn finish_setting_edit(&mut self) {
        self.settings.editing = None;
        self.settings.editing_original = None;
        self.settings.error = None;
        self.focus = Focus::Settings;
        self.request_redraw();
    }

    /// 提交字体名：立刻换字体并写回配置。
    ///
    /// 名字认不出来就留在输入框里，配置退回原值。
    ///
    /// 清空表示使用平台默认字体，这是允许的：配置中留空即默认，输入框中显示「系统默认」。
    fn settings_commit_font(&mut self, setting: Setting, value: Option<String>) {
        // 无法识别的字体名要在这里拦截：渲染层找不到字体时会静默回退到默认字体，
        // 用户会以为设置已生效，但画面没有变化。
        if let Some(message) = font_error(&value) {
            self.settings.error = Some((setting, message));
            self.request_redraw();
            return;
        }

        let original = self.settings.editing_original.clone();
        *self.font_setting(setting) = value;

        match self.apply_fonts() {
            Ok(()) => {
                self.settings.editing = None;
                self.settings.editing_original = None;
                self.settings.error = None;
                self.focus = Focus::Settings;
                self.save_config();
            }
            Err(message) => {
                // 无法应用时退回原值，配置中不保留无法使用的字体。
                *self.font_setting(setting) = original;
                self.settings.error = Some((setting, message));
            }
        }

        self.request_redraw();
    }

    /// 应用字体菜单中选中的字体；`None` 表示系统默认。
    ///
    /// 字体不能使用时配置保持原值，原因显示在该行。
    pub(in crate::app) fn settings_choose_font(&mut self, setting: Setting, value: Option<String>) {
        self.settings.editing_original = self.font_setting(setting).clone();
        self.settings_commit_font(setting, value);
        self.settings.editing_original = None;
    }

    /// 字体菜单中选中字体 `name`：换掉列表中的第一个字体，其后的后备字体保留（`name` 原在其中
    /// 时从中移去）。
    pub(in crate::app) fn settings_choose_primary_font(&mut self, setting: Setting, name: &str) {
        let current = self.font_value(setting).clone();
        let list = plinth_config::font_list(current.as_deref());
        let rest = list.into_iter().skip(1).filter(|&n| n != name);
        let list: Vec<&str> = std::iter::once(name).chain(rest).collect();
        self.settings_choose_font(setting, Some(list.join(", ")));
    }

    /// 「后备字体」中点击字体 `name`：不在列表中时加到末尾，已在其中时移去。第一个字体不变。
    pub(in crate::app) fn settings_toggle_fallback_font(&mut self, setting: Setting, name: &str) {
        let current = self.font_value(setting).clone();
        let mut list = plinth_config::font_list(current.as_deref());
        if list.first().is_none_or(|&first| first == name) {
            return;
        }
        match list.iter().position(|&n| n == name) {
            Some(at) => _ = list.remove(at),
            None => list.push(name),
        }
        self.settings_choose_font(setting, Some(list.join(", ")));
    }

    /// 放大或缩小字号（`⌘+` `⌘−`），`⌘0` 还原（`up` 为 `None`）。
    ///
    /// 焦点在终端时调整终端字号，否则调整编辑区字号，两者互不影响；还原即回到默认字号。改动
    /// 写回配置，界面字号不变。
    pub(super) fn step_font_size(&mut self, up: Option<bool>) {
        // 当前标签是 PDF、图片或仅预览的 JSON 时缩放预览。
        if !self.focus.in_terminal()
            && (self.zoom_pdf(up, None) || self.zoom_picture(up, None) || self.step_json_zoom(up))
        {
            return;
        }
        self.step_font_size_in(self.focus.in_terminal(), up);
    }

    /// 同 [`Self::step_font_size`]，由 `terminal` 指定调整终端还是编辑区的字号。
    pub(super) fn step_font_size_in(&mut self, terminal: bool, up: Option<bool>) {
        let pick = |fonts: ViewFonts| if terminal { fonts.terminal } else { fonts.code };
        let current = pick(ViewFonts::of(&self.config));
        let next = up.map(|up| step(current, up, Config::EDITOR_SIZE_RANGE));
        if next == Some(current) {
            let size = current.to_string();
            self.flash(if terminal {
                t!("settings-terminal-font-size-limit", size = size)
            } else {
                t!("settings-font-size-limit", size = size)
            });
            return;
        }
        if terminal {
            self.config.terminal_size = next;
        } else {
            self.config.editor_size = next;
        }

        let size = pick(ViewFonts::of(&self.config)).to_string();
        self.apply_font_sizes();
        self.save_config();
        self.flash(if terminal {
            t!("settings-terminal-font-size", size = size)
        } else {
            t!("settings-font-size", size = size)
        });
    }

    /// 按档位（[`ZOOM_STEPS`]）放大或缩小界面（`up` 为 `true` 时放大），`up` 为 `None` 时还原为
    /// 100%。
    ///
    /// 配置文件中写了档位以外的值时，移到该方向上最近的档位。改动写回配置。
    pub(super) fn step_zoom(&mut self, up: Option<bool>) {
        let current = self.config.ui_zoom.unwrap_or(100);
        let next = match up {
            Some(true) => ZOOM_STEPS.into_iter().find(|&zoom| zoom > current),
            Some(false) => ZOOM_STEPS.into_iter().rev().find(|&zoom| zoom < current),
            None => Some(100),
        };
        let Some(next) = next else {
            self.flash(t!("settings-zoom-limit", zoom = current.to_string()));
            return;
        };
        self.set_zoom(next);
        self.flash(t!("settings-zoom", zoom = next.to_string()));
    }
}
