//! A logical setting owns exactly the same fields for comparison, reset and undo.
//! An empty destination extracts a patch without retaining unrelated preferences.
use super::*;
use crate::layout::settings::FileSwitch as File;

macro_rules! field {
    ($c:ident, $dest:ident, $modified:expr, $($name:ident),+) => {{
        if let Some(out) = $dest {
            $(out.$name.clone_from(&$c.$name);)+
        }
        $modified
    }};
}

pub(super) fn preference(s: Setting, c: &Config, dest: Option<&mut Config>) -> bool {
    use crate::layout::QuickFont::*;
    use Setting::*;
    match s {
        QuickFont(UiLatin) => field!(c, dest, c.ui_latin_font.is_some(), ui_latin_font),
        QuickFont(UiCjk) => field!(c, dest, c.ui_cjk_font.is_some(), ui_cjk_font),
        QuickFont(BodyLatin) => field!(
            c,
            dest,
            c.markdown_latin_font.is_some(),
            markdown_latin_font
        ),
        QuickFont(BodyCjk) => field!(c, dest, c.markdown_cjk_font.is_some(), markdown_cjk_font),
        QuickFont(CodeLatin) => field!(c, dest, c.editor_latin_font.is_some(), editor_latin_font),
        QuickFont(CodeCjk) => field!(c, dest, c.editor_cjk_font.is_some(), editor_cjk_font),
        Motion(effect) => {
            let value = c.ui_motion.get(effect);
            if let Some(out) = dest {
                out.ui_motion.set(effect, value);
            }
            value.is_some_and(|v| v != effect.default_enabled())
        }
        StatusBarReadTime => field!(
            c,
            dest,
            c.status_bar_show_read_time == Some(false),
            status_bar_show_read_time
        ),
        KeySearch => !c.shortcuts.is_empty(),
        item if item.is_pandoc_path() => {
            field!(c, dest, c.export_pandoc_path.is_some(), export_pandoc_path)
        }
        item if item.is_image_upload_port() => field!(
            c,
            dest,
            c.markdown_image_upload_port.is_some(),
            markdown_image_upload_port
        ),
        Language => field!(c, dest, c.language.is_some(), language),
        RestoreWindow => field!(c, dest, c.restore_window == Some(false), restore_window),
        DeveloperMode => field!(
            c,
            dest,
            c.ui_developer_mode == Some(true),
            ui_developer_mode
        ),
        MarkdownLayoutGuides => field!(
            c,
            dest,
            c.ui_markdown_layout_guides == Some(true),
            ui_markdown_layout_guides
        ),
        RemoteImages => field!(
            c,
            dest,
            c.markdown_remote_images == Some(true),
            markdown_remote_images
        ),
        UiZoom => field!(c, dest, c.ui_zoom.unwrap_or(100) != 100, ui_zoom),
        StatusBarMode => field!(
            c,
            dest,
            c.status_bar_mode.is_some() || c.status_bar.is_some(),
            status_bar_mode,
            status_bar
        ),
        StatusBarAutoFade => field!(
            c,
            dest,
            c.status_bar_auto_fade == Some(true),
            status_bar_auto_fade
        ),
        TextDirection => field!(
            c,
            dest,
            c.markdown_text_direction
                .is_some_and(|v| v != Default::default()),
            markdown_text_direction
        ),
        EditorSurface => field!(
            c,
            dest,
            c.ui_editor_surface.is_some_and(|v| v != Default::default()),
            ui_editor_surface
        ),
        SidebarSurface => field!(
            c,
            dest,
            c.ui_sidebar_surface
                .is_some_and(|v| v != Default::default()),
            ui_sidebar_surface
        ),
        LayoutPreset => field!(
            c,
            dest,
            c.ui_layout_preset.is_some_and(|v| v != Default::default()),
            ui_layout_preset
        ),
        TabBarMode => field!(
            c,
            dest,
            c.ui_tab_bar_mode.is_some_and(|v| v != Default::default()),
            ui_tab_bar_mode
        ),
        TabStyle => field!(
            c,
            dest,
            c.ui_tab_style.is_some_and(|v| v != Default::default()),
            ui_tab_style
        ),
        IconStyle => field!(
            c,
            dest,
            c.ui_icon_style.is_some_and(|v| v != Default::default()),
            ui_icon_style
        ),
        FileIcons | FileIconThemes => field!(
            c,
            dest,
            c.ui_file_icon_theme.is_some()
                || c.ui_file_icons.is_some_and(|v| v != Default::default()),
            ui_file_icons,
            ui_file_icon_theme
        ),
        HideMarkdownExt => field!(
            c,
            dest,
            c.ui_hide_markdown_extension == Some(false),
            ui_hide_markdown_extension
        ),
        TreeMenuStyle => field!(
            c,
            dest,
            c.ui_tree_menu_style
                .is_some_and(|v| v != Default::default()),
            ui_tree_menu_style
        ),
        AppMenuButton => field!(c, dest, c.ui_menu_button == Some(false), ui_menu_button),
        MarkdownHideSyntax => field!(
            c,
            dest,
            c.markdown_hide_syntax == Some(true),
            markdown_hide_syntax
        ),
        SelectionToolbar => field!(
            c,
            dest,
            c.markdown_selection_toolbar == Some(false),
            markdown_selection_toolbar
        ),
        MarkdownAutoPair => field!(
            c,
            dest,
            c.markdown_auto_pair == Some(false),
            markdown_auto_pair
        ),
        MarkdownShortcuts => field!(
            c,
            dest,
            c.markdown_shortcuts == Some(false),
            markdown_shortcuts
        ),
        MarkdownTabEscape => field!(
            c,
            dest,
            c.markdown_tab_escape == Some(false),
            markdown_tab_escape
        ),
        OpenFolder => field!(
            c,
            dest,
            c.open_folder_in_new_window.is_some(),
            open_folder_in_new_window
        ),
        DropFolder => field!(
            c,
            dest,
            c.drop_folder.is_some_and(|v| v != Default::default()),
            drop_folder
        ),
        ImageLocation => field!(
            c,
            dest,
            c.markdown_image_folder.is_some(),
            markdown_image_folder
        ),
        ImageAskName => field!(
            c,
            dest,
            c.markdown_ask_image_name == Some(true),
            markdown_ask_image_name
        ),
        ImageSyntax => field!(
            c,
            dest,
            c.markdown_image_html == Some(true),
            markdown_image_html
        ),
        ImageAlt => field!(
            c,
            dest,
            c.markdown_image_empty_alt == Some(true),
            markdown_image_empty_alt
        ),
        ImageName => field!(
            c,
            dest,
            c.markdown_image_name.is_some(),
            markdown_image_name
        ),
        MarkdownDropFileAction => field!(
            c,
            dest,
            c.markdown_drop_file_action
                .is_some_and(|v| v != Default::default()),
            markdown_drop_file_action
        ),
        _ => workspace_and_document_preference(s, c, dest),
    }
}

