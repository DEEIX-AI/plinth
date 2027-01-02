//! 设置表单。复用排版阶段保存的可见行、底槽与分组坐标，绘制期间只更新命中和编辑状态。
use super::*;
use std::borrow::Cow;

pub(super) struct SettingsForm<'a> {
    app: &'a App,
    layout: &'a SettingsLayout,
    editing: &'a mut Option<(Setting, TextField)>,
    hits: &'a mut plinth_cpui::HitMap<SettingsPart>,
}

impl<'a> SettingsForm<'a> {
    pub(super) fn new(
        app: &'a App,
        layout: &'a SettingsLayout,
        editing: &'a mut Option<(Setting, TextField)>,
        hits: &'a mut plinth_cpui::HitMap<SettingsPart>,
    ) -> Self {
        Self {
            app,
            layout,
            editing,
            hits,
        }
    }
    pub(super) fn draw(&mut self, frame: &mut Frame<'_>) -> Option<Rect> {
        self.groups(frame);
        let (app, layout) = (self.app, self.layout);
        let body = layout.body;
        let hover = &app.settings.preview_hover;
        let hovered_group = widgets::pointer_in(app, body, None)
            .and(hover.group)
            .and_then(|i| layout.groups.get(i).copied());
        let mut caret = None;
        for row in &layout.rows {
            if row.row.bottom() < body.y || row.row.y > body.bottom() {
                continue;
            }
            let row_caret = self.row(frame, row);
            caret = caret.or(row_caret);
            preview::draw_trigger(app, frame, row, hovered_group, body);
        }
        caret
    }
    fn groups(&self, frame: &mut Frame<'_>) {
        let (app, layout) = (self.app, self.layout);
        let (p, body) = (&app.palette, layout.body);
        // 组标题使用小字号和淡色，避免与设置项争夺视觉重心。
        for heading in &layout.headings {
            let end = widgets::section_heading(app, frame, heading.rect, &heading.title, body);
            if heading.beta {
                draw_beta_badge(app, frame, end + 8.0, heading.rect, body);
            }
        }
        if let Some(reset) = layout.typography_reset
            && reset.bottom() >= body.y
            && reset.y <= body.bottom()
        {
            let is_default = app.typography_is_default();
            widgets::reset_link(
                app,
                frame,
                reset,
                t!("settings-typography-reset"),
                !is_default,
                body,
            );
        }
        for &group in &layout.groups {
            widgets::card_surface(frame, p, group, body);
        }
        let divider = widgets::row_divider(p);
        for &line in &layout.separators {
            frame.rect_clipped(line, divider, 0.0, body);
        }
    }

    /// 绘制一行设置：名称在左，控件靠右；较高的行在名称下方还有一行说明。
    ///
    /// 用键盘移动时，选中的行铺一层圆角底色。分组下方的文字按钮（「添加语言…」）前有一个加号，
    /// 使用强调色，悬停时铺淡底色。返回正在编辑的输入框的光标矩形。
    pub(super) fn row(&mut self, frame: &mut Frame<'_>, row: &SettingRow) -> Option<Rect> {
        let (app, layout) = (self.app, self.layout);
        let clip = layout.body;
        let p = &app.palette;
        let selected = app.settings.keyboard
            && !app.settings.preview_focus
            && app.settings.preview.is_none()
            && app.settings.selected == row.setting
            && matches!(app.focus, Focus::Settings | Focus::Setting);
        if selected {
            // 内缩 4 逻辑像素，使圆角在组的底色上清晰可见。
            frame.rect_clipped(
                row.row.inset(4.0, 4.0),
                p.selected_inactive,
                p.control_radius,
                clip,
            );
        }

        if let Setting::ThemePalette { dark } = row.setting {
            if let Some(parts) = layout.colorways[dark as usize] {
                themes::draw_colorways(app, frame, row, dark, parts, clip);
            }
            return None;
        }
        if row.setting == Setting::StatusBarMode && !layout.searching {
            status_bar::draw_styles(app, frame, layout, clip);
            return None;
        }
        if row.setting == Setting::Version && !layout.searching {
            draw_version_row(app, frame, row, clip);
            return None;
        }
        let dimmed = app.setting_dimmed(row.setting);
        let result_hovered = layout.searching
            && app.settings.preview.is_none()
            && widgets::pointer_in(app, clip, None).is_some_and(|(px, py)| {
                row.row.contains(px, py)
                    && !row.preview.is_some_and(|r| r.contains(px, py))
                    && (!row.control.contains(px, py)
                        || row.setting == Setting::KeySearch
                        || row.setting.detail_parent().is_some())
            });
        let label_color = if result_hovered {
            p.accent
        } else if dimmed {
            p.text_muted
        } else {
            widgets::title_color(p)
        };

        if let Some(handled) = self.special_row(frame, row, label_color) {
            return handled;
        }
        self.label(frame, row, label_color);
        self.control(frame, row, dimmed)
    }

