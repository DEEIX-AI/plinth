//! 弹出菜单：右键点中的是什么、各项的文字和勾选、交给系统菜单显示。

use plinth_i18n::t;

use super::popup::PopupAnchorMode;
use super::*;

/// 菜单中一项需要的数据，由 `Prepared` 持有，弹出菜单时借给系统菜单。
#[cfg(target_os = "macos")]
pub(in crate::app) struct Prepared {
    label: MenuLabel,
    /// 快捷键的按键字符和修饰键位。
    key: (String, usize),
    icon: Option<Image>,
    /// 原生 SF Symbol 锚点名称（当 `icon` 为 `None` 且该菜单启用克制锚点图标时设置）。
    sf_symbol: Option<&'static str>,
    /// 图标的逻辑尺寸（宽，高）。
    icon_size: (f32, f32),
    enabled: bool,
    checked: bool,
    heading: bool,
    /// 按住 `⌥` 时代替前一项（[`MenuEntry::Alternate`]）。
    alternate: bool,
    pub(in crate::app) tag: isize,
    /// 嵌入该行的原生分段控件（标签列表与当前选中下标）。
    pub(in crate::app) segmented: Option<(Vec<&'static str>, usize)>,
    pub(in crate::app) children: Vec<Option<Prepared>>,
}

#[cfg(target_os = "macos")]
impl Prepared {
    fn item(&self) -> crate::macos::MenuItem<'_> {
        crate::macos::MenuItem {
            title: &self.label.title,
            detail: self.label.detail.as_deref(),
            subtitle: self.label.subtitle.as_deref(),
            tooltip: self.label.tooltip.as_deref(),
            icon: self.icon.as_ref().map(|image| crate::macos::MenuIcon {
                image,
                size: self.icon_size,
            }),
            sf_symbol: self.sf_symbol,
            key: &self.key.0,
            modifiers: self.key.1,
            enabled: self.enabled,
            checked: self.checked,
            heading: self.heading,
            alternate: self.alternate,
            tag: self.tag,
            segmented: self.segmented.as_ref().map(|(labels, selected)| {
                crate::macos::MenuSegmented {
                    labels,
                    selected: *selected,
                }
            }),
            submenu: self
                .children
                .iter()
                .map(|c| c.as_ref().map(Prepared::item))
                .collect(),
        }
    }
}

/// 命令 `command` 的菜单项图标的逻辑尺寸（宽，高）。
#[cfg(target_os = "macos")]
fn menu_icon_size(command: MenuCommand) -> (f32, f32) {
    match command {
        MenuCommand::ShowTab(_) => (super::popup::TAB_LIST_ICON, super::popup::TAB_LIST_ICON),
        _ => MENU_ICON,
    }
}

