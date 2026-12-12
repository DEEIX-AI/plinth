//! 配置文件的节与字段映射表（键名、JSON 读入校验与序列化写回）。

use super::*;

/// 一项设置在配置文件里的写法：键名、读入和写回。
///
/// 解析、序列化以及写回时保留不认识的键，都以 [`Config::SECTIONS`] 和 [`Config::TOP_LEVEL`] 两张表
/// 为准；新增一项设置在对应的表里加一行即可。
pub(super) struct Field<T> {
    /// 键名：节内的键（如 `size`），或顶层的键（如 `theme`）。
    pub(super) key: &'static str,
    /// 把 `value` 读入 `target`；类型不符、超出范围等问题记入 `problems`，文案中用 `name`（如
    /// `editor.size`）指代这一项。
    pub(super) read: fn(target: &mut T, value: &Json, name: &str, problems: &mut Vec<String>),
    /// 返回要写出的值；`None` 表示用户没写过，不写出。
    pub(super) write: fn(target: &T) -> Option<Json>,
}

/// 布尔设置的 [`Field`]：键名和 [`Config`] 中对应的字段。
macro_rules! bool_field {
    ($key:literal, $field:ident) => {
        Field {
            key: $key,
            read: |config, value, name, problems| config.$field = read_bool(value, name, problems),
            write: |config| config.$field.map(Json::Bool),
        }
    };
}

/// 字符串设置的 [`Field`]：键名和 [`Config`] 中对应的字段，读入规则见 [`read_string`]。
macro_rules! string_field {
    ($key:literal, $field:ident) => {
        Field {
            key: $key,
            read: |config, value, name, problems| {
                config.$field = read_string(value, name, problems)
            },
            write: |config| config.$field.clone().map(Json::String),
        }
    };
}

impl Config {
    /// 配置文件中的各节（顶层值为对象的键）和其中的设置，按写出的顺序排列。
    pub(super) const SECTIONS: &[(&str, &[Field<Self>])] = &[
        ("editor", Self::EDITOR),
        ("ui", Self::UI),
        ("tree", Self::TREE),
        ("files", Self::FILES),
        ("markdown", Self::MARKDOWN),
        ("update", Self::UPDATE),
        ("terminal", Self::TERMINAL),
        ("network", Self::NETWORK),
        ("keyboard", Self::KEYBOARD),
        ("format", Self::FORMAT),
        ("attribution", Self::ATTRIBUTION),
        ("import", Self::IMPORT),
        ("export", Self::EXPORT),
        ("sync", Self::SYNC),
        ("experimental", Self::EXPERIMENTAL),
    ];

