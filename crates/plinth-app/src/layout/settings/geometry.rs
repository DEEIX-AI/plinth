//! 设置卡片与原生设置窗口的几何排布、滚动条计算及点击命中。

use super::*;
use plinth_i18n::t;

/// 设置页滚动条的轨道：贴着滚动区域 `area`（正文或快捷键列表）的右边，宽 4，上下各让出 4。
pub fn settings_track(area: Rect) -> Rect {
    Rect::new(area.right() - 7.0, area.y + 4.0, 4.0, area.h - 8.0)
}

/// 设置页滚动条的滑块：`area` 为滚动区域，`scroll`、`max` 为滚动量和最大滚动量；内容放得下时
/// 返回 `None`。
///
/// 绘制、点击和拖动都用这份几何。滑块的长度和位置按轨道折算，滚到底时滑块到达轨道末端。
pub fn settings_thumb(area: Rect, scroll: f32, max: f32) -> Option<Rect> {
    if max <= 0.0 {
        return None;
    }
    let track = settings_track(area);
    let thumb = scrollbar_thumb(track, scroll, max + track.h)?;
    Some(Rect::new(track.x, thumb.y, track.w, thumb.h))
}

#[cfg(not(target_arch = "wasm32"))]
/// 扩展列表操作。索引仅用于本帧的点击，跨面板操作携带插件 ID。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginAction {
    Browse(crate::app::CatalogView),
    FilterInstalled(crate::app::CatalogView),
    Details,
    Readme(usize),
    Categories,
    SelectLocal(usize),
    SelectBackup(usize),
    SelectRelease(usize),
    PageMenu,
    ItemMenu(usize),
    Refresh,
    Search,
    ClearSearch,
    Preview(usize),
    /// 在编辑器中打开插件清单（`plugin.json`）。
    EditManifest(usize),
    /// 在编辑器中打开插件的主要样式或配置资源（主题、图标主题或样式覆盖层）。
    EditResource(usize),
    /// 一键应用该扩展提供的主题（双模式主题同时更新浅色与深色槽位）。
    ApplyTheme(usize),
    /// 一键应用该扩展提供的文件图标主题。
    ApplyIcons(usize),
    Reveal(usize),
    Download(usize),
    /// 选择新插件。
    Install,
    /// 选择同一 ID 的新版本。
    Update(usize),
    /// 移至备份。
    Remove(usize),
    /// 恢复备份。
    Restore(usize),
}

/// 设置浮层中可以单独悬停和点击的部件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPart {
    /// 标题后的预览入口。
    Preview(Setting),
    /// 预览内容拦截点击，避免触发下层的控件。
    PreviewBody,
    /// 右上角的关闭按钮。
    Close,
    /// 右上角「编辑 theme.toml」按钮（仅外观页且当前主题有源文件时显示）。
    EditActiveTheme,
    /// 分类栏顶部的搜索框。
    SearchField,
    /// 分类栏顶部搜索框中的清除按钮（`×`）。
    SearchClear,
    /// 分类栏中的一项。
    Page(SettingsPage),
    /// 分类栏项左侧的折叠箭头按钮（独立展开/收起，不切换当前页）。
    NavToggle(SettingsPage),
    /// 左侧折叠树中展开的子分组行。
    NavSection(SettingsPage, usize),
    /// The name on a search result opens its section.
    Result(Setting),
    /// 字体名、格式化命令的输入框。
    Field(Setting),
    /// 字体输入框右端的下拉按钮。
    FontMenu(Setting),
    /// 开关。
    Switch(Setting),
    /// 状态栏标题栏右侧的「恢复默认」按钮。
    StatusBarReset,
    /// 整行是按钮的一行，或点击后弹出菜单的值。
    Action(Setting),
    /// 点击后复制到剪贴板的值（版本号）。
    Copy(Setting),
    /// 点击后在浏览器中打开的链接。
    Link(Setting),
    /// 「快捷键」页的搜索框。
    KeySearch,
    /// 「快捷键」页搜索框中的清除按钮（`×`）。
    KeySearchClear,
    /// 搜索框右端的「录制按键」。
    Record,
    /// 「快捷键」页顶部「恢复全部默认」按钮（有自定义修改时才出现）。
    KeyResetAll,
    /// 「快捷键」页列表中的一行，参数是该行的命令：点击后原位录制新快捷键。
    KeyRow(keymap::Action),
    /// 录制时胶囊右侧的「×」清空按钮。
    KeyClear,
    /// 已修改的一行胶囊左侧的「恢复默认」。
    KeyReset(keymap::Action),
    /// 存在冲突或纯打字键警告时的「替换 / 保存」。
    KeySave,
    /// 存在冲突或纯打字键警告时的「取消」。
    KeyCancel,
    /// 毛玻璃透明度滑杆。
    SidebarTransparency,
    /// 排版刻度滑杆的拖动轨道。
    Slider(Setting),
    /// 数值的减号。
    Decrease(Setting),
    /// 数值的加号。
    Increase(Setting),
    /// 分段控件中的一段（按设置项和段序号标识）。
    Segment(Setting, usize),
    /// 顶部主题操作条：一键随机主题。
    ThemeMixShuffle,
    /// 顶部主题操作条：保存当前随机主题为本地主题。
    ThemeMixSave,
    /// 顶部主题操作条：还原到已选主题。
    ThemeMixReset,
    /// 点击主题色样或自定义色盘。
    Colorway(bool, themes::ColorwayAction),
    /// 「工作区」列表：点击行直接打开该工作区。
    SyncFolderOpen(usize),
    /// 「工作区」列表：重命名内置工作区。
    SyncFolderRename(usize),
    /// 「工作区」列表：切换置顶状态。
    SyncFolderPin(usize),
    /// 「工作区」列表：从列表移除（不删文件）。
    SyncFolderRemove(usize),
    /// 「扩展 (Beta)」页：切换第 `usize` 个 L0 扩展的启停状态。
    #[cfg(not(target_arch = "wasm32"))]
    ExtensionToggle(usize),
    /// 管理本机插件包。
    #[cfg(not(target_arch = "wasm32"))]
    Plugin(PluginAction),
    /// 字体二级页面顶部标题栏中的「< 槽位名」返回按钮。
    SubpageBack,
    /// 字体二级页面：恢复默认（跟随主题）。
    FontChainReset,
    /// 主题与排版页「排版」标题右侧的「恢复默认」按钮。
    TypographyReset,
    /// 编辑器页「源码与差异」标题右侧的「恢复默认」按钮。
    SourceDiffReset,
    /// 恢复动效总开关的系统偏好和各项默认值。
    MotionReset,
    /// 拖动已选字体，松开后应用新的优先顺序。
    FontChainDrag(usize),
    /// 字体二级页面：从降级链移除第 `usize` 项。
    FontChainRemove(usize),
    /// 字体二级页面：已安装字库搜索与自定义输入栏。
    FontCatalogSearch,
    /// 字体二级页面：清空已安装字库搜索框。
    FontCatalogSearchClear,
    FontSample,
    FontSampleClear,
    FontFacet(crate::app::settings::FontFacet),
    /// 字体二级页面：刷新本机已安装字库。
    FontImport,
    FontFilters,
    FontCatalogRefresh,
    FontTab(crate::app::settings::FontTab),
    FontPackageAction(usize),
    /// 字体二级页面：切换已安装字库筛选器。
    FontCatalogFilter(crate::app::settings::FontFilter),
    /// 字体二级页面：点击已安装字库中的第 `usize` 个字族。
    FontCatalogRow(usize),
    /// 主题工作室二级页面内的交互控件。
    ThemeStudio(crate::app::settings::ThemeStudioPart),
    /// 「关于」页中的按钮或卡片行。
    About(super::AboutAction),
}

