//! 设置页的布尔开关、文件树过滤策略与行尾配置更新。

use super::*;

impl App {
    /// “全部”仅解除格式与规则筛选。只有再开启显示隐藏文件，文件树才展示系统项。
    pub(in crate::app) fn tree_hidden_entries(&self) -> plinth_editor::HiddenEntries {
        use plinth_editor::HiddenEntries;
        if self.config.files_show_hidden == Some(true) {
            if self.config.files_visibility == Some(plinth_config::FileTreeVisibility::All) {
                HiddenEntries::All
            } else {
                HiddenEntries::DotFiles
            }
        } else if self.notebook_sidebar() {
            HiddenEntries::Hide
        } else {
            HiddenEntries::DotFiles
        }
    }

    /// 返回当前生效的文件可见性规则（隐藏项、`.gitignore` 联动、格式类别、白/黑名单与自定义扩展名）。
    pub(crate) fn effective_visibility_rules(&self) -> plinth_editor::VisibilityRules {
        let hidden_entries = self.tree_hidden_entries();
        let vis = self.config.files_visibility.unwrap_or_default();
        if vis == plinth_config::FileTreeVisibility::All {
            return plinth_editor::VisibilityRules {
                hidden_entries,
                respect_gitignore: false,
                supported_only: false,
                whitelist_mode: false,
                show_notes: true,
                show_attachments: true,
                show_config: true,
                show_code: true,
                custom_extensions: Vec::new(),
            };
        }
        plinth_editor::VisibilityRules {
            hidden_entries,
            respect_gitignore: self.config.files_respect_gitignore == Some(true),
            supported_only: vis == plinth_config::FileTreeVisibility::SupportedOnly,
            whitelist_mode: self.config.files_filter_mode.unwrap_or_default()
                == plinth_config::FileFilterMode::Whitelist,
            show_notes: self.config.files_show_notes != Some(false),
            show_attachments: self.config.files_show_attachments != Some(false),
            show_config: self.config.files_show_config != Some(false),
            show_code: self.config.files_show_code != Some(false),
            custom_extensions: self.config.files_custom_formats.clone(),
        }
        .normalize()
    }

    /// 返回当前工作区应启用的（仅显示受支持文件，自定义排除列表）。
    pub(crate) fn effective_file_filters(&self) -> (bool, &[String]) {
        match self.config.files_visibility {
            Some(plinth_config::FileTreeVisibility::All) => (false, &[]),
            Some(plinth_config::FileTreeVisibility::SupportedOnly) => {
                (true, &self.config.files_exclude)
            }
            None | Some(plinth_config::FileTreeVisibility::Custom) => {
                (false, &self.config.files_exclude)
            }
        }
    }

    // New workspaces and single-note parent trees need the same filters before their first layout.
    pub(in crate::app) fn init_sidebar_tree(&mut self) {
        self.apply_compact_folders();
        let rules = self.effective_visibility_rules();
        let excludes = self.effective_file_filters().1.to_vec();
        self.set_sidebar_filters(&rules, &excludes);
    }

    fn set_sidebar_filters(&mut self, rules: &plinth_editor::VisibilityRules, excludes: &[String]) {
        for tree in [
            &mut self.editor.workspace,
            &mut self.panels.sidebar.parent_tree,
        ]
        .into_iter()
        .flatten()
        {
            tree.set_visibility_rules(rules.clone());
            tree.set_excludes(excludes);
        }
    }

    /// 把当前的 `files.visibility`、格式筛选、`.gitignore` 与 `files.exclude` 应用到工作区文件树、⌘P 索引与全局搜索。
    pub(in crate::app) fn apply_file_filters(&mut self) {
        let rules = self.effective_visibility_rules();
        let (_, excludes) = self.effective_file_filters();
        let excludes = excludes.to_vec();
        self.set_sidebar_filters(&rules, &excludes);
        self.overlays.picker.index.set_visibility_rules(rules);
        self.overlays.picker.index.set_excludes(&excludes);
        self.invalidate_flat_notes();
        self.notebook_search_changed(true, &[]);
        if self.overlays.picker.open {
            if self.overlays.picker.folder_dropdown_open {
                self.refresh_folder_dropdown_options();
            }
            self.picker_refresh();
        }
        if !self.panels.global.query.text().is_empty() {
            self.run_global_search();
        }
    }

    /// 设置新建文档的默认行尾风格（LF / CRLF）。
    pub(in crate::app) fn set_default_line_ending(&mut self, eol: plinth_config::DefaultEol) {
        self.config.default_line_ending = Some(eol);
        self.editor.default_line_ending = Some(eol.to_line_ending());
        self.save_config();
        self.request_redraw();
    }

    /// 切换滚动粘滞标题栏（命令面板与快捷键用）。
    pub(in crate::app) fn toggle_sticky_scroll(&mut self) {
        let next = self.config.sticky_scroll == Some(false);
        self.config.sticky_scroll = Some(next);
        self.caches.sticky_cache = None;
        self.save_config();
        self.request_redraw();
    }

    /// 切换编辑区右侧缩略图（命令面板与快捷键用）。
    pub(in crate::app) fn toggle_minimap(&mut self) {
        let next = self.config.minimap != Some(true);
        self.config.minimap = Some(next);
        self.relayout();
        self.save_config();
        self.request_redraw();
    }

    /// 设定写作专注模式（关闭 / 当前句 / 当前段），并同步切换侧栏专注态。
    pub(in crate::app) fn set_markdown_focus_mode(&mut self, mode: plinth_config::FocusMode) {
        let was_on = self.config.markdown_focus_mode().is_on();
        self.config.markdown_focus = Some(mode);
        let is_on = mode.is_on();
        if was_on != is_on {
            self.apply_markdown_focus(is_on);
        }
        if self.config.markdown_typewriter_sync_focus == Some(true) {
            self.config.markdown_typewriter = Some(is_on);
        }
        self.save_config();
        self.request_redraw();
    }