    fn label(&self, frame: &mut Frame<'_>, row: &SettingRow, label_color: Color) {
        let app = self.app;
        let clip = self.layout.body;
        let (x, room) = (row.row.x + SETTINGS_INSET, row.text.w);
        let max_label_width = if row.setting == Setting::KeySearch {
            (row.row.w - SETTINGS_INSET * 2.0 - 20.0).max(0.0)
        } else {
            // 未悬停时也预留按钮宽度，避免鼠标移入后长标题突然重新截断。
            row.preview.map_or(room, |r| r.x - x - 4.0).max(0.0)
        };
        #[cfg(not(target_arch = "wasm32"))]
        let current_theme;
        let title_text = match row.setting {
            #[cfg(not(target_arch = "wasm32"))]
            Setting::Desktop(crate::layout::DesktopSetting::ThemeBuilder) => {
                current_theme = format!("{} · {}", row.setting.label(), app.theme.active.meta.name);
                &current_theme
            }
            Setting::ThemeGroup { index, .. } => app.theme_group_title(index),
            other => other.label(),
        };
        let label = widgets::truncate_medium_end(frame, title_text, app.fonts.ui, max_label_width);
        let (top, description) = if row.text.h >= SETTINGS_ROW_TALL {
            let (top, bottom) = two_lines(row.text);
            (top, Some(Rect::new(x, bottom.y, room, bottom.h)))
        } else {
            (row.text, None)
        };
        let end = widgets::ui_text_medium(frame, app, x, top, &label, label_color, clip);
        if let Some((setting, message)) = &app.settings.error
            && *setting == row.setting
        {
            let right = x + max_label_width;
            let available = (right - end - 16.).max(0.);
            let error = ellipsize(frame, message, app.fonts.ui_small, available);
            let width = frame.measure(FontKind::Ui, app.fonts.ui_small, &error);
            ui_text_small(
                frame,
                app,
                right - width,
                top,
                &error,
                app.palette.error,
                clip,
            );
        }
        if let Some(bottom) = description {
            draw_row_description(app, frame, row.setting, bottom, clip);
        }
    }