fn workspace_and_document_preference(s: Setting, c: &Config, dest: Option<&mut Config>) -> bool {
    use Setting::*;
    match s {
        SyncConflictPolicy => field!(
            c,
            dest,
            c.sync_conflict_policy
                .is_some_and(|v| v != Default::default()),
            sync_conflict_policy
        ),
        ImportLocalizeImages => field!(
            c,
            dest,
            c.import_localize_images == Some(false),
            import_localize_images
        ),
        ImportOpenAfter => field!(
            c,
            dest,
            c.import_open_after == Some(false),
            import_open_after
        ),
        ExportPdfPageSize => field!(
            c,
            dest,
            c.export_pdf_page_size.is_some(),
            export_pdf_page_size
        ),
        ExportHtmlInlineAssets => field!(
            c,
            dest,
            c.export_html_inline_assets == Some(false),
            export_html_inline_assets
        ),
        ExportMarkdownFrontMatter => field!(
            c,
            dest,
            c.export_markdown_front_matter.is_some(),
            export_markdown_front_matter
        ),
        Theme => field!(
            c,
            dest,
            c.theme
                .is_some_and(|v| v != plinth_config::ThemeChoice::Auto),
            theme
        ),
        LightTheme => field!(c, dest, c.light_theme.is_some(), light_theme),
        DarkTheme => field!(c, dest, c.dark_theme.is_some(), dark_theme),
        UiFont => field!(c, dest, c.ui_font.is_some(), ui_font),
        BodyFont => field!(c, dest, c.markdown_body_font.is_some(), markdown_body_font),
        HeadingFont => field!(
            c,
            dest,
            c.markdown_heading_font.is_some(),
            markdown_heading_font
        ),
        CodeFont | EditorFont => field!(c, dest, c.editor_font.is_some(), editor_font),
        MarkdownFontSize => field!(
            c,
            dest,
            c.markdown_font_size.is_some() && c.markdown_custom_font_size != Some(false),
            markdown_font_size,
            markdown_custom_font_size
        ),
        BodyFontWeight => field!(
            c,
            dest,
            c.markdown_font_weight.unwrap_or(Config::FONT_WEIGHT) != Config::FONT_WEIGHT,
            markdown_font_weight
        ),
        LineHeight => field!(
            c,
            dest,
            c.markdown_line_height.is_some(),
            markdown_line_height
        ),
        LetterSpacing => field!(
            c,
            dest,
            c.markdown_letter_spacing.is_some(),
            markdown_letter_spacing
        ),
        ContentWidth => field!(
            c,
            dest,
            c.markdown_content_width.is_some() || c.markdown_text_width.is_some(),
            markdown_content_width,
            markdown_text_width
        ),
        ParagraphSpacing => field!(
            c,
            dest,
            c.markdown_paragraph_spacing.is_some(),
            markdown_paragraph_spacing
        ),
        FirstLineIndent => field!(
            c,
            dest,
            c.markdown_first_line_indent.unwrap_or_default() != 0,
            markdown_first_line_indent
        ),
        EditorSize => field!(
            c,
            dest,
            c.editor_size
                .is_some_and(|size| (size - crate::theme::CODE_FONT).abs() > f32::EPSILON),
            editor_size
        ),
        TabWidth => field!(
            c,
            dest,
            c.tab_width.is_some_and(|width| width != 4),
            tab_width
        ),
        AutoSave => field!(c, dest, !c.save_after_idle(), auto_save),
        SaveOnSwitch => {
            field!(
                c,
                dest,
                c.save_on_switch.is_some_and(
                    |v| v != (c.auto_save == Some(plinth_config::AutoSave::OnFocusChange))
                ),
                save_on_switch
            )
        }
        DefaultLineEnding => field!(
            c,
            dest,
            c.default_line_ending
                .is_some_and(|v| v != Default::default()),
            default_line_ending
        ),
        StartupBehavior => field!(
            c,
            dest,
            c.effective_startup_behavior() != Config::default().effective_startup_behavior(),
            startup_behavior,
            restore_folder
        ),
        DefaultFileLocation => field!(
            c,
            dest,
            c.default_file_location.is_some(),
            default_file_location
        ),
        FilesVisibility => field!(
            c,
            dest,
            c.files_visibility.is_some_and(|v| v != Default::default()),
            files_visibility
        ),
        ShowHiddenFiles => field!(
            c,
            dest,
            c.files_show_hidden == Some(true),
            files_show_hidden
        ),
        FilesRespectGitignore => field!(
            c,
            dest,
            c.files_respect_gitignore == Some(true),
            files_respect_gitignore
        ),
        FilesFilterMode => field!(
            c,
            dest,
            c.files_filter_mode.is_some_and(|v| v != Default::default()),
            files_filter_mode
        ),
        FilesShowNotes => field!(c, dest, c.files_show_notes == Some(false), files_show_notes),
        FilesShowAttachments => field!(
            c,
            dest,
            c.files_show_attachments == Some(false),
            files_show_attachments
        ),
        FilesShowConfig => field!(
            c,
            dest,
            c.files_show_config == Some(false),
            files_show_config
        ),
        FilesShowCode => field!(c, dest, c.files_show_code == Some(false), files_show_code),
        FilesCustomFormats => field!(
            c,
            dest,
            !c.files_custom_formats.is_empty(),
            files_custom_formats
        ),
        FilesExclude => field!(c, dest, !c.files_exclude.is_empty(), files_exclude),
        TemplatesFolder => field!(c, dest, c.templates_folder.is_some(), templates_folder),
        TemplateDateFormat => field!(
            c,
            dest,
            c.template_date_format.is_some(),
            template_date_format
        ),
        TemplateTimeFormat => field!(
            c,
            dest,
            c.template_time_format.is_some(),
            template_time_format
        ),
        WordWrap => field!(c, dest, c.word_wrap.is_some(), word_wrap),
        Outline => field!(c, dest, c.outline == Some(false), outline),
        LineNumbers => field!(
            c,
            dest,
            c.line_numbers.is_some_and(|v| v != Default::default()),
            line_numbers
        ),
        DiffInline => field!(c, dest, c.diff_inline == Some(true), diff_inline),
        CompactFolders => field!(c, dest, c.compact_folders == Some(false), compact_folders),
        MarkdownLineNumbers => field!(
            c,
            dest,
            c.markdown_line_numbers == Some(true),
            markdown_line_numbers
        ),
        MarkdownCodeLineNumbers => field!(
            c,
            dest,
            c.markdown_code_line_numbers == Some(true),
            markdown_code_line_numbers
        ),
        MarkdownPreserveLineBreaks => field!(
            c,
            dest,
            c.markdown_preserve_line_breaks == Some(false),
            markdown_preserve_line_breaks
        ),
        MarkdownFocus => field!(
            c,
            dest,
            c.markdown_focus.is_some_and(|v| v != Default::default()),
            markdown_focus
        ),
        MarkdownTypewriter => field!(
            c,
            dest,
            c.markdown_typewriter == Some(true),
            markdown_typewriter
        ),
        _ => service_or_export_preference(s, c, dest),
    }
}