    /// 按命令快捷键在「关闭 ↔ 当前段」（或已开启当前句时切回关闭）间切换专注模式。
    pub(in crate::app) fn toggle_markdown_focus_mode(&mut self) {
        let next = if self.config.markdown_focus_mode().is_on() {
            plinth_config::FocusMode::Off
        } else {
            plinth_config::FocusMode::Paragraph
        };
        self.set_markdown_focus_mode(next);
    }

    /// 设定实时排版视图单击链接时的行为（编辑 vs 打开）。
    pub(in crate::app) fn set_markdown_link_click(
        &mut self,
        behavior: plinth_config::LinkClickBehavior,
    ) {
        self.config.markdown_link_click = Some(behavior);
        self.save_config();
        self.request_redraw();
    }

    /// 设置文件树的可见范围预设。
    pub(in crate::app) fn set_files_visibility(
        &mut self,
        visibility: plinth_config::FileTreeVisibility,
    ) {
        self.config.files_visibility = Some(visibility);
        self.apply_file_filters();
        self.save_config();
        self.request_redraw();
    }

    /// 返回当前是否开启「删除文件前先确认」。
    pub(crate) fn confirm_delete_on(&self) -> bool {
        self.config.confirm_delete != Some(false)
    }

    /// 返回删除文件后的默认去向（系统废纸篓 / 工作区 `.trash/` / 彻底删除）。
    pub(crate) fn trash_destination(&self) -> plinth_config::TrashDestination {
        self.config.trash_destination.unwrap_or_default()
    }

    /// 返回新建笔记与「另存为」的默认扩展名。
    pub(crate) fn default_file_extension(&self) -> plinth_config::DefaultNoteExt {
        self.config.default_file_extension.unwrap_or_default()
    }

    /// 返回未命名 Markdown 笔记首次保存时的默认文件名策略。
    pub(crate) fn default_file_name(&self) -> plinth_config::DefaultFileName {
        self.config.default_file_name.unwrap_or_default()
    }

    /// 设定未命名笔记首次保存时的默认文件名策略。
    pub(in crate::app) fn set_default_file_name(&mut self, policy: plinth_config::DefaultFileName) {
        self.config.default_file_name = Some(policy);
        self.save_config();
        self.request_redraw();
    }

    /// 返回工作区文件树排序规则。
    pub(crate) fn file_tree_sort_order(&self) -> plinth_config::FileTreeSortOrder {
        self.config.file_tree_sort_order.unwrap_or_default()
    }

    /// 返回重命名或移动笔记时的内部链接更新策略。
    pub(crate) fn auto_update_links_policy(&self) -> plinth_config::LinkUpdatePolicy {
        self.config.auto_update_links_on_rename.unwrap_or_default()
    }

    /// 把 `files.sortOrder` 应用到当前文件树排序。
    pub(in crate::app) fn apply_file_tree_sort_order(&mut self) {
        let (reverse, by_modified, by_created) = match self.file_tree_sort_order() {
            plinth_config::FileTreeSortOrder::NameAsc => (false, false, false),
            plinth_config::FileTreeSortOrder::NameDesc => (true, false, false),
            plinth_config::FileTreeSortOrder::ModifiedDesc => (false, true, false),
            plinth_config::FileTreeSortOrder::CreatedDesc => (false, false, true),
        };
        self.panels.sidebar.reverse_name_order = reverse;
        self.panels.sidebar.sort_by_modified = by_modified;
        self.panels.sidebar.sort_by_created = by_created;
        self.sync_sidebar_sort();
    }

    pub(in crate::app) fn sync_sidebar_sort(&mut self) {
        let notebook = self.notebook_sidebar();
        let sidebar = &mut self.panels.sidebar;
        if let Some(ws) = self
            .editor
            .workspace
            .as_mut()
            .or(sidebar.parent_tree.as_mut())
        {
            ws.set_reverse_name_order(notebook && sidebar.reverse_name_order);
            ws.set_sort_by_modified(sidebar.sort_by_modified);
            ws.set_sort_by_created(sidebar.sort_by_created);
            ws.set_manual_sort(notebook && sidebar.manual_sort);
        }
    }

    /// 设定删除后移入位置。
    pub(in crate::app) fn set_trash_destination(&mut self, dest: plinth_config::TrashDestination) {
        self.config.trash_destination = Some(dest);
        self.save_config();
        self.request_redraw();
    }

    /// 设定新建笔记默认扩展名。
    pub(in crate::app) fn set_default_file_extension(
        &mut self,
        ext: plinth_config::DefaultNoteExt,
    ) {
        self.config.default_file_extension = Some(ext);
        self.save_config();
        self.request_redraw();
    }

    /// 设定工作区文件树排序规则并刷新文件树与设置页演示。
    pub(in crate::app) fn set_file_tree_sort_order(
        &mut self,
        order: plinth_config::FileTreeSortOrder,
    ) {
        self.config.file_tree_sort_order = Some(order);
        self.panels.sidebar.manual_sort = false;
        self.apply_file_tree_sort_order();
        self.save_config();
        self.request_redraw();
    }

    /// 设定重命名或移动笔记时是否自动更新内部链接。
    pub(in crate::app) fn set_auto_update_links_policy(
        &mut self,
        policy: plinth_config::LinkUpdatePolicy,
    ) {
        self.config.auto_update_links_on_rename = Some(policy);
        self.save_config();
        self.request_redraw();
    }

    /// A workspace can restrict network access, never grant it.
    pub(crate) fn workspace_controls_attachment(&self, setting: Setting) -> bool {
        let project = &self.panels.project_markdown;
        match setting {
            Setting::ImageInsertAction => project.image_insert_action.is_some(),
            Setting::ImageRelativePath => project.image_path_style.is_some(),
            Setting::ImageEscapeUrl => project.escape_image_url.is_some(),
            Setting::ImageLocalizeRemote => project.localize_remote_images == Some(false),
            Setting::MarkdownDropFileAction => project.drop_file_action.is_some(),
            _ => false,
        }
    }