impl App {
    fn add_link_copy_entries(&self, menu: &mut Vec<MenuEntry>) {
        if let Some((_, text)) = &self.preview.markdown.menu_link {
            menu.extend([
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::CopyLinkText, !text.is_empty()),
                MenuEntry::Item(MenuCommand::CopyLinkAddress, true),
            ]);
        }
    }

    pub(in crate::app::input) fn keyboard_editor_menu(&mut self) -> Option<MenuTarget> {
        let doc = self.editor.active()?;
        if doc.diff.is_some() {
            return Some(MenuTarget::Diff(doc.id, true));
        }
        if doc.preview_kind() == Some(PreviewKind::Markdown)
            && doc.preview_mode() == PreviewMode::Preview
        {
            // 键盘沿用当前选区，不应再提供上次右击的链接、图片或拼写操作。
            self.clear_markdown_menu_hit();
            return self.markdown_selection_menu();
        }
        Some(MenuTarget::Editor(doc.id))
    }

    fn markdown_selection_menu(&self) -> Option<MenuTarget> {
        let target = self.markdown_menu_target()?;
        Some(MenuTarget::Markdown(Box::new(target)))
    }

    /// 处理右键点击（macOS 上也包括 `⌃` 单击）：点在标签上弹出标签菜单，点在文件树里弹出
    /// 文件树菜单，点在编辑区里弹出编辑区菜单。
    ///
    /// 文件树中点中的那一行先被选中，点在空白处表示根目录。其他位置没有菜单。设置浮层或
    /// 快速打开面板打开时不处理。
    pub(in crate::app) fn context_click(&mut self, x: f32, y: f32) {
        if self.settings.open
            && let Some(part) = self.settings_part_at(x, y)
        {
            if self.desktop_settings_context_click(part, x, y) {
                return;
            }
            if let SettingsPart::KeyRow(action) = part {
                self.cancel_key_edit();
                self.open_context_menu(MenuTarget::Shortcut(action), (x, y));
                return;
            }
        }
        if self.settings.open || self.overlays.form_dialog.is_some() || self.overlays.picker.open {
            return;
        }

        // 正在输入名字时点击了右键：已报错时直接放弃关闭，否则先尝试提交，与左键一致。
        if self.panels.name_input.is_some()
            && !self.name_input_rect().is_some_and(|r| r.contains(x, y))
        {
            self.dismiss_or_submit_name_input();
        }

        let sidebar_shown = self.panels.sidebar.visible
            || (self.panels.sidebar.peek && self.layout.sidebar.right() > 0.0);
        let in_peek_sheet = self.panels.sidebar.peek
            && !self.panels.sidebar.visible
            && self.layout.sidebar.right() > 0.0
            && self.layout.sidebar.contains(x, y);
        let document = if in_peek_sheet {
            None
        } else {
            self.tab_at(x, y)
                .and_then(|(index, _)| self.editor.documents.get(index))
        };
        let target = if let Some(doc) = document {
            MenuTarget::Tab(doc.id)
        } else if self.sidebar_flat_list()
            && sidebar_shown
            && self.layout.tree.contains(x, y)
            && self.editor.workspace.is_some()
        {
            self.focus = Focus::Tree;
            let path = self
                .flat_row_at(y)
                .and_then(|i| self.panels.sidebar.flat_notes.items.get(i))
                .map(|item| item.path.clone());
            MenuTarget::Tree(path)
        } else if sidebar_shown
            && self.layout.sidebar.contains(x, y)
            && let Some(path) = self.sidebar_pinned_item_at(x, y)
        {
            if let Some(ws) = &mut self.editor.workspace {
                let row = ws.row_of(&path);
                ws.select(row);
            }
            self.focus = Focus::Tree;
            MenuTarget::Tree(Some(path))
        } else if sidebar_shown
            && self.layout.sidebar.contains(x, y)
            && self
                .notebook_folder_heading()
                .is_some_and(|r| r.contains(x, y))
        {
            if let Some(ws) = &mut self.editor.workspace {
                ws.select(None);
            }
            self.focus = Focus::Tree;
            MenuTarget::Tree(None)
        } else if sidebar_shown
            && self.panels.sidebar.view == SidebarView::Files
            && (self.layout.tree.contains(x, y) || self.in_tree_overflow(x, y))
            && self.sidebar_tree().is_some()
        {
            let row = self.tree_row_at(y);
            let segment = row.and_then(|i| self.tree_segment_at(i, x));
            let notebook = self.notebook_sidebar();
            let Some(ws) = self.sidebar_tree_mut() else {
                return;
            };
            // 点在选区里的一行上时菜单作用于选中的各项，否则只选这一行。
            if !row.is_some_and(|i| ws.is_selected(i))
                || (notebook && row.is_some_and(|i| ws.is_folder_row(&ws.rows()[i].path)))
            {
                ws.select(row);
            }
            // 点在合并显示的一行上时，菜单作用于点中的那一级目录。
            if let Some(i) = row.filter(|_| !ws.multi_selected()) {
                ws.select_segment(i, segment.as_deref());
            }
            let target = row.map(|i| segment.unwrap_or_else(|| ws.rows()[i].path.clone()));
            self.focus = Focus::Tree;
            MenuTarget::Tree(target)
        } else if let Some((path, m)) = self.search_context_target(x, y) {
            let global = &self.panels.global;
            MenuTarget::SearchResult(
                path,
                m,
                global.engine.version(),
                global.replace.text().to_owned(),
            )
        } else if let Some((id, right)) = self.diff_context_target(x, y) {
            MenuTarget::Diff(id, right)
        } else if !self.notebook_sidebar()
            && sidebar_shown
            && self.panels.sidebar.view == SidebarView::Files
            && let Some((_, index)) = self
                .panels
                .sidebar
                .navigation
                .recent
                .iter()
                .find(|(rect, _)| rect.contains(x, y))
                .copied()
        {
            MenuTarget::RecentFolder(index)
        } else if in_peek_sheet {
            return;
        } else if let Some(id) = self.terminal_tab_context_target(x, y) {
            MenuTarget::TerminalTab(id)
        } else if let Some(block) = self.terminal_context_target(x, y) {
            MenuTarget::Terminal(block)
        } else if self.property_context_menu_at(x, y) {
            return;
        } else if self.markdown_context_target(x, y) {
            let Some(target) = self.markdown_selection_menu() else {
                return;
            };
            target
        } else if self
            .markdown_shown_area()
            .is_some_and(|area| area.contains(x, y))
        {
            // 旧帧中已失效的位置不能交给源码编辑区重新命中。
            self.request_redraw();
            return;
        } else if !cfg!(target_arch = "wasm32")
            && self
                .shown_picture()
                .is_some_and(|(_, area)| area.contains(x, y))
            && !self.over_corner_card(x, y)
            && let Some(path) = self.editor.active().and_then(|doc| doc.path.clone())
        {
            MenuTarget::Picture(path)
        } else if let Some(menu) = self.base_context_menu(x, y) {
            MenuTarget::Base(menu)
        } else if let Some(id) = self.editor_context_target(x, y) {
            MenuTarget::Editor(id)
        } else {
            return;
        };

        self.open_context_menu(target, (x, y));
    }

    /// 右键点在搜索面板的一个结果行上：选中这一行，焦点给结果列表，返回它（文件路径，第几处
    /// 匹配）。
    fn search_context_target(&mut self, x: f32, y: f32) -> Option<(PathBuf, Option<usize>)> {
        if !self.panel_shown() {
            return None;
        }
        if !self.panel_parts().results.contains(x, y) || !self.panel_rect().contains(x, y) {
            return None;
        }
        let index = self.result_row_at(y)?;
        self.panels.global.select_row(index);
        self.focus = Focus::Results;
        self.panels.global.selected.clone()
    }

    /// 返回右键点击处所在的编辑区文档；该位置不应弹出编辑区菜单时返回 `None`。
    ///
    /// 点在选区外时光标先移到点击处；点在选区内时保留选区，菜单作用于该选区。查找条、
    /// 跳转条、右上角的冲突卡片和提示条覆盖的区域，以及不显示文本的文档没有菜单。
    fn editor_context_target(&mut self, x: f32, y: f32) -> Option<DocumentId> {
        let l = self.layout;
        let covered = l.search.contains(x, y)
            || (self.bars.goto_input.is_some() && self.prompt_bar().contains(x, y))
            || self.over_corner_card(x, y);
        if covered || !l.editor.contains(x, y) {
            return None;
        }

        let pos = self.pos_at(x.max(l.text.x), y)?;
        let doc = self.editor.active_mut()?;
        if !doc.shows_text() {
            return None;
        }
        if !(doc.selection.from()..=doc.selection.to()).contains(&pos) {
            doc.selection = Selection::point(pos);
            doc.goal_cell = None;
        }
        let id = doc.id;

        // 分栏的源码和预览共用编辑区焦点。右键直接打开菜单，不经过左键的失焦处理。
        self.preview.markdown.focused = false;
        self.preview.markdown.selection = None;
        self.focus = Focus::Editor;
        self.ime.preedit.clear();
        Some(id)
    }

    /// 右键点在终端的标签上：它成为正在看的标签，返回它的编号。
    fn terminal_tab_context_target(&mut self, x: f32, y: f32) -> Option<u16> {
        let index = match self.hits.terminal.at(x, y).copied()? {
            crate::app::terminal::HeaderHit::Tab(i) | crate::app::terminal::HeaderHit::Close(i) => {
                i
            }
            _ => return None,
        };
        self.activate_terminal_tab(index);
        self.focus = Focus::Terminal;
        self.terminal.tabs.get(index).map(|t| t.id)
    }

    /// 右键点在终端面板的网格上（标签栏以下）：焦点给终端，弹终端的菜单；返回点着的命令块。
    ///
    /// 程序要了鼠标时右键已经上报给程序了，到不了这里（按着 `⇧` 时才到）。
    fn terminal_context_target(&mut self, x: f32, y: f32) -> Option<Option<u32>> {
        let card = self.layout.terminal;
        let hit = card.contains(x, y)
            && y >= card.y + crate::app::terminal::header_height(card)
            && self.terminal.tab().is_some();
        if !hit {
            return None;
        }
        self.focus = Focus::Terminal;
        Some(self.terminal_block_under(x, y))
    }

    /// 右键点在 YAML 属性行或嵌套节点上时直接打开属性类型/操作菜单。
    fn property_context_menu_at(&mut self, x: f32, y: f32) -> bool {
        use plinth_richtext::overlay::PropertyControl;
        if !self.note_properties_available()
            || !self.markdown_hits_current()
            || !self.preview.markdown.area.contains(x, y)
        {
            return false;
        }
        let target =
            self.hits
                .markdown_links
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, (rect, _))| {
                    if rect.contains(x, y) {
                        self.hits.property_control(index).cloned()
                    } else {
                        None
                    }
                });
        match target {
            Some(PropertyControl::Row(index, _)) => self.open_property_menu(Some(index), (x, y)),
            Some(PropertyControl::Nested(path, _)) => self.open_nested_property_menu(&path, (x, y)),
            _ => return false,
        }
        true
    }

    fn prepend_spell_entries(&self, editable: bool, menu: &mut Vec<MenuEntry>) {
        if !editable {
            return;
        }
        let Some(spell) = &self.preview.markdown.menu_spell else {
            return;
        };
        let mut head = Vec::new();
        if spell.suggestions.is_empty() {
            head.push(MenuEntry::Item(MenuCommand::SpellNoSuggestions, false));
        } else {
            for i in 0..spell.suggestions.len() {
                head.push(MenuEntry::Item(MenuCommand::SpellReplace(i), true));
            }
        }
        head.push(MenuEntry::Item(MenuCommand::SpellAddToDictionary, true));
        head.push(MenuEntry::Separator);
        head.append(menu);
        *menu = head;
    }

    fn build_settings_menu_entries(&mut self, target: &MenuTarget) -> Option<Vec<MenuEntry>> {
        let entries = match target {
            MenuTarget::LightTheme | MenuTarget::DarkTheme => {
                let dark = matches!(target, MenuTarget::DarkTheme);
                let mut entries: Vec<MenuEntry> = (0
                    ..crate::theme::registry::ThemeRegistry::builtins().len())
                    .map(|i| MenuEntry::Item(MenuCommand::ThemeBuiltin(i), true))
                    .collect();
                entries.extend(
                    self.theme
                        .registry
                        .custom_entries(dark)
                        .map(|(index, _)| MenuEntry::Item(MenuCommand::ThemeCustom(index), true)),
                );
                entries
            }
            MenuTarget::ThemeOption(kind, _) => (0..=self.theme.active.options.labels(*kind).len())
                .map(|index| MenuEntry::Item(MenuCommand::ThemeOption(*kind, index), true))
                .collect(),
            MenuTarget::ThemeGroup(group, _) => (0..self.theme_group_choice_count(*group))
                .map(|index| MenuEntry::Item(MenuCommand::ThemeGroup(*group, index), true))
                .collect(),
            MenuTarget::WordCountUnit => word_count_unit_menu(),
            MenuTarget::Zoom => crate::app::settings::ZOOM_STEPS
                .iter()
                .map(|&pct| MenuEntry::Item(MenuCommand::ZoomPercent(pct), true))
                .collect(),
            MenuTarget::MarkdownFontSize => markdown_font_size_menu(),
            MenuTarget::LineHeight => line_height_menu(),
            MenuTarget::LetterSpacing => letter_spacing_menu(),
            MenuTarget::ContentWidth => content_width_menu(),
            MenuTarget::ParagraphSpacing => paragraph_spacing_menu(),
            MenuTarget::FirstLineIndent => (0..crate::layout::FIRST_LINE_INDENT_OPTIONS.len())
                .map(|i| MenuEntry::Item(MenuCommand::FirstLineIndent(i), true))
                .collect(),
            MenuTarget::StartupBehavior => (0..plinth_config::StartupBehavior::ALL.len())
                .map(|i| MenuEntry::Item(MenuCommand::StartupBehavior(i), true))
                .collect(),
            MenuTarget::DefaultFileLocation { options, .. } => {
                let mut entries = vec![MenuEntry::Item(MenuCommand::DefaultFileLocationNone, true)];
                if !options.is_empty() {
                    entries.push(MenuEntry::Separator);
                    entries.extend(
                        (0..options.len()).map(|i| {
                            MenuEntry::Item(MenuCommand::DefaultFileLocationPreset(i), true)
                        }),
                    );
                }
                self.extend_default_file_location_desktop(&mut entries);
                entries
            }
            MenuTarget::ImageHosts => {
                let (_, count) = self.host_menu();
                let mut items: Vec<_> = (0..count)
                    .map(|i| MenuEntry::Item(MenuCommand::ImageHost(i), true))
                    .collect();
                items.push(MenuEntry::Separator);
                let providers = (0..crate::app::image_hosts::Provider::ALL.len())
                    .map(|i| MenuEntry::Item(MenuCommand::ImageHost(count + i), true))
                    .collect();
                items.push(MenuEntry::Submenu(t!("host-add").into(), None, providers));
                items
            }
            MenuTarget::MarkdownDropFileAction => (0..plinth_config::DropFileAction::ALL.len())
                .map(|i| MenuEntry::Item(MenuCommand::MarkdownDropFileAction(i), true))
                .collect(),
            MenuTarget::FileIconThemes => {
                let mut entries: Vec<_> = (0..crate::app::file_icons::BUILTIN_FILE_ICONS.len()
                    + self.icon_pack_count())
                    .map(|i| MenuEntry::Item(MenuCommand::FileIconTheme(i), true))
                    .collect();
                self.extend_file_icon_theme_desktop(&mut entries);
                entries
            }
            MenuTarget::FileTreeSortOrder => (0..plinth_config::FileTreeSortOrder::ALL.len())
                .map(|i| MenuEntry::Item(MenuCommand::FileTreeSortOrder(i), true))
                .collect(),
            MenuTarget::SettingsLanguage => {
                let mut entries: Vec<MenuEntry> = plinth_i18n::LocaleChoice::ALL
                    .into_iter()
                    .map(|choice| MenuEntry::Item(MenuCommand::SettingsLanguage(choice), true))
                    .collect();
                let extra = self.settings_language_extra_entries();
                if !extra.is_empty() {
                    entries.push(MenuEntry::Separator);
                    entries.extend(extra);
                }
                entries
            }
            MenuTarget::OpenFolderMode => crate::layout::OPEN_FOLDER_OPTIONS
                .into_iter()
                .map(|choice| MenuEntry::Item(MenuCommand::OpenFolderMode(choice), true))
                .collect(),
            MenuTarget::DropFolder => (0..plinth_config::FolderDrop::ALL.len())
                .map(|i| MenuEntry::Item(MenuCommand::DropFolder(i), true))
                .collect(),
            MenuTarget::ExternalFileOpen => (0..plinth_config::ExternalFileOpen::ALL.len())
                .map(|i| MenuEntry::Item(MenuCommand::ExternalFileOpen(i), true))
                .collect(),
            MenuTarget::NetworkProxy => menus::network_proxy_menu(),
            MenuTarget::ExportPreset => (0..self.registries.export_presets.presets.len())
                .map(|i| MenuEntry::Item(MenuCommand::ExportPreset(i), true))
                .collect(),
            MenuTarget::ExportSubpagePreset => (0..self.registries.export_presets.presets.len())
                .map(|i| MenuEntry::Item(MenuCommand::ExportSubpagePreset(i), true))
                .collect(),
            MenuTarget::DefaultShell => default_shell_menu(self.terminal.shells.len()),
            MenuTarget::OptionAsMeta => option_as_meta_menu(),
            &MenuTarget::Font(setting) => match setting {
                Setting::QuickFont(slot) => self.quick_font_picker_entries(slot),
                _ => menus::font_popover_entries(setting, self.font_value(setting).as_deref()),
            },
            &MenuTarget::Shortcut(action) => {
                let has_keys = !self.current_keys(action).is_empty();
                shortcut_menu(ShortcutMenuState {
                    has_keys,
                    customized: self.shortcut_customized(action),
                })
            }
            _ => return None,
        };
        Some(entries)
    }

    fn build_markdown_menu_entries(&self) -> Vec<MenuEntry> {
        if self.markdown_live() {
            let (selected, editable) = match self.editor.active() {
                Some(doc) => (!doc.selection.is_empty(), doc.readonly_reason().is_none()),
                None => (false, false),
            };
            let copy_as = vec![
                MenuEntry::Item(MenuCommand::CopyMarkdown, selected),
                MenuEntry::Item(MenuCommand::CopyRichText, selected),
                MenuEntry::Item(MenuCommand::CopyPlainText, selected),
                MenuEntry::Item(MenuCommand::CopyHtml, selected),
            ];
            let mut menu = Vec::new();
            self.prepend_spell_entries(editable, &mut menu);
            menu.extend([
                MenuEntry::Item(MenuCommand::Cut, selected),
                MenuEntry::Item(MenuCommand::Copy, selected),
                MenuEntry::Item(MenuCommand::Paste, true),
                MenuEntry::Item(MenuCommand::PastePlain, true),
                MenuEntry::Submenu(t!("menu-copy-as-group").into(), None, copy_as),
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::SelectAll, true),
            ]);
            self.add_link_copy_entries(&mut menu);
            let (picture, image) = (
                self.preview.markdown.menu_picture.is_some(),
                self.preview.markdown.menu_image.is_some(),
            );
            if picture || image {
                menu.push(MenuEntry::Separator);
            }
            if picture {
                menu.push(MenuEntry::Item(MenuCommand::OpenImage, true));
                if !cfg!(target_arch = "wasm32") {
                    menu.push(MenuEntry::Item(MenuCommand::CopyImagePixels, true));
                }
            }
            if image {
                if self.local_upload_target().is_some() {
                    menu.push(MenuEntry::Item(MenuCommand::UploadImage, true));
                }
                use crate::app::preview::markdown::resize::PRESETS;
                let sizes = PRESETS.map(|p| MenuEntry::Item(MenuCommand::ImageWidth(p), true));
                menu.push(MenuEntry::Submenu(
                    t!("menu-image-size").into(),
                    None,
                    sizes.into(),
                ));
            }
            if let Some(table) = self.live_table_menu() {
                menu.extend([
                    MenuEntry::Separator,
                    MenuEntry::Submenu(
                        t!("menu-table").into(),
                        Some(crate::app::desktop_menu::spec::MenuAnchorIcon::Table),
                        table,
                    ),
                ]);
            }
            if self
                .editor
                .active()
                .and_then(|d| d.path.as_deref())
                .is_some_and(|p| self.relative_path(p).is_some())
            {
                menu.extend([
                    MenuEntry::Separator,
                    MenuEntry::Item(MenuCommand::RevealInTree, true),
                ]);
            }
            return menu;
        }
        let mut menu = vec![
            MenuEntry::Item(MenuCommand::Copy, self.markdown_selected_text().is_some()),
            MenuEntry::Item(MenuCommand::SelectAll, true),
        ];
        self.add_link_copy_entries(&mut menu);
        if self.preview.markdown.menu_picture.is_some() {
            menu.extend([
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::OpenImage, true),
            ]);
            if !cfg!(target_arch = "wasm32") {
                menu.push(MenuEntry::Item(MenuCommand::CopyImagePixels, true));
            }
        }
        if self
            .editor
            .active()
            .and_then(|d| d.path.as_deref())
            .is_some_and(|p| self.relative_path(p).is_some())
        {
            menu.extend([
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::RevealInTree, true),
            ]);
        }
        menu
    }

    fn build_tab_menu_entries(&self, id: DocumentId) -> Option<Vec<MenuEntry>> {
        let index = self
            .editor
            .index_of(id)
            .filter(|&i| i < self.editor.tab_count())?;
        let docs = self.editor.tabs();
        let path = docs[index].path.as_deref();
        let span = self.tab_span(id, index);
        let selection = self.tab_selection();
        let selected_ids = if selection.contains(&id) {
            selection
        } else {
            vec![id]
        };
        let relative = path.is_some_and(|p| self.relative_path(p).is_some());
        let doc = &docs[index];
        let pinned = doc.is_pinned();
        let mut menu = tab_menu(TabMenuState {
            span,
            selected: selected_ids.len(),
            count: docs.len(),
            has_path: path.is_some(),
            in_workspace: relative,
            any_saved: docs.iter().any(|d| !d.is_dirty() && !d.is_pinned()),
            pinned,
        });
        let closable_other = docs
            .iter()
            .any(|d| !d.is_pinned() && !selected_ids.contains(&d.id));
        let closable_left = docs[..span.0].iter().any(|d| !d.is_pinned());
        let closable_right = docs[span.1 + 1..].iter().any(|d| !d.is_pinned());
        let closable_any = docs.iter().any(|d| !d.is_pinned());
        for entry in &mut menu {
            if let MenuEntry::Item(cmd, enabled) = entry {
                match cmd {
                    MenuCommand::CloseOthers => *enabled = closable_other,
                    MenuCommand::CloseLeft => *enabled = closable_left,
                    MenuCommand::CloseRight => *enabled = closable_right,
                    MenuCommand::CloseAll => *enabled = closable_any,
                    _ => {}
                }
            }
        }
        if doc.can_lock() && doc.shows_text() {
            let command = MenuCommand::ReadOnly(!doc.is_locked());
            menu.extend([MenuEntry::Separator, MenuEntry::Item(command, true)]);
        }
        Some(menu)
    }

    fn build_menu_entries(&mut self, target: &MenuTarget) -> Option<Vec<MenuEntry>> {
        if let Some(entries) = self.build_settings_menu_entries(target) {
            return Some(entries);
        }
        let entries = match target {
            #[cfg(not(target_arch = "wasm32"))]
            MenuTarget::Desktop(desktop) => self.desktop_menu_entries(desktop),
            MenuTarget::Project => {
                let root = self.editor.root();
                let current = root.and_then(|r| self.state.recent.iter().position(|p| p == r));
                let mut menu = project_menu(
                    self.state.recent.len().min(plinth_config::RECENT_IN_MENU),
                    current,
                    root.is_some(),
                );
                self.add_folder_entries(&mut menu);
                menu
            }
            MenuTarget::NotebookWorkspaces { items } => {
                notebook_workspace_entries(items.len(), self.sidebar_root().is_some())
            }
            MenuTarget::NotebookWorkspaceItem(path) => {
                let not_active = self.sidebar_root() != Some(path.as_path());
                vec![
                    MenuEntry::Item(MenuCommand::WorkspacePinToggle, true),
                    MenuEntry::Item(MenuCommand::OpenInNewWindow, true),
                    MenuEntry::Separator,
                    MenuEntry::Item(MenuCommand::Reveal, true),
                    MenuEntry::Item(MenuCommand::CopyPath, true),
                    MenuEntry::Separator,
                    MenuEntry::Item(MenuCommand::WorkspaceHideFromList, not_active),
                ]
            }
            MenuTarget::AppMenu => self.app_menu_entries(),
            MenuTarget::Tree(path) => self.tree_menu_entries(path.as_deref()),
            MenuTarget::Picture(_) => {
                let mut menu = vec![
                    MenuEntry::Item(MenuCommand::CopyImagePixels, true),
                    MenuEntry::Separator,
                    MenuEntry::Item(MenuCommand::Reveal, true),
                ];
                if !cfg!(target_arch = "wasm32") {
                    menu.push(MenuEntry::Item(MenuCommand::OpenDefaultApp, true));
                }
                menu
            }
            MenuTarget::Editor(id) => {
                let doc = self.editor.document(*id)?;
                let editable = doc.readonly_reason().is_none();
                let is_markdown = doc.preview_kind() == Some(PreviewKind::Markdown);
                let bookmarked = doc
                    .bookmarks()
                    .lines()
                    .contains(&doc.text().line_of(doc.selection.head));
                let mut menu = editor_menu(EditorMenuState {
                    editable,
                    bookmarked,
                    is_markdown,
                });
                if is_markdown {
                    let insert_at = menu
                        .iter()
                        .position(|e| matches!(e, MenuEntry::Item(MenuCommand::PastePlain, _)))
                        .map_or(menu.len(), |i| i + 1);
                    menu.insert(
                        insert_at,
                        MenuEntry::Submenu(
                            t!("menu-copy-as-group").into(),
                            None,
                            vec![
                                MenuEntry::Item(MenuCommand::CopyRichText, true),
                                MenuEntry::Item(MenuCommand::CopyPlainText, true),
                                MenuEntry::Item(MenuCommand::CopyHtml, true),
                            ],
                        ),
                    );
                }
                self.prepend_spell_entries(editable, &mut menu);
                menu
            }
            MenuTarget::NoteProperty(menu) => {
                if !menu.nested_path.is_empty() {
                    self.nested_property_menu(menu)
                } else {
                    let mut entries = self.property_menu(menu.index);
                    if !menu.options.is_empty() {
                        entries.push(MenuEntry::Separator);
                        entries.extend(
                            (0..menu.options.len())
                                .map(|i| MenuEntry::Item(MenuCommand::PropertyOption(i), true)),
                        );
                    }
                    entries
                }
            }
            MenuTarget::Markdown(_) => self.build_markdown_menu_entries(),
            MenuTarget::TableHandle {
                version,
                block,
                kind,
                ..
            } => {
                let readonly = !self.markdown_version_matches(Some(*version))
                    || self
                        .editor
                        .active()
                        .is_none_or(|d| d.readonly_reason().is_some());
                let mut entries = table_handle_menu(
                    *kind,
                    TableHandleMenuOptions {
                        has_custom_widths: self.table_has_custom_widths(*block),
                        readonly,
                    },
                );
                if matches!(kind, TableMenuKind::Table)
                    && !readonly
                    && self.markdown_live()
                    && !self.markdown_hide_syntax()
                {
                    entries.insert(0, MenuEntry::Item(MenuCommand::Table("source-table"), true));
                }
                entries
            }
            MenuTarget::CalloutKind { .. } => plinth_preview::markdown::Alert::ALL
                .into_iter()
                .map(|alert| MenuEntry::Item(MenuCommand::CalloutKind(alert), true))
                .collect(),
            MenuTarget::TerminalTab(id) => vec![
                MenuEntry::Item(MenuCommand::RenameTerminal, true),
                MenuEntry::Item(MenuCommand::SplitTerminal, self.terminal_splittable(*id)),
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::CloseTerminal, true),
                MenuEntry::Item(
                    MenuCommand::CloseOtherTerminals,
                    self.terminal.tabs.len() > 1,
                ),
            ],
            &MenuTarget::Terminal(block) => {
                let tab = self.terminal.tab()?;
                let running = tab.ended.is_none() && !self.terminal.crashed;
                let block = block.and_then(|id| {
                    let b = tab.blocks.iter().find(|b| b.id == id)?;
                    Some(TerminalBlockMenu {
                        has_command: !b.text.is_empty(),
                        can_rerun: self.terminal_can_rerun(id),
                    })
                });
                terminal_menu(TerminalMenuState {
                    selected: tab.selection_range().is_some(),
                    running,
                    block,
                })
            }
            &MenuTarget::Diff(id, right) => {
                if self.editor.active().map(|d| d.id) != Some(id) {
                    return None;
                }
                diff_menu(right)
            }
            MenuTarget::Tab(id) => self.build_tab_menu_entries(*id)?,
            MenuTarget::Indent(id) => {
                let doc = self.editor.document(*id)?;
                let editable = doc.readonly_reason().is_none() && !doc.is_large();
                indent_menu(indent_size_title(doc.indent()), editable)
            }
            MenuTarget::LineEnding(id) => {
                let doc = self.editor.document(*id)?;
                let editable = doc.readonly_reason().is_none() && !doc.is_large();
                line_ending_menu(doc.line_ending, editable)
            }
            MenuTarget::Encoding(id) => {
                let doc = self.editor.document(*id)?;
                let large = doc.is_large();
                let reopen = |encoding| {
                    doc.path.is_some() && (!large || encoding == plinth_editor::Encoding::Utf8)
                };
                encoding_menu(reopen, |encoding| {
                    doc.encoding.writable() && doc.can_save_with(encoding)
                })
            }
            MenuTarget::ReopenEncoding(id) => {
                let doc = self.editor.document(*id)?;
                let large = doc.is_large();
                encoding_reopen_menu(|encoding| {
                    doc.path.is_some() && (!large || encoding == plinth_editor::Encoding::Utf8)
                })
            }
            MenuTarget::SaveEncoding(id) => {
                let doc = self.editor.document(*id)?;
                encoding_save_menu(|encoding| {
                    doc.encoding.writable() && doc.can_save_with(encoding)
                })
            }
            MenuTarget::RecentFolder(i) => vec![
                MenuEntry::Item(MenuCommand::OpenRecent(*i), true),
                MenuEntry::Item(MenuCommand::OpenRecentInNewWindow(*i), true),
            ],
            MenuTarget::SyncFolder(_) => vec![
                MenuEntry::Item(MenuCommand::OpenFiles, true),
                MenuEntry::Item(MenuCommand::OpenInNewWindow, true),
            ],
            MenuTarget::Language(id) => {
                let doc = self.editor.document(*id)?;
                document_language_menu(doc.path.is_some())
            }
            MenuTarget::ReadOnly(id) => {
                let own = self.editor.document(*id).is_some_and(|doc| doc.is_locked());
                read_only_menu(ReadOnlyMenuState {
                    own,
                    all: self.editor.all_locked(),
                })
            }
            MenuTarget::SearchResult(_, m, ..) => search_result_menu(
                if m.is_none() {
                    SearchResultRowKind::File
                } else {
                    SearchResultRowKind::Match
                },
                self.panels.global.replace_open,
            ),
            MenuTarget::TreeTools => self.tree_tools_menu(),
            MenuTarget::SidebarNew => {
                let has_workspace = self.sidebar_root().or_else(|| self.editor.root()).is_some();
                vec![
                    MenuEntry::Item(MenuCommand::DesktopAction(Action::NewFile), true),
                    MenuEntry::Item(
                        MenuCommand::DesktopAction(Action::NewFromTemplate),
                        has_workspace,
                    ),
                    MenuEntry::Item(MenuCommand::NewFolder, true),
                    MenuEntry::Separator,
                    MenuEntry::Item(MenuCommand::NewManagedWorkspace, true),
                ]
            }
            MenuTarget::TabList => self.build_tab_list_menu_entries(),
            MenuTarget::TerminalShells => (0..self.terminal_shell_list().len())
                .map(|i| MenuEntry::Item(MenuCommand::NewTerminalShell(i), true))
                .collect(),
            // 目录菜单不经过这里（`App::open_crumb_menu`）。
            MenuTarget::Folder => return None,
            MenuTarget::DocumentMore => self.doc_more_menu_entries(),
            MenuTarget::Base(menu) => self.base_menu_entries(menu),
            other => self.status_menu_entries(other)?,
        };
        Some(entries)
    }

    fn build_tab_list_menu_entries(&self) -> Vec<MenuEntry> {
        let count = self.editor.tab_count();
        let mut items: Vec<MenuEntry> = (0..count)
            .map(|i| MenuEntry::Item(MenuCommand::ShowTab(i), true))
            .collect();
        if count > 0 {
            let docs = self.editor.tabs();
            let active = self.editor.active;
            let active_id = active.and_then(|i| docs.get(i)).map(|d| d.id);
            let has_saved = docs.iter().any(|d| !d.is_dirty() && !d.is_pinned());
            let has_closable_other =
                active_id.is_some_and(|id| docs.iter().any(|d| !d.is_pinned() && d.id != id));
            let has_closable_right =
                active.is_some_and(|i| docs[i + 1..].iter().any(|d| !d.is_pinned()));
            let has_closable_any = docs.iter().any(|d| !d.is_pinned());
            items.push(MenuEntry::Separator);
            items.push(MenuEntry::Item(
                MenuCommand::CloseOthers,
                has_closable_other,
            ));
            items.push(MenuEntry::Item(MenuCommand::CloseRight, has_closable_right));
            items.push(MenuEntry::Item(MenuCommand::CloseSaved, has_saved));
            items.push(MenuEntry::Item(MenuCommand::CloseAll, has_closable_any));
        }
        items
    }

    pub(super) fn menu_key_context(&self, target: &MenuTarget) -> Context {
        match target {
            MenuTarget::AppMenu => self.key_context(),
            MenuTarget::Tree(_) => Context::Tree,
            MenuTarget::Editor(_)
            | MenuTarget::Diff(..)
            | MenuTarget::Markdown(_)
            | MenuTarget::DocumentMore
            | MenuTarget::TableHandle { .. }
            | MenuTarget::CalloutKind { .. } => Context::Editor,
            MenuTarget::Terminal(_) | MenuTarget::TerminalTab(_) => Context::Terminal,
            MenuTarget::SearchResult(..) => Context::Panel,
            _ => Context::Other,
        }
    }

    pub(crate) fn menu_setting_anchor(target: &MenuTarget) -> Option<Setting> {
        match *target {
            MenuTarget::LightTheme => Some(Setting::LightTheme),
            MenuTarget::DarkTheme => Some(Setting::DarkTheme),
            MenuTarget::ThemeOption(kind, _) => Some(Setting::ThemeOption(kind)),
            MenuTarget::ThemeGroup(group, _) => Some(Setting::ThemeGroup {
                index: group,
                toggle: false,
            }),
            MenuTarget::WordCountUnit => Some(Setting::WordCountUnit),
            MenuTarget::MarkdownFontSize => Some(Setting::MarkdownFontSize),
            MenuTarget::LineHeight => Some(Setting::LineHeight),
            MenuTarget::LetterSpacing => Some(Setting::LetterSpacing),
            MenuTarget::ContentWidth => Some(Setting::ContentWidth),
            MenuTarget::ParagraphSpacing => Some(Setting::ParagraphSpacing),
            MenuTarget::FirstLineIndent => Some(Setting::FirstLineIndent),
            MenuTarget::StartupBehavior => Some(Setting::StartupBehavior),
            MenuTarget::DefaultFileLocation { .. } => Some(Setting::DefaultFileLocation),
            MenuTarget::ImageHosts => {
                Some(Setting::ImageHost(crate::app::image_hosts::Field::Profile))
            }
            MenuTarget::MarkdownDropFileAction => Some(Setting::MarkdownDropFileAction),
            MenuTarget::FileIconThemes => Some(Setting::FileIconThemes),
            MenuTarget::FileTreeSortOrder => Some(Setting::FileTreeSortOrder),
            MenuTarget::SettingsLanguage => Some(Setting::Language),
            MenuTarget::OpenFolderMode => Some(Setting::OpenFolder),
            MenuTarget::DropFolder => Some(Setting::DropFolder),
            MenuTarget::ExternalFileOpen => Some(Setting::ExternalFileOpen),
            MenuTarget::NetworkProxy => Some(Setting::NetworkProxy),
            MenuTarget::DefaultShell => Some(Setting::TerminalShell),
            MenuTarget::ExportPreset => Some(Setting::ExportPreset),
            MenuTarget::ExportSubpagePreset => Some(Setting::ExportSubpagePreset),
            MenuTarget::OptionAsMeta => Some(Setting::TerminalOptionAsMeta),
            MenuTarget::Font(setting) => Some(setting),
            _ => None,
        }
    }

    /// 复合选择器（带搜索框、字体预览或行内管理按钮）始终使用应用内自绘 Popover。
    pub(crate) fn menu_uses_custom_popover(target: &MenuTarget) -> bool {
        matches!(
            target,
            MenuTarget::AppMenu | MenuTarget::NotebookWorkspaces { .. } | MenuTarget::Font(_)
        )
    }

    fn theme_menu_has_deletable_items(&self, target: &MenuTarget) -> bool {
        let dark = match target {
            MenuTarget::LightTheme => false,
            MenuTarget::DarkTheme => true,
            _ => return false,
        };
        self.theme
            .registry
            .custom_entries(dark)
            .any(|(idx, _)| self.theme.registry.is_user_theme_index(idx))
    }

    /// 单选值 Pop-Up 选择器：弹出时将当前打勾项对准触发控件（遵循 macOS `NSPopUpButton` 规范）。
    pub(crate) fn menu_is_popup_select(target: &MenuTarget) -> bool {
        matches!(
            target,
            MenuTarget::Indent(_)
                | MenuTarget::LineEnding(_)
                | MenuTarget::SettingsLanguage
                | MenuTarget::OpenFolderMode
                | MenuTarget::DropFolder
                | MenuTarget::ExternalFileOpen
                | MenuTarget::NetworkProxy
                | MenuTarget::LightTheme
                | MenuTarget::DarkTheme
                | MenuTarget::WordCountUnit
                | MenuTarget::MarkdownFontSize
                | MenuTarget::LineHeight
                | MenuTarget::LetterSpacing
                | MenuTarget::ContentWidth
                | MenuTarget::ParagraphSpacing
                | MenuTarget::FirstLineIndent
                | MenuTarget::FileIconThemes
                | MenuTarget::FileTreeSortOrder
                | MenuTarget::StartupBehavior
                | MenuTarget::DefaultFileLocation { .. }
                | MenuTarget::ImageHosts
                | MenuTarget::MarkdownDropFileAction
                | MenuTarget::ExportPreset
                | MenuTarget::ExportSubpagePreset
                | MenuTarget::OptionAsMeta
                | MenuTarget::DefaultShell
                | MenuTarget::ThemeOption(..)
                | MenuTarget::ThemeGroup(..)
        )
    }

    /// 当前目标菜单是否应走系统原生 `NSMenu`。
    pub(crate) fn should_use_native_popup_menu(&self, target: &MenuTarget) -> bool {
        self.window.handle.is_some()
            && self.native_menus_enabled()
            && !Self::menu_uses_custom_popover(target)
            && !self.theme_menu_has_deletable_items(target)
    }

    /// 为 `target` 生成菜单项，并在窗口坐标 `at`（逻辑像素）处弹出系统菜单。
    ///
    /// 目标文档已不存在时不弹出。
    pub(in crate::app) fn open_context_menu(&mut self, target: MenuTarget, at: (f32, f32)) {
        if let MenuTarget::Editor(id) = target {
            self.preview.markdown.menu_spell = None;
            let editable = self
                .editor
                .document(id)
                .is_some_and(|doc| doc.readonly_reason().is_none() && doc.edits_text());
            if editable && self.spell_checkable_document() {
                self.refresh_source_spell_issues(false);
                if let Some((range, word)) = self.source_spell_issue_at_caret(id) {
                    self.preview.markdown.menu_spell = self.spell_menu(range, word);
                }
            }
        }
        let markdown_control = matches!(
            target,
            MenuTarget::NoteProperty(_)
                | MenuTarget::TableHandle { .. }
                | MenuTarget::CalloutKind { .. }
        );
        let Some(entries) = self.build_menu_entries(&target) else {
            return;
        };

        // 菜单上显示的快捷键按菜单弹出的位置取：文件树中取文件树的键位，编辑区中取编辑区的键位。
        let app_menu = matches!(target, MenuTarget::AppMenu);
        let context = self.menu_key_context(&target);
        // 单选值 Pop-Up 选择器弹出时将当前打勾项对准触发控件位置。
        let at_checked = Self::menu_is_popup_select(&target);
        // 拆分按钮的菜单：`at` 是菜单的右上角，菜单往左展开；单选 Pop-Up 选择器改为文字原点锚定，
        // 避免展开时当前项文字相对触发按钮发生水平位移。
        let right_aligned = !at_checked
            && matches!(
                target,
                MenuTarget::TabList
                    | MenuTarget::Font(_)
                    | MenuTarget::DocumentMore
                    | MenuTarget::StatusWords
                    | MenuTarget::StatusTextDirection
                    | MenuTarget::Zoom
            );
        // 设置中下拉选项的菜单不窄于弹出它的控件。
        let control = Self::menu_setting_anchor(&target);
        let theme_menu = matches!(target, MenuTarget::LightTheme | MenuTarget::DarkTheme);
        let language_menu = matches!(target, MenuTarget::SettingsLanguage);
        let font_menu_target = matches!(target, MenuTarget::Font(_));
        let workspace_menu = matches!(target, MenuTarget::NotebookWorkspaces { .. });
        let use_native = self.should_use_native_popup_menu(&target);
        let control_rect =
            control.and_then(|setting| self.settings_layout().row(setting).map(|r| r.control));
        let custom_lead_offset = CHECK_COLUMN - plinth_cpui::widgets::SELECT_TEXT_INSET;
        let min_width = if workspace_menu {
            NOTEBOOK_MENU_WIDTH
        } else if at_checked && let Some(ctrl) = control_rect {
            ctrl.w + custom_lead_offset
        } else {
            control_rect.map_or(0.0, |r| r.w)
        };
        let custom_at = if at_checked && let Some(ctrl) = control_rect {
            (ctrl.x - custom_lead_offset, ctrl.y + ctrl.h * 0.5)
        } else {
            at
        };

        if entries.is_empty() {
            return;
        }
        if markdown_control {
            self.activate_markdown_control(
                plinth_richtext::overlay::ControlOverlay::Menu,
                matches!(target, MenuTarget::TableHandle { .. }),
            );
        }

        // 菜单项是否打勾、显示什么取决于目标，因此先记录目标，再准备菜单项。
        let allow_anchors = super::anchors::target_uses_anchor_icons(&target);
        let popup_anchor_mode = if app_menu {
            PopupAnchorMode::AppMenuRoot
        } else if allow_anchors {
            PopupAnchorMode::TopLevelOnly
        } else {
            PopupAnchorMode::None
        };
        self.overlays.context_menu = Some(ContextMenu {
            target,
            entries: entries.clone(),
            popup: None,
        });
        self.set_hover(Hover::None);

        // 使用应用内自绘菜单：非 macOS、无窗口测试、复合搜索 Picker，或用户在 macOS 关闭了原生菜单。
        if !use_native {
            let mut more_groups = Vec::new();
            let mut rows = self.popup_rows_with_more(
                &entries,
                context,
                popup_anchor_mode,
                &mut 0,
                &mut more_groups,
            );
            if app_menu || font_menu_target {
                rows.insert(0, PopupRow::Query(String::new()));
            }
            if let Some(menu) = &mut self.overlays.context_menu {
                let font_setting = match &menu.target {
                    MenuTarget::Font(setting) => Some(*setting),
                    _ => None,
                };
                let mut popup = PopupMenu::new(rows, custom_at, (at_checked, right_aligned));
                popup.opened_on_press = Some(self.pointer.mouse);
                popup.install_more_groups(more_groups);
                if app_menu {
                    popup.min_width = 236.0;
                    popup.search_placeholder = Some(t!("menu-search-commands").to_owned());
                } else if font_menu_target {
                    popup.picker_style = true;
                    popup.min_width = min_width.max(248.0);
                    popup.max_height = Some(340.0);
                    popup.search_placeholder =
                        Some(t!("settings-font-picker-search-placeholder").to_owned());
                    popup.footer_action = font_setting
                        .and_then(|s| match s {
                            Setting::QuickFont(slot) => Some(slot.base()),
                            s if s.opens_font_subpage() => Some(s),
                            _ => None,
                        })
                        .map(|_| t!("settings-font-manage-library").to_owned());
                    popup.reveal_initial_hover = true;
                    let level = &mut popup.levels[0];
                    level.hover = level
                        .rows
                        .iter()
                        .position(|r| matches!(r, PopupRow::Item { checked: true, .. }))
                        .or_else(|| level.rows.iter().position(PopupRow::selectable));
                } else if theme_menu {
                    popup.min_width = min_width.max(180.0);
                    popup.max_height = Some(288.0);
                } else if language_menu {
                    popup.min_width = min_width.max(148.0);
                    popup.max_height = Some(288.0);
                } else if at_checked {
                    popup.min_width = min_width.max(136.0);
                    popup.max_height = Some(288.0);
                } else {
                    popup.min_width = min_width;
                }
                menu.popup = Some(popup);
            }
            if font_menu_target || app_menu {
                self.reset_blink();
                self.update_ime_area();
            }
            self.update_cursor_icon();
            self.request_redraw();
            return;
        }

        #[cfg(target_os = "macos")]
        let prepared = self.prepare_menu(&entries, context, allow_anchors, &mut 0);

        // 菜单打开期间系统在跟踪菜单事件，窗口不会重绘，因此先把选中的行同步绘制一次，
        // 再弹出菜单。
        self.paint_now();

        #[cfg(target_os = "macos")]
        if let Some(window) = self.window.handle.clone() {
            let items: Vec<_> = prepared
                .iter()
                .map(|p| p.as_ref().map(Prepared::item))
                .collect();
            // 界面的逻辑像素乘以界面缩放倍数得到 `AppKit` 的点。
            let zoom = f64::from(self.zoom());
            let native_lead_offset = 22.0 - plinth_cpui::widgets::SELECT_TEXT_INSET;
            let (native_x, native_y, native_min_w) = if at_checked && let Some(ctrl) = control_rect
            {
                (
                    ctrl.x - native_lead_offset,
                    ctrl.y + ((ctrl.h - 22.0) * 0.5).max(0.0),
                    (ctrl.w + native_lead_offset).max(min_width),
                )
            } else {
                (at.0, at.1, min_width)
            };
            let at = (f64::from(native_x) * zoom, f64::from(native_y) * zoom);
            let place = crate::macos::MenuPlace {
                at,
                at_checked,
                right_aligned,
                min_width: f64::from(native_min_w) * zoom,
                dark: self.palette.dark,
            };
            let picked = crate::macos::popup_menu(&window, &items, place, |seg_idx| {
                if let Some(&width) = plinth_config::TextWidth::ALL.get(seg_idx) {
                    self.set_markdown_text_width(width);
                    self.paint_now();
                }
            });
            if !picked {
                // 系统菜单被取消（Esc 或点击菜单外）时不会派发 `MenuCommand`，立即清理状态并刷新悬停。
                self.overlays.context_menu = None;
                self.overlays.menu_button = None;
                self.refresh_pointer_hover();
                self.request_redraw();
            }
        }
    }

    /// 先算好各菜单项需要的数据（标题、快捷键、图标、是否打勾），再借给系统菜单。
    ///
    /// 菜单项按显示顺序从 1 起编号，和 [`MenuEntry::command_at`] 数的一样。
    /// `numbered` 是已经编到的号。
    #[cfg(target_os = "macos")]
    pub(in crate::app) fn prepare_menu(
        &mut self,
        entries: &[MenuEntry],
        context: Context,
        allow_anchors: bool,
        numbered: &mut isize,
    ) -> Vec<Option<Prepared>> {
        use crate::app::desktop_menu::spec::MenuAnchorIcon;
        use crate::macos::key_equivalent;

        entries
            .iter()
            .map(|entry| match entry {
                MenuEntry::Item(command, enabled) | MenuEntry::Alternate(command, enabled) => {
                    let icon = self.menu_icon(*command);
                    let force_download = Self::is_download_command(*command);
                    let sf_symbol = if force_download {
                        Some(MenuAnchorIcon::Download.sf_symbol())
                    } else if allow_anchors && icon.is_none() {
                        super::anchors::command_sf_symbol(*command)
                    } else {
                        None
                    };
                    Some(Prepared {
                        tag: {
                            *numbered += 1;
                            *numbered
                        },
                        label: self.menu_label(*command),
                        key: command
                            .shortcut(context)
                            .and_then(key_equivalent)
                            .unwrap_or_default(),
                        icon,
                        sf_symbol,
                        icon_size: menu_icon_size(*command),
                        enabled: *enabled,
                        checked: self.menu_checked(*command),
                        heading: false,
                        alternate: matches!(entry, MenuEntry::Alternate(..)),
                        segmented: None,
                        children: Vec::new(),
                    })
                }
                MenuEntry::Submenu(title, submenu_icon, items) => {
                    let icon = super::popup::submenu_lead(items).and_then(|c| self.menu_icon(c));
                    let sf_symbol = (allow_anchors && icon.is_none())
                        .then(|| submenu_icon.map(MenuAnchorIcon::sf_symbol))
                        .flatten();
                    Some(Prepared {
                        label: MenuLabel::plain(title),
                        key: Default::default(),
                        icon,
                        sf_symbol,
                        icon_size: super::popup::submenu_lead(items)
                            .map_or(MENU_ICON, menu_icon_size),
                        enabled: true,
                        checked: false,
                        heading: false,
                        alternate: false,
                        tag: 0,
                        segmented: None,
                        children: self.prepare_menu(items, context, false, numbered),
                    })
                }
                MenuEntry::Heading(title) => Some(Prepared {
                    label: MenuLabel::plain(title),
                    key: Default::default(),
                    icon: None,
                    sf_symbol: None,
                    icon_size: MENU_ICON,
                    enabled: false,
                    checked: false,
                    heading: true,
                    alternate: false,
                    tag: 0,
                    segmented: None,
                    children: Vec::new(),
                }),
                MenuEntry::More { label, items, .. } => Some(Prepared {
                    label: MenuLabel::plain(label),
                    key: Default::default(),
                    icon: None,
                    sf_symbol: None,
                    icon_size: MENU_ICON,
                    enabled: true,
                    checked: false,
                    heading: false,
                    alternate: false,
                    tag: 0,
                    segmented: None,
                    children: self.prepare_menu(items, context, false, numbered),
                }),
                MenuEntry::TextWidth(enabled) => {
                    let labels: Vec<&'static str> = crate::layout::Setting::ContentWidth
                        .segmented_labels()
                        .unwrap_or(&[])
                        .iter()
                        .map(|f| f())
                        .collect();
                    let selected = self.segmented_index(crate::layout::Setting::ContentWidth);
                    Some(Prepared {
                        label: MenuLabel::plain(t!("menu-text-width")),
                        key: Default::default(),
                        icon: None,
                        sf_symbol: None,
                        icon_size: MENU_ICON,
                        enabled: *enabled,
                        checked: false,
                        heading: false,
                        alternate: false,
                        tag: 0,
                        segmented: Some((labels, selected)),
                        children: Vec::new(),
                    })
                }
                MenuEntry::Separator => None,
            })
            .collect()
    }

    /// 是否给菜单项 `command` 打勾。
    ///
    /// 在 `(x, y)`（图标位的左上角）绘制菜单项图标 `icon`，图标位的尺寸见
    /// [`MenuIcon::size`]。
    ///
    /// 窗口的深浅外观跟随主题，菜单跟随窗口，因此图标颜色与菜单的深浅外观一致。
    pub(crate) fn draw_menu_icon(
        &self,
        frame: &mut plinth_render::Frame<'_>,
        icon: MenuIcon,
        (x, y): (f32, f32),
        clip: Rect,
    ) {
        match icon {
            MenuIcon::Folder => icons::folder(frame, (x, y), false, self.palette.folder, clip),
            MenuIcon::Workspace { kind, .. } => icons::with_emphasized(true, || match kind {
                WorkspaceMenuIcon::Builtin => icons::ui(
                    frame,
                    crate::icons::UiIcon::Notebook,
                    (x + 7.5, y + 7.0),
                    14.0,
                    self.palette.accent,
                    clip,
                ),
                WorkspaceMenuIcon::Cloud => icons::ui(
                    frame,
                    crate::icons::UiIcon::Cloud,
                    (x + 7.5, y + 7.0),
                    14.0,
                    self.palette.accent,
                    clip,
                ),
                WorkspaceMenuIcon::Local => icons::ui(
                    frame,
                    crate::icons::UiIcon::Folder,
                    (x + 7.5, y + 7.0),
                    14.0,
                    self.palette.text_muted,
                    clip,
                ),
            }),
            MenuIcon::Folders => icons::folders(frame, (x, y), self.palette.folder, clip),
            MenuIcon::File(glyph, [dark, light]) => {
                let color = plinth_render::Color::hex(if self.palette.dark { dark } else { light });
                // 文件图标 12 × 15。
                icons::file(frame, (x + 2.0, y + 0.5), glyph, color, clip);
            }
            MenuIcon::Tab(i) => {
                let Some(doc) = self.editor.documents.get(i) else {
                    return;
                };
                let (glyph, color) = self
                    .palette
                    .file_icon(&crate::app::workspace::tab_names::tab_icon_name(doc));
                // 文件图标 12 × 15。
                icons::file(frame, (x + 2.0, y + 0.5), glyph, color, clip);
            }
            MenuIcon::Anchor(icon) => {
                icons::ui(
                    frame,
                    icon,
                    (x + 7.0, y + 7.0),
                    14.0,
                    self.palette.text_muted,
                    clip,
                );
            }
            MenuIcon::Callout(alert) => {
                super::popup::draw_callout_menu_icon(
                    frame,
                    alert,
                    (x + 7.0, y + 7.0),
                    self.palette.text_muted,
                    clip,
                );
            }
        }
    }

    /// 把菜单项 `command` 的图标画成图片，交给系统菜单；没有图标或没有渲染器时为 `None`。
    #[cfg(target_os = "macos")]
    pub(in crate::app) fn menu_icon(&mut self, command: MenuCommand) -> Option<Image> {
        let icon = self.menu_icon_kind(command)?;
        let (w, h) = icon.size();
        let clip = Rect::new(0.0, 0.0, w, h);
        let mut renderer = self.frame.renderer.take()?;
        let image = renderer.draw_transparent(w, h, |frame| {
            self.draw_menu_icon(frame, icon, (0.0, 0.0), clip);
        });
        self.frame.renderer = Some(renderer);
        Some(image)
    }

    /// 文件树工具栏「⋯」的菜单：列出收起的各个工具，按工具栏中的顺序排列。
    pub(super) fn tree_tools_menu(&self) -> Vec<MenuEntry> {
        if self.notebook_sidebar() {
            use MenuCommand::*;
            use MenuEntry::{Item, Separator};
            return vec![
                Item(NotebookNameOrder(false), true),
                Item(NotebookNameOrder(true), true),
                Item(TreeModifiedOrder, true),
                Item(TreeCreatedOrder, true),
                Separator,
                Item(NotebookShowHidden, true),
                Item(NotebookRespectGitignore, true),
                Item(NotebookHideCodeAndConfig, true),
                Separator,
                Item(TreeLocate, true),
                Item(TreeCollapseAll, true),
                Item(NotebookOutline, self.outline_view_available()),
                Separator,
                Item(NewFolder, true),
                Item(TreeRefresh, true),
            ];
        }
        crate::layout::folded_tools(self.hits.tree_tool_count())
            .iter()
            .map(|&tool| {
                let command = match tool {
                    TreeTool::NewFile => MenuCommand::NewFile,
                    TreeTool::NewFolder => MenuCommand::NewFolder,
                    TreeTool::Refresh => MenuCommand::TreeRefresh,
                    TreeTool::CollapseAll => MenuCommand::TreeCollapseAll,
                    TreeTool::Locate => MenuCommand::TreeLocate,
                };
                MenuEntry::Item(command, true)
            })
            .collect()
    }

    /// 处理对项目名的点击：在项目名下方弹出最近项目菜单。
    pub(in crate::app) fn open_project_menu(&mut self) {
        let hit = self.hits.project_rect();
        self.open_button_menu(MenuButton::Project, MenuTarget::Project, menu_below(hit));
    }

    /// 从按钮 `button` 上弹出 `target` 的菜单（在 `at` 处，见 [`App::open_context_menu`]）：系统
    /// 菜单开着期间按钮画成按下的样子，菜单关掉以后还原。
    pub(in crate::app) fn open_button_menu(
        &mut self,
        button: MenuButton,
        target: MenuTarget,
        at: (f32, f32),
    ) {
        self.overlays.menu_button = Some(button);
        self.open_context_menu(target, at);
        // 系统菜单关掉以后才返回；窗口内的菜单还开着，关掉时再放开按钮。
        if self.popup().is_none() {
            self.overlays.menu_button = None;
        }
        self.request_redraw();
    }

    /// 立即同步绘制一帧，不等待下一轮事件循环。
    pub(in crate::app) fn paint_now(&mut self) {
        self.relayout();
        if let Some(mut renderer) = self.frame.renderer.take() {
            self.declare_base(&mut renderer);
            renderer.draw(|frame| view::draw(self, frame));
            self.frame.renderer = Some(renderer);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn extension_item_menu_entries(&self, index: usize) -> Vec<MenuEntry> {
        use crate::layout::PluginAction::*;
        let Some(e) = self.extensions.entries.get(index) else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        let mut primary = Vec::new();
        if e.enabled {
            if let Some(tid) = e.contributed_themes.first() {
                let active = self.configured_theme(false) == Some(tid.as_str())
                    || self.configured_theme(true) == Some(tid.as_str());
                if !active {
                    primary.push(MenuEntry::Item(
                        MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(ApplyTheme(
                            index,
                        ))),
                        true,
                    ));
                }
            }
            if let Some(icon_key) = e.contributed_icons.first()
                && self.config.ui_file_icon_theme.as_deref() != Some(icon_key.as_str())
            {
                primary.push(MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(ApplyIcons(
                        index,
                    ))),
                    true,
                ));
            }
        }
        if !primary.is_empty() {
            entries.extend(primary);
            entries.push(MenuEntry::Separator);
        }
        entries.push(MenuEntry::Item(
            MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(EditManifest(index))),
            true,
        ));
        if e.primary_resource.is_some() {
            entries.push(MenuEntry::Item(
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(EditResource(index))),
                true,
            ));
        }
        entries.push(MenuEntry::Item(
            MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(Reveal(index))),
            true,
        ));
        if e.managed {
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::Item(
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(Update(index))),
                true,
            ));
            if let Some(j) = self.extensions.backups.iter().position(|b| b.id == e.id) {
                entries.push(MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(Restore(j))),
                    true,
                ));
            }
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::Item(
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(Remove(index))),
                true,
            ));
        }
        entries
    }
}