/// 计算设置浮层布局所需的界面状态。
#[derive(Clone, Copy)]
pub struct SettingsView<'a> {
    /// 当前页。
    pub page: SettingsPage,
    /// 分类栏顶部搜索框中的文字；不为空白时正文换成搜索结果。
    pub query: &'a str,
    pub search_sections: &'a dyn Fn() -> Vec<(SettingsPage, Section)>,
    /// 「快捷键」页搜索框是否非空（决定是否显示清除钮）。
    pub keys_query_non_empty: bool,
    /// 是否存在用户自定义修改的快捷键（决定是否显示「恢复全部默认」按钮）。
    pub has_custom_shortcuts: bool,
    /// 分类栏中「终端」一项的显示比例（0 到 1，开关终端模块时渐变，见
    /// [`SettingsPage::listed`]）。
    pub terminal: f32,
    pub modules: Modules,
    pub show_image_folder: bool,
    pub image_upload: bool,
    pub host_expanded: bool,
    pub image_host: (crate::app::image_hosts::Provider, bool, bool),
    pub image_location: plinth_editor::paste::ImageLocation,
    pub image_override: bool,
    pub image_draft: bool,
    pub image_workspace: bool,
    /// 正在输入的设置项。仅选中一行时仍为 `None`。
    pub editing: Option<Setting>,
    /// 正文的滚动量（像素）。
    pub scroll: f32,
    /// 左侧分类栏子分组滚动量（像素）。
    pub nav_scroll: f32,
    /// 左侧分类栏中已展开子分组的页面位图。
    pub nav_expanded: u32,
    /// 卡片相对窗口中央的偏移（逻辑像素），见 [`settings_card`]。
    pub offset: (f32, f32),
    /// 随机主题当前是否处于未保存的实时预览状态。
    pub theme_mixer_active: bool,
    /// 仅在布局包含工作区卡片时组装列表，其他页面和搜索不访问目录。
    pub sync_folders: &'a dyn Fn() -> SyncFolderList,
    /// 若已进入字体二级页面，则为对应的字体设置项。
    pub font_subpage: Option<&'a crate::app::settings::FontSubpageState>,
    /// 从主题工作室进入字体二级页时的自定义标题（例如具体槽位名）。
    pub font_subpage_title: Option<&'a str>,
    /// 若已进入主题工作室二级页面，则为当前状态与活动主题。
    pub theme_studio: Option<(
        &'a crate::app::settings::ThemeStudioState,
        &'a std::sync::Arc<plinth_theme::Theme>,
    )>,
    /// 若已进入表单或预设管理类二级详情页面，则为对应的入口设置项。
    pub detail_subpage: Option<Setting>,
    /// 当前字体槽位的降级链长度。
    pub font_chain_len: usize,
    /// 已安装字库筛选后的下标列表。
    pub font_catalog_indices: &'a [usize],
    /// 当前状态栏显示模式（决定条件行是否显示）。
    pub status_bar_mode: plinth_config::StatusBarMode,
    /// 当前文件树显示范围（非「自定义」时折叠细分格式筛选行）。
    pub files_visibility: plinth_config::FileTreeVisibility,
    /// 当前正文字体是否原生支持偏细（350）字重。
    pub body_supports_light: bool,
    /// 当前主题密度解析后的标准控件高度（未设置或 `comfortable` 时为 `SETTINGS_CONTROL_H`）。
    pub control_height: f32,
    /// 「关于」页顶部「检查更新」链接文案（不支持应用内更新时为 `None`）。
    pub about_update_label: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsHeading {
    pub rect: Rect,
    pub title: String,
    pub beta: bool,
}

/// 设置浮层的整套几何。
///
/// 绘制、悬停和点击都从这里取位置，保证三者一致。
///
/// 卡片在整个窗口中居中（它覆盖侧栏和编辑区），大小固定，换页时不变化；窗口放不下时缩小到窗口以内。
/// 左侧是分类栏，右侧上方是标题和关闭按钮，下方是这一页的各组设置项，放不下时滚动。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SettingsLayout {
    /// 设置卡片。
    pub card: Rect,
    /// 左侧的分类栏。
    pub nav: Rect,
    /// 分类栏顶部的搜索框。
    pub search: Rect,
    /// 搜索框内的清除（`×`）按钮（有输入时才显示）。
    pub search_clear: Option<Rect>,
    /// 分类栏中的每一项及其位置。
    pub pages: Vec<(SettingsPage, Rect)>,
    /// 左侧折叠树中已展开的子分组行：`(所属页, 分组索引, 标题, 矩形)`。
    pub nav_sections: Vec<(SettingsPage, usize, String, Rect)>,
    /// 左侧分类栏列表裁剪区域（搜索框以下）。
    pub nav_list_clip: Rect,
    /// 左侧分类栏内容总高度（用于独立滚动）。
    pub nav_content_h: f32,
    /// 当前页右侧各带标题分组相对 `body.y` 的未滚动 Y 偏移量。
    pub heading_offsets: Vec<f32>,
    /// 哪些页具有可折叠的多分组（用于绘制折叠箭头）。
    pub collapsible_pages: Vec<SettingsPage>,
    pub nav_row_height: f32,
    /// 正在显示的页。
    pub page: SettingsPage,
    /// 是否在显示搜索结果（搜索框不为空白）：此时正文是 [`search_sections`] 的各组，分类栏中
    /// 不标出当前页。
    pub searching: bool,
    /// 右侧顶部：「设置 › 外观」和关闭按钮。
    pub header: Rect,
    /// 右上角「编辑 theme.toml」按钮。
    pub edit_theme: Option<Rect>,
    /// 扩展页右上角「手动安装…」按钮。
    #[cfg(not(target_arch = "wasm32"))]
    pub ext_install: Option<Rect>,
    /// 标题栏过窄时，搜索框自动移到工具栏。
    pub ext_search: Option<Rect>,
    /// 关闭按钮。
    pub close: Rect,
    /// 标题下方可以滚动的区域。
    pub body: Rect,
    /// 「快捷键」页顶部的固定控件。
    pub keys_header: KeysHeader,
    /// 每组的底色区域。
    pub groups: Vec<Rect>,
    /// 组上方的标题：标题所在行的位置和标题文字。
    pub headings: Vec<SettingsHeading>,
    /// 徽标宽度和标题右侧的间隔，侧栏和分组标题共用。
    pub beta_space: f32,
    /// 组内行与行之间的细线。
    pub separators: Vec<Rect>,
    /// 各设置行。
    pub rows: Vec<SettingRow>,
    /// 各分段控件中每一段的矩形，顺序与 `Setting::segmented_labels` 一致。
    pub segments: Vec<(Setting, Vec<Rect>)>,
    /// 主题与排版页「主题」顶栏操作按钮的布局。
    pub theme_bar: themes::ThemeBarLayout,
    pub(crate) colorways: [Option<themes::ColorwayParts>; 2],
    /// 主题与排版页「排版」标题右侧的「恢复默认」按钮。
    pub typography_reset: Option<Rect>,
    /// 编辑器页「源码与差异」标题右侧的「恢复默认」按钮。
    pub source_diff_reset: Option<Rect>,
    /// 动效分组的恢复默认按钮。
    pub motion_reset: Option<Rect>,
    /// 界面与动效页「状态栏」标题右侧的「恢复默认」按钮。
    pub status_bar_reset: Option<Rect>,
    /// 「同步」页常用文件夹列表卡片的布局。
    pub sync_folders: SyncFoldersLayout,
    /// 若处于字体二级页面，则为对应的字体设置项。
    pub font_subpage: Option<Setting>,
    /// 是否处于主题工作室二级页面。
    pub theme_studio: bool,
    /// 若处于通用表单或预设管理类二级详情页面，则为对应的入口设置项。
    pub detail_subpage: Option<Setting>,
    /// 标题栏中可点击的「← 主题与排版」返回按钮区域。
    pub subpage_back: Option<Rect>,
    /// 二级详情页顶部标题覆盖文字。
    pub subpage_title: Option<String>,
    /// 字体二级页面正文的完整几何。
    pub font_subpage_layout: Option<super::fonts::FontSubpageLayout>,
    /// 主题工作室二级页面正文的完整几何。
    pub theme_studio_layout: Option<super::theme_studio::ThemeStudioLayout>,
    /// 「关于」页双卡片布局的完整几何。
    pub about_layout: Option<super::AboutLayout>,
    /// 内容的总高度（像素），用于计算最大滚动量。
    pub content_h: f32,
}