    /// 返回当前生效的粘贴图片命名规则（工作区 `.plinth/config.json` 优先于全局配置）。
    pub(crate) fn effective_image_name(&self) -> Option<&str> {
        self.panels
            .project_markdown
            .image_name
            .as_deref()
            .or(self.config.markdown_image_name.as_deref())
    }

    /// 返回当前生效的插入本地图片策略（工作区 `.plinth/config.json` 优先于全局配置）。
    pub(crate) fn effective_image_insert_action(&self) -> plinth_config::ImageInsertAction {
        self.panels
            .project_markdown
            .image_insert_action
            .or(self.config.markdown_image_insert_action)
            .unwrap_or_default()
    }

    /// 返回当前生效的图片链接路径风格（工作区 `.plinth/config.json` 优先于全局配置）。
    pub(crate) fn effective_image_path_style(&self) -> plinth_config::ImagePathStyle {
        self.panels
            .project_markdown
            .image_path_style
            .or(self.config.markdown_image_path_style)
            .unwrap_or_default()
    }

    /// 返回当前生效的网络图片本地化开关（工作区 `.plinth/config.json` 优先于全局配置）。
    pub(crate) fn effective_image_localize_remote(&self) -> bool {
        // A shared workspace can opt out, but cannot authorize downloads for the user.
        self.config.markdown_image_localize_remote == Some(true)
            && !self.workspace_controls_attachment(Setting::ImageLocalizeRemote)
    }

    /// 返回当前生效的图片链接百分号编码开关（工作区 `.plinth/config.json` 优先于全局配置）。
    pub(crate) fn effective_image_escape_url(&self) -> bool {
        self.panels
            .project_markdown
            .escape_image_url
            .or(self.config.markdown_escape_image_url)
            == Some(true)
    }

    /// 返回当前生效的拖入普通文件动作（工作区 `.plinth/config.json` 优先于全局配置）。
    pub(crate) fn effective_drop_file_action(&self) -> plinth_config::DropFileAction {
        self.panels
            .project_markdown
            .drop_file_action
            .or(self.config.markdown_drop_file_action)
            .unwrap_or_default()
    }

    /// 设定拖入/粘贴本地图片时的默认策略。
    pub(in crate::app) fn set_image_insert_action(
        &mut self,
        action: plinth_config::ImageInsertAction,
    ) {
        self.config.markdown_image_insert_action = Some(action);
        self.save_config();
        self.request_redraw();
    }

    /// 设定图片链接路径风格。
    pub(in crate::app) fn set_image_path_style(&mut self, style: plinth_config::ImagePathStyle) {
        self.config.markdown_image_path_style = Some(style);
        self.save_config();
        self.request_redraw();
    }

    /// 返回当前生效的「同步与磁盘冲突策略」。
    pub(crate) fn sync_conflict_policy(&self) -> plinth_config::SyncConflictPolicy {
        self.config.sync_conflict_policy.unwrap_or_default()
    }

    /// 设定同步与磁盘冲突策略（自动三方合并 / 始终弹窗询问）。
    pub(in crate::app) fn set_sync_conflict_policy(
        &mut self,
        policy: plinth_config::SyncConflictPolicy,
    ) {
        self.config.sync_conflict_policy = Some(policy);
        self.save_config();
        self.request_redraw();
    }

    /// 返回「图床自动上传成功后保留本地副本」开关状态（默认保留）。
    pub(crate) fn keep_uploaded_image_local(&self) -> bool {
        self.config.markdown_image_upload_keep_local != Some(false)
    }

    /// 返回当前生效的「导出 HTML 侧边目录」开关状态。
    pub(crate) fn export_html_outline_on(&self) -> bool {
        self.config
            .export_html_include_outline
            .unwrap_or(self.active_export_preset().html_include_outline)
    }

    /// 返回当前生效的「导出 PDF 书签目录大纲」开关状态。
    pub(crate) fn export_pdf_outline_on(&self) -> bool {
        self.config
            .export_pdf_include_outline
            .unwrap_or(self.active_export_preset().pdf_include_outline)
    }

    /// 返回当前生效的「导出 PDF 页眉页脚与页码」开关状态。
    pub(crate) fn export_pdf_header_footer_on(&self) -> bool {
        self.config
            .export_pdf_header_footer
            .unwrap_or(self.active_export_preset().pdf_header_footer)
    }

    /// 返回当前生效的 PNG 长图导出像素倍率（1x / 2x / 3x）。
    pub(crate) fn export_image_scale(&self) -> plinth_config::ExportImageScale {
        self.config.export_image_scale.unwrap_or_else(|| {
            plinth_config::ExportImageScale::from_f32(self.active_export_preset().image_scale)
        })
    }

    /// 返回导出标准 Markdown 时是否将 `[[双链]]` 转为相对链接。
    pub(crate) fn export_markdown_wikilinks_on(&self) -> bool {
        self.config
            .export_markdown_wikilinks_to_relative
            .unwrap_or(self.active_export_preset().markdown_wikilinks_to_relative)
    }

    /// 返回文档导出成功后的默认动作。
    pub(crate) fn export_after_action(&self) -> plinth_config::ExportAfterAction {
        self.config.export_after_action.unwrap_or_default()
    }

    /// 设定 PNG 长图导出像素倍率。
    pub(in crate::app) fn set_export_image_scale(
        &mut self,
        scale: plinth_config::ExportImageScale,
    ) {
        self.config.export_image_scale = Some(scale);
        self.save_config();
        self.request_redraw();
    }

    /// 设定文档导出成功后的默认动作。
    pub(in crate::app) fn set_export_after_action(
        &mut self,
        action: plinth_config::ExportAfterAction,
    ) {
        self.config.export_after_action = Some(action);
        self.save_config();
        self.request_redraw();
    }