    /// 新增标准设置只需在设置目录声明控件类型，绘制与命中由这里统一分派。
    fn control(&mut self, frame: &mut Frame<'_>, row: &SettingRow, dimmed: bool) -> Option<Rect> {
        let (app, layout) = (self.app, self.layout);
        let (p, clip) = (&app.palette, layout.body);
        let (editing_state, hits) = (&mut *self.editing, &mut *self.hits);
        let editing = matches!(editing_state, Some((s, _)) if *s == row.setting);
        match row.setting.control() {
            SettingControl::Font | SettingControl::Text => {
                draw_field(app, frame, row, clip, editing_state)
            }
            SettingControl::Command if editing => draw_field(app, frame, row, clip, editing_state),
            SettingControl::Command | SettingControl::Choice => {
                let text = app.settings_popup_label(row.setting);
                let enabled = true;
                let part = Some(if row.setting.control() == SettingControl::Command {
                    SettingsPart::Field(row.setting)
                } else {
                    SettingsPart::Action(row.setting)
                });
                let map = if row.setting.opens_font_subpage() || row.setting.opens_detail_subpage()
                {
                    widgets::subpage_trigger(app, frame, row.control, &text, enabled, part, clip)
                } else {
                    widgets::select(
                        app,
                        frame,
                        row.control,
                        &text,
                        widgets::SelectState {
                            enabled,
                            open: app.settings_menu_open(row.setting),
                            part,
                        },
                        clip,
                    )
                };
                hits.merge(map);
                None
            }
            SettingControl::Switch => {
                let on = app.switch_on(row.setting);
                hits.merge(widgets::switch(
                    app,
                    frame,
                    row.control,
                    widgets::SwitchState {
                        setting: Some(row.setting),
                        part: None,
                        on,
                        enabled: !dimmed,
                    },
                    clip,
                ));
                None
            }
            SettingControl::Search => {
                let icon = (row.row.right() - SETTINGS_INSET - 4.0, center(row.row).1);
                icons::chevron(frame, icon, 7.0, Direction::Right, p.text_dim, clip);
                None
            }
            SettingControl::Link | SettingControl::CopyValue => {
                draw_link(app, frame, row, clip);
                None
            }
            SettingControl::Button => {
                self.button(frame, row);
                None
            }
            SettingControl::Slider => {
                if row.setting == Setting::SidebarTransparency {
                    frame.with_opacity(if dimmed { 0.42 } else { 1.0 }, |frame| {
                        widgets::transparency_slider(app, frame, row.control, clip);
                    });
                    None
                } else {
                    widgets::tick_slider(app, frame, row.control, row.setting, clip, editing_state)
                }
            }
            SettingControl::Stepper => {
                let (caret, map) =
                    widgets::stepper(app, frame, row.control, row.setting, clip, editing_state);
                hits.merge(map);
                caret
            }
            SettingControl::Segmented => {
                widgets::segmented(app, frame, row.setting, row.control, layout, clip);
                None
            }
        }
    }

    fn special_row(
        &mut self,
        frame: &mut Frame<'_>,
        row: &SettingRow,
        label_color: Color,
    ) -> Option<Option<Rect>> {
        let app = self.app;
        let (searching, clip) = (self.layout.searching, self.layout.body);
        let (room, x) = (row.text.w, row.row.x + SETTINGS_INSET);
        let editing_state = &mut *self.editing;
        let p = &app.palette;
        if searching && row.setting.detail_parent().is_some() {
            let label = widgets::truncate_medium_end(
                frame,
                row.setting.label(),
                app.fonts.ui,
                (room - 24.).max(0.),
            );
            widgets::ui_text_medium(frame, app, x, row.text, &label, label_color, clip);
            icons::chevron(
                frame,
                (row.text.right() - 5., center(row.row).1),
                7.,
                Direction::Right,
                p.text_dim,
                clip,
            );
            return Some(None);
        }
        if let Setting::ImageBase(location) = row.setting {
            let selected = location == app.image_location();
            let dot = Rect::new(x, center(row.row).1 - 7., 14., 14.);
            frame.rect_clipped(
                dot,
                if selected { p.accent_fill } else { p.text_dim },
                7.,
                clip,
            );
            let inset = if selected { 4. } else { 1. };
            frame.rect_clipped(
                dot.inset(inset, inset),
                if selected {
                    p.text_on_accent
                } else {
                    p.group_bg
                },
                7. - inset,
                clip,
            );
            let label = widgets::truncate_medium_end(
                frame,
                row.setting.label(),
                app.fonts.ui,
                (room - 2. * SETTINGS_INSET - 23.).max(0.),
            );
            widgets::ui_text_medium(frame, app, x + 23., row.text, &label, label_color, clip);
            return Some(None);
        }
        if row.setting == Setting::ImageSavePreview
            && let Some((Setting::ImageLocation, error)) = &app.settings.error
        {
            let text = ellipsize(
                frame,
                error,
                app.fonts.ui_small,
                (row.row.w - 2. * SETTINGS_INSET).max(0.),
            );
            ui_text_small(frame, app, x, row.row, &text, p.error, clip);
            return Some(None);
        }
        if row.setting == Setting::ImageFolder {
            let (hint, color) = match &app.settings.error {
                Some((Setting::ImageFolder, error)) => (error.as_str(), p.error),
                _ => (app.image_folder_hint(), widgets::desc_color(p)),
            };
            let hint = ellipsize(frame, hint, app.fonts.ui_small, room);
            ui_text_small(frame, app, row.text.x, row.text, &hint, color, clip);
            return Some(draw_field(app, frame, row, clip, editing_state));
        }
        if row.setting == Setting::ImageBrowse {
            self.button(frame, row);
            return Some(None);
        }
        None
    }