    const FILES: &[Field<Self>] = &[
        Field {
            key: "exclude",
            read: |config, value, name, problems| {
                let Some(items) = value.as_array() else {
                    problems.push(t!("config-not-array", name = name));
                    return;
                };
                for item in items {
                    if let Some(pattern) = item.as_str() {
                        config.files_exclude.push(pattern.to_owned());
                    } else {
                        problems.push(t!("config-item-not-string", name = name));
                    }
                }
            },
            write: |config| {
                (!config.files_exclude.is_empty()).then(|| {
                    Json::Array(
                        config
                            .files_exclude
                            .iter()
                            .cloned()
                            .map(Json::String)
                            .collect(),
                    )
                })
            },
        },
        bool_field!("rememberRecent", remember_recent_files),
        Field {
            key: "visibility",
            read: |config, value, name, problems| {
                config.files_visibility = match value.as_str() {
                    Some("all") => Some(FileTreeVisibility::All),
                    Some("supported") => Some(FileTreeVisibility::SupportedOnly),
                    Some("custom") => Some(FileTreeVisibility::Custom),
                    _ => {
                        problems.push(t!("config-files-visibility-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .files_visibility
                    .map(|v| Json::String(v.name().into()))
            },
        },
        Field {
            key: "eol",
            read: |config, value, name, problems| {
                config.default_line_ending = match value.as_str() {
                    Some("lf") => Some(DefaultEol::Lf),
                    Some("crlf") => Some(DefaultEol::CrLf),
                    _ => {
                        problems.push(t!("config-eol-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .default_line_ending
                    .map(|eol| Json::String(eol.name().into()))
            },
        },
        bool_field!("insertFinalNewline", insert_final_newline),
        bool_field!("confirmDelete", confirm_delete),
        Field {
            key: "trashDestination",
            read: |config, value, name, problems| {
                config.trash_destination = match value.as_str() {
                    Some("system-trash") => Some(TrashDestination::SystemTrash),
                    Some("workspace-trash") => Some(TrashDestination::WorkspaceTrash),
                    Some("permanent") => Some(TrashDestination::Permanent),
                    _ => {
                        problems.push(t!("config-trash-destination-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .trash_destination
                    .map(|dest| Json::String(dest.name().into()))
            },
        },
        Field {
            key: "defaultExtension",
            read: |config, value, name, problems| {
                config.default_file_extension = match value.as_str() {
                    Some("md" | ".md") => Some(DefaultNoteExt::Md),
                    Some("markdown" | ".markdown") => Some(DefaultNoteExt::Markdown),
                    Some("txt" | ".txt") => Some(DefaultNoteExt::Txt),
                    _ => {
                        problems.push(t!("config-default-extension-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .default_file_extension
                    .map(|ext| Json::String(ext.name().into()))
            },
        },
        Field {
            key: "sortOrder",
            read: |config, value, name, problems| {
                config.file_tree_sort_order = match value.as_str() {
                    Some("name-asc") => Some(FileTreeSortOrder::NameAsc),
                    Some("name-desc") => Some(FileTreeSortOrder::NameDesc),
                    Some("modified-desc") => Some(FileTreeSortOrder::ModifiedDesc),
                    Some("created-desc") => Some(FileTreeSortOrder::CreatedDesc),
                    _ => {
                        problems.push(t!("config-sort-order-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .file_tree_sort_order
                    .map(|order| Json::String(order.name().into()))
            },
        },
        Field {
            key: "autoUpdateLinks",
            read: |config, value, name, problems| {
                config.auto_update_links_on_rename = match value.as_str() {
                    Some("always") => Some(LinkUpdatePolicy::Always),
                    Some("ask") => Some(LinkUpdatePolicy::Ask),
                    Some("never") => Some(LinkUpdatePolicy::Never),
                    _ => {
                        problems.push(t!("config-link-update-policy-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .auto_update_links_on_rename
                    .map(|policy| Json::String(policy.name().into()))
            },
        },
    ];

    /// 顶层的单值设置，写在各节之后。
    pub(super) const TOP_LEVEL: &[Field<Self>] = &[
        Field {
            key: "theme",
            read: |config, value, name, problems| {
                config.theme = match value.as_str() {
                    Some("auto") => Some(ThemeChoice::Auto),
                    Some("dark") => Some(ThemeChoice::Dark),
                    Some("light") => Some(ThemeChoice::Light),
                    _ => {
                        problems.push(t!("config-theme-invalid", name = name));
                        None
                    }
                }
            },
            write: |config| {
                let theme = match config.theme? {
                    ThemeChoice::Auto => "auto",
                    ThemeChoice::Dark => "dark",
                    ThemeChoice::Light => "light",
                };
                Some(Json::String(theme.to_owned()))
            },
        },
        string_field!("lightTheme", light_theme),
        string_field!("darkTheme", dark_theme),
        Field {
            key: "language",
            read: |config, value, name, problems| {
                config.language = value.as_str().and_then(LocaleChoice::from_key);
                if config.language.is_none() {
                    problems.push(t!("config-language-invalid", name = name));
                }
            },
            write: |config| Some(Json::String(config.language?.key().to_owned())),
        },
    ];

    /// `editor` 一节。
    const EDITOR: &[Field<Self>] = &[
        string_field!("font", editor_font),
        Field {
            key: "size",
            read: |config, value, name, problems| {
                let label = t!("config-label-font-size");
                config.editor_size =
                    read_number(value, name, Config::EDITOR_SIZE_RANGE, label, problems)
            },
            write: |config| config.editor_size.map(number),
        },
        Field {
            key: "tabWidth",
            read: |config, value, name, problems| {
                let label = t!("config-label-tab-width");
                config.tab_width =
                    read_number(value, name, Config::TAB_WIDTH_RANGE, label, problems)
                        .filter(|v| {
                            let whole = v.fract() == 0.0;
                            if !whole {
                                let value = v.to_string();
                                problems.push(t!("config-not-integer", name = name, value = value));
                            }
                            whole
                        })
                        .map(|v| v as usize)
            },
            write: |config| config.tab_width.map(|width| Json::Number(width as f64)),
        },
        Field {
            key: "autoSave",
            // 早先的版本是开关：`true` 即切换焦点时保存。
            read: |config, value, name, problems| {
                config.auto_save = match (value, value.as_str()) {
                    (Json::Bool(false), _) | (_, Some("off")) => Some(AutoSave::Off),
                    (Json::Bool(true), _) | (_, Some("onFocusChange")) => {
                        Some(AutoSave::OnFocusChange)
                    }
                    (_, Some("afterDelay")) => Some(AutoSave::AfterDelay),
                    _ => {
                        problems.push(t!("config-auto-save-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                let value = match config.auto_save? {
                    AutoSave::Off => "off",
                    AutoSave::OnFocusChange => "onFocusChange",
                    AutoSave::AfterDelay => "afterDelay",
                };
                Some(Json::String(value.into()))
            },
        },
        bool_field!("hotExit", hot_exit),
        bool_field!("confirmClose", confirm_close),
        bool_field!("restoreFolder", restore_folder),
        Field {
            key: "startupBehavior",
            read: |config, value, name, problems| {
                config.startup_behavior = match value.as_str() {
                    Some("new-file") => Some(StartupBehavior::NewFile),
                    Some("restore-folders") => Some(StartupBehavior::RestoreFolders),
                    Some("restore-files-and-folders") => {
                        Some(StartupBehavior::RestoreFilesAndFolders)
                    }
                    _ => {
                        problems.push(t!("config-startup-behavior-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .startup_behavior
                    .map(|behavior| Json::String(behavior.name().into()))
            },
        },
        Field {
            key: "externalFileOpen",
            read: |config, value, name, problems| {
                config.external_file_open = match value.as_str() {
                    Some("standalone") => Some(ExternalFileOpen::Standalone),
                    Some("new-tab") => Some(ExternalFileOpen::NewTab),
                    Some("new-window") => Some(ExternalFileOpen::NewWindow),
                    _ => {
                        problems.push(t!("config-external-file-open-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .external_file_open
                    .map(|mode| Json::String(mode.name().into()))
            },
        },
        bool_field!("quitOnLastWindowClose", quit_on_last_window_close),
        string_field!("defaultFileLocation", default_file_location),
        bool_field!("openFolderInNewWindow", open_folder_in_new_window),
        Field {
            key: "dropFolder",
            read: |config, value, name, problems| {
                config.drop_folder = match value.as_str() {
                    Some("ask") => Some(FolderDrop::Ask),
                    Some("add") => Some(FolderDrop::Add),
                    Some("open") => Some(FolderDrop::Open),
                    _ => {
                        problems.push(t!("config-drop-folder-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                let value = match config.drop_folder? {
                    FolderDrop::Ask => "ask",
                    FolderDrop::Add => "add",
                    FolderDrop::Open => "open",
                };
                Some(Json::String(value.into()))
            },
        },
        bool_field!("stickyScroll", sticky_scroll),
        bool_field!("wordWrap", word_wrap),
        bool_field!("wholeLines", whole_lines),
        bool_field!("minimap", minimap),
        bool_field!("smoothScrolling", smooth_scrolling),
        bool_field!("outline", outline),
        Field {
            key: "renderWhitespace",
            read: |config, value, name, problems| {
                config.render_whitespace = match value.as_str() {
                    Some("none") => Some(RenderWhitespace::None),
                    Some("selection") => Some(RenderWhitespace::Selection),
                    Some("trailing") => Some(RenderWhitespace::Trailing),
                    Some("all") => Some(RenderWhitespace::All),
                    _ => {
                        problems.push(t!("config-render-whitespace-invalid", name = name));
                        None
                    }
                }
            },
            write: |config| {
                let value = match config.render_whitespace? {
                    RenderWhitespace::None => "none",
                    RenderWhitespace::Selection => "selection",
                    RenderWhitespace::Trailing => "trailing",
                    RenderWhitespace::All => "all",
                };
                Some(Json::String(value.to_owned()))
            },
        },
        bool_field!("diffInline", diff_inline),
        bool_field!("lineNumbers", line_numbers),
        bool_field!("statusBar", status_bar),
        bool_field!("restoreWindow", restore_window),
    ];

    /// `ui` 一节。
    const UI: &[Field<Self>] = &[
        string_field!("font", ui_font),
        bool_field!("animations", ui_animations),
        bool_field!("persistentTabs", ui_persistent_tabs),
        Field {
            key: "layoutPreset",
            read: |config, value, name, problems| {
                config.ui_layout_preset = match value.as_str() {
                    Some("minimal") => Some(LayoutPreset::Minimal),
                    Some("document") => Some(LayoutPreset::Document),
                    Some("workbench") => Some(LayoutPreset::Workbench),
                    _ => {
                        problems.push(t!("config-layout-preset-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .ui_layout_preset
                    .map(|choice| Json::String(choice.name().into()))
            },
        },
        Field {
            key: "tabBarMode",
            read: |config, value, name, problems| {
                config.ui_tab_bar_mode = match value.as_str() {
                    Some("multi-only") => Some(TabBarMode::MultiOnly),
                    Some("always") => Some(TabBarMode::Always),
                    _ => {
                        problems.push(t!("config-tab-bar-mode-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .ui_tab_bar_mode
                    .map(|choice| Json::String(choice.name().into()))
            },
        },
        bool_field!("hideMarkdownExtension", ui_hide_markdown_extension),
        Field {
            key: "treeMenuStyle",
            read: |config, value, name, problems| {
                config.ui_tree_menu_style = match value.as_str() {
                    Some("note-first") => Some(TreeMenuStyle::NoteFirst),
                    Some("file-explorer") => Some(TreeMenuStyle::FileExplorer),
                    _ => {
                        problems.push(t!("config-tree-menu-style-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .ui_tree_menu_style
                    .map(|choice| Json::String(choice.name().into()))
            },
        },
        bool_field!("menuButton", ui_menu_button),
        Field {
            key: "accentColor",
            read: |config, value, name, problems| match value.as_str() {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        config.ui_accent_color = None;
                    } else if let Some(normalized) = normalize_hex_rgb(trimmed) {
                        config.ui_accent_color = Some(normalized);
                    } else {
                        problems.push(t!("config-accent-color-invalid", name = name));
                        config.ui_accent_color = None;
                    }
                }
                None => problems.push(t!("config-not-string", name = name)),
            },
            write: |config| {
                config
                    .ui_accent_color
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| Json::String(s.to_owned()))
            },
        },
        Field {
            key: "wordCountUnit",
            read: |config, value, name, problems| {
                config.ui_word_count_unit = match value.as_str() {
                    Some("words") => Some(WordCountUnit::Words),
                    Some("characters") => Some(WordCountUnit::Characters),
                    Some("characters-with-spaces") => Some(WordCountUnit::CharactersWithSpaces),
                    _ => {
                        problems.push(t!("config-word-count-unit-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .ui_word_count_unit
                    .map(|choice| Json::String(choice.name().into()))
            },
        },
        Field {
            // 已移除性能悬浮监控：兼容旧配置文件，静默忽略并在写回时省略。
            key: "perfHud",
            read: |_, _, _, _| {},
            write: |_| None,
        },
        Field {
            key: "size",
            read: |config, value, name, problems| {
                let label = t!("config-label-font-size");
                config.ui_size = read_number(value, name, Config::UI_SIZE_RANGE, label, problems)
            },
            write: |config| config.ui_size.map(number),
        },
        Field {
            key: "zoom",
            read: |config, value, name, problems| {
                let label = t!("config-label-zoom");
                config.ui_zoom = read_number(value, name, Config::ZOOM_RANGE, label, problems)
                    .map(|zoom| zoom.round() as u16);
            },
            write: |config| config.ui_zoom.map(|zoom| number(f32::from(zoom))),
        },
        Field {
            key: "fontWeight",
            read: |config, value, name, problems| {
                let label = t!("config-label-font-weight");
                let range = Config::FONT_WEIGHT_RANGE;
                config.ui_font_weight =
                    read_number(value, name, range, label, problems).map(|w| w.round() as u16);
            },
            write: |config| {
                config
                    .ui_font_weight
                    .map(|weight| number(f32::from(weight)))
            },
        },
        Field {
            // `titleBarStyle` 在配置中是字符串，读入后只保留是否用系统的标题栏。
            key: "titleBarStyle",
            read: |config, value, name, problems| match value.as_str() {
                Some("custom") => config.ui_native_title_bar = Some(false),
                Some("native") => config.ui_native_title_bar = Some(true),
                _ => problems.push(t!("config-title-bar-style-invalid", name = name)),
            },
            write: |config| {
                let native = config.ui_native_title_bar?;
                Some(Json::String(
                    if native { "native" } else { "custom" }.into(),
                ))
            },
        },
    ];

    /// `tree` 一节。
    const TREE: &[Field<Self>] = &[
        bool_field!("confirmDragAndDrop", confirm_drag_and_drop),
        bool_field!("compactFolders", compact_folders),
        bool_field!("previewOnClick", preview_on_click),
    ];

    /// `markdown` 一节。
    const MARKDOWN: &[Field<Self>] = &[
        string_field!("bodyFont", markdown_body_font),
        string_field!("headingFont", markdown_heading_font),
        bool_field!("customFontSize", markdown_custom_font_size),
        Field {
            key: "fontSize",
            read: |config, value, name, problems| {
                let label = t!("config-label-font-size");
                config.markdown_font_size = read_number(
                    value,
                    name,
                    Config::MARKDOWN_FONT_SIZE_RANGE,
                    label,
                    problems,
                );
            },
            write: |config| config.markdown_font_size.map(number),
        },
        Field {
            key: "lineHeight",
            read: |config, value, name, problems| {
                let label = t!("config-label-line-height");
                config.markdown_line_height =
                    read_number(value, name, Config::LINE_HEIGHT_RANGE, label, problems);
            },
            write: |config| config.markdown_line_height.map(number),
        },
        Field {
            key: "contentWidth",
            read: |config, value, name, problems| {
                let label = t!("config-label-content-width");
                config.markdown_content_width =
                    read_number(value, name, Config::CONTENT_WIDTH_RANGE, label, problems)
                        .map(|w| w.round() as u16);
            },
            write: |config| config.markdown_content_width.map(|w| number(f32::from(w))),
        },
        Field {
            key: "paragraphSpacing",
            read: |config, value, name, problems| {
                let label = t!("config-label-paragraph-spacing");
                config.markdown_paragraph_spacing = read_number(
                    value,
                    name,
                    Config::PARAGRAPH_SPACING_RANGE,
                    label,
                    problems,
                );
            },
            write: |config| config.markdown_paragraph_spacing.map(number),
        },
        Field {
            key: "letterSpacing",
            read: |config, value, name, problems| {
                config.markdown_letter_spacing = read_number(
                    value,
                    name,
                    Config::LETTER_SPACING_RANGE,
                    t!("config-label-letter-spacing"),
                    problems,
                );
            },
            write: |config| config.markdown_letter_spacing.map(number),
        },
        bool_field!("remoteImages", markdown_remote_images),
        bool_field!("lineNumbers", markdown_line_numbers),
        bool_field!("codeLineNumbers", markdown_code_line_numbers),
        bool_field!("shortcuts", markdown_shortcuts),
        Field {
            key: "focusMode",
            read: |config, value, name, problems| {
                config.markdown_focus = match value {
                    Json::Bool(false) => Some(FocusMode::Off),
                    Json::Bool(true) => Some(FocusMode::Paragraph),
                    Json::String(s) if s == "off" => Some(FocusMode::Off),
                    Json::String(s) if s == "sentence" => Some(FocusMode::Sentence),
                    Json::String(s) if s == "paragraph" => Some(FocusMode::Paragraph),
                    _ => {
                        problems.push(t!("config-focus-mode-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_focus
                    .map(|mode| Json::String(mode.name().into()))
            },
        },
        bool_field!("typewriterMode", markdown_typewriter),
        bool_field!("typewriterSyncFocus", markdown_typewriter_sync_focus),
        bool_field!("autoSpaceCjk", markdown_auto_space_cjk),
        bool_field!("autoPairCjk", markdown_auto_pair_cjk),
        bool_field!("cornerQuotes", markdown_corner_quotes),
        bool_field!("cjkShortcuts", markdown_cjk_shortcuts),
        Field {
            key: "linkClick",
            read: |config, value, name, problems| {
                config.markdown_link_click = match value.as_str() {
                    Some("edit") => Some(LinkClickBehavior::Edit),
                    Some("open") => Some(LinkClickBehavior::Open),
                    _ => {
                        problems.push(t!("config-link-click-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_link_click
                    .map(|behavior| Json::String(behavior.name().into()))
            },
        },
        bool_field!("copyAsMarkdown", markdown_copy_as_markdown),
        bool_field!("pasteHtmlAsMarkdown", markdown_paste_html_as_markdown),
        bool_field!("spellCheck", markdown_spell_check),
        Field {
            key: "spellCheckDictionary",
            read: |config, value, name, problems| {
                let Some(items) = value.as_array() else {
                    problems.push(t!("config-not-array", name = name));
                    return;
                };
                let mut words = Vec::new();
                for item in items {
                    let Some(word) = item.as_str() else {
                        problems.push(t!("config-item-not-string", name = name));
                        continue;
                    };
                    let trimmed = word.trim();
                    if trimmed.is_empty()
                        || words
                            .iter()
                            .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
                    {
                        continue;
                    }
                    words.push(trimmed.to_owned());
                }
                config.markdown_spell_check_dictionary = (!words.is_empty()).then_some(words);
            },
            write: |config| {
                config
                    .markdown_spell_check_dictionary
                    .as_ref()
                    .filter(|words| !words.is_empty())
                    .map(|words| Json::Array(words.iter().cloned().map(Json::String).collect()))
            },
        },
        bool_field!("preserveLineBreaks", markdown_preserve_line_breaks),
        bool_field!("strictMode", markdown_strict_mode),
        Field {
            key: "frontMatterView",
            read: |config, value, name, problems| {
                config.markdown_front_matter_view = match value.as_str() {
                    Some("properties") => Some(FrontMatterView::Properties),
                    Some("source") => Some(FrontMatterView::Source),
                    Some("hidden") => Some(FrontMatterView::Hidden),
                    _ => {
                        problems.push(t!("config-front-matter-view-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_front_matter_view
                    .map(|mode| Json::String(mode.name().into()))
            },
        },
        bool_field!("hideEmptyFrontMatter", markdown_hide_empty_front_matter),
        Field {
            key: "bulletMarker",
            read: |config, value, name, problems| {
                config.markdown_bullet_marker = match value.as_str() {
                    Some("-" | "dash") => Some(BulletMarker::Dash),
                    Some("*" | "asterisk") => Some(BulletMarker::Asterisk),
                    Some("+" | "plus") => Some(BulletMarker::Plus),
                    _ => {
                        problems.push(t!("config-bullet-marker-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_bullet_marker
                    .map(|marker| Json::String(marker.name().into()))
            },
        },
        bool_field!("highlight", markdown_ext_highlight),
        bool_field!("superSub", markdown_ext_super_sub),
        bool_field!("wikiLinks", markdown_ext_wiki_links),
        bool_field!("footnotes", markdown_ext_footnotes),
        bool_field!("callouts", markdown_ext_callouts),
        bool_field!("comments", markdown_ext_comments),
        bool_field!("codeWordWrap", markdown_code_word_wrap),
        bool_field!("mathEnabled", markdown_math_enabled),
        bool_field!("mathSingleDollar", markdown_math_single_dollar),
        bool_field!("mathLatexDelimiters", markdown_math_latex_delimiters),
        bool_field!("taskStrikethrough", markdown_task_strikethrough),
        bool_field!("emoji", markdown_ext_emoji),
        bool_field!("autolink", markdown_ext_autolink),
        bool_field!("toc", markdown_ext_toc),
        bool_field!("tableHorizontalScroll", markdown_table_horizontal_scroll),
        Field {
            key: "mathAlign",
            read: |config, value, name, problems| {
                config.markdown_math_align = match value.as_str() {
                    Some("center") => Some(MathAlign::Center),
                    Some("left") => Some(MathAlign::Left),
                    _ => {
                        problems.push(t!("config-math-align-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_math_align
                    .map(|align| Json::String(align.name().into()))
            },
        },
        bool_field!("mermaidEnabled", markdown_mermaid_enabled),
        bool_field!("diagramCollapseTall", markdown_diagram_collapse_tall),
        bool_field!("selectionToolbar", markdown_selection_toolbar),
        bool_field!("autoPair", markdown_auto_pair),
        bool_field!("tabEscape", markdown_tab_escape),
        string_field!("imageFolder", markdown_image_folder),
        string_field!("imageName", markdown_image_name),
        Field {
            key: "imageInsertAction",
            read: |config, value, name, problems| {
                config.markdown_image_insert_action = match value.as_str() {
                    Some("copy-external") => Some(ImageInsertAction::CopyExternal),
                    Some("copy-always") => Some(ImageInsertAction::CopyAlways),
                    Some("keep-path") => Some(ImageInsertAction::KeepPath),
                    _ => {
                        problems.push(t!("config-image-insert-action-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_image_insert_action
                    .map(|action| Json::String(action.name().into()))
            },
        },
        Field {
            key: "imagePathStyle",
            read: |config, value, name, problems| {
                config.markdown_image_path_style = match value.as_str() {
                    Some("relative") => Some(ImagePathStyle::Relative),
                    Some("dot-slash") => Some(ImagePathStyle::DotSlash),
                    Some("absolute") => Some(ImagePathStyle::Absolute),
                    _ => {
                        problems.push(t!("config-image-path-style-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_image_path_style
                    .map(|style| Json::String(style.name().into()))
            },
        },
        bool_field!("localizeRemoteImages", markdown_image_localize_remote),
        Field {
            key: "dropFileAction",
            read: |config, value, name, problems| {
                config.markdown_drop_file_action = match value.as_str() {
                    Some("open") => Some(DropFileAction::Open),
                    Some("insertLink") => Some(DropFileAction::InsertLink),
                    Some("ask") => Some(DropFileAction::Ask),
                    _ => {
                        problems.push(t!("config-drop-file-action-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_drop_file_action
                    .map(|choice| Json::String(choice.name().into()))
            },
        },
        Field {
            key: "textWidth",
            read: |config, value, name, problems| {
                config.markdown_text_width = match value.as_str() {
                    Some("standard") => Some(TextWidth::Standard),
                    Some("wide") => Some(TextWidth::Wide),
                    Some("full") => Some(TextWidth::Full),
                    _ => {
                        problems.push(t!("config-text-width-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                let value = match config.markdown_text_width? {
                    TextWidth::Standard => "standard",
                    TextWidth::Wide => "wide",
                    TextWidth::Full => "full",
                };
                Some(Json::String(value.into()))
            },
        },
    ];

    /// `update` 一节。
    const UPDATE: &[Field<Self>] = &[bool_field!("autoCheck", update_auto_check)];

    /// `terminal` 一节。
    const TERMINAL: &[Field<Self>] = &[
        Field {
            key: "external",
            // 只有空白视为没写，使用系统默认的终端程序，不报告。
            read: |config, value, name, problems| match value.as_str() {
                Some(app) => {
                    let app = app.trim();
                    config.external_terminal = (!app.is_empty()).then(|| app.to_owned());
                }
                None => problems.push(t!("config-not-string", name = name)),
            },
            write: |config| config.external_terminal.clone().map(Json::String),
        },
        bool_field!("enabled", terminal_enabled),
        string_field!("font", terminal_font),
        Field {
            key: "size",
            read: |config, value, name, problems| {
                let label = t!("config-label-font-size");
                config.terminal_size =
                    read_number(value, name, Config::EDITOR_SIZE_RANGE, label, problems)
            },
            write: |config| config.terminal_size.map(number),
        },
        string_field!("shell", terminal_shell),
        bool_field!("shellIntegration", terminal_shell_integration),
        bool_field!("confirmClose", terminal_confirm_close),
        bool_field!("prompt", terminal_prompt),
        bool_field!("copyOnSelect", terminal_copy_on_select),
        bool_field!("boldIsBright", terminal_bold_is_bright),
        bool_field!("verticalTabs", terminal_vertical_tabs),
        bool_field!("applicationPriority", terminal_application_priority),
        Field {
            // `position` 在配置里是字符串，读入后只保留是否在右边。
            key: "position",
            read: |config, value, name, problems| match value.as_str() {
                Some("bottom") => config.terminal_right = Some(false),
                Some("right") => config.terminal_right = Some(true),
                _ => problems.push(t!("config-terminal-position-invalid", name = name)),
            },
            write: |config| {
                let right = config.terminal_right?;
                Some(Json::String(if right { "right" } else { "bottom" }.into()))
            },
        },
        Field {
            key: "scrollback",
            read: |config, value, name, problems| {
                let label = t!("config-label-lines");
                config.terminal_scrollback =
                    read_number(value, name, Config::SCROLLBACK_RANGE, label, problems)
                        .map(|n| n.round() as u32);
            },
            write: |config| config.terminal_scrollback.map(|n| number(n as f32)),
        },
        Field {
            key: "minimumContrast",
            read: |config, value, name, problems| {
                let label = t!("config-label-contrast");
                config.terminal_minimum_contrast =
                    read_number(value, name, Config::CONTRAST_RANGE, label, problems);
            },
            write: |config| config.terminal_minimum_contrast.map(number),
        },
        Field {
            key: "optionAsMeta",
            read: |config, value, name, problems| {
                config.option_as_meta = match value.as_str() {
                    Some("left") => Some(OptionAsMeta::Left),
                    Some("right") => Some(OptionAsMeta::Right),
                    Some("both") => Some(OptionAsMeta::Both),
                    Some("none") => Some(OptionAsMeta::None),
                    _ => {
                        problems.push(t!("config-option-as-meta-invalid", name = name));
                        None
                    }
                }
            },
            write: |config| {
                config
                    .option_as_meta
                    .map(|o| Json::String(o.name().to_owned()))
            },
        },
    ];

    /// `network` 一节。
    const NETWORK: &[Field<Self>] = &[
        bool_field!("systemProxy", system_proxy),
        string_field!("proxy", network_proxy),
    ];

    /// `keyboard` 一节：键位方案和改过的快捷键；命令名和按键写法由应用检查。
    const KEYBOARD: &[Field<Self>] = &[
        Field {
            key: "keymap",
            read: |config, value, name, problems| {
                config.keymap = match value.as_str() {
                    Some(key @ ("idea" | "vscode")) => Some(key.to_owned()),
                    _ => {
                        problems.push(t!("config-keymap-invalid", name = name));
                        None
                    }
                }
            },
            write: |config| config.keymap.clone().map(Json::String),
        },
        Field {
            key: "shortcuts",
            read: |config, value, name, problems| {
                let entries = value.as_object().and_then(|object| {
                    (object.iter())
                        .map(|(command, keys)| {
                            let keys = keys.as_array()?.iter().map(|key| key.as_str());
                            let keys: Option<Vec<&str>> = keys.collect();
                            Some((
                                command.clone(),
                                keys?.into_iter().map(str::to_owned).collect(),
                            ))
                        })
                        .collect::<Option<BTreeMap<String, Vec<String>>>>()
                });
                match entries {
                    Some(entries) => config.shortcuts = entries,
                    None => problems.push(t!("config-shortcuts-invalid", name = name)),
                }
            },
            write: |config| {
                (!config.shortcuts.is_empty()).then(|| {
                    let keys = |keys: &Vec<String>| {
                        Json::Array(keys.iter().cloned().map(Json::String).collect())
                    };
                    let object = config.shortcuts.iter().map(|(k, v)| (k.clone(), keys(v)));
                    Json::Object(object.collect())
                })
            },
        },
    ];

    /// `format` 一节，用户配置和项目配置共用。
    ///
    /// 语言可以写 id 或状态栏上显示的名字（如 `json`、`JSON`），统一存成 id。
    pub(super) const FORMAT: &[Field<Self>] = &[
        bool_field!("onSave", format_on_save),
        Field {
            key: "onSaveExclude",
            read: |config, value, name, problems| {
                let Some(items) = value.as_array() else {
                    problems.push(t!("config-not-array", name = name));
                    return;
                };
                for item in items {
                    let Some(language) = item.as_str() else {
                        problems.push(t!("config-item-not-string", name = name));
                        continue;
                    };
                    if let Some(id) = language_id(language, name, problems)
                        && !config.format_on_save_exclude.contains(&id)
                    {
                        config.format_on_save_exclude.push(id);
                    }
                }
            },
            write: |config| {
                let ids = &config.format_on_save_exclude;
                (!ids.is_empty())
                    .then(|| Json::Array(ids.iter().cloned().map(Json::String).collect()))
            },
        },
        Field {
            key: "commands",
            read: |config, value, name, problems| {
                read_commands(value, name, &mut config.format_commands, problems)
            },
            write: |config| commands_json(&config.format_commands),
        },
        bool_field!("fixOnSave", fix_on_save),
        Field {
            key: "fixCommands",
            read: |config, value, name, problems| {
                read_commands(value, name, &mut config.fix_commands, problems)
            },
            write: |config| commands_json(&config.fix_commands),
        },
    ];

    /// `attribution` 一节，用户配置和项目配置共用。
    pub(super) const ATTRIBUTION: &[Field<Self>] = &[
        bool_field!("enabled", attribution_enabled),
        bool_field!("showHighlights", attribution_show_highlights),
    ];

    /// 项目配置 `.plinth/config.json` 允许覆盖的 `markdown` 字段。
    pub(super) const PROJECT_MARKDOWN: &[Field<Self>] = &[
        string_field!("imageFolder", markdown_image_folder),
        string_field!("imageName", markdown_image_name),
        Field {
            key: "imageInsertAction",
            read: |config, value, name, problems| {
                config.markdown_image_insert_action = match value.as_str() {
                    Some("copy-external") => Some(ImageInsertAction::CopyExternal),
                    Some("copy-always") => Some(ImageInsertAction::CopyAlways),
                    Some("keep-path") => Some(ImageInsertAction::KeepPath),
                    _ => {
                        problems.push(t!("config-image-insert-action-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_image_insert_action
                    .map(|action| Json::String(action.name().into()))
            },
        },
        Field {
            key: "imagePathStyle",
            read: |config, value, name, problems| {
                config.markdown_image_path_style = match value.as_str() {
                    Some("relative") => Some(ImagePathStyle::Relative),
                    Some("dot-slash") => Some(ImagePathStyle::DotSlash),
                    Some("absolute") => Some(ImagePathStyle::Absolute),
                    _ => {
                        problems.push(t!("config-image-path-style-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_image_path_style
                    .map(|style| Json::String(style.name().into()))
            },
        },
        bool_field!("localizeRemoteImages", markdown_image_localize_remote),
        Field {
            key: "dropFileAction",
            read: |config, value, name, problems| {
                config.markdown_drop_file_action = match value.as_str() {
                    Some("open") => Some(DropFileAction::Open),
                    Some("insertLink") => Some(DropFileAction::InsertLink),
                    Some("ask") => Some(DropFileAction::Ask),
                    _ => {
                        problems.push(t!("config-drop-file-action-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_drop_file_action
                    .map(|choice| Json::String(choice.name().into()))
            },
        },
    ];

    /// `import` 一节：导入默认策略。
    const IMPORT: &[Field<Self>] = &[
        bool_field!("localizeImages", import_localize_images),
        bool_field!("openAfter", import_open_after),
    ];

    /// `export` 一节：导出默认规则与外部工具。
    const EXPORT: &[Field<Self>] = &[
        Field {
            key: "pdfPageSize",
            read: |config, value, name, problems| {
                config.export_pdf_page_size = match value.as_str() {
                    Some("a4") => Some(PdfPageSize::A4),
                    Some("letter") => Some(PdfPageSize::Letter),
                    Some("a5") => Some(PdfPageSize::A5),
                    _ => {
                        problems.push(t!("config-pdf-page-size-invalid", name = name));
                        None
                    }
                }
            },
            write: |config| {
                config
                    .export_pdf_page_size
                    .map(|size| Json::String(size.name().to_owned()))
            },
        },
        bool_field!("htmlInlineAssets", export_html_inline_assets),
        bool_field!("pdfIncludeOutline", export_pdf_include_outline),
        bool_field!("pdfHeaderFooter", export_pdf_header_footer),
        Field {
            key: "imageScale",
            read: |config, value, name, problems| {
                config.export_image_scale = match value {
                    Json::String(s) if s == "1x" => Some(ExportImageScale::OneX),
                    Json::String(s) if s == "2x" => Some(ExportImageScale::TwoX),
                    Json::String(s) if s == "3x" => Some(ExportImageScale::ThreeX),
                    Json::Number(n) if (*n - 1.0).abs() < f64::EPSILON => {
                        Some(ExportImageScale::OneX)
                    }
                    Json::Number(n) if (*n - 2.0).abs() < f64::EPSILON => {
                        Some(ExportImageScale::TwoX)
                    }
                    Json::Number(n) if (*n - 3.0).abs() < f64::EPSILON => {
                        Some(ExportImageScale::ThreeX)
                    }
                    _ => {
                        problems.push(t!("config-export-image-scale-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .export_image_scale
                    .map(|scale| Json::String(scale.name().to_owned()))
            },
        },
        bool_field!(
            "markdownWikilinksToRelative",
            export_markdown_wikilinks_to_relative
        ),
        Field {
            key: "afterAction",
            read: |config, value, name, problems| {
                config.export_after_action = match value.as_str() {
                    Some("none") => Some(ExportAfterAction::None),
                    Some("reveal") => Some(ExportAfterAction::RevealInFolder),
                    Some("open") => Some(ExportAfterAction::OpenFile),
                    _ => {
                        problems.push(t!("config-export-after-action-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .export_after_action
                    .map(|action| Json::String(action.name().to_owned()))
            },
        },
        Field {
            key: "markdownFrontMatter",
            read: |config, value, name, problems| {
                config.export_markdown_front_matter = match value.as_str() {
                    Some("keep") => Some(FrontMatterExport::Keep),
                    Some("strip") => Some(FrontMatterExport::Strip),
                    _ => {
                        problems.push(t!("config-front-matter-export-invalid", name = name));
                        None
                    }
                }
            },
            write: |config| {
                config
                    .export_markdown_front_matter
                    .map(|mode| Json::String(mode.name().to_owned()))
            },
        },
        string_field!("pandocPath", export_pandoc_path),
    ];

    /// `sync` 一节：外部冲突处理偏好。
    const SYNC: &[Field<Self>] = &[Field {
        key: "conflictPolicy",
        read: |config, value, name, problems| {
            config.sync_conflict_policy = match value.as_str() {
                Some("auto-merge") => Some(SyncConflictPolicy::AutoMerge),
                Some("always-ask") => Some(SyncConflictPolicy::AlwaysAsk),
                _ => {
                    problems.push(t!("config-sync-conflict-policy-invalid", name = name));
                    None
                }
            }
        },
        write: |config| {
            config
                .sync_conflict_policy
                .map(|policy| Json::String(policy.name().to_owned()))
        },
    }];

    /// `experimental` 一节，存放尚未稳定的实验性功能开关。
    const EXPERIMENTAL: &[Field<Self>] = &[
        bool_field!("agent", experimental_agent),
        bool_field!("extensions", experimental_extensions),
    ];

    /// 在 `fields` 中找键名为 `key` 的一项。
    pub(super) fn find<'a>(fields: &'a [Field<Self>], key: &str) -> Option<&'a Field<Self>> {
        fields.iter().find(|field| field.key == key)
    }

    /// 顶层的 `key` 是否是认识的设置：[`Config::SECTIONS`] 中某一节的名字，或 [`Config::TOP_LEVEL`] 中的一项。
    pub(super) fn is_known(key: &str) -> bool {
        Self::SECTIONS.iter().any(|&(name, _)| name == key)
            || Self::find(Self::TOP_LEVEL, key).is_some()
    }

    /// 把名为 `name` 的一节读入 `config`：不是对象，或其中有 `fields` 以外的键时，记入 `problems`。
    pub(super) fn read_section(
        config: &mut Self,
        name: &str,
        fields: &[Field<Self>],
        section: &Json,
        problems: &mut Vec<String>,
    ) {
        let Some(values) = section.as_object() else {
            problems.push(t!("config-not-object", name = name));
            return;
        };
        for (key, value) in values {
            match Self::find(fields, key) {
                Some(field) => (field.read)(config, value, &format!("{name}.{key}"), problems),
                None => problems.push(t!("config-unknown-key", key = format!("{name}.{key}"))),
            }
        }
    }
}

/// 把 `f32` 转成 JSON 数字，按 `f32` 的最短十进制写法输出：`12.3` 不写成 `12.300000190734863`。
/// 校验并返回规范化的大写 `#RRGGBB` 十六进制颜色串。
fn normalize_hex_rgb(raw: &str) -> Option<String> {
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", hex.to_ascii_uppercase()))
}

fn number(value: f32) -> Json {
    Json::Number(value.to_string().parse().unwrap_or(f64::from(value)))
}