    /// 设定笔记 YAML 属性头默认展示方式（属性面板 / YAML 源码 / 隐藏）。
    pub(in crate::app) fn set_markdown_front_matter_view(
        &mut self,
        view: plinth_config::FrontMatterView,
    ) {
        self.config.markdown_front_matter_view = Some(view);
        self.preview.markdown.property_source.clear();
        self.preview.markdown.property_layout_dirty = true;
        self.save_config();
        self.request_redraw();
    }

    /// 设定无序列表自动切换与格式化时使用的项目符号（`-` / `*` / `+`）。
    pub(in crate::app) fn set_markdown_bullet_marker(
        &mut self,
        marker: plinth_config::BulletMarker,
    ) {
        self.config.markdown_bullet_marker = Some(marker);
        self.save_config();
        self.request_redraw();
    }

    /// 设定块级数学公式的对齐方式（居中 / 左对齐）。
    pub(in crate::app) fn set_markdown_math_align(&mut self, align: plinth_config::MathAlign) {
        self.config.markdown_math_align = Some(align);
        self.save_config();
        self.request_redraw();
    }

    pub(crate) fn motion_is_default(&self) -> bool {
        self.config.ui_animations.is_none() && self.config.ui_motion == Default::default()
    }

    pub(in crate::app) fn reset_motion_settings(&mut self) {
        self.config.ui_animations = None;
        self.config.ui_motion = Default::default();
        self.settings.switch_slide = None;
        self.save_config();
        self.request_redraw();
    }