    fn button(&mut self, frame: &mut Frame<'_>, row: &SettingRow) {
        let (app, clip, hits) = (self.app, self.layout.body, &mut *self.hits);
        if let Some(spec) = app.settings_button_spec(row.setting) {
            hits.merge(widgets::button_sized(
                app,
                frame,
                row.control,
                widgets::ButtonStyle {
                    label: spec.label,
                    font_size: app.fonts.ui,
                    role: spec.role,
                    enabled: spec.enabled,
                    action: Some(SettingsPart::Action(row.setting)),
                },
                clip,
            ));
        }
    }
}

fn draw_version_row(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let x = row.row.x + SETTINGS_INSET;
    let center = row.row.y + row.row.h / 2.0;
    let tile = Rect::new(x, center - 22.0, 44.0, 44.0);
    crate::view::workspace::start::draw_app_icon(frame, tile, clip);
    let left = tile.right() + 14.0;
    let title = Rect::new(left, center - 24.0, row.row.w, 26.0);
    let subtitle = Rect::new(left, center + 3.0, row.row.w, 20.0);
    widgets::label_bold(
        frame,
        app,
        app.fonts.ui + 7.0,
        (left, title),
        crate::layout::PRODUCT_NAME,
        p.text,
        clip,
    );
    label(
        frame,
        app,
        app.fonts.ui_small,
        (left, subtitle),
        &crate::layout::platform_label(),
        p.text_muted,
        clip,
    );
    draw_link(app, frame, row, clip);
}

