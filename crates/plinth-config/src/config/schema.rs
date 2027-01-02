//! 配置文件的节与字段映射表（键名、JSON 读入校验与序列化写回）。

use super::*;

/// 一项设置在配置文件里的写法：键名、读入和写回。
///
/// [`Config::SECTIONS`] 和 [`Config::TOP_LEVEL`] 决定哪些键参与读写。面向配置编辑器的类型、
/// 默认值和说明见 [`config_schema_entries`]。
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

macro_rules! motion_field {
    ($effect:ident) => {
        Field {
            key: Motion::$effect.key(),
            read: |config, value, name, problems| {
                config
                    .ui_motion
                    .set(Motion::$effect, read_bool(value, name, problems));
            },
            write: |config| config.ui_motion.get(Motion::$effect).map(Json::Bool),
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

/// 选项可来自未安装的主题，实际应用时再按当前清单匹配 ID。
macro_rules! theme_options_field {
    ($key:literal, $field:ident) => {
        Field {
            key: $key,
            read: |config, value, name, problems| {
                let Some(map) = value.as_object() else {
                    problems.push(t!("config-not-object", name = name));
                    return;
                };
                for (theme, option) in map {
                    if let Some(id) = read_string(option, &format!("{name}.{theme}"), problems) {
                        config.$field.insert(theme.clone(), id);
                    }
                }
            },
            write: |config| {
                (!config.$field.is_empty()).then(|| {
                    Json::object(
                        config
                            .$field
                            .iter()
                            .map(|(id, value)| (id.as_str(), Json::String(value.clone()))),
                    )
                })
            },
        }
    };
}

/// 枚举设置的 [`Field`]：按 `ALL` 与 `name()` 做精确字符串读写，不匹配时调用 `$err(name)` 生成错误文案。
macro_rules! enum_field {
    ($key:literal, $field:ident, $ty:ty, $err:expr) => {
        Field {
            key: $key,
            read: |config, value, name, problems| {
                config.$field = value
                    .as_str()
                    .and_then(|s| <$ty>::ALL.iter().copied().find(|v| v.name() == s));
                if config.$field.is_none() {
                    let err: fn(&str) -> String = $err;
                    problems.push(err(name));
                }
            },
            write: |config| config.$field.map(|v| Json::String(v.name().into())),
        }
    };
}

const IMAGE_FOLDER_FIELD: Field<Config> = string_field!("imageFolder", markdown_image_folder);
const IMAGE_NAME_FIELD: Field<Config> = string_field!("imageName", markdown_image_name);
const IMAGE_INSERT_ACTION_FIELD: Field<Config> = enum_field!(
    "imageInsertAction",
    markdown_image_insert_action,
    ImageInsertAction,
    |name| t!("config-image-insert-action-invalid", name = name)
);
const IMAGE_PATH_STYLE_FIELD: Field<Config> = enum_field!(
    "imagePathStyle",
    markdown_image_path_style,
    ImagePathStyle,
    |name| t!("config-image-path-style-invalid", name = name)
);
const ESCAPE_IMAGE_URL_FIELD: Field<Config> =
    bool_field!("escapeImageUrl", markdown_escape_image_url);
const LOCALIZE_REMOTE_IMAGES_FIELD: Field<Config> =
    bool_field!("localizeRemoteImages", markdown_image_localize_remote);
const DROP_FILE_ACTION_FIELD: Field<Config> = enum_field!(
    "dropFileAction",
    markdown_drop_file_action,
    DropFileAction,
    |name| t!("config-drop-file-action-invalid", name = name)
);

impl Config {
    /// 配置文件中的各节（顶层值为对象的键）和其中的设置，按写出的顺序排列。
    pub(super) const SECTIONS: &[(&str, &[Field<Self>])] = &[
        ("editor", Self::EDITOR),
        ("ui", Self::UI),
        ("statusBar", Self::STATUS_BAR),
        ("tree", Self::TREE),
        ("files", Self::FILES),
        ("markdown", Self::MARKDOWN),
        ("telemetry", &[bool_field!("enabled", telemetry_enabled)]),
        ("update", Self::UPDATE),
        ("terminal", Self::TERMINAL),
        ("network", Self::NETWORK),
        ("keyboard", Self::KEYBOARD),
        ("format", Self::FORMAT),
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
        string_field!("templatesFolder", templates_folder),
        string_field!("templateDateFormat", template_date_format),
        string_field!("templateTimeFormat", template_time_format),
        bool_field!("rememberRecent", remember_recent_files),
        bool_field!("showHidden", files_show_hidden),
        bool_field!("respectGitignore", files_respect_gitignore),
        enum_field!("filterMode", files_filter_mode, FileFilterMode, |name| t!(
            "config-files-filter-mode-invalid",
            name = name
        )),
        bool_field!("showNotes", files_show_notes),
        bool_field!("showAttachments", files_show_attachments),
        bool_field!("showConfig", files_show_config),
        bool_field!("showCode", files_show_code),
        Field {
            key: "customFormats",
            read: |config, value, name, problems| {
                let Some(items) = value.as_array() else {
                    problems.push(t!("config-not-array", name = name));
                    return;
                };
                for item in items {
                    if let Some(ext) = item.as_str() {
                        config.files_custom_formats.push(ext.to_owned());
                    } else {
                        problems.push(t!("config-item-not-string", name = name));
                    }
                }
            },
            write: |config| {
                (!config.files_custom_formats.is_empty()).then(|| {
                    Json::Array(
                        config
                            .files_custom_formats
                            .iter()
                            .cloned()
                            .map(Json::String)
                            .collect(),
                    )
                })
            },
        },
        enum_field!(
            "visibility",
            files_visibility,
            FileTreeVisibility,
            |name| t!("config-files-visibility-invalid", name = name)
        ),
        enum_field!("eol", default_line_ending, DefaultEol, |name| {
            t!("config-eol-invalid", name = name)
        }),
        bool_field!("insertFinalNewline", insert_final_newline),
        bool_field!("trimTrailingWhitespace", trim_trailing_whitespace),
        bool_field!("confirmDelete", confirm_delete),
        enum_field!(
            "trashDestination",
            trash_destination,
            TrashDestination,
            |name| t!("config-trash-destination-invalid", name = name)
        ),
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
        enum_field!(
            "defaultFileName",
            default_file_name,
            DefaultFileName,
            |name| t!("config-default-file-name-invalid", name = name)
        ),
        enum_field!(
            "sortOrder",
            file_tree_sort_order,
            FileTreeSortOrder,
            |name| t!("config-sort-order-invalid", name = name)
        ),
        enum_field!(
            "autoUpdateLinks",
            auto_update_links_on_rename,
            LinkUpdatePolicy,
            |name| t!("config-link-update-policy-invalid", name = name)
        ),
    ];

    /// 顶层的单值设置，写在各节之后。
    pub(super) const TOP_LEVEL: &[Field<Self>] = &[
        enum_field!("theme", theme, ThemeChoice, |name| {
            t!("config-theme-invalid", name = name)
        }),
        string_field!("lightTheme", light_theme),
        string_field!("darkTheme", dark_theme),
        theme_options_field!("themeColors", theme_colors),
        theme_options_field!("themeColorways", theme_colorways),
        theme_options_field!("themeRhythms", theme_rhythms),
        theme_options_field!("themeOptions", theme_options),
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
        string_field!("latinFont", editor_latin_font),
        string_field!("cjkFont", editor_cjk_font),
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
                config
                    .auto_save
                    .map(|mode| Json::String(mode.name().into()))
            },
        },
        Field {
            key: "autoSaveDelay",
            read: |config, value, name, problems| {
                config.auto_save_delay = read_number(
                    value,
                    name,
                    Config::AUTO_SAVE_DELAY_RANGE,
                    t!("config-label-auto-save-delay"),
                    problems,
                )
                .and_then(|ms| {
                    // Reject fractions before rounding to the schema's f32 precision.
                    let raw = value.as_number()?;
                    if raw.fract() != 0.0 {
                        problems.push(t!(
                            "config-not-integer",
                            name = name,
                            value = raw.to_string()
                        ));
                        return None;
                    }
                    Some(ms as u32)
                });
            },
            write: |config| config.auto_save_delay.map(|ms| Json::Number(f64::from(ms))),
        },
        bool_field!("saveOnSwitch", save_on_switch),
        bool_field!("hotExit", hot_exit),
        bool_field!("confirmClose", confirm_close),
        bool_field!("restoreFolder", restore_folder),
        enum_field!(
            "startupBehavior",
            startup_behavior,
            StartupBehavior,
            |name| t!("config-startup-behavior-invalid", name = name)
        ),
        enum_field!(
            "externalFileOpen",
            external_file_open,
            ExternalFileOpen,
            |name| t!("config-external-file-open-invalid", name = name)
        ),
        bool_field!("quitOnLastWindowClose", quit_on_last_window_close),
        string_field!("defaultFileLocation", default_file_location),
        bool_field!("openFolderInNewWindow", open_folder_in_new_window),
        enum_field!("dropFolder", drop_folder, FolderDrop, |name| {
            t!("config-drop-folder-invalid", name = name)
        }),
        bool_field!("stickyScroll", sticky_scroll),
        bool_field!("wordWrap", word_wrap),
        bool_field!("wholeLines", whole_lines),
        bool_field!("minimap", minimap),
        bool_field!("smoothScrolling", smooth_scrolling),
        bool_field!("outline", outline),
        enum_field!(
            "renderWhitespace",
            render_whitespace,
            RenderWhitespace,
            |name| t!("config-render-whitespace-invalid", name = name)
        ),
        bool_field!("diffInline", diff_inline),
        Field {
            key: "lineNumbers",
            read: |config, value, name, problems| {
                config.line_numbers = match value {
                    Json::String(s) => LineNumbers::ALL.iter().copied().find(|v| v.name() == s),
                    Json::Bool(true) => Some(LineNumbers::All),
                    Json::Bool(false) => Some(LineNumbers::Off),
                    _ => None,
                };
                if config.line_numbers.is_none() {
                    problems.push(t!("config-line-numbers-invalid", name = name));
                }
            },
            write: |config| config.line_numbers.map(|v| Json::String(v.name().into())),
        },
        bool_field!("statusBar", status_bar),
        bool_field!("restoreWindow", restore_window),
    ];

    /// `ui` 一节。
    const UI: &[Field<Self>] = &[
        string_field!("font", ui_font),
        bool_field!("advancedFonts", ui_advanced_fonts),
        string_field!("latinFont", ui_latin_font),
        string_field!("cjkFont", ui_cjk_font),
        bool_field!("animations", ui_animations),
        motion_field!(ScrollBounce),
        motion_field!(SmoothScroll),
        motion_field!(CaretGlide),
        motion_field!(TableDrag),
        motion_field!(Reorder),
        motion_field!(Highlight),
        motion_field!(Fold),
        motion_field!(Sidebar),
        bool_field!("sidebarVibrancy", ui_sidebar_vibrancy),
        Field {
            key: "sidebarTransparency",
            read: |config, value, name, problems| {
                config.ui_sidebar_transparency = read_number(
                    value,
                    name,
                    Config::SIDEBAR_TRANSPARENCY_RANGE,
                    t!("config-label-sidebar-transparency"),
                    problems,
                )
                .map(|value| value.round() as u8);
            },
            write: |config| config.ui_sidebar_transparency.map(|v| number(f32::from(v))),
        },
        bool_field!("persistentTabs", ui_persistent_tabs),
        enum_field!("layoutPreset", ui_layout_preset, LayoutPreset, |name| t!(
            "config-layout-preset-invalid",
            name = name
        )),
        Field {
            key: "rightSidebarTools",
            read: |config, value, name, problems| {
                let Some(items) = value.as_array() else {
                    problems.push(t!("config-not-array", name = name));
                    return;
                };
                let mut tools = Vec::new();
                for item in items {
                    let Some(id) = item.as_str() else {
                        problems.push(t!("config-item-not-string", name = name));
                        return;
                    };
                    let id = match id {
                        "incoming" | "outgoing" => "links",
                        "keys" => "properties",
                        other => other,
                    };
                    if !tools.iter().any(|saved| saved == id) {
                        tools.push(id.to_owned());
                    }
                }
                config.ui_right_sidebar_tools = tools;
            },
            write: |config| {
                let ids = &config.ui_right_sidebar_tools;
                (!ids.is_empty())
                    .then(|| Json::Array(ids.iter().cloned().map(Json::String).collect()))
            },
        },
        enum_field!("editorSurface", ui_editor_surface, SurfaceStyle, |name| t!(
            "config-surface-invalid",
            name = name
        )),
        enum_field!(
            "sidebarSurface",
            ui_sidebar_surface,
            SurfaceStyle,
            |name| t!("config-surface-invalid", name = name)
        ),
        enum_field!(
            "rightSidebarSurface",
            ui_right_sidebar_surface,
            SurfaceStyle,
            |name| t!("config-surface-invalid", name = name)
        ),
        enum_field!("tabBarMode", ui_tab_bar_mode, TabBarMode, |name| t!(
            "config-tab-bar-mode-invalid",
            name = name
        )),
        Field {
            key: "tabStyle",
            read: |config, value, name, problems| match value.as_str() {
                Some("joined" | "inside") => config.ui_tab_style = Some(TabStyle::Joined),
                Some("pill") => config.ui_tab_style = Some(TabStyle::Pill),
                _ => {
                    config.ui_tab_style = None;
                    problems.push(t!("config-tab-style-invalid", name = name));
                }
            },
            write: |config| config.ui_tab_style.map(|v| Json::String(v.name().into())),
        },
        enum_field!("iconStyle", ui_icon_style, IconStyle, |name| t!(
            "config-icon-style-invalid",
            name = name
        )),
        enum_field!("fileIcons", ui_file_icons, FileIcons, |name| t!(
            "config-file-icons-invalid",
            name = name
        )),
        string_field!("fileIconTheme", ui_file_icon_theme),
        bool_field!("showFileIcons", ui_show_file_icons),
        bool_field!("hideMarkdownExtension", ui_hide_markdown_extension),
        enum_field!(
            "treeMenuStyle",
            ui_tree_menu_style,
            TreeMenuStyle,
            |name| t!("config-tree-menu-style-invalid", name = name)
        ),
        enum_field!(
            "treeDoubleClick",
            ui_tree_double_click,
            TreeDoubleClick,
            |name| t!("config-tree-double-click-invalid", name = name)
        ),
        bool_field!("menuButton", ui_menu_button),
        bool_field!("menuBar", ui_menu_bar),
        bool_field!("nativeMenus", ui_native_menus),
        bool_field!("sidebarAutoPeek", ui_sidebar_auto_peek),
        enum_field!("sidebarDensity", ui_sidebar_density, UiDensity, |name| t!(
            "config-ui-density-invalid",
            name = name
        )),
        enum_field!("outlineSide", ui_outline_side, OutlineSide, |name| t!(
            "config-outline-side-invalid",
            name = name
        )),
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
        enum_field!(
            "wordCountUnit",
            ui_word_count_unit,
            WordCountUnit,
            |name| t!("config-word-count-unit-invalid", name = name)
        ),
        bool_field!("developerMode", ui_developer_mode),
        bool_field!("markdownLayoutGuides", ui_markdown_layout_guides),
        bool_field!("markdownInputTrace", ui_markdown_input_trace),
        bool_field!("statusBarShowWords", status_bar_show_words),
        bool_field!("statusBarShowLines", status_bar_show_lines),
        bool_field!("statusBarShowReadTime", status_bar_show_read_time),
        bool_field!("statusBarShowModified", status_bar_show_modified),
        bool_field!("statusBarShowCreated", status_bar_show_created),
        enum_field!(
            "statusBarDateFormat",
            status_bar_date_format,
            StatusBarDateFormat,
            |name| t!("config-status-bar-date-format-invalid", name = name)
        ),
        Field {
            // 旧版面板开关不自动启用开发者模式，写回时省略。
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
            // 已移除全局字重配置：兼容旧配置文件，静默忽略并在写回时省略。
            key: "fontWeight",
            read: |_, _, _, _| {},
            write: |_| None,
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
        string_field!("latinFont", markdown_latin_font),
        string_field!("cjkFont", markdown_cjk_font),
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
            key: "firstLineIndent",
            read: |config, value, name, problems| {
                let label = t!("config-label-first-line-indent");
                config.markdown_first_line_indent = read_number(
                    value,
                    name,
                    Config::FIRST_LINE_INDENT_RANGE,
                    label,
                    problems,
                )
                .filter(|v| {
                    let whole = v.fract() == 0.0;
                    if !whole {
                        let value = v.to_string();
                        problems.push(t!("config-not-integer", name = name, value = value));
                    }
                    whole
                })
                .map(|v| v as u8);
            },
            write: |config| {
                config
                    .markdown_first_line_indent
                    .map(|chars| Json::Number(f64::from(chars)))
            },
        },
        Field {
            key: "fontWeight",
            read: |config, value, name, problems| {
                config.markdown_font_weight = read_number(
                    value,
                    name,
                    Config::MARKDOWN_FONT_WEIGHT_RANGE,
                    t!("config-label-font-weight"),
                    problems,
                )
                .filter(|v| {
                    let whole = v.fract() == 0.0;
                    if !whole {
                        let value = v.to_string();
                        problems.push(t!("config-not-integer", name = name, value = value));
                    }
                    whole
                })
                .map(|v| v as u16);
            },
            write: |config| {
                config
                    .markdown_font_weight
                    .map(|w| Json::Number(f64::from(w)))
            },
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
        bool_field!("outline", markdown_outline),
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
        bool_field!("smartQuotes", markdown_smart_quotes),
        bool_field!("smartDashes", markdown_smart_dashes),
        bool_field!("textReplacements", markdown_text_replacements),
        enum_field!(
            "linkClick",
            markdown_link_click,
            LinkClickBehavior,
            |name| t!("config-link-click-invalid", name = name)
        ),
        bool_field!("copyAsMarkdown", markdown_copy_as_markdown),
        bool_field!("pasteHtmlAsMarkdown", markdown_paste_html_as_markdown),
        enum_field!(
            "textDirection",
            markdown_text_direction,
            TextDirection,
            |name| t!("config-text-direction-invalid", name = name)
        ),
        bool_field!("spellCheck", markdown_spell_check),
        bool_field!("spellAutoCorrect", markdown_spell_auto_correct),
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
        enum_field!(
            "frontMatterView",
            markdown_front_matter_view,
            FrontMatterView,
            |name| t!("config-front-matter-view-invalid", name = name)
        ),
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
        Field {
            key: "indentSize",
            read: |config, value, name, problems| {
                config.markdown_indent_size = match value.as_number() {
                    Some(n) if (n - 2.0).abs() < f64::EPSILON => Some(MarkdownIndentSize::Two),
                    Some(n) if (n - 4.0).abs() < f64::EPSILON => Some(MarkdownIndentSize::Four),
                    _ => {
                        problems.push(t!("config-markdown-indent-size-invalid", name = name));
                        None
                    }
                };
            },
            write: |config| {
                config
                    .markdown_indent_size
                    .map(|size| Json::Number(f64::from(size.as_u8())))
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
        enum_field!("mathAlign", markdown_math_align, MathAlign, |name| t!(
            "config-math-align-invalid",
            name = name
        )),
        bool_field!("mermaidEnabled", markdown_mermaid_enabled),
        bool_field!("diagramCollapseTall", markdown_diagram_collapse_tall),
        bool_field!("selectionToolbar", markdown_selection_toolbar),
        bool_field!("hideSyntax", markdown_hide_syntax),
        bool_field!("autoPair", markdown_auto_pair),
        bool_field!("tabEscape", markdown_tab_escape),
        bool_field!("proseTabAscii", markdown_prose_tab_ascii),
        bool_field!("newDocumentDefaultH1", markdown_new_doc_default_h1),
        bool_field!("collapseTallBlocks", markdown_collapse_tall_blocks),
        bool_field!("typoraHeadingShortcuts", markdown_heading_shortcuts_typora),
        bool_field!("collapsibleHeadings", markdown_collapsible_headings),
        bool_field!("dragHeadingSection", markdown_drag_heading_section),
        bool_field!("askImageName", markdown_ask_image_name),
        bool_field!("imageHtml", markdown_image_html),
        bool_field!("imageEmptyAlt", markdown_image_empty_alt),
        IMAGE_FOLDER_FIELD,
        IMAGE_NAME_FIELD,
        IMAGE_INSERT_ACTION_FIELD,
        IMAGE_PATH_STYLE_FIELD,
        ESCAPE_IMAGE_URL_FIELD,
        LOCALIZE_REMOTE_IMAGES_FIELD,
        bool_field!("imageUpload", markdown_image_upload),
        bool_field!("imageUploadKeepLocal", markdown_image_upload_keep_local),
        Field {
            key: "imageUploadPort",
            read: |config, value, name, problems| {
                config.markdown_image_upload_port = value
                    .as_number()
                    .filter(|n| (1.0..=65535.0).contains(n) && n.fract() == 0.0)
                    .map(|n| n as u16);
                if config.markdown_image_upload_port.is_none() {
                    problems.push(t!("config-image-upload-port-invalid", name = name));
                }
            },
            write: |config| {
                config
                    .markdown_image_upload_port
                    .map(|port| Json::Number(f64::from(port)))
            },
        },
        DROP_FILE_ACTION_FIELD,
        enum_field!("textWidth", markdown_text_width, TextWidth, |name| t!(
            "config-text-width-invalid",
            name = name
        )),
        enum_field!(
            "defaultView",
            markdown_default_view,
            MarkdownDefaultView,
            |name| t!("config-markdown-default-view-invalid", name = name)
        ),
    ];

    /// `update` 一节。
    const UPDATE: &[Field<Self>] = &[
        bool_field!("autoCheck", update_auto_check),
        // 旧配置可能保存过更新通道，忽略它并避免启动时报告未知设置。
        Field {
            key: "channel",
            read: |_, _, _, _| {},
            write: |_| None,
        },
    ];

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
        enum_field!("optionAsMeta", option_as_meta, OptionAsMeta, |name| t!(
            "config-option-as-meta-invalid",
            name = name
        )),
    ];

    /// `network` 一节。
    const NETWORK: &[Field<Self>] = &[
        bool_field!("systemProxy", system_proxy),
        string_field!("proxy", network_proxy),
    ];

    /// `keyboard` 一节：改过的快捷键；命令名和按键写法由应用检查。
    const KEYBOARD: &[Field<Self>] = &[
        Field {
            // 已移除键位方案切换：兼容旧配置文件，静默忽略并在写回时省略。
            key: "keymap",
            read: |_, _, _, _| {},
            write: |_| None,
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

    /// 项目配置 `.plinth/config.json` 允许覆盖的 `markdown` 字段。
    pub(super) const PROJECT_MARKDOWN: &[Field<Self>] = &[
        IMAGE_FOLDER_FIELD,
        IMAGE_NAME_FIELD,
        IMAGE_INSERT_ACTION_FIELD,
        IMAGE_PATH_STYLE_FIELD,
        ESCAPE_IMAGE_URL_FIELD,
        LOCALIZE_REMOTE_IMAGES_FIELD,
        DROP_FILE_ACTION_FIELD,
    ];

    /// `import` 一节：导入默认策略。
    const IMPORT: &[Field<Self>] = &[
        bool_field!("localizeImages", import_localize_images),
        bool_field!("openAfter", import_open_after),
    ];

    /// `export` 一节：导出默认规则与外部工具。
    const EXPORT: &[Field<Self>] = &[
        enum_field!("pdfPageSize", export_pdf_page_size, PdfPageSize, |name| t!(
            "config-pdf-page-size-invalid",
            name = name
        )),
        bool_field!("htmlInlineAssets", export_html_inline_assets),
        bool_field!("htmlIncludeOutline", export_html_include_outline),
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
        enum_field!(
            "afterAction",
            export_after_action,
            ExportAfterAction,
            |name| t!("config-export-after-action-invalid", name = name)
        ),
        enum_field!(
            "markdownFrontMatter",
            export_markdown_front_matter,
            FrontMatterExport,
            |name| t!("config-front-matter-export-invalid", name = name)
        ),
        string_field!("pandocPath", export_pandoc_path),
    ];

    /// `statusBar` 一节：状态栏显示模式、分项开关与淡出行为。
    const STATUS_BAR: &[Field<Self>] = &[
        enum_field!("mode", status_bar_mode, StatusBarMode, |name| t!(
            "config-status-bar-mode-invalid",
            name = name
        )),
        bool_field!("showPosition", status_bar_show_position),
        bool_field!("showSaveState", status_bar_show_save_state),
        bool_field!("showSpellCheck", status_bar_show_spell_check),
        bool_field!("showEncoding", status_bar_show_encoding),
        bool_field!("showBacklinks", status_bar_show_backlinks),
        bool_field!("showFocus", status_bar_show_focus),
        bool_field!("showTypewriter", status_bar_show_typewriter),
        bool_field!("showTextDirection", status_bar_show_text_direction),
        bool_field!("showSelection", status_bar_show_selection),
        bool_field!("autoFade", status_bar_auto_fade),
    ];

    /// `sync` 一节：外部冲突处理偏好。
    const SYNC: &[Field<Self>] = &[enum_field!(
        "conflictPolicy",
        sync_conflict_policy,
        SyncConflictPolicy,
        |name| t!("config-sync-conflict-policy-invalid", name = name)
    )];

    /// `experimental` 一节，存放尚未稳定的实验性功能开关。
    const EXPERIMENTAL: &[Field<Self>] = &[
        Field {
            key: "agent",
            read: |_, _, _, _| {},
            write: |_| None,
        },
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

/// 校验并返回规范化的大写 `#RRGGBB` 十六进制颜色串。
fn normalize_hex_rgb(raw: &str) -> Option<String> {
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", hex.to_ascii_uppercase()))
}

/// 配置写回和 Schema 边界使用同一个最短十进制值，避免 `2.8` 被判定为超过自身的上限。
pub(super) fn decimal(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

fn number(value: f32) -> Json {
    Json::Number(decimal(value))
}