    /// 当主依赖开关处于冲突状态（如严格模式开启、数学公式或 Mermaid 总开关关闭）时弱化显示从属项。
    pub(crate) fn setting_dimmed(&self, setting: Setting) -> bool {
        match setting {
            #[cfg(target_os = "macos")]
            Setting::SidebarVibrancy => self.window.reduce_transparency,
            setting if self.workspace_controls_attachment(setting) => true,
            Setting::ImageBase(_) => self.restoring_image_location(),
            Setting::ImageWorkspaceOverride => self.workspace_config_root().is_none(),
            Setting::FilesRespectGitignore => {
                self.config.files_visibility == Some(plinth_config::FileTreeVisibility::All)
            }
            Setting::FilesFilterMode
            | Setting::FilesShowNotes
            | Setting::FilesShowAttachments
            | Setting::FilesShowConfig
            | Setting::FilesShowCode
            | Setting::FilesCustomFormats => {
                self.config.files_visibility != Some(plinth_config::FileTreeVisibility::Custom)
            }
            Setting::MarkdownLayoutGuides | Setting::MarkdownInputTrace => {
                self.config.ui_developer_mode != Some(true)
            }
            Setting::Motion(_) => !self.animations_on(),
            Setting::SidebarTransparency => !self.sidebar_vibrancy_on(),
            Setting::MarkdownExtHighlight
            | Setting::MarkdownExtSuperSub
            | Setting::MarkdownExtWikiLinks
            | Setting::MarkdownExtCallouts
            | Setting::MarkdownExtComments
            | Setting::MarkdownExtEmoji
            | Setting::MarkdownExtToc => self.markdown_strict_mode_on(),
            Setting::MarkdownMathSingleDollar
            | Setting::MarkdownMathLatexDelimiters
            | Setting::MarkdownMathAlign => !self.markdown_math_enabled_on(),
            Setting::MarkdownDiagramCollapseTall => !self.markdown_mermaid_enabled_on(),
            Setting::MarkdownTypewriterSyncFocus => !self.switch_on(Setting::MarkdownTypewriter),
            Setting::SpellAutoCorrect | Setting::SpellCheckDictionary => {
                !self.switch_on(Setting::SpellCheck)
            }
            Setting::WordCountUnit | Setting::StatusBarReadTime | Setting::StatusBarAutoFade => {
                !setting.visible_in_status_mode(self.status_bar_mode())
            }
            #[cfg(feature = "experimental-modules")]
            setting if setting.is_sync_form_input() => !self.sync_form_can_edit(),
            _ => false,
        }
    }
    /// 开关 `setting` 当前是否开启。
    pub(crate) fn switch_on(&self, setting: Setting) -> bool {
        match setting {
            Setting::RestoreWindow => self.config.restore_window != Some(false),
            Setting::DeveloperMode => self.config.ui_developer_mode == Some(true),
            Setting::MarkdownLayoutGuides => self.config.ui_markdown_layout_guides == Some(true),
            Setting::MarkdownInputTrace => self.config.ui_markdown_input_trace == Some(true),
            Setting::ImageAskName => self.config.markdown_ask_image_name == Some(true),
            Setting::ImageHost(_) => self.host_summary().2,
            s if s.is_image_upload_switch() => self.config.markdown_image_upload == Some(true),
            s if s.is_image_upload_keep_local() => self.keep_uploaded_image_local(),
            Setting::RemoteImages => self.config.remote_images_enabled(),
            Setting::ImageLocalizeRemote => self.effective_image_localize_remote(),
            Setting::StatusBarReadTime => self.status_bar_show_read_time(),
            Setting::StatusBarAutoFade => self.status_bar_auto_fade(),
            Setting::HideMarkdownExt => self.config.ui_hide_markdown_extension != Some(false),
            Setting::ShowHiddenFiles => self.config.files_show_hidden == Some(true),
            Setting::FilesRespectGitignore => self.config.files_respect_gitignore == Some(true),
            Setting::FilesShowNotes => self.config.files_show_notes != Some(false),
            Setting::FilesShowAttachments => self.config.files_show_attachments != Some(false),
            Setting::FilesShowConfig => self.config.files_show_config != Some(false),
            Setting::FilesShowCode => self.config.files_show_code != Some(false),
            Setting::ShowFileIcons => self.show_tree_icons(),
            Setting::UiAnimations => self.animations_on(),
            Setting::Motion(effect) => self.config.ui_motion.enabled(effect),
            Setting::SidebarVibrancy => self.sidebar_vibrancy_on(),
            Setting::NativeMenus => self.config.ui_native_menus != Some(false),
            Setting::TitleMenuBar => self.title_menu_enabled(),
            Setting::NativeTitleBar => self.config.ui_native_title_bar == Some(true),
            Setting::AppMenuButton => self.app_menu_button_shown(),
            Setting::MarkdownHideSyntax => self.markdown_hide_syntax(),
            Setting::SelectionToolbar => self.config.markdown_selection_toolbar != Some(false),
            Setting::MarkdownAutoPair => self.markdown_auto_pair(),
            Setting::MarkdownShortcuts => self.config.markdown_shortcuts != Some(false),
            Setting::MarkdownTabEscape => self.config.markdown_tab_escape != Some(false),
            Setting::AutoSpaceCjk => self.config.markdown_auto_space_cjk == Some(true),
            Setting::AutoPairCjk => self.config.markdown_auto_pair_cjk != Some(false),
            Setting::CornerQuotes => self.config.markdown_corner_quotes == Some(true),
            Setting::CjkShortcuts => self.config.markdown_cjk_shortcuts != Some(false),
            Setting::MarkdownSmartQuotes => self.smart_quotes(),
            Setting::MarkdownSmartDashes => self.smart_dashes(),
            Setting::MarkdownTextReplacements => self.text_replacements(),
            Setting::MarkdownTypewriter => self.config.markdown_typewriter == Some(true),
            Setting::MarkdownTypewriterSyncFocus => {
                self.config.markdown_typewriter_sync_focus == Some(true)
            }
            Setting::MarkdownCopyAsMarkdown => self.config.markdown_copy_as_markdown != Some(false),
            Setting::MarkdownPasteHtmlAsMarkdown => {
                self.config.markdown_paste_html_as_markdown != Some(false)
            }
            Setting::SpellCheck => self.config.markdown_spell_check == Some(true),
            Setting::SpellAutoCorrect => self.spell_auto_correct(),
            Setting::AutoSave => self.config.save_after_idle(),
            Setting::SaveOnSwitch => self.config.save_on_switch(),
            Setting::FileSwitch(item) => item.enabled(&self.config),
            Setting::ConfirmDelete => self.confirm_delete_on(),
            Setting::QuitOnLastWindowClose => self.config.quit_on_last_window_close == Some(true),
            Setting::WordWrap => self.effective_word_wrap(),
            Setting::DiffInline => self.config.diff_inline == Some(true),
            Setting::ExperimentalExtensions => self.extensions_enabled(),
            Setting::CompactFolders => self.config.compact_folders != Some(false),
            Setting::NewDocDefaultH1 => self.config.markdown_new_doc_default_h1 == Some(true),
            Setting::CollapseTallBlocks => self.config.markdown_collapse_tall_blocks == Some(true),
            Setting::ThemeGroup {
                index,
                toggle: true,
            } => self.theme_group_bool(index),
            Setting::HeadingShortcutsTypora => {
                self.config.markdown_heading_shortcuts_typora == Some(true)
            }
            Setting::MarkdownCollapsibleHeadings => {
                self.config.markdown_collapsible_headings != Some(false)
            }
            Setting::MarkdownDragHeadingSection => {
                self.config.markdown_drag_heading_section != Some(false)
            }
            Setting::MarkdownLineNumbers => self.markdown_line_numbers_on(),
            Setting::MarkdownCodeLineNumbers => self.markdown_code_line_numbers_on(),
            Setting::MarkdownPreserveLineBreaks => self.markdown_preserve_line_breaks(),
            Setting::MarkdownStrictMode => self.markdown_strict_mode_on(),
            Setting::MarkdownHideEmptyFrontMatter => self.markdown_hide_empty_front_matter_on(),
            Setting::MarkdownExtHighlight => self.markdown_ext_highlight_on(),
            Setting::MarkdownExtSuperSub => self.markdown_ext_super_sub_on(),
            Setting::MarkdownExtWikiLinks => self.markdown_ext_wiki_links_on(),
            Setting::MarkdownExtFootnotes => self.markdown_ext_footnotes_on(),
            Setting::MarkdownExtCallouts => self.markdown_ext_callouts_on(),
            Setting::MarkdownExtComments => self.markdown_ext_comments_on(),
            Setting::MarkdownCodeWordWrap => self.markdown_code_word_wrap_on(),
            Setting::MarkdownMathEnabled => self.markdown_math_enabled_on(),
            Setting::MarkdownMathSingleDollar => self.markdown_math_single_dollar_on(),
            Setting::MarkdownMathLatexDelimiters => self.markdown_math_latex_delimiters_on(),
            Setting::MarkdownTaskStrikethrough => self.markdown_task_strikethrough_on(),
            Setting::MarkdownExtEmoji => self.markdown_ext_emoji_on(),
            Setting::MarkdownExtAutolink => self.markdown_ext_autolink_on(),
            Setting::MarkdownExtToc => self.markdown_ext_toc_on(),
            Setting::MarkdownTableHorizontalScroll => self.markdown_table_horizontal_scroll_on(),
            Setting::MarkdownMermaidEnabled => self.markdown_mermaid_enabled_on(),
            Setting::MarkdownDiagramCollapseTall => self.markdown_diagram_collapse_tall_on(),
            Setting::Telemetry => self.config.telemetry_enabled != Some(false),
            Setting::CheckUpdates => self.config.update_auto_check != Some(false),
            Setting::TerminalModule => self.terminal_enabled(),
            Setting::TerminalCopyOnSelect => self.config.terminal_copy_on_select == Some(true),
            Setting::TerminalConfirmClose => self.config.terminal_confirm_close != Some(false),
            Setting::TerminalPrompt => self.config.terminal_prompt != Some(false),
            Setting::TerminalApplicationPriority => {
                self.config.terminal_application_priority == Some(true)
            }
            Setting::TerminalShellIntegration => {
                self.config.terminal_shell_integration != Some(false)
            }
            Setting::ImportLocalizeImages => self.config.import_localize_images != Some(false),
            Setting::ImageEscapeUrl => self.effective_image_escape_url(),
            Setting::ImportOpenAfter => self.config.import_open_after != Some(false),
            Setting::ExportHtmlInlineAssets => self.config.export_html_inline_assets != Some(false),
            Setting::ExportHtmlOutline => self.export_html_outline_on(),
            Setting::ExportPdfOutline => self.export_pdf_outline_on(),
            Setting::ExportPdfHeaderFooter => self.export_pdf_header_footer_on(),
            Setting::ExportMarkdownWikilinks => self.export_markdown_wikilinks_on(),
            Setting::ExportSubpagePdfOutline => self.export_subpage_preset().pdf_include_outline,
            Setting::ExportSubpagePdfHeaderFooter => self.export_subpage_preset().pdf_header_footer,
            Setting::ExportSubpageHtmlInlineAssets => {
                self.export_subpage_preset().html_inline_assets
            }
            Setting::ExportSubpageHtmlOutline => self.export_subpage_preset().html_include_outline,
            Setting::ExportSubpageMarkdownWikilinks => {
                self.export_subpage_preset().markdown_wikilinks_to_relative
            }
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormEnabled => self
                .settings
                .sync_subpage()
                .is_some_and(|sub| sub.draft.enabled),
            #[cfg(feature = "experimental-modules")]
            Setting::SyncFormE2ee => self
                .settings
                .sync_subpage()
                .is_some_and(|sub| sub.draft.e2ee_enabled),
            _ => false,
        }
    }