/// 一行设置：名称在左，控件靠右。
///
/// `row` 是整行，选中时的圆角底色铺满整行。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingRow {
    /// 这一行对应的设置项。
    pub setting: Setting,
    /// 整行的矩形。
    pub row: Rect,
    /// 标题和说明的可用区域，窄窗下可位于控件上方。
    pub text: Rect,
    /// 控件的矩形。
    pub control: Rect,
    /// 预览入口的绘制与点击区域。
    pub preview: Option<Rect>,
    /// 只有多行分组的末项在两侧都能放下预览时优先向下展开。
    pub(super) prefer_preview_below: bool,
}

/// 要测量的设置页文字，包括当前选中的下拉值和按钮文字。
pub(crate) enum SettingsMeasure<'a> {
    SmallText(&'a str),
    UiText(&'a str),
    Title(&'a str),
    PageTitle(&'a str),
    SubpageTitle(&'a str),
    Popup(Setting),
    Button(Setting),
}

/// Keep the field and native picker on one line with separate keyboard stops.
/// The hint spans both controls so longer validation errors have room.
fn image_folder_controls(
    mut row: Rect,
    control_h: f32,
    rows: &mut Vec<SettingRow>,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> f32 {
    let left = row.x + SETTINGS_INSET + 23.;
    let width = (row.right() - SETTINGS_INSET - left).max(0.);
    let height = control_h + 34.;
    row.h = height;
    let mut button = control_rect(Setting::ImageBrowse, row, false, control_h, measure);
    let mut field = Rect::new(left, row.y + 2., width, control_h);
    let hint = Rect::new(left, field.bottom() + 3., width, 22.);
    if !cfg!(target_arch = "wasm32") {
        button.w = button.w.min(width * 0.54);
        button.x = left + width - button.w;
        button.y = field.y;
        field.w = (button.x - left - 8.).max(0.);
        row.w = (button.x - row.x - 4.).max(0.);
    }
    rows.push(SettingRow {
        setting: Setting::ImageFolder,
        row,
        text: hint,
        control: field,
        preview: None,
        prefer_preview_below: false,
    });
    if !cfg!(target_arch = "wasm32") {
        rows.push(SettingRow {
            setting: Setting::ImageBrowse,
            row: button,
            text: button,
            control: button,
            preview: None,
            prefer_preview_below: false,
        });
    }
    height
}

impl SettingsLayout {
    pub(crate) fn header_is_beta(&self) -> bool {
        !self.searching
            && (self.page.is_beta()
                || self.font_subpage.is_some()
                || self.detail_subpage == Some(Setting::ExportPresetsManager)
                || {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.detail_subpage
                            == Some(Setting::Desktop(super::DesktopSetting::ThemeFiles))
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        false
                    }
                })
    }

    /// 计算设置浮层的几何。
    ///
    /// `window` 是窗口矩形，`view` 是当前的界面状态，`measure` 返回文字的宽度（逻辑像素）。
    pub fn compute(
        window: Rect,
        view: &SettingsView<'_>,
        measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
    ) -> Self {
        Self::compute_at(settings_card(window, view.offset), view, measure, None)
    }

    /// Lay out the native settings window without a card margin or a second close button.
    pub(crate) fn compute_window(
        window: Rect,
        chrome: f32,
        view: &SettingsView<'_>,
        measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
    ) -> Self {
        Self::compute_at(window, view, measure, Some(chrome))
    }

    fn compute_at(
        card: Rect,
        view: &SettingsView<'_>,
        measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
        chrome: Option<f32>,
    ) -> Self {
        let &SettingsView {
            page,
            query,
            keys_query_non_empty,
            has_custom_shortcuts,
            modules,
            scroll,
            font_subpage,
            font_subpage_title,
            theme_studio,
            detail_subpage,
            font_chain_len,
            font_catalog_indices,
            about_update_label,
            ..
        } = view;
        let searching = !query.trim().is_empty();
        let standalone = chrome.is_some();

        // 按树形箭头、内边距和标题位置预留宽度。
        let beta_space =
            measure(SettingsMeasure::SmallText(t!("settings-badge-beta"))).ceil() + 20.0;
        let nav_layout = compute_nav(card, chrome, view, beta_space, measure);
        let top = card.y + chrome.unwrap_or_default().min(card.h);

        let right = Rect::new(
            nav_layout.nav.right(),
            top,
            (card.w - nav_layout.nav.w).max(0.0),
            card.bottom() - top,
        );
        let header = Rect::new(right.x, right.y, right.w, SETTINGS_HEADER.min(right.h));
        let close = if chrome.is_some() {
            Rect::default()
        } else {
            Rect::new(
                header.right() - 12.0 - BUTTON,
                header.y + (header.h - BUTTON) / 2.0,
                BUTTON,
                BUTTON,
            )
        };
        let body = Rect::new(
            right.x,
            header.bottom(),
            right.w,
            (right.bottom() - header.bottom()).max(0.0),
        );
        let keys_header = if page == SettingsPage::Keys {
            let reset_all_w = has_custom_shortcuts
                .then(|| measure(SettingsMeasure::SmallText(t!("settings-keys-reset-all"))));
            KeysLayout::header(
                body,
                super::keys::KeysHeaderOptions {
                    standalone,
                    has_query: keys_query_non_empty,
                    reset_all_text_w: reset_all_w,
                },
            )
        } else {
            KeysLayout::header(
                body,
                super::keys::KeysHeaderOptions {
                    standalone,
                    has_query: false,
                    reset_all_text_w: None,
                },
            )
        };

        let active_font_subpage = (!searching && page == SettingsPage::Appearance)
            .then_some(font_subpage)
            .flatten()
            .filter(|s| s.setting.opens_font_subpage());
        let active_theme_studio =
            (!searching && page == SettingsPage::Appearance && active_font_subpage.is_none())
                .then_some(theme_studio)
                .flatten();
        let active_detail_subpage = (!searching
            && page != SettingsPage::Keys
            && active_font_subpage.is_none()
            && active_theme_studio.is_none())
        .then_some(detail_subpage)
        .flatten()
        .filter(|s| super::pages::detail_subpage_roots().contains(&(*s, page)));
        let subpage_title = if active_font_subpage.is_some() {
            font_subpage_title.map(str::to_owned)
        } else if active_theme_studio.is_some_and(|(s, _)| s.source_copy) {
            Some(t!("settings-theme-edit-file-btn").to_owned())
        } else {
            None
        };
        let subpage_back = active_font_subpage
            .map(|s| s.setting)
            .or(active_theme_studio.map(|_| Setting::ThemeStudio))
            .or(active_detail_subpage)
            .map(|sub_setting| {
                let title = subpage_title
                    .as_deref()
                    .unwrap_or_else(|| sub_setting.label());
                let back_w = measure(SettingsMeasure::SubpageTitle(title)).ceil() + 32.0;
                let back_h = 30.0_f32.min((header.h - 8.0).max(20.0));
                Rect::new(
                    header.x + SETTINGS_PAD - 6.0,
                    header.y + (header.h - back_h) / 2.0,
                    back_w,
                    back_h,
                )
            });
        let font_subpage_layout = active_font_subpage.map(|state| {
            super::fonts::FontSubpageLayout::compute(
                body,
                state,
                font_chain_len,
                font_catalog_indices,
                scroll,
                |text| measure(SettingsMeasure::SmallText(text)),
            )
        });
        let theme_studio_layout = active_theme_studio.map(|(studio, active_theme)| {
            super::theme_studio::ThemeStudioLayout::compute(
                body,
                studio,
                active_theme,
                scroll,
                measure,
            )
        });
        let about_layout = (!searching
            && page == SettingsPage::About
            && font_subpage_layout.is_none()
            && theme_studio_layout.is_none())
        .then(|| super::AboutLayout::compute(body, scroll, about_update_label, view, measure));

        let sections = if font_subpage_layout.is_some()
            || theme_studio_layout.is_some()
            || about_layout.is_some()
        {
            Vec::new()
        } else if let Some(sub) = active_detail_subpage {
            visible_subpage_sections(sub, view)
                .into_iter()
                .map(|section| (page, section))
                .collect()
        } else if searching {
            (view.search_sections)()
        } else {
            page.visible_sections(modules)
                .into_iter()
                .map(|section| (page, section))
                .collect()
        };
        let (source_diff_reset, motion_reset, status_bar_reset) = compute_subpage_header_resets(
            active_detail_subpage,
            subpage_back,
            header,
            close,
            standalone,
            measure,
        );
        let body_layout = compute_sections_body(
            body,
            view,
            sections,
            active_detail_subpage,
            beta_space,
            measure,
        );

        #[cfg(target_arch = "wasm32")]
        let managing_themes = false;
        #[cfg(not(target_arch = "wasm32"))]
        let managing_themes =
            active_detail_subpage == Some(Setting::Desktop(super::DesktopSetting::ThemeFiles));
        let edit_theme = if managing_themes
            && modules.editable_theme
            && font_subpage_layout.is_none()
            && theme_studio_layout.is_none()
        {
            let right_edge = if standalone {
                header.right() - SETTINGS_PAD
            } else {
                close.x - 10.0
            };
            let title_w = measure(SettingsMeasure::PageTitle(page.title())).ceil()
                + if page.is_beta() { beta_space } else { 0.0 };
            let min_x = header.x + SETTINGS_PAD + title_w + 18.0;
            let btn_h = 26.0_f32.min((header.h - 10.0).max(20.0));
            let btn_y = header.y + (header.h - btn_h) / 2.0;
            let min_x = subpage_back.map_or(min_x, |r| r.right() + beta_space + 18.);
            let th_w = (measure(SettingsMeasure::SmallText(t!(
                "settings-theme-edit-file-btn"
            ))) + 18.0)
                .ceil();
            (right_edge - th_w >= min_x).then(|| Rect::new(right_edge - th_w, btn_y, th_w, btn_h))
        } else {
            None
        };

        #[cfg(not(target_arch = "wasm32"))]
        let (ext_install, ext_search) = if !searching
            && subpage_back.is_none()
            && page == SettingsPage::Extensions
            && modules.extensions
        {
            let right_edge = if standalone {
                header.right() - SETTINGS_PAD
            } else {
                close.x - 10.0
            };
            let title_w = measure(SettingsMeasure::PageTitle(page.title())).ceil()
                + if page.is_beta() { beta_space } else { 0.0 };
            let min_x = header.x + SETTINGS_PAD + title_w + 18.0;
            let btn_h = 26.0_f32.min((header.h - 10.0).max(20.0));
            let btn_y = header.y + (header.h - btn_h) / 2.0;
            let install_w = (measure(SettingsMeasure::SmallText(t!("plugin-add"))) + 32.).ceil();
            let install_rect = (right_edge - install_w >= min_x)
                .then(|| Rect::new(right_edge - install_w, btn_y, install_w, btn_h));
            let end = install_rect.map_or(right_edge, |r| r.x - 8.);
            let width = (end - min_x).min(240.);
            let search = (width >= 120.).then(|| Rect::new(end - width, btn_y, width, btn_h));
            (install_rect, search)
        } else {
            (None, None)
        };
        #[cfg(target_arch = "wasm32")]
        let ext_search = None;

        let natural_content_h =
            body_layout.y_end + super::super::drawn_scroll(scroll) - body.y + SETTINGS_BOTTOM;
        let bottom_spacer = if !searching
            && active_detail_subpage.is_none()
            && font_subpage_layout.is_none()
            && theme_studio_layout.is_none()
            && body_layout.heading_offsets.len() >= 2
        {
            body_layout.heading_offsets.last().map_or(0.0, |&last_off| {
                (last_off + body.h - natural_content_h).max(0.0)
            })
        } else {
            0.0
        };
        let content_h = natural_content_h + bottom_spacer;

        SettingsLayout {
            card,
            nav: nav_layout.nav,
            search: nav_layout.search,
            search_clear: nav_layout.search_clear,
            pages: nav_layout.pages,
            nav_sections: nav_layout.nav_sections,
            nav_list_clip: nav_layout.nav_list_clip,
            nav_content_h: nav_layout.nav_content_h,
            heading_offsets: body_layout.heading_offsets,
            collapsible_pages: nav_layout.collapsible_pages,
            nav_row_height: nav_layout.nav_row_height,
            page,
            searching,
            header,
            edit_theme,
            #[cfg(not(target_arch = "wasm32"))]
            ext_install,
            ext_search,
            close,
            body,
            keys_header,
            groups: body_layout.groups,
            headings: body_layout.headings,
            beta_space,
            separators: body_layout.separators,
            rows: body_layout.rows,
            segments: body_layout.segments,
            theme_bar: body_layout.theme_bar,
            colorways: body_layout.colorways,
            typography_reset: body_layout.typography_reset,
            source_diff_reset,
            motion_reset,
            status_bar_reset,
            sync_folders: body_layout.sync_folders,
            font_subpage: active_font_subpage.map(|s| s.setting),
            theme_studio: active_theme_studio.is_some(),
            detail_subpage: active_detail_subpage,
            subpage_back,
            subpage_title,
            font_subpage_layout,
            theme_studio_layout,
            about_layout,
            content_h,
        }
    }

    /// 返回当前滚动位置对应的左侧展开子分组索引，标题进入视口顶部 24px 内即高亮。
    pub fn active_nav_section(&self, scroll: f32) -> Option<usize> {
        if self.searching || self.subpage_back.is_some() || self.heading_offsets.is_empty() {
            return None;
        }
        let probe = super::super::drawn_scroll(scroll) + 24.0;
        let idx = self
            .heading_offsets
            .iter()
            .rposition(|&off| off <= probe)
            .unwrap_or(0);
        Some(idx)
    }

    /// 返回左侧分类栏的最大纵向滚动量（逻辑像素）。
    pub fn nav_max_scroll(&self) -> f32 {
        (self.nav_content_h - self.nav_list_clip.h).max(0.0)
    }

    /// 返回 `setting` 所在的行；没有时返回 `None`。
    pub fn row(&self, setting: Setting) -> Option<&SettingRow> {
        self.rows.iter().find(|r| r.setting == setting)
    }

    /// 返回分段控件 `setting` 各段的矩形列表。
    pub fn segment_rects(&self, setting: Setting) -> Option<&[Rect]> {
        self.segments
            .iter()
            .find(|(s, _)| *s == setting)
            .map(|(_, rects)| rects.as_slice())
    }

    /// 返回正文的最大滚动量（像素）。
    pub fn max_scroll(&self) -> f32 {
        if let Some(sub) = &self.font_subpage_layout {
            return sub.max_scroll();
        }
        if let Some(sub) = &self.theme_studio_layout {
            return sub.max_scroll();
        }
        if let Some(about) = &self.about_layout {
            return about.max_scroll();
        }
        (self.content_h - self.body.h).max(0.0)
    }

    /// 卡片顶部与标题行同高的一条，横跨两栏：其中没有部件的地方可以拖动卡片。
    pub fn title_strip(&self) -> Rect {
        Rect::new(self.card.x, self.card.y, self.card.w, self.header.h)
    }

    /// 返回 `(x, y)` 处可点击的部件；落在控件之外时返回 `None`。
    #[cfg(not(target_arch = "wasm32"))]
    fn desktop_header_part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if self.ext_install.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::Plugin(PluginAction::PageMenu));
        }
        None
    }

    pub fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if self.close.contains(x, y) {
            return Some(SettingsPart::Close);
        }
        if self.edit_theme.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::EditActiveTheme);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(part) = self.desktop_header_part_at(x, y) {
            return Some(part);
        }
        if self.subpage_back.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::SubpageBack);
        }
        if self.motion_reset.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::MotionReset);
        }
        if self.source_diff_reset.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::SourceDiffReset);
        }
        if self.status_bar_reset.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::StatusBarReset);
        }
        if self.search_clear.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::SearchClear);
        }
        if self.search.contains(x, y) {
            return Some(SettingsPart::SearchField);
        }

        if self.nav_list_clip.contains(x, y) {
            if let Some(&(page, idx, _, _)) = self
                .nav_sections
                .iter()
                .find(|(_, _, _, r)| r.contains(x, y))
            {
                return Some(SettingsPart::NavSection(page, idx));
            }
            if let Some(&(page, row)) = self.pages.iter().find(|(_, r)| r.contains(x, y)) {
                if self.collapsible_pages.contains(&page) && x >= row.right() - 22.0 {
                    return Some(SettingsPart::NavToggle(page));
                }
                return Some(SettingsPart::Page(page));
            }
        }

        if !self.body.contains(x, y) {
            return None;
        }
        if let Some(sub) = &self.font_subpage_layout {
            return sub.part_at(x, y);
        }
        if let Some(sub) = &self.theme_studio_layout {
            return sub.part_at(x, y);
        }
        if self.about_layout.is_some() {
            return None;
        }

        if self.typography_reset.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::TypographyReset);
        }

        let bar = &self.theme_bar;
        if bar.shuffle.contains(x, y) {
            return Some(SettingsPart::ThemeMixShuffle);
        }
        if bar.save.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::ThemeMixSave);
        }
        if bar.reset.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::ThemeMixReset);
        }
        for row in &self.sync_folders.rows {
            let i = row.index;
            if row.rename.contains(x, y) {
                return Some(SettingsPart::SyncFolderRename(i));
            }
            if row.pin.contains(x, y) {
                return Some(SettingsPart::SyncFolderPin(i));
            }
            if row.remove.contains(x, y) {
                return Some(SettingsPart::SyncFolderRemove(i));
            }
            if row.row.contains(x, y) {
                return Some(SettingsPart::SyncFolderOpen(i));
            }
        }

        let row = self.rows.iter().find(|r| r.row.contains(x, y))?;
        if row.preview.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::Preview(row.setting));
        }
        if self.searching
            && (row.setting.detail_parent().is_some()
                || !row.control.contains(x, y)
                || row.setting == Setting::KeySearch)
        {
            return Some(SettingsPart::Result(row.setting));
        }
        if !row.control.contains(x, y) && !row.setting.opens_detail_subpage() {
            return None;
        }

        if let Setting::ThemePalette { dark } = row.setting {
            return self.colorways[dark as usize]?
                .at(x, y)
                .map(|action| SettingsPart::Colorway(dark, action));
        }
        match row.setting.control() {
            SettingControl::Font if font_menu_button(row.control).contains(x, y) => {
                Some(SettingsPart::FontMenu(row.setting))
            }
            SettingControl::Font | SettingControl::Text | SettingControl::Command => {
                Some(SettingsPart::Field(row.setting))
            }
            SettingControl::Switch => Some(SettingsPart::Switch(row.setting)),
            SettingControl::Choice | SettingControl::Button => {
                Some(SettingsPart::Action(row.setting))
            }
            SettingControl::Slider => {
                if row.setting == Setting::SidebarTransparency {
                    Some(SettingsPart::SidebarTransparency)
                } else {
                    let parts = SliderParts::with_value(row.control);
                    if row.setting.stepper_editable() && parts.value.contains(x, y) {
                        Some(SettingsPart::Field(row.setting))
                    } else if x < parts.value.x
                        || (!row.setting.stepper_editable() && row.control.contains(x, y))
                    {
                        Some(SettingsPart::Slider(row.setting))
                    } else {
                        None
                    }
                }
            }
            SettingControl::Stepper => {
                let parts = stepper_parts(row.control);
                if parts.minus.contains(x, y) {
                    Some(SettingsPart::Decrease(row.setting))
                } else if parts.plus.contains(x, y) {
                    Some(SettingsPart::Increase(row.setting))
                } else if row.setting.stepper_editable() && parts.value.contains(x, y) {
                    Some(SettingsPart::Field(row.setting))
                } else {
                    None
                }
            }
            SettingControl::Segmented => self
                .segment_rects(row.setting)
                .and_then(|segs| segs.iter().position(|r| r.contains(x, y)))
                .map(|i| SettingsPart::Segment(row.setting, i)),
            SettingControl::CopyValue => Some(SettingsPart::Copy(row.setting)),
            SettingControl::Link => Some(SettingsPart::Link(row.setting)),
            SettingControl::Search => None,
        }
    }
}