fn draw_row_description(
    app: &App,
    frame: &mut Frame<'_>,
    setting: Setting,
    bottom: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let (x, room) = (bottom.x, bottom.w);
    match setting {
        // 更新：说明换成当前的状态，找到新版本时用强调色。
        Setting::ImageLocation if !app.settings_searching() => {
            let text = ellipsize(
                frame,
                t!("settings-image-workspace-controlled"),
                app.fonts.ui_small,
                room,
            );
            ui_text_small(frame, app, x, bottom, &text, p.text_muted, clip);
        }
        Setting::Updates => {
            let (text, color) = crate::view::status::update_status(app);
            let text = ellipsize(frame, &text, app.fonts.ui_small, room);
            ui_text_small(frame, app, x, bottom, &text, color, clip);
        }
        // 说明按布局时的宽度折行，最后一行仍放不下时在末尾截短。
        setting => {
            let text = match setting {
                s if app.workspace_controls_attachment(s) => {
                    t!("settings-image-workspace-controlled")
                }
                Setting::ImageName if app.panels.project_markdown.image_name.is_some() => {
                    t!("settings-image-workspace-name")
                }
                Setting::FilesExclude
                    if app.config.files_visibility
                        == Some(plinth_config::FileTreeVisibility::All) =>
                {
                    t!("settings-files-exclude-paused")
                }
                Setting::WorkspaceConfig if app.settings_workspace_config().is_none() => {
                    t!("settings-workspace-config-no-folder")
                }
                Setting::DefaultMarkdownApp => match app.settings.default_markdown_status {
                    crate::app::DefaultMarkdownStatus::Default => {
                        t!("settings-default-markdown-app-done")
                    }
                    crate::app::DefaultMarkdownStatus::Available => {
                        t!("settings-default-markdown-app-desc")
                    }
                    crate::app::DefaultMarkdownStatus::Unavailable => {
                        t!("settings-default-markdown-app-missing")
                    }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Setting::Desktop(crate::layout::DesktopSetting::ShellCommand) => {
                    match app.settings.shell_command_status {
                        crate::app::settings::ShellCommandStatus::Installed => {
                            t!("settings-shell-command-installed")
                        }
                        crate::app::settings::ShellCommandStatus::NotInstalled => {
                            t!("settings-shell-command-desc")
                        }
                        crate::app::settings::ShellCommandStatus::Unavailable
                            if cfg!(target_os = "macos") =>
                        {
                            t!("settings-shell-command-unbundled")
                        }
                        crate::app::settings::ShellCommandStatus::Unavailable => {
                            t!("settings-shell-command-managed")
                        }
                    }
                }
                _ => setting
                    .description(app.extensions_enabled())
                    .unwrap_or_default(),
            };
            let size = app.fonts.ui_small;
            let mut measure = |s: &str| frame.measure(FontKind::Ui, size, s);
            let lines = crate::layout::description_lines(setting, text, room, &mut measure);
            let last = lines.len().saturating_sub(1);
            for (i, line) in lines.into_iter().enumerate() {
                let line = if i == last {
                    truncate_end(frame, line, size, room)
                } else {
                    Cow::Borrowed(line)
                };
                let at = Rect::new(x, bottom.y + i as f32 * SETTINGS_DESC_LINE, room, bottom.h);
                let desc_color = widgets::desc_color(p);
                ui_text_small(frame, app, x, at, &line, desc_color, clip);
            }
        }
    }
}

/// 绘制「关于」页的链接：右对齐的显示名后跟外链箭头；在应用内打开的更新日志后跟朝右的箭头。
///
/// 悬停时只在内容处铺悬停底色（[`crate::layout::value_area`]），点击范围与之相同。
fn draw_link(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &app.palette;
    let Some(text) = app.settings_copy_text(row.setting) else {
        if matches!(
            row.setting,
            Setting::ImageSavePreview | Setting::ImageLinkPreview
        ) {
            let hint = t!("settings-image-preview-incomplete");
            let width = frame.measure(FontKind::Ui, app.fonts.ui_small, hint);
            ui_text_small(
                frame,
                app,
                row.control.right() - width,
                row.control,
                hint,
                p.text_muted,
                clip,
            );
        }
        return;
    };
    let icon_w = crate::layout::LINK_ICON_W;
    let text = if matches!(
        row.setting,
        Setting::ImageSavePreview | Setting::ImageLinkPreview
    ) {
        let room = (row.control.w - icon_w - crate::layout::VALUE_PADDING).max(0.0);
        ellipsize(frame, &text, app.fonts.ui, room)
    } else if row.setting == Setting::Version {
        let room = (row.control.w - icon_w - crate::layout::VALUE_PADDING).max(0.0);
        truncate_end(frame, &text, app.fonts.ui, room)
    } else {
        Cow::Borrowed(text.as_str())
    };
    let text_w = frame.measure(FontKind::Ui, app.fonts.ui, &text);
    let area = crate::layout::value_area(row.control, text_w + icon_w);
    if widgets::hovered_rect(app, area, clip, None) {
        frame.rect_clipped(area, p.hover_fill(), RADIUS_ROW, clip);
    }
    let right = area.right() - SETTINGS_GLYPH_PAD;
    let center = (right - 4.5, area.y + area.h / 2.0);
    match row.setting {
        Setting::ImageSavePreview
        | Setting::ImageLinkPreview
        | Setting::Version
        | Setting::SyncStatusOverview
        | Setting::SyncFormWorkspace => icons::copy(frame, center, p.text_dim, clip),
        Setting::ReleaseNotes => {
            icons::chevron(frame, center, 6.5, Direction::Right, p.text_dim, clip)
        }
        _ => icons::external(frame, center, p.text_dim, clip),
    }
    ui_text(
        frame,
        app,
        right - icon_w - text_w,
        area,
        &text,
        p.text_muted,
        clip,
    );
}

/// 返回两行高的设置行中，名称所在的行和下方说明所在的行。
fn two_lines(row: Rect) -> (Rect, Rect) {
    let top = Rect::new(row.x, row.y + 11.0, row.w, 20.0);
    let bottom = Rect::new(row.x, top.bottom() + 2.0, row.w, 18.0);
    (top, bottom)
}

fn draw_field(
    app: &App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    clip: Rect,
    editing_state: &mut Option<(Setting, TextField)>,
) -> Option<Rect> {
    let editing = matches!(editing_state, Some((s, _)) if *s == row.setting);
    let font_combo = row.setting.control() == SettingControl::Font;
    #[cfg(feature = "experimental-modules")]
    let enabled = !(row.setting.is_sync_form_input() && !app.sync_form_can_edit());
    #[cfg(not(feature = "experimental-modules"))]
    let enabled = true;
    let has_error = matches!(&app.settings.error, Some((s, _)) if *s == row.setting);
    let menu_open = app.settings_menu_open(row.setting);

    let (configured, placeholder) = match row.setting {
        Setting::TerminalFont => (
            app.config.terminal_font.clone(),
            t!("settings-terminal-font-default"),
        ),
        Setting::MarkdownFontSize
        | Setting::LineHeight
        | Setting::LetterSpacing
        | Setting::ParagraphSpacing => (None, t!("settings-follow-theme")),
        Setting::TerminalShell => (None, t!("settings-terminal-shell-placeholder")),
        Setting::NetworkProxy => (None, t!("settings-network-proxy-placeholder")),
        Setting::ImageFolder => {
            let hint = if app.image_location() == plinth_editor::paste::ImageLocation::Custom {
                "../assets"
            } else {
                "assets"
            };
            (Some(app.image_folder_input().to_owned()), hint)
        }
        Setting::ImageHost(field) => (
            Some(app.host_value(field)).filter(|s| !s.is_empty()),
            field.hint(app.host_summary().0),
        ),
        s if s.is_image_upload_port() => (app.host_port().map(|port| port.to_string()), "36677"),
        Setting::ImageName => (app.effective_image_name().map(str::to_owned), "image"),
        Setting::FilesExclude => (
            (!app.config.files_exclude.is_empty()).then(|| app.config.files_exclude.join(", ")),
            t!("settings-files-exclude-placeholder"),
        ),
        Setting::FilesCustomFormats => (
            (!app.config.files_custom_formats.is_empty())
                .then(|| app.config.files_custom_formats.join(", ")),
            t!("settings-files-custom-formats-placeholder"),
        ),
        Setting::TemplatesFolder => (
            app.config.templates_folder.clone(),
            t!("settings-templates-folder-placeholder"),
        ),
        Setting::TemplateDateFormat => (
            app.config.template_date_format.clone(),
            crate::app::workspace::templates::DEFAULT_DATE_FORMAT,
        ),
        Setting::TemplateTimeFormat => (
            app.config.template_time_format.clone(),
            crate::app::workspace::templates::DEFAULT_TIME_FORMAT,
        ),
        Setting::SpellCheckDictionary => (
            app.config
                .markdown_spell_check_dictionary
                .as_ref()
                .filter(|v| !v.is_empty())
                .map(|v| v.join(", ")),
            t!("settings-spell-dict-placeholder"),
        ),
        #[cfg(not(target_arch = "wasm32"))]
        Setting::Desktop(crate::layout::DesktopSetting::ExportPandocPath) => (
            app.config.export_pandoc_path.clone(),
            t!("settings-export-pandoc-placeholder"),
        ),
        Setting::ExportSubpageName => app.export_subpage_field_display(),
        #[cfg(feature = "experimental-modules")]
        Setting::SyncFormRemoteUrl
        | Setting::SyncFormBucketOrRepo
        | Setting::SyncFormPrefixOrBranch
        | Setting::SyncFormRegion => app.sync_subpage_field_display(row.setting),
        _ => (app.config.editor_font.clone(), t!("settings-font-default")),
    };

    widgets::text_input(
        app,
        frame,
        row.control,
        widgets::InputState {
            placeholder,
            configured,
            font_combo,
            enabled,
            editing,
            menu_open,
            has_error,
        },
        clip,
        editing_state,
    )
}