    /// 切换开关 `setting` 的状态。
    pub(in crate::app) fn settings_toggle(&mut self, setting: Setting) {
        self.settings_set_switch(setting, !self.switch_on(setting));
    }

    pub(super) fn settings_set_switch(&mut self, setting: Setting, on: bool) {
        if self.workspace_controls_attachment(setting) || self.switch_on(setting) == on {
            return;
        }
        if !self.apply_markdown_switch(setting, on) {
            match setting {
                Setting::ExportSubpagePdfOutline => {
                    self.set_export_subpage_pdf_outline(on);
                    return;
                }
                Setting::ExportSubpagePdfHeaderFooter => {
                    self.set_export_subpage_pdf_header_footer(on);
                    return;
                }
                Setting::ExportSubpageHtmlInlineAssets => {
                    self.set_export_subpage_html_inline_assets(on);
                    return;
                }
                Setting::ExportSubpageHtmlOutline => {
                    self.set_export_subpage_html_outline(on);
                    return;
                }
                Setting::ExportSubpageMarkdownWikilinks => {
                    self.set_export_subpage_markdown_wikilinks(on);
                    return;
                }
                #[cfg(feature = "experimental-modules")]
                Setting::SyncFormEnabled => {
                    self.set_sync_form_enabled(on);
                    return;
                }
                #[cfg(feature = "experimental-modules")]
                Setting::SyncFormE2ee => {
                    self.set_sync_form_e2ee(on);
                    return;
                }
                Setting::RestoreWindow => self.config.restore_window = Some(on),
                Setting::DeveloperMode => {
                    self.config.ui_developer_mode = Some(on);
                    if !on {
                        self.clear_input_trace();
                    }
                }
                Setting::MarkdownInputTrace => {
                    if self.setting_dimmed(setting) {
                        return;
                    }
                    self.config.ui_markdown_input_trace = Some(on);
                    if !on {
                        self.clear_input_trace();
                    }
                }
                Setting::MarkdownLayoutGuides => {
                    if self.setting_dimmed(setting) {
                        return;
                    }
                    self.config.ui_markdown_layout_guides = Some(on);
                }
                Setting::ImageHost(_) => {
                    self.set_host_auto(on);
                    return;
                }
                s if s.is_image_upload_switch() => {
                    self.settings.host_expanded = false;
                    self.config.markdown_image_upload = Some(on);
                }
                s if s.is_image_upload_keep_local() => {
                    self.config.markdown_image_upload_keep_local = Some(on);
                }
                Setting::RemoteImages => {
                    self.config.markdown_remote_images = Some(on);
                    self.preview.markdown.forget_images();
                }
                Setting::ImageAskName => self.config.markdown_ask_image_name = Some(on),
                Setting::ImageLocalizeRemote => {
                    self.config.markdown_image_localize_remote = Some(on);
                }
                Setting::StatusBarReadTime => self.config.status_bar_show_read_time = Some(on),
                Setting::StatusBarAutoFade => self.config.status_bar_auto_fade = Some(on),
                Setting::HideMarkdownExt => {
                    self.config.ui_hide_markdown_extension = Some(on);
                }
                Setting::ShowHiddenFiles => {
                    self.config.files_show_hidden = Some(on);
                    self.apply_file_filters();
                    self.refresh_sidebar_entries();
                }
                Setting::FilesRespectGitignore => {
                    self.config.files_respect_gitignore = Some(on);
                    self.apply_file_filters();
                }
                Setting::FilesShowNotes => {
                    self.config.files_show_notes = Some(on);
                    self.apply_file_filters();
                }
                Setting::FilesShowAttachments => {
                    self.config.files_show_attachments = Some(on);
                    self.apply_file_filters();
                }
                Setting::FilesShowConfig => {
                    self.config.files_show_config = Some(on);
                    self.apply_file_filters();
                }
                Setting::FilesShowCode => {
                    self.config.files_show_code = Some(on);
                    self.apply_file_filters();
                }
                Setting::ShowFileIcons => {
                    if self.config.ui_file_icons == Some(plinth_config::FileIcons::Hidden) {
                        self.config.ui_file_icons = Some(plinth_config::FileIcons::Plinth);
                    }
                    self.config.ui_show_file_icons = Some(on);
                    self.settings.snapshots.invalidate_all();
                    self.relayout();
                }
                Setting::UiAnimations => self.config.ui_animations = Some(on),
                Setting::Motion(effect) => {
                    if !self.animations_on() {
                        return;
                    }
                    self.config.ui_motion.set(effect, Some(on));
                }
                Setting::SidebarVibrancy => {
                    if self.setting_dimmed(setting) {
                        return;
                    }
                    self.config.ui_sidebar_vibrancy = Some(on);
                    if !on && self.settings.selected == Setting::SidebarTransparency {
                        self.settings.selected = Setting::SidebarVibrancy;
                    }
                }
                Setting::NativeMenus => self.config.ui_native_menus = Some(on),
                Setting::NativeTitleBar | Setting::TitleMenuBar => {
                    if setting == Setting::NativeTitleBar {
                        self.config.ui_native_title_bar = Some(on);
                        if on {
                            self.config.ui_menu_bar = None;
                        }
                    } else {
                        self.config.ui_menu_bar = on.then_some(true);
                        if on {
                            self.config.ui_native_title_bar = Some(false);
                        }
                    }
                    self.sync_title_bar();
                    self.relayout();
                }
                Setting::AppMenuButton => self.config.ui_menu_button = Some(on),
                Setting::SelectionToolbar => self.config.markdown_selection_toolbar = Some(on),
                Setting::MarkdownHideSyntax => {
                    self.config.markdown_hide_syntax = Some(on);
                    self.on_markdown_hide_syntax_changed();
                }
                Setting::ThemeGroup {
                    index,
                    toggle: true,
                } => {
                    self.toggle_theme_group(index);
                    return;
                }
                Setting::AutoSave | Setting::SaveOnSwitch => {
                    use plinth_config::AutoSave;
                    // Resolve both before changing either: legacy onFocusChange implies switching.
                    let idle = if setting == Setting::AutoSave {
                        on
                    } else {
                        self.config.save_after_idle()
                    };
                    let switch = if setting == Setting::SaveOnSwitch {
                        on
                    } else {
                        self.config.save_on_switch()
                    };
                    self.config.auto_save = Some(if idle {
                        AutoSave::AfterDelay
                    } else if switch {
                        AutoSave::OnFocusChange
                    } else {
                        AutoSave::Off
                    });
                    self.config.save_on_switch = Some(switch);
                    self.reset_auto_save();
                }
                Setting::FileSwitch(item) => item.set(&mut self.config, on),
                Setting::ConfirmDelete => self.config.confirm_delete = Some(on),
                Setting::QuitOnLastWindowClose => self.config.quit_on_last_window_close = Some(on),
                Setting::WordWrap => self.config.word_wrap = Some(on),
                Setting::DiffInline => self.config.diff_inline = Some(on),
                Setting::ExperimentalExtensions => self.set_experimental_extensions(on),
                Setting::CompactFolders => self.config.compact_folders = Some(on),
                Setting::Telemetry => {
                    self.config.telemetry_enabled = Some(on);
                    crate::usage::configure(on);
                }
                Setting::CheckUpdates => {
                    self.config.update_auto_check = Some(on);
                    self.sync_update_settings();
                }
                Setting::TerminalModule => self.config.terminal_enabled = Some(on),
                Setting::TerminalCopyOnSelect => self.config.terminal_copy_on_select = Some(on),
                Setting::TerminalConfirmClose => self.config.terminal_confirm_close = Some(on),
                Setting::TerminalPrompt => self.config.terminal_prompt = Some(on),
                Setting::TerminalApplicationPriority => {
                    self.config.terminal_application_priority = Some(on)
                }
                Setting::TerminalShellIntegration => {
                    self.config.terminal_shell_integration = Some(on)
                }
                Setting::ImportLocalizeImages => self.config.import_localize_images = Some(on),
                Setting::ImageEscapeUrl => self.config.markdown_escape_image_url = Some(on),
                Setting::ImportOpenAfter => self.config.import_open_after = Some(on),
                Setting::ExportHtmlInlineAssets => self.config.export_html_inline_assets = Some(on),
                Setting::ExportHtmlOutline => self.config.export_html_include_outline = Some(on),
                Setting::ExportPdfOutline => self.config.export_pdf_include_outline = Some(on),
                Setting::ExportPdfHeaderFooter => self.config.export_pdf_header_footer = Some(on),
                Setting::ExportMarkdownWikilinks => {
                    self.config.export_markdown_wikilinks_to_relative = Some(on);
                }
                _ => return,
            }
        }
        // 由命令切换（如 ⌥Z 自动换行）时只在设置可见时播放开关动画。
        let visible = self.settings.open && setting.page().is_some();
        self.settings.switch_slide = self
            .clock(super::animation::SWITCH_SLIDE)
            .filter(|_| visible)
            .map(|clock| (setting, clock));
        if setting == Setting::WordWrap {
            self.word_wrap_changed();
        }
        if matches!(setting, Setting::AppMenuButton | Setting::TerminalModule) {
            self.relayout();
        }
        if setting == Setting::DiffInline {
            self.apply_diff_layout();
        }
        if setting == Setting::CompactFolders {
            self.apply_compact_folders();
        }
        // 关闭终端模块时辅助进程和里面的 shell 一起结束；开着时等用户按 ⌃` 再启动。
        if setting == Setting::TerminalModule && !on {
            self.stop_terminal();
        }
        self.save_config();
        self.request_redraw();
    }