/// 返回宽 `width` 的组里一行的高度。
///
/// 有说明的行按说明折成的行数加高（见 [`description_lines`]）。
///
/// `measure` 量说明文字的宽度。
fn row_height(
    setting: Setting,
    room: f32,
    extensions_enabled: bool,
    measure: &mut dyn FnMut(&str) -> f32,
) -> f32 {
    match setting.description(extensions_enabled) {
        Some(text) => {
            let lines = description_lines(setting, text, room, measure).len();
            SETTINGS_ROW_TALL + lines.saturating_sub(1) as f32 * SETTINGS_DESC_LINE
        }
        None => SETTINGS_ROW,
    }
}

/// 返回一行中说明文字可用的宽度（逻辑像素）：从名称的左缘到控件左侧，留出 16 的间隔。
pub fn description_room(row: Rect, control: Rect) -> f32 {
    (control.x - row.x - SETTINGS_INSET - 16.0).max(0.0)
}

/// 把 `setting` 的说明 `text` 按宽度 `room` 折成多行，最多 [`SETTINGS_DESC_LINES`] 行；
/// 放不下时最后一行是剩下的全部文字，由绘制时在末尾截短。
///
/// 「软件更新」一行下方是单行的更新状态，不折行。
pub fn description_lines<'a>(
    setting: Setting,
    text: &'a str,
    room: f32,
    measure: &mut dyn FnMut(&str) -> f32,
) -> Vec<&'a str> {
    if setting == Setting::Updates {
        return vec![text];
    }
    let mut lines = crate::layout::wrap_text(text, room, measure);
    if lines.len() > SETTINGS_DESC_LINES {
        // 各行都是 `text` 的子串：最后一行从它在 `text` 中的位置一直取到末尾。
        let start = lines[SETTINGS_DESC_LINES - 1].as_ptr() as usize - text.as_ptr() as usize;
        lines.truncate(SETTINGS_DESC_LINES - 1);
        lines.push(&text[start..]);
    }
    lines
}