fn service_or_export_preference(s: Setting, c: &Config, dest: Option<&mut Config>) -> bool {
    use Setting::*;
    match s {
        CheckUpdates => field!(
            c,
            dest,
            c.update_auto_check == Some(false),
            update_auto_check
        ),
        UpdateChannel => field!(c, dest, c.update_channel.is_some(), update_channel),
        NetworkProxy => field!(
            c,
            dest,
            c.network_proxy.is_some() || c.system_proxy == Some(false),
            network_proxy,
            system_proxy
        ),
        TerminalShell => field!(c, dest, c.terminal_shell.is_some(), terminal_shell),
        TerminalPosition => field!(c, dest, c.terminal_right == Some(true), terminal_right),
        TerminalTabPosition => field!(
            c,
            dest,
            c.terminal_vertical_tabs == Some(true),
            terminal_vertical_tabs
        ),
        TerminalFont => field!(c, dest, c.terminal_font.is_some(), terminal_font),
        TerminalSize => field!(c, dest, c.terminal_size.is_some(), terminal_size),
        TerminalCopyOnSelect => field!(
            c,
            dest,
            c.terminal_copy_on_select == Some(true),
            terminal_copy_on_select
        ),
        TerminalConfirmClose => field!(
            c,
            dest,
            c.terminal_confirm_close == Some(false),
            terminal_confirm_close
        ),
        TerminalPrompt => field!(c, dest, c.terminal_prompt == Some(false), terminal_prompt),
        TerminalShellIntegration => field!(
            c,
            dest,
            c.terminal_shell_integration == Some(false),
            terminal_shell_integration
        ),
        TerminalApplicationPriority => field!(
            c,
            dest,
            c.terminal_application_priority == Some(true),
            terminal_application_priority
        ),
        TerminalOptionAsMeta => field!(
            c,
            dest,
            c.option_as_meta
                .is_some_and(|v| v != plinth_config::OptionAsMeta::Left),
            option_as_meta
        ),
        TerminalModule => field!(c, dest, c.terminal_enabled == Some(true), terminal_enabled),
        ExperimentalExtensions => field!(
            c,
            dest,
            c.experimental_extensions == Some(false),
            experimental_extensions
        ),
        ExternalFileOpen => field!(
            c,
            dest,
            c.external_file_open
                .is_some_and(|v| v != Default::default()),
            external_file_open
        ),
        QuitOnLastWindowClose => field!(
            c,
            dest,
            c.quit_on_last_window_close == Some(true),
            quit_on_last_window_close
        ),
        WordCountUnit => field!(
            c,
            dest,
            c.ui_word_count_unit
                .is_some_and(|v| v != Default::default()),
            ui_word_count_unit
        ),
        UiAnimations => field!(c, dest, c.ui_animations.is_some(), ui_animations),
        SidebarVibrancy => field!(
            c,
            dest,
            c.ui_sidebar_vibrancy == Some(true),
            ui_sidebar_vibrancy
        ),
        SidebarTransparency => field!(
            c,
            dest,
            c.ui_sidebar_transparency.is_some(),
            ui_sidebar_transparency
        ),
        AutoSpaceCjk => field!(
            c,
            dest,
            c.markdown_auto_space_cjk == Some(true),
            markdown_auto_space_cjk
        ),
        AutoPairCjk => field!(
            c,
            dest,
            c.markdown_auto_pair_cjk == Some(false),
            markdown_auto_pair_cjk
        ),
        CornerQuotes => field!(
            c,
            dest,
            c.markdown_corner_quotes == Some(true),
            markdown_corner_quotes
        ),
        CjkShortcuts => field!(
            c,
            dest,
            c.markdown_cjk_shortcuts == Some(false),
            markdown_cjk_shortcuts
        ),
        MarkdownSmartQuotes => field!(
            c,
            dest,
            c.markdown_smart_quotes == Some(true),
            markdown_smart_quotes
        ),
        MarkdownSmartDashes => field!(
            c,
            dest,
            c.markdown_smart_dashes == Some(true),
            markdown_smart_dashes
        ),
        MarkdownTextReplacements => field!(
            c,
            dest,
            c.markdown_text_replacements == Some(true),
            markdown_text_replacements
        ),
        MarkdownTypewriterSyncFocus => field!(
            c,
            dest,
            c.markdown_typewriter_sync_focus == Some(true),
            markdown_typewriter_sync_focus
        ),
        MarkdownLinkClick => field!(
            c,
            dest,
            c.markdown_link_click
                .is_some_and(|v| v != Default::default()),
            markdown_link_click
        ),
        MarkdownCopyAsMarkdown => field!(
            c,
            dest,
            c.markdown_copy_as_markdown == Some(false),
            markdown_copy_as_markdown
        ),
        MarkdownPasteHtmlAsMarkdown => field!(
            c,
            dest,
            c.markdown_paste_html_as_markdown == Some(false),
            markdown_paste_html_as_markdown
        ),
        SpellCheck => field!(
            c,
            dest,
            c.markdown_spell_check == Some(true),
            markdown_spell_check
        ),
        SpellAutoCorrect => field!(
            c,
            dest,
            c.markdown_spell_auto_correct == Some(true),
            markdown_spell_auto_correct
        ),
        SpellCheckDictionary => field!(
            c,
            dest,
            c.markdown_spell_check_dictionary
                .as_ref()
                .is_some_and(|v| !v.is_empty()),
            markdown_spell_check_dictionary
        ),
        MarkdownStrictMode => field!(
            c,
            dest,
            c.markdown_strict_mode == Some(true),
            markdown_strict_mode
        ),
        MarkdownBulletMarker => field!(
            c,
            dest,
            c.markdown_bullet_marker
                .is_some_and(|v| v != Default::default()),
            markdown_bullet_marker
        ),
        MarkdownFrontMatterView => field!(
            c,
            dest,
            c.markdown_front_matter_view
                .is_some_and(|v| v != Default::default()),
            markdown_front_matter_view
        ),
        MarkdownHideEmptyFrontMatter => field!(
            c,
            dest,
            c.markdown_hide_empty_front_matter == Some(true),
            markdown_hide_empty_front_matter
        ),
        _ => syntax_and_export_preference(s, c, dest),
    }
}