    fn apply_markdown_switch(&mut self, setting: Setting, on: bool) -> bool {
        match setting {
            Setting::MarkdownAutoPair => self.config.markdown_auto_pair = Some(on),
            Setting::MarkdownShortcuts => self.config.markdown_shortcuts = Some(on),
            Setting::MarkdownTabEscape => self.config.markdown_tab_escape = Some(on),
            Setting::AutoSpaceCjk => self.config.markdown_auto_space_cjk = Some(on),
            Setting::AutoPairCjk => self.config.markdown_auto_pair_cjk = Some(on),
            Setting::CornerQuotes => self.config.markdown_corner_quotes = Some(on),
            Setting::CjkShortcuts => self.config.markdown_cjk_shortcuts = Some(on),
            Setting::MarkdownLineNumbers => self.config.markdown_line_numbers = Some(on),
            Setting::MarkdownCodeLineNumbers => self.config.markdown_code_line_numbers = Some(on),
            Setting::MarkdownPreserveLineBreaks => {
                self.config.markdown_preserve_line_breaks = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownStrictMode => {
                self.config.markdown_strict_mode = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownHideEmptyFrontMatter => {
                self.config.markdown_hide_empty_front_matter = Some(on);
                self.preview.markdown.property_layout_dirty = true;
            }
            Setting::MarkdownExtHighlight => {
                self.config.markdown_ext_highlight = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownExtSuperSub => {
                self.config.markdown_ext_super_sub = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownExtWikiLinks => {
                self.config.markdown_ext_wiki_links = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownExtFootnotes => {
                self.config.markdown_ext_footnotes = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownExtCallouts => {
                self.config.markdown_ext_callouts = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownExtComments => {
                self.config.markdown_ext_comments = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownCodeWordWrap => {
                self.config.markdown_code_word_wrap = Some(on);
            }
            Setting::MarkdownMathEnabled => {
                self.config.markdown_math_enabled = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownMathSingleDollar => {
                self.config.markdown_math_single_dollar = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownMathLatexDelimiters => {
                self.config.markdown_math_latex_delimiters = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownTaskStrikethrough => {
                self.config.markdown_task_strikethrough = Some(on);
            }
            Setting::MarkdownExtEmoji => {
                self.config.markdown_ext_emoji = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownExtAutolink => {
                self.config.markdown_ext_autolink = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownExtToc => {
                self.config.markdown_ext_toc = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownTableHorizontalScroll => {
                self.config.markdown_table_horizontal_scroll = Some(on);
            }
            Setting::MarkdownMermaidEnabled => {
                self.config.markdown_mermaid_enabled = Some(on);
            }
            Setting::MarkdownDiagramCollapseTall => {
                self.config.markdown_diagram_collapse_tall = Some(on);
            }
            Setting::NewDocDefaultH1 => {
                self.config.markdown_new_doc_default_h1 = Some(on);
            }
            Setting::CollapseTallBlocks => {
                self.config.markdown_collapse_tall_blocks = Some(on);
                self.advance_markdown();
            }
            Setting::HeadingShortcutsTypora => {
                self.config.markdown_heading_shortcuts_typora = Some(on);
            }
            Setting::MarkdownCollapsibleHeadings => {
                self.config.markdown_collapsible_headings = Some(on);
                self.on_markdown_collapsible_headings_changed();
            }
            Setting::MarkdownDragHeadingSection => {
                self.config.markdown_drag_heading_section = Some(on);
                self.request_redraw();
            }
            Setting::MarkdownTypewriter => {
                self.config.markdown_typewriter = Some(on);
                if self.config.markdown_typewriter_sync_focus == Some(true) {
                    let target = if on {
                        if self.config.markdown_focus_mode().is_on() {
                            self.config.markdown_focus_mode()
                        } else {
                            plinth_config::FocusMode::Paragraph
                        }
                    } else {
                        plinth_config::FocusMode::Off
                    };
                    let was_on = self.config.markdown_focus_mode().is_on();
                    self.config.markdown_focus = Some(target);
                    if was_on != target.is_on() {
                        self.apply_markdown_focus(target.is_on());
                    }
                }
            }
            Setting::MarkdownTypewriterSyncFocus => {
                self.config.markdown_typewriter_sync_focus = Some(on);
                if on
                    && self.config.markdown_typewriter == Some(true)
                    && !self.config.markdown_focus_mode().is_on()
                {
                    self.config.markdown_focus = Some(plinth_config::FocusMode::Paragraph);
                    self.apply_markdown_focus(true);
                }
            }
            Setting::MarkdownCopyAsMarkdown => {
                self.config.markdown_copy_as_markdown = Some(on);
            }
            Setting::MarkdownPasteHtmlAsMarkdown => {
                self.config.markdown_paste_html_as_markdown = Some(on);
            }
            Setting::SpellCheck => {
                self.config.markdown_spell_check = Some(on);
                self.invalidate_spelling();
            }
            Setting::SpellAutoCorrect => {
                self.config.markdown_spell_auto_correct = Some(on);
            }
            Setting::MarkdownSmartQuotes => {
                self.config.markdown_smart_quotes = Some(on);
            }
            Setting::MarkdownSmartDashes => {
                self.config.markdown_smart_dashes = Some(on);
            }
            Setting::MarkdownTextReplacements => {
                self.config.markdown_text_replacements = Some(on);
            }
            _ => return false,
        }
        true
    }

    /// 判断「编辑器 › 源码与差异」分组中的各项设置是否全部处于默认值。
    pub(crate) fn source_diff_is_default(&self) -> bool {
        self.config.editor_size.is_none()
            && self.config.tab_width.is_none()
            && self.config.line_numbers.is_none()
            && self.config.word_wrap.is_none()
            && self.config.diff_inline.is_none()
            && self.config.markdown_shortcuts.is_none()
    }

    /// 将「编辑器 › 源码与差异」分组中的全部设置恢复为默认值。
    pub(in crate::app) fn reset_source_diff_settings(&mut self) {
        if self.source_diff_is_default() {
            return;
        }
        if matches!(
            &self.settings.editing,
            Some((Setting::EditorSize | Setting::TabWidth, _))
        ) {
            self.finish_setting_edit();
        }
        self.config.editor_size = None;
        self.config.tab_width = None;
        self.config.line_numbers = None;
        self.config.word_wrap = None;
        self.config.diff_inline = None;
        self.config.markdown_shortcuts = None;
        self.motion.gutter_hover_fade = None;
        self.motion.gutter_hover_line = None;
        self.editor.tab_width = plinth_editor::Editor::default().tab_width;
        self.apply_fonts().ok();
        self.apply_diff_layout();
        self.relayout();
        self.save_config();
        self.request_redraw();
    }
}