struct NavLayout {
    nav: Rect,
    search: Rect,
    search_clear: Option<Rect>,
    pages: Vec<(SettingsPage, Rect)>,
    nav_sections: Vec<(SettingsPage, usize, String, Rect)>,
    nav_list_clip: Rect,
    nav_content_h: f32,
    collapsible_pages: Vec<SettingsPage>,
    nav_row_height: f32,
}

fn compute_nav(
    card: Rect,
    chrome: Option<f32>,
    view: &SettingsView<'_>,
    beta_space: f32,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> NavLayout {
    let searching = !view.query.trim().is_empty();
    let nav_w = SettingsPage::listed(view.modules)
        .map(|p| {
            let badge = if p.is_beta() { beta_space } else { 0.0 };
            let section_titles: Vec<&str> = if matches!(
                p,
                SettingsPage::Keys | SettingsPage::Extensions | SettingsPage::About
            ) {
                Vec::new()
            } else {
                p.visible_sections(view.modules)
                    .into_iter()
                    .filter_map(|s| s.title)
                    .collect()
            };
            let collapsible = section_titles.len() >= 2;
            let chevron = if collapsible { 18.0 } else { 0.0 };
            let page_w =
                measure(SettingsMeasure::Title(p.title())).ceil() + 16.0 + 36.0 + badge + chevron;
            if collapsible {
                section_titles
                    .into_iter()
                    .map(|t| measure(SettingsMeasure::UiText(t)).ceil() + 34.0 + 16.0 + 2.0)
                    .fold(page_w, f32::max)
            } else {
                page_w
            }
        })
        .fold(SETTINGS_NAV_W, f32::max);
    let nav = Rect::new(card.x, card.y, nav_w.min(card.w * 0.38), card.h);
    let top = card.y + chrome.unwrap_or_default().min(card.h);
    // 搜索框与右侧标题行垂直居中对齐，各页列在其下。
    let search = Rect::new(
        nav.x + 8.0,
        top + (SETTINGS_HEADER - SETTINGS_CONTROL_H) / 2.0,
        (nav.w - 16.0).max(0.0),
        SETTINGS_CONTROL_H,
    );
    let search_clear =
        (!view.query.is_empty()).then(|| search_clear_button(search, search.right()));
    let nav_top = search.bottom() + 8.0;
    let nav_list_clip = Rect::new(
        nav.x,
        nav_top,
        nav.w,
        (nav.bottom() - nav_top - 6.0).max(0.0),
    );
    let nav_row_height = SETTINGS_NAV_ROW;
    let nav_sub_height = SETTINGS_NAV_ROW;
    let mut collapsible_pages = Vec::new();
    let mut nav_sections = Vec::new();
    let mut pages = Vec::new();
    let mut ny = nav_top;
    for p in SettingsPage::ALL
        .into_iter()
        .filter(|p| p.available_in_build())
    {
        let share = match p {
            SettingsPage::Terminal => view.terminal,
            _ => 1.0,
        };
        let h = nav_row_height * share;
        let row = Rect::new(nav.x + 8.0, ny, (nav.w - 16.0).max(0.0), h);
        ny += (nav_row_height + 1.0) * share;
        if h <= 0.0 {
            continue;
        }
        let section_titles: Vec<String> = if matches!(
            p,
            SettingsPage::Keys | SettingsPage::Extensions | SettingsPage::About
        ) {
            Vec::new()
        } else {
            p.visible_sections(view.modules)
                .into_iter()
                .filter_map(|s| s.title.map(str::to_owned))
                .collect()
        };
        if section_titles.len() >= 2 {
            collapsible_pages.push(p);
        }
        pages.push((p, row));
        if !searching
            && (view.nav_expanded & (1u32 << (p as u32))) != 0
            && section_titles.len() >= 2
        {
            for (si, title) in section_titles.into_iter().enumerate() {
                let srow = Rect::new(nav.x + 8.0, ny, (nav.w - 16.0).max(0.0), nav_sub_height);
                nav_sections.push((p, si, title, srow));
                ny += nav_sub_height + 1.0;
            }
        }
    }
    let nav_content_h = (ny - nav_top + 6.0).max(0.0);
    let drawn_nav = super::super::drawn_scroll(view.nav_scroll)
        .clamp(0.0, (nav_content_h - nav_list_clip.h).max(0.0));
    for (_, row) in &mut pages {
        row.y -= drawn_nav;
    }
    for (_, _, _, srow) in &mut nav_sections {
        srow.y -= drawn_nav;
    }
    NavLayout {
        nav,
        search,
        search_clear,
        pages,
        nav_sections,
        nav_list_clip,
        nav_content_h,
        collapsible_pages,
        nav_row_height,
    }
}

struct BodyLayout {
    groups: Vec<Rect>,
    headings: Vec<SettingsHeading>,
    heading_offsets: Vec<f32>,
    separators: Vec<Rect>,
    rows: Vec<SettingRow>,
    segments: Vec<(Setting, Vec<Rect>)>,
    theme_bar: themes::ThemeBarLayout,
    colorways: [Option<themes::ColorwayParts>; 2],
    typography_reset: Option<Rect>,
    sync_folders: SyncFoldersLayout,
    y_end: f32,
}

fn compute_subpage_header_resets(
    active_detail_subpage: Option<Setting>,
    subpage_back: Option<Rect>,
    header: Rect,
    close: Rect,
    standalone: bool,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> (Option<Rect>, Option<Rect>, Option<Rect>) {
    let (mut source_diff_reset, mut motion_reset, mut status_bar_reset) = (None, None, None);
    let (Some(sub), Some(back)) = (active_detail_subpage, subpage_back) else {
        return (None, None, None);
    };
    let (slot, label) = match sub {
        Setting::SourceDiffSettings => (&mut source_diff_reset, t!("settings-source-diff-reset")),
        Setting::MotionSettings => (&mut motion_reset, t!("settings-motion-reset")),
        Setting::StatusBarSettings => (&mut status_bar_reset, t!("settings-status-bar-reset")),
        _ => return (None, None, None),
    };
    let reset_w = (measure(SettingsMeasure::SmallText(label)) + 16.0).round();
    // `widgets::reset_link` 内部文字右端距 `rect.right()` 有 8px 内边距，独立窗口向右补 8px
    // 使文字与下方卡片右边缘对齐。
    let right_edge = if standalone {
        header.right() - SETTINGS_PAD + 8.0
    } else {
        close.x - 4.0
    };
    let min_x = back.right() + 12.0;
    if right_edge - reset_w >= min_x {
        *slot = Some(Rect::new(
            right_edge - reset_w,
            header.y + (header.h - SETTINGS_TITLE) * 0.5,
            reset_w,
            SETTINGS_TITLE,
        ));
    }
    (source_diff_reset, motion_reset, status_bar_reset)
}

fn compute_sections_body(
    body: Rect,
    view: &SettingsView<'_>,
    sections: Vec<(SettingsPage, super::pages::Section)>,
    active_detail_subpage: Option<Setting>,
    beta_space: f32,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> BodyLayout {
    let searching = !view.query.trim().is_empty();
    let (x, group_w) = (
        body.x + SETTINGS_PAD,
        (body.w - SETTINGS_PAD * 2.0).max(0.0),
    );
    let drawn = super::super::drawn_scroll(view.scroll);
    let mut y = body.y - drawn;
    let mut groups = Vec::new();
    let mut headings = Vec::new();
    let mut heading_offsets = Vec::new();
    let mut separators = Vec::new();
    let mut rows = Vec::new();
    let mut segments = Vec::new();
    let mut theme_bar = themes::ThemeBarLayout::default();
    let mut colorways = [None; 2];
    let mut typography_reset = None;
    #[cfg_attr(
        target_arch = "wasm32",
        allow(unused_mut, reason = "mutated on desktop targets, unchanged on wasm32")
    )]
    let mut sync_folders = SyncFoldersLayout::default();

    for (i, (source, section)) in sections.into_iter().enumerate() {
        if i > 0 {
            y += SETTINGS_GROUP_GAP;
        }
        let heading = match (searching, section.title) {
            (true, Some(title)) => Some(format!("{} › {title}", source.title())),
            (true, None) => Some(source.title().to_owned()),
            (false, title) => title.map(str::to_owned),
        };
        if let Some(title) = heading {
            let reset = if !searching && section.items.contains(&Setting::MarkdownFontSize) {
                Some((&mut typography_reset, t!("settings-typography-reset")))
            } else {
                None
            };
            let title_w = if let Some((slot, label)) = reset {
                let reset_w = (measure(SettingsMeasure::SmallText(label)) + 16.0).round();
                let rect = Rect::new(
                    x + group_w - SETTINGS_INSET - reset_w + 8.0,
                    y,
                    reset_w,
                    SETTINGS_TITLE,
                );
                *slot = Some(rect);
                (rect.x - (x + SETTINGS_INSET) - 8.0).max(0.0)
            } else {
                (group_w - SETTINGS_INSET).max(0.0)
            };
            // 搜索结果没有单独的页标题，徽标随来源分组显示。
            let beta = section.beta || (searching && source.is_beta());
            let text_w = if beta {
                (title_w - beta_space).max(0.0)
            } else {
                title_w
            };
            if !searching {
                heading_offsets.push((y + drawn - body.y).max(0.0));
            }
            headings.push(SettingsHeading {
                rect: Rect::new(x + SETTINGS_INSET, y, text_w, SETTINGS_TITLE),
                title,
                beta,
            });
            y += SETTINGS_TITLE;
        }
        let mut items = section.items;
        if active_detail_subpage == Some(Setting::ImageLocation) {
            items.retain(|s| match s {
                Setting::ImageScope => view.image_workspace,
                Setting::ImageWorkspaceOverride => view.image_draft,
                Setting::ImageFolder | Setting::ImageBrowse => false,
                _ => true,
            });
            if view.show_image_folder
                && let Some(index) = items
                    .iter()
                    .position(|s| *s == Setting::ImageBase(view.image_location))
            {
                items.insert(index + 1, Setting::ImageFolder);
            }
        }
        let has_theme_bar = !searching && items.contains(&Setting::ThemeStudio);
        if has_theme_bar {
            theme_bar = themes::compute(
                x,
                &mut y,
                group_w,
                themes::ThemeBarState {
                    mixer_active: view.theme_mixer_active,
                    native: super::pages::is_desktop(),
                },
                &mut |text| measure(SettingsMeasure::SmallText(text)),
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !searching && items.contains(&Setting::Desktop(super::DesktopSetting::SyncAddFolder)) {
            sync_folders = sync::compute(x, &mut y, group_w, (view.sync_folders)(), body);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = view.sync_folders;

        let top = y;
        let group_start = rows.len();
        for setting in items {
            if !searching
                && (!setting.visible_in_status_mode(view.status_bar_mode)
                    || !setting.visible_in_files_visibility(view.files_visibility))
            {
                continue;
            }
            if rows.len() > group_start && setting != Setting::ImageFolder {
                let inner = group_w - SETTINGS_INSET * 2.0;
                separators.push(Rect::new(x + SETTINGS_INSET, y, inner.max(0.0), 1.0));
            }
            let row = Rect::new(x, y, group_w, SETTINGS_ROW);
            let mut out = RowOut {
                rows: &mut rows,
                segments: &mut segments,
                colorways: &mut colorways,
            };
            y += layout_section_row(setting, row, view, &mut out, measure);
        }
        // 以实际排出的行判断组尾，搜索过滤和条件隐藏都会改变分组。
        if let [_, .., last] = &mut rows[group_start..] {
            last.prefer_preview_below = true;
        }
        if y > top {
            groups.push(Rect::new(x, top, group_w, y - top));
        }
    }

    BodyLayout {
        groups,
        headings,
        heading_offsets,
        separators,
        rows,
        segments,
        theme_bar,
        colorways,
        typography_reset,
        sync_folders,
        y_end: y,
    }
}

/// Reuse regular setting measurements inside the custom About page.
pub(super) fn about_switch(
    row: Rect,
    view: &SettingsView<'_>,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> SettingRow {
    let mut rows = Vec::new();
    let mut out = RowOut {
        rows: &mut rows,
        segments: &mut Vec::new(),
        colorways: &mut [None; 2],
    };
    layout_section_row(
        Setting::Telemetry,
        Rect {
            h: SETTINGS_ROW,
            ..row
        },
        view,
        &mut out,
        measure,
    );
    rows[0]
}

struct RowOut<'a> {
    rows: &'a mut Vec<SettingRow>,
    segments: &'a mut Vec<(Setting, Vec<Rect>)>,
    colorways: &'a mut [Option<themes::ColorwayParts>; 2],
}

fn layout_section_row(
    setting: Setting,
    mut row: Rect,
    view: &SettingsView<'_>,
    out: &mut RowOut<'_>,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> f32 {
    let searching = !view.query.trim().is_empty();
    let editing = view.editing == Some(setting);
    if searching && setting.detail_parent().is_some() {
        let text = row.inset(SETTINGS_INSET, 0.);
        out.rows.push(SettingRow {
            setting,
            row,
            text,
            control: row,
            preview: None,
            prefer_preview_below: false,
        });
        return row.h;
    }
    if matches!(setting, Setting::ImageBase(_)) {
        out.rows.push(SettingRow {
            setting,
            row,
            text: row,
            control: row,
            preview: None,
            prefer_preview_below: false,
        });
        return row.h;
    }
    if setting == Setting::ImageFolder {
        return image_folder_controls(row, view.control_height, out.rows, measure);
    }
    if setting == Setting::StatusBarMode && !searching {
        // 样式图与标题共用一个点击区域。沿用分段控件的键盘导航和命中逻辑。
        row.h = 122.0;
        let control = row.inset(SETTINGS_INSET, 12.0);
        let gap = 12.0_f32.min(control.w * 0.05);
        let count = plinth_config::StatusBarMode::ALL.len();
        let stride = (control.w + gap) / count as f32;
        let choices = (0..count)
            .map(|i| {
                let left = (stride * i as f32).round();
                let right = (stride * (i + 1) as f32).round() - gap;
                Rect::new(
                    control.x + left,
                    control.y,
                    (right - left).max(0.0),
                    control.h,
                )
            })
            .collect();
        out.segments.push((setting, choices));
        out.rows.push(SettingRow {
            setting,
            row,
            text: row,
            control,
            preview: None,
            prefer_preview_below: false,
        });
        return row.h;
    }
    if let Setting::ThemePalette { dark } = setting {
        let strip = view.modules.theme_colorways[dark as usize].expect("visible colorway row");
        let parts = strip.layout(row, measure(SettingsMeasure::Title(setting.label())));
        row.h = parts.row_height;
        out.rows.push(SettingRow {
            setting,
            row,
            text: row,
            preview: None,
            prefer_preview_below: false,
            control: parts.control,
        });
        out.colorways[dark as usize] = Some(parts);
        return row.h;
    }
    let (mut control, mut seg_rects) = if setting.control() == SettingControl::Segmented
        && let Some(labels) = setting.segmented_labels_for(view.body_supports_light)
    {
        let (track, segs) = if setting == Setting::Theme {
            let width = (row.w - SETTINGS_INSET * 2.0).clamp(0.0, 98.0);
            let track = Rect::new(
                row.right() - SETTINGS_INSET - width,
                row.y + (row.h - 32.0) / 2.0,
                width,
                32.0,
            );
            (track, equal_segments(track, labels.len()).collect())
        } else {
            compute_segments(row, labels, view.control_height, &mut |text| {
                measure(SettingsMeasure::SmallText(text))
            })
        };
        (track, Some(segs))
    } else {
        (
            control_rect(setting, row, editing, view.control_height, measure),
            None,
        )
    };
    let room = description_room(row, control);
    let stacked = seg_rects.is_some()
        && measure(SettingsMeasure::Title(setting.label())).ceil()
            + if setting.has_preview() { 32.0 } else { 0.0 }
            > room;
    let text_w = if stacked {
        (row.w - 2.0 * SETTINGS_INSET).max(0.0)
    } else {
        room
    };
    let text_h = match setting {
        Setting::Version if !searching => 88.0,
        Setting::ImageLocation if !searching && view.image_override => SETTINGS_ROW_TALL,
        Setting::ImageLocation => SETTINGS_ROW,
        _ => row_height(setting, text_w, view.modules.extensions, &mut |text| {
            measure(SettingsMeasure::SmallText(text))
        }),
    };
    let text = Rect::new(row.x + SETTINGS_INSET, row.y, text_w, text_h);
    let dy = if stacked {
        row.h = text.h + control.h + 10.0;
        text.bottom() - control.y
    } else {
        row.h = text.h;
        (row.h - SETTINGS_ROW) / 2.0
    };
    control.y += dy;
    if let Some(mut segs) = seg_rects.take() {
        for seg in &mut segs {
            seg.y += dy;
        }
        out.segments.push((setting, segs));
    }
    out.rows.push(SettingRow {
        setting,
        row,
        control,
        text,
        preview: preview::trigger(setting, text, measure),
        prefer_preview_below: false,
    });
    row.h
}

fn visible_subpage_sections(sub: Setting, view: &SettingsView<'_>) -> Vec<super::pages::Section> {
    let mut sections = super::pages::subpage_sections(sub);
    if sub == Setting::ImageUploads {
        let (provider, saved, _) = view.image_host;
        for section in &mut sections {
            section.items.retain(|&setting| {
                if !view.image_upload {
                    return setting.is_image_upload_switch();
                }
                match setting {
                    Setting::ImageHost(field) => {
                        field.in_summary() || view.host_expanded && field.in_form(provider, saved)
                    }
                    s if s.is_image_upload_port() => view.host_expanded && provider.local(),
                    _ => true,
                }
            });
        }
        sections.retain(|section| !section.items.is_empty());
    }
    // 单组二级页的标题（及 Beta 标记）已在顶栏「< 二级页名」中展示，不再在卡片上方重复。
    if sections.len() == 1 {
        sections[0].title = None;
    }
    sections
}