fn syntax_and_export_preference(s: Setting, c: &Config, dest: Option<&mut Config>) -> bool {
    use Setting::*;
    match s {
        MarkdownExtHighlight => field!(
            c,
            dest,
            c.markdown_ext_highlight == Some(false),
            markdown_ext_highlight
        ),
        MarkdownExtSuperSub => field!(
            c,
            dest,
            c.markdown_ext_super_sub == Some(false),
            markdown_ext_super_sub
        ),
        MarkdownExtWikiLinks => field!(
            c,
            dest,
            c.markdown_ext_wiki_links == Some(false),
            markdown_ext_wiki_links
        ),
        MarkdownExtFootnotes => field!(
            c,
            dest,
            c.markdown_ext_footnotes == Some(false),
            markdown_ext_footnotes
        ),
        MarkdownExtCallouts => field!(
            c,
            dest,
            c.markdown_ext_callouts == Some(false),
            markdown_ext_callouts
        ),
        MarkdownExtComments => field!(
            c,
            dest,
            c.markdown_ext_comments == Some(false),
            markdown_ext_comments
        ),
        MarkdownCodeWordWrap => field!(
            c,
            dest,
            c.markdown_code_word_wrap == Some(false),
            markdown_code_word_wrap
        ),
        MarkdownMathEnabled => field!(
            c,
            dest,
            c.markdown_math_enabled == Some(false),
            markdown_math_enabled
        ),
        MarkdownMathSingleDollar => field!(
            c,
            dest,
            c.markdown_math_single_dollar == Some(false),
            markdown_math_single_dollar
        ),
        MarkdownMathLatexDelimiters => field!(
            c,
            dest,
            c.markdown_math_latex_delimiters == Some(false),
            markdown_math_latex_delimiters
        ),
        MarkdownTaskStrikethrough => field!(
            c,
            dest,
            c.markdown_task_strikethrough == Some(false),
            markdown_task_strikethrough
        ),
        MarkdownExtEmoji => field!(
            c,
            dest,
            c.markdown_ext_emoji == Some(false),
            markdown_ext_emoji
        ),
        MarkdownExtAutolink => field!(
            c,
            dest,
            c.markdown_ext_autolink == Some(false),
            markdown_ext_autolink
        ),
        MarkdownExtToc => field!(c, dest, c.markdown_ext_toc == Some(false), markdown_ext_toc),
        MarkdownTableHorizontalScroll => field!(
            c,
            dest,
            c.markdown_table_horizontal_scroll == Some(false),
            markdown_table_horizontal_scroll
        ),
        MarkdownMathAlign => field!(
            c,
            dest,
            c.markdown_math_align.is_some(),
            markdown_math_align
        ),
        MarkdownMermaidEnabled => field!(
            c,
            dest,
            c.markdown_mermaid_enabled == Some(false),
            markdown_mermaid_enabled
        ),
        MarkdownDiagramCollapseTall => field!(
            c,
            dest,
            c.markdown_diagram_collapse_tall == Some(false),
            markdown_diagram_collapse_tall
        ),
        NewDocDefaultH1 => field!(
            c,
            dest,
            c.markdown_new_doc_default_h1 == Some(true),
            markdown_new_doc_default_h1
        ),
        CollapseTallBlocks => field!(
            c,
            dest,
            c.markdown_collapse_tall_blocks == Some(true),
            markdown_collapse_tall_blocks
        ),
        HeadingShortcutsTypora => field!(
            c,
            dest,
            c.markdown_heading_shortcuts_typora == Some(true),
            markdown_heading_shortcuts_typora
        ),
        MarkdownCollapsibleHeadings => field!(
            c,
            dest,
            c.markdown_collapsible_headings == Some(false),
            markdown_collapsible_headings
        ),
        MarkdownDragHeadingSection => field!(
            c,
            dest,
            c.markdown_drag_heading_section == Some(false),
            markdown_drag_heading_section
        ),
        SidebarDensity => field!(
            c,
            dest,
            c.ui_sidebar_density
                .is_some_and(|v| v != Default::default()),
            ui_sidebar_density
        ),
        ConfirmDelete => field!(c, dest, c.confirm_delete == Some(false), confirm_delete),
        TrashDestination => field!(
            c,
            dest,
            c.trash_destination.is_some_and(|v| v != Default::default()),
            trash_destination
        ),
        DefaultFileExtension => field!(
            c,
            dest,
            c.default_file_extension
                .is_some_and(|v| v != Default::default()),
            default_file_extension
        ),
        DefaultFileName => field!(
            c,
            dest,
            c.default_file_name.is_some_and(|v| v != Default::default()),
            default_file_name
        ),
        FileTreeSortOrder => field!(
            c,
            dest,
            c.file_tree_sort_order
                .is_some_and(|v| v != Default::default()),
            file_tree_sort_order
        ),
        AutoUpdateLinksOnRename => field!(
            c,
            dest,
            c.auto_update_links_on_rename
                .is_some_and(|v| v != Default::default()),
            auto_update_links_on_rename
        ),
        ImageInsertAction => field!(
            c,
            dest,
            c.markdown_image_insert_action
                .is_some_and(|v| v != Default::default()),
            markdown_image_insert_action
        ),
        ImageRelativePath => field!(
            c,
            dest,
            c.markdown_image_path_style
                .is_some_and(|v| v != Default::default()),
            markdown_image_path_style
        ),
        ImageEscapeUrl => field!(
            c,
            dest,
            c.markdown_escape_image_url == Some(true),
            markdown_escape_image_url
        ),
        ImageLocalizeRemote => field!(
            c,
            dest,
            c.markdown_image_localize_remote == Some(true),
            markdown_image_localize_remote
        ),
        ExportAfterAction => field!(
            c,
            dest,
            c.export_after_action.is_some(),
            export_after_action
        ),
        ExportPdfOutline => field!(
            c,
            dest,
            c.export_pdf_include_outline.is_some(),
            export_pdf_include_outline
        ),
        ExportPdfHeaderFooter => field!(
            c,
            dest,
            c.export_pdf_header_footer.is_some(),
            export_pdf_header_footer
        ),
        ExportImageScale => field!(c, dest, c.export_image_scale.is_some(), export_image_scale),
        ExportMarkdownWikilinks => field!(
            c,
            dest,
            c.export_markdown_wikilinks_to_relative.is_some(),
            export_markdown_wikilinks_to_relative
        ),
        FileSwitch(File::HotExit) => field!(c, dest, c.hot_exit == Some(false), hot_exit),
        FileSwitch(File::ConfirmClose) => {
            field!(c, dest, c.confirm_close == Some(true), confirm_close)
        }
        FileSwitch(File::ConfirmDragAndDrop) => field!(
            c,
            dest,
            c.confirm_drag_and_drop == Some(false),
            confirm_drag_and_drop
        ),
        FileSwitch(File::RememberRecentFiles) => field!(
            c,
            dest,
            c.remember_recent_files == Some(false),
            remember_recent_files
        ),
        FileSwitch(File::TrimTrailingWhitespace) => field!(
            c,
            dest,
            c.trim_trailing_whitespace == Some(true),
            trim_trailing_whitespace
        ),
        FileSwitch(File::InsertFinalNewline) => {
            field!(
                c,
                dest,
                c.insert_final_newline == Some(true),
                insert_final_newline
            )
        }
        // Actions, subpage entries, managed resources, permissions and credentials.
        _ => false,
    }
}

pub(super) fn patch(c: &Config, items: &[Setting]) -> Config {
    let mut out = Config::default();
    for &s in items {
        preference(s, c, Some(&mut out));
    }
    out
}