pub(super) fn notebook_workspace_entries(count: usize, has_workspace_root: bool) -> Vec<MenuEntry> {
    let mut menu: Vec<MenuEntry> = (0..count)
        .map(|i| MenuEntry::Item(MenuCommand::SwitchNotebookWorkspace(i), true))
        .collect();
    menu.push(MenuEntry::Separator);
    menu.push(MenuEntry::Item(MenuCommand::AddNotebookWorkspace, true));
    menu.push(MenuEntry::Item(MenuCommand::NewManagedWorkspace, true));
    menu.push(MenuEntry::Item(MenuCommand::ManageWorkspaces, true));
    menu.push(MenuEntry::Separator);
    menu.push(MenuEntry::Item(MenuCommand::Reveal, has_workspace_root));
    menu
}

#[derive(Clone, Copy)]
pub(super) struct TableHandleMenuOptions {
    pub has_custom_widths: bool,
    pub readonly: bool,
}

pub(super) fn table_handle_menu(
    kind: TableMenuKind,
    options: TableHandleMenuOptions,
) -> Vec<MenuEntry> {
    let TableHandleMenuOptions {
        has_custom_widths,
        readonly,
    } = options;
    let item = |op, enabled| MenuEntry::Item(MenuCommand::Table(op), enabled);
    let edit = |op, enabled| MenuEntry::Item(MenuCommand::Table(op), enabled && !readonly);
    match kind {
        TableMenuKind::Table => vec![
            item("copy-table", true),
            item("select-table", true),
            item("reset-widths", has_custom_widths),
            MenuEntry::Separator,
            edit("delete", true),
        ],
        TableMenuKind::Column { col, cols, .. } => vec![
            edit("sort-asc", true),
            edit("sort-desc", true),
            MenuEntry::Separator,
            item("copy-column", true),
            edit("cut-column", cols > 1),
            MenuEntry::Separator,
            edit("column-left", true),
            edit("column", true),
            MenuEntry::Separator,
            edit("move-col-left", col > 0),
            edit("move-col-right", col + 1 < cols),
            MenuEntry::Separator,
            MenuEntry::Submenu(
                t!("menu-table-align").into(),
                None,
                vec![
                    edit("left", true),
                    edit("center", true),
                    edit("right", true),
                ],
            ),
            item("reset-widths", has_custom_widths),
            MenuEntry::Separator,
            edit("delete-column", cols > 1),
        ],
        TableMenuKind::Row { row, rows } => vec![
            edit("row-above", row > 0),
            edit("row", true),
            MenuEntry::Separator,
            edit("move-row-up", row > 1),
            edit("move-row-down", row > 0 && row + 1 < rows),
            MenuEntry::Separator,
            item("copy-row", true),
            edit("cut-row", row > 0 && rows > 2),
            MenuEntry::Separator,
            edit("delete-row", row > 0 && rows > 2),
            MenuEntry::Separator,
            item("copy-table", true),
            item("select-table", true),
            edit("delete", true),
        ],
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl App {
    fn desktop_settings_context_click(&mut self, part: SettingsPart, x: f32, y: f32) -> bool {
        match part {
            SettingsPart::FontCatalogRow(index) | SettingsPart::FontPackageAction(index) => {
                if let Some((family, tags)) = self
                    .settings
                    .font_subpage()
                    .and_then(|s| s.editable_tags(index))
                {
                    self.open_context_menu(
                        MenuTarget::Desktop(DesktopMenuTarget::FontTags(family, tags)),
                        (x, y),
                    );
                }
                true
            }
            SettingsPart::Action(setting @ (Setting::LightTheme | Setting::DarkTheme)) => {
                let dark = setting == Setting::DarkTheme;
                if let Some(custom_index) = self.active_custom_theme_index(dark) {
                    self.open_context_menu(
                        MenuTarget::Desktop(DesktopMenuTarget::CustomTheme(custom_index)),
                        (x, y),
                    );
                }
                true
            }
            SettingsPart::SyncFolderOpen(index) => {
                self.open_context_menu(MenuTarget::SyncFolder(index), (x, y));
                true
            }
            _ => false,
        }
    }

    fn extend_default_file_location_desktop(&self, entries: &mut Vec<MenuEntry>) {
        entries.push(MenuEntry::Separator);
        entries.push(MenuEntry::Item(
            MenuCommand::Desktop(DesktopMenuCommand::DefaultFileLocationChoose),
            true,
        ));
    }

    fn extend_file_icon_theme_desktop(&self, entries: &mut Vec<MenuEntry>) {
        if self.extensions_enabled() {
            entries.push(MenuEntry::Item(
                MenuCommand::Desktop(DesktopMenuCommand::MoreExtensions(
                    crate::app::CatalogView::Icons,
                )),
                !self.plugin_transfer_active(),
            ));
        }
    }

    fn settings_language_extra_entries(&mut self) -> Vec<MenuEntry> {
        let mut extra = Vec::new();
        if !self.extensions_enabled() {
            return extra;
        }
        // 先读本地目录，更新与新安装两类操作都来自同一份快照。
        if self.catalog_should_auto_refresh() && self.link.proxy.is_some() {
            self.refresh_catalog_silent();
        }
        let ready = !self.plugin_transfer_active();
        for (ext_idx, loc) in self.extensions.localizations.iter().enumerate() {
            let update = self
                .extensions
                .entries
                .iter()
                .find(|e| {
                    e.managed
                        && loc
                            .key
                            .strip_prefix(e.id.as_str())
                            .is_some_and(|rest| rest.starts_with(':'))
                })
                .and_then(|e| self.catalog_language_update(e));
            if let Some(release_idx) = update {
                extra.push(MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::InstallCatalogLanguage(release_idx)),
                    ready,
                ));
                continue;
            }
            extra.push(MenuEntry::Item(
                MenuCommand::SettingsExternalLocale(ext_idx),
                true,
            ));
        }
        extra.extend(self.catalog_languages_not_installed().into_iter().map(|i| {
            MenuEntry::Item(
                MenuCommand::Desktop(DesktopMenuCommand::InstallCatalogLanguage(i)),
                ready,
            )
        }));
        extra
    }

    #[cfg(target_os = "macos")]
    fn is_download_command(command: MenuCommand) -> bool {
        matches!(
            command,
            MenuCommand::Desktop(DesktopMenuCommand::InstallCatalogLanguage(_))
        )
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    fn desktop_settings_context_click(&mut self, _part: SettingsPart, _x: f32, _y: f32) -> bool {
        false
    }

    fn extend_default_file_location_desktop(&self, _entries: &mut Vec<MenuEntry>) {}

    fn extend_file_icon_theme_desktop(&self, _entries: &mut Vec<MenuEntry>) {}

    fn settings_language_extra_entries(&mut self) -> Vec<MenuEntry> {
        if !self.extensions_enabled() {
            return Vec::new();
        }
        (0..self.extensions.localizations.len())
            .map(|ext_idx| MenuEntry::Item(MenuCommand::SettingsExternalLocale(ext_idx), true))
            .collect()
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn native_default_location_uses_the_same_menu_snapshot() {
    let mut app = crate::app::snapshot::blank_app(false);
    let base = crate::app::snapshot::empty_folder("native-location-menu");
    app.state.notebook_workspaces = (0..200).map(|i| base.join(format!("notes-{i}"))).collect();
    app.config.default_file_location = Some(base.join("notes-199").to_string_lossy().into_owned());
    app.open_settings_page(Some(crate::layout::SettingsPage::Files));
    app.settings_open_menu(Setting::DefaultFileLocation);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    let entries = menu.entries.clone();
    let context = app.menu_key_context(&menu.target);
    let anchors = super::anchors::target_uses_anchor_icons(&menu.target);
    let rows = app.prepare_menu(&entries, context, anchors, &mut 0);
    let checked: Vec<_> = rows.iter().flatten().filter(|row| row.checked).collect();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].label.title, "notes-199");
    assert_eq!(app.settings.location_lists.get(), 1);
}
