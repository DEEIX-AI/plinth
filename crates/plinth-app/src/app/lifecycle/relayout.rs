//! 窗口内各区域的布局编排：顶栏按钮、分栏预览、缩略图以及右上角浮层区域。

use super::*;

/// 分栏预览时每一半的最小宽度（逻辑像素，经验值）。
pub(crate) const SPLIT_MIN: f32 = 240.0;

/// 第一次改变宽度立即重排，短时间内的后续变化沿用该宽度，直到窗口停止变化。
pub(in crate::app) struct ResizeWrap {
    doc: plinth_editor::DocumentId,
    revision: u64,
    until: Instant,
    deferred: bool,
}

impl ResizeWrap {
    pub(in crate::app) fn holds(&self, doc: &plinth_editor::Document, now: Instant) -> bool {
        self.deferred && self.doc == doc.id && self.revision == doc.revision && now < self.until
    }
}

impl App {
    fn track_resize_wrap(&mut self, before: f32, width: f32) {
        let old = self.frame.resize_wrap.take();
        // 最大化、还原等宽度突变直接重排。大文件已有独立的后台断行任务。
        if before <= 0.0 || (before - width).abs() >= before * 0.25 {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.wrap_width().is_none()
            || !doc.shows_text()
            || !doc
                .text()
                .rope()
                .is_some_and(|r| r.len_lines() >= 2_000 || r.len_bytes() >= 256 * 1024)
        {
            return;
        }
        let now = self.frame.resize_wrap_now();
        self.frame.resize_wrap = Some(ResizeWrap {
            doc: doc.id,
            revision: doc.revision,
            until: now + Duration::from_millis(100),
            deferred: old
                .is_some_and(|r| r.doc == doc.id && r.revision == doc.revision && now < r.until),
        });
    }

    pub(in crate::app) fn resize_wrap_tick(&mut self, now: Instant) -> Option<Instant> {
        let resize = self.frame.resize_wrap.as_ref()?;
        if now < resize.until {
            return resize.deferred.then_some(resize.until);
        }
        let redraw = resize.deferred;
        self.frame.resize_wrap = None;
        if redraw {
            self.request_redraw();
        }
        None
    }

    /// 重新计算各区域的矩形。
    ///
    /// 窗口尺寸、面板宽度、标签或预览状态变化后调用；面板跟着焦点关闭也在这一步完成。
    pub(crate) fn relayout(&mut self) {
        if self.settings.standalone {
            if let Some(renderer) = &self.frame.renderer {
                let (w, h) = renderer.logical_size();
                let window = Rect::new(0.0, 0.0, w, h);
                if window != self.layout.window {
                    self.layout = Layout {
                        window,
                        editor: window,
                        ..Layout::default()
                    };
                    self.settings.scroll = self
                        .settings
                        .scroll
                        .clamp(0.0, self.settings_scroll_area().1);
                }
            }
            return;
        }
        self.note_terminal_tab_position();
        // 面板打开以后换了标签（⌘W、切换标签、后退前进、新建文件）：面板里的符号、书签、用法
        // 都属于原来的文档，回车会在新标签里跳到错误的位置，所以关掉。`close_picker` 会再次
        // 调用本函数，那时面板已经关了。
        if self.overlays.picker.open
            && self.editor.active().map(|d| d.id) != self.overlays.picker.doc
        {
            self.close_picker();
            return;
        }
        // 浮层和焦点不分家：快捷键、点击把焦点挪到了其他位置（⌘F、⇧⌘F、⌃G、⌃Tab、点编辑区……）
        // 时面板、输入条跟着关掉。否则 Esc 和回车都到不了面板，面板会一直留在屏幕上。
        if self.overlays.picker.open && self.focus != Focus::Picker {
            self.close_picker();
            return;
        }
        if self.bars.goto_input.is_some() && self.focus != Focus::Prompt {
            self.bars.dismiss_prompt();
        }
        // 切换到不能替换的标签时收起替换。
        if self.bars.find.replace_open && !self.can_replace() {
            self.bars.find.replace_open = false;
            if self.focus == Focus::Replace {
                self.focus = Focus::Search;
            }
        }
        let Some(renderer) = &self.frame.renderer else {
            return;
        };
        let (w, h) = renderer.logical_size();
        let prev_w = self.layout.window.w;
        self.sync_right_sidebar_for_width(prev_w, w);
        self.sync_sidebar_for_width(prev_w, w);
        if self.panels.right_sidebar.peek
            && (self.panels.right_sidebar.visible
                || self.settings.open
                || self.overlays.picker.open
                || self.is_start_home())
        {
            self.panels.right_sidebar.peek = false;
        }
        if !self.right_sidebar_open() && !self.panels.right_sidebar.peek {
            self.release_right_panel();
            self.hits.panel.clear();
        }
        if self.panels.sidebar.peek
            && (self.panels.sidebar.visible || self.settings.open || self.overlays.picker.open)
        {
            self.panels.sidebar.peek = false;
        }

        // 仅在「底部通栏」模式下占固定底栏高度；「悬浮胶囊」与「隐藏」均不压缩正文底边。
        let status_height = if self.status_bar_mode() == plinth_config::StatusBarMode::Bar {
            self.theme
                .active
                .layout
                .status_height
                .map_or(STATUS_HEIGHT, f32::from)
        } else {
            0.0
        };
        let rows = match (
            self.bars.find.open && self.editor.active.is_some(),
            self.bars.find.replace_open,
        ) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        };
        // ⌘P 面板高度随结果数变化：至少一行（显示「正在整理文件…」「没有匹配」），最多
        // `PICKER_MAX_ROWS` 行，且不能延伸到状态栏。
        let title_menu = self.title_menu_layout(w);
        let top_bar_height = if cfg!(windows) && self.window.controls && title_menu.height == 0. {
            WINDOWS_CAPTION_HEIGHT
        } else {
            TOP_BAR
        };
        let (panel, shown) = (self.panels.sidebar.width, self.sidebar_shown());
        let sidebar_inset = self.sidebar_card_metrics().map_or(0., |(inset, _)| inset);
        let picker_list_height = if self.overlays.picker.open {
            let row_height = self.compact_picker_row_height();
            let room = (h
                - status_height
                - title_menu.height
                - (sidebar_inset * shown).round()
                - (ISLAND_MARGIN + top_bar_height)
                - BAR_HEIGHT
                - 2.0 * PICKER_PAD
                - 16.0)
                .max(0.0);
            let most = ((room / row_height).floor() as usize).clamp(1, PICKER_MAX_ROWS);
            self.overlays.picker.hits.len().clamp(1, most) as f32 * row_height
        } else {
            0.0
        };
        let (right_panel, right_shown) =
            (self.panels.right_sidebar.width, self.right_sidebar_shown());
        self.layout = Layout::compute(crate::layout::LayoutInputs {
            width: w,
            top_bar_height,
            title_menu,
            height: h,
            panel_width: panel,
            sidebar_inset,
            shown,
            right_panel_width: right_panel,
            right_shown,
            search_rows: rows,
            picker_list_height,
            gutter_width: self.gutter_width(),
            status_height,
        });
        self.place_app_menu_button();
        if self.writing_workspace() {
            let show_app_menu = self.layout.app_menu_button.w > 0.0;
            #[cfg(target_arch = "wasm32")]
            let lights = if matches!(
                self.palette.window_controls,
                plinth_theme::WindowControlsStyle::Classic
                    | plinth_theme::WindowControlsStyle::Hidden
            ) {
                0.0
            } else {
                crate::layout::traffic_lights_end()
            };
            #[cfg(not(target_arch = "wasm32"))]
            let lights = crate::layout::traffic_lights_end();
            let fixed_x = if show_app_menu {
                self.layout.app_menu_button.right() + BUTTON_GAP
            } else if lights > 0.0 {
                // 窄栏先收紧红绿灯和开关之间的间隔，给三段切换器留出空间。
                let spare = (self.layout.sidebar.w - MIN_PANEL_WIDTH).max(0.);
                lights
                    + self.layout.title_inset
                    + (8. - self.layout.title_inset + spare).clamp(0., 8.)
            } else {
                self.layout.title_inset + 8.0
            };
            // 在查询展开比例之前就固定开关位置，让热区与绘制使用同一坐标。
            self.layout.sidebar_button.x = fixed_x;
            let auto_hide = self.closed_header_tools_auto_hide();
            let share = self.closed_header_tools_share();
            let tabs_inset = if self.tab_strip_shown() { 0.0 } else { 8.0 };
            let l = &mut self.layout;
            l.sidebar_button.w = SIDEBAR_TRIGGER_W * share;
            let gap = SIDEBAR_TRIGGER_GAP * share;
            let right = l.tabs.right();
            l.tabs.x = if auto_hide {
                fixed_x + l.sidebar_button.w + gap
            } else {
                (l.top_bar.x + tabs_inset).max(l.sidebar_button.right() + gap)
            };
            l.tabs.w = (right - l.tabs.x).max(0.0);
        }
        self.place_writing_card(shown, right_shown);
        // 差异标签：查找条放在差异的标题栏下面，不盖住标题栏右端的按钮。
        if self.layout.search.h > 0.0 && self.editor.active().is_some_and(|d| d.diff.is_some()) {
            self.layout.search.y += crate::app::diff::DIFF_HEADER;
        }

        self.place_terminal();
        self.place_title_bar_buttons();
        self.place_top_doc_actions();
        self.place_terminal_button();
        self.place_panes();
        self.place_editor_parts();
        // 依附于触发位置的浮层在终端、窗格都排好以后再放。
        self.place_places();
        self.place_property_picker();
        if self.product_search_dialog() {
            let recent = self.quick_open_recents();
            let in_workspace = self.product_search_shows_filters();
            let preview_on = self.state.quick_search_preview && self.product_search_shows_preview();
            let show_filters = in_workspace && self.overlays.picker.filters_open;
            let max_width = if preview_on {
                860.0
            } else if recent {
                560.0
            } else {
                600.0
            };
            let max_height = if preview_on { 640.0 } else { 520.0 };
            let width = (w - 48.0).clamp(280.0, max_width).min(w);
            let available = (h - 72.0).clamp(240.0, max_height).min(h);
            let height = if recent && !preview_on {
                crate::layout::PickerParts::recent_height(
                    available,
                    self.overlays.picker.hits.len(),
                    self.overlays.picker.sections.len(),
                )
            } else {
                let initial_headers = usize::from(in_workspace);
                crate::layout::PickerParts::dialog_height(available, show_filters, initial_headers)
            };
            let top = ((h - height) * 0.34)
                .max(32.0)
                .min((h - height).max(0.0))
                .round();
            self.layout.picker = Rect::new(((w - width) * 0.5).round(), top, width, height);
        }
        self.animate_picker((w, h));
        if let Some(bottom) = self.overlays.picker.places_bottom {
            self.layout.picker.y = bottom - self.layout.picker.h;
        }

        if !self.panels.sidebar.visible
            && self.panels.sidebar.peek
            && self.panels.sidebar.motion.is_none()
        {
            if self.writing_workspace() {
                let sheet_x = CARD_MARGIN;
                let sheet_top = self.layout.top_bar.bottom().max(TOP_BAR_END) + 4.0;
                let sheet_bottom = (h - 12.0).max(sheet_top + 120.0).min(h - 4.0);
                // 浮动侧栏不占正文宽度，可以沿用用户设置的侧栏宽度。
                let sheet_w = panel.round().min((w - sheet_x * 2.0).max(0.0));
                let sheet_h = (sheet_bottom - sheet_top).max(0.0);
                self.layout.sidebar = Rect::new(sheet_x, sheet_top, sheet_w, sheet_h);
                self.layout.sidebar_header = Rect::new(sheet_x, sheet_top, sheet_w, SIDEBAR_HEADER);
                self.layout.tree = Rect::new(
                    sheet_x,
                    self.layout.sidebar_header.bottom(),
                    sheet_w,
                    (self.layout.sidebar.bottom() - self.layout.sidebar_header.bottom()).max(0.0),
                );
            } else {
                self.layout.sidebar.x = 0.0;
                self.layout.sidebar_header.x = 0.0;
                self.layout.tree.x = 0.0;
            }
        }
        if !self.panels.right_sidebar.visible
            && self.panels.right_sidebar.peek
            && self.panels.right_sidebar.motion.is_none()
        {
            if self.writing_workspace() {
                let sheet_top = self.layout.top_bar.bottom().max(TOP_BAR_END) + 4.0;
                let sheet_bottom = (h - 12.0).max(sheet_top + 120.0).min(h - 4.0);
                let sheet_w = right_panel
                    .clamp(MIN_RIGHT_PANEL_WIDTH, MAX_RIGHT_PANEL_WIDTH)
                    .round()
                    .min((w - CARD_MARGIN * 2.0).max(0.0));
                let sheet_x = (w - CARD_MARGIN - sheet_w).max(CARD_MARGIN);
                let sheet_h = (sheet_bottom - sheet_top).max(0.0);
                self.layout.right_sidebar = Rect::new(sheet_x, sheet_top, sheet_w, sheet_h);
            } else {
                let sheet_w = self.layout.right_sidebar.w.min(w);
                self.layout.right_sidebar.x = w - sheet_w;
            }
        }

        self.place_notebook_sidebar();
        self.clamp_flat_scroll();
        // 搜索有自己的列表，不能命中工作区文件树原来的区域。
        if self.panels.sidebar.view == SidebarView::Search {
            let tree = self.layout.tree;
            self.layout.tree = Rect::new(tree.x, tree.y, 0.0, 0.0);
        }
        if prev_w != w {
            self.track_resize_wrap(prev_w, w);
        }
        self.sync_wrap();
        self.sync_typewriter_view();
        self.sync_terminal();
    }

    fn place_title_bar_buttons(&mut self) {
        self.place_window_controls();
        // 原生窗口按钮与自绘窗口按钮共用标签中心。
        if !self.window.controls || self.layout.title_inset > 0. {
            let inset = if self.layout.card.w > 0.0
                && self.tab_strip_shown()
                && self.effective_tab_style() == plinth_config::TabStyle::Joined
            {
                JOINED_TAB_INSET
            } else {
                0.0
            };
            let l = &mut self.layout;
            let center = l.top_bar.y + (l.top_bar.h + inset) * 0.5;
            if l.controls.w > 0. && l.title_menu.height == 0. {
                l.controls.y = center - l.controls.h * 0.5;
            }
            l.sidebar_button.y = center - l.sidebar_button.h * 0.5;
            l.app_menu_button.y = center - l.app_menu_button.h * 0.5;
            #[cfg(target_os = "macos")]
            if let Some(lights) = &self.link.traffic_lights
                && lights.set_bar_geometry(f64::from(2.0 * center), f64::from(l.title_inset))
            {
                self.place_traffic_lights();
            }
        }
        self.place_right_sidebar_button();
    }

    /// 在编辑区里放置随当前标签变化的部分：二级导航条（`view_header`）、右上角文档操作、分栏预览、
    /// 合并的两侧、缩略图。
    pub(in crate::app) fn place_editor_parts(&mut self) {
        self.place_view_header();
        self.place_preview_button();
        self.place_browser_button();
        self.place_split();
        self.place_minimap();
        self.place_writing_source_column();
    }

    /// 写作工作区全宽 Markdown 源码模式复用居中阅读栏宽，与实时排版保持水平重心连续。
    fn place_writing_source_column(&mut self) {
        if !self.writing_markdown_source() {
            return;
        }
        let minimap_w = if self.layout.minimap.w > 0.0 {
            self.layout.editor.right() - self.layout.minimap.x
        } else {
            0.0
        };
        let area = Rect::new(
            self.layout.editor.x,
            self.layout.editor.y,
            (self.layout.editor.w - minimap_w).max(0.0),
            self.layout.editor.h,
        );
        let wrapping = self.effective_word_wrap();
        let col = self.markdown_column(area);
        let l = &mut self.layout;
        let gutter_w = l.gutter.w;
        let text_x = (col.left - TEXT_PAD).max(area.x + gutter_w);
        let gutter_x = (text_x - gutter_w).max(area.x);
        let max_w = (area.right() - text_x).max(0.0);
        let text_w = if wrapping {
            (col.width + TEXT_PAD + SCROLLBAR_HIT).min(max_w)
        } else {
            max_w
        };
        l.gutter = Rect::new(
            gutter_x,
            l.editor.y,
            gutter_w.min((text_x - gutter_x).max(0.0)),
            l.editor.h,
        );
        l.text = Rect::new(text_x, l.editor.y, text_w, l.editor.h);
    }

    pub(crate) fn writing_surface(&self, shell: f32) -> WritingSurface {
        use plinth_config::SurfaceStyle;
        let layout = &self.theme.active.layout;
        match self.config.ui_editor_surface.unwrap_or_default() {
            SurfaceStyle::Flat => WritingSurface::at(layout, 0.),
            SurfaceStyle::Card if !WritingSurface::at(layout, 1.).is_inset() => {
                WritingSurface::at(&Default::default(), shell)
            }
            _ => WritingSurface::at(layout, shell),
        }
    }

    fn place_writing_card(&mut self, left_shown: f32, right_shown: f32) {
        self.layout.card = Rect::default();
        self.layout.card_radius = 0.0;
        if !self.writing_workspace() || self.editor.panes.is_split() {
            return;
        }
        let tabbed = self.tab_strip_shown();
        let style = self.effective_tab_style();
        let frame_mode = self.palette.window_frame;
        let force_outer_bar = self.theme.active.layout.tabs_inside == Some(false)
            || frame_mode == plinth_theme::WindowFrame::Classic;
        let outer_tabs = (tabbed && style == plinth_config::TabStyle::Joined) || force_outer_bar;
        // 切换 Windows 系统标题栏只改变窗口装饰，保留原来的工作区布局。
        let outer_chrome = outer_tabs
            || self.window.controls
            || (cfg!(windows) && self.config.ui_native_title_bar == Some(true));
        let search_dialog = self.product_search_dialog();
        let ls = left_shown.clamp(0.0, 1.0);
        let rs = right_shown.clamp(0.0, 1.0);
        let shell = ls.max(rs);
        let surface = self.writing_surface(shell);
        let l = &mut self.layout;
        let [inset_t, inset_r, inset_b, inset_l] = surface.insets;
        let mut x = l.top_bar.x + (surface.gap * ls + inset_l * (1.0 - ls)).round();
        if outer_chrome {
            x = x.max(inset_l);
        }
        let right_pad = inset_r * (1.0 - rs) + surface.gap * rs;
        let w = l.top_bar.right() - right_pad.round() - x;
        let classic_full_status =
            frame_mode == plinth_theme::WindowFrame::Classic && l.status.h > 0.0;
        let card_bottom = if classic_full_status {
            l.window.bottom() - l.status.h - inset_b
        } else {
            l.window.bottom() - inset_b
        };
        let editor_bottom = if classic_full_status {
            card_bottom
        } else {
            card_bottom - l.status.h.max(0.0)
        };
        let top_end = if outer_tabs {
            OUTER_TAB_BAR_END.min(l.top_bar.h + ISLAND_MARGIN)
        } else {
            l.top_bar.h + ISLAND_MARGIN
        };
        if w < 120.0 || editor_bottom < l.title_menu.height + l.title_inset + top_end + 80.0 {
            return;
        }
        if l.status.h > 0.0 {
            if classic_full_status {
                l.status = Rect::new(0.0, l.window.bottom() - l.status.h, l.window.w, l.status.h);
                l.right_sidebar.h = (l.status.y - l.right_sidebar.y).max(0.0);
                l.right_splitter.h = l.right_splitter.h.min(l.right_sidebar.h);
                if l.sidebar.h > 0.0 {
                    let sb = (l.status.y - l.sidebar.y).max(0.0);
                    l.sidebar.h = sb;
                    l.tree.h = (l.sidebar.bottom() - l.tree.y).max(0.0);
                }
            } else {
                l.status = Rect::new(x, editor_bottom, w, l.status.h);
            }
        }
        let (card_top, top_bar) = if outer_chrome {
            // 保持书签高度，连同下方正文一起移到内嵌侧栏的起点。
            (
                l.title_inset + l.title_menu.height + top_end,
                Rect::new(x, l.title_inset + l.title_menu.height, w, top_end),
            )
        } else {
            let bar_h = if tabbed {
                (TOP_BAR - 2.0 * shell).round()
            } else {
                TOP_BAR
            };
            let bar_top = inset_t.max(l.title_inset);
            (inset_t, Rect::new(x, bar_top, w, bar_h))
        };
        let card = Rect::new(x, card_top, w, (card_bottom - card_top).max(0.0));
        let editor = Rect::new(
            x,
            top_bar.bottom(),
            w,
            (editor_bottom - top_bar.bottom()).max(0.0),
        );
        let gutter_w = l.gutter.w;
        l.card = card;
        l.card_radius = surface.radius;
        l.top_bar = top_bar;
        l.editor = editor;
        l.gutter = Rect::new(editor.x, editor.y, gutter_w, editor.h);
        l.text = Rect::new(
            editor.x + gutter_w,
            editor.y,
            (editor.w - gutter_w).max(0.0),
            editor.h,
        );
        if l.search.h > 0.0 {
            l.search.x = editor.right() - SCROLLBAR_HIT - 8.0 - l.search.w;
            l.search.y = editor.y + 8.0;
        }
        if l.picker.h > 0.0 && !search_dialog {
            l.picker.y = editor.y + 8.0;
        }
        // 内嵌时首个书签沿卡片左边框向下延伸。平铺时没有这条边框，
        // 给左下圆角和底线留位置，避免竖线在正文上沿突然中断。
        let (inset, right_inset) = match (tabbed, style) {
            (false, _) => (8., 8.),
            (true, plinth_config::TabStyle::Pill) => (6., 6.),
            (true, plinth_config::TabStyle::Joined) if surface.radius <= 0.25 => {
                (TAB_FLARE_RADIUS + 5., 8.)
            }
            (true, plinth_config::TabStyle::Joined) => (0., 8.),
        };
        let auto_hide = self.closed_header_tools_auto_hide();
        let share = self.closed_header_tools_share();
        let mut tabs_x = if auto_hide {
            self.layout.sidebar_button.x
        } else {
            top_bar.x + inset
        };
        let gap = SIDEBAR_TRIGGER_GAP * share;
        if top_bar.y < self.layout.title_menu.height + TOP_BAR_END
            && self.layout.sidebar_button.x < top_bar.right()
        {
            tabs_x = tabs_x.max(self.layout.sidebar_button.right() + gap);
        }
        self.layout.tabs = Rect::new(
            tabs_x,
            top_bar.y,
            (top_bar.right() - right_inset - tabs_x).max(0.0),
            top_bar.h,
        );
    }

    /// 非 macOS 桌面端在顶栏左上角放置主菜单按钮（`☰`），并将侧栏开关和标签栏让到其右侧。
    fn place_app_menu_button(&mut self) {
        let show = self.window.app_menu
            && self.layout.title_menu.height == 0.0
            && (self.app_menu_button_shown() || self.title_menu_enabled());
        let show_sidebar = self.sidebar_button_shown();
        let tabs_inset = if self.tab_strip_shown() {
            0.0
        } else {
            TAB_INSET
        };
        let l = &mut self.layout;
        l.app_menu_button = Rect::default();
        if !show {
            return;
        }
        let y = l.sidebar_button.y;
        l.app_menu_button = Rect::new(l.title_inset + 8.0, y, BUTTON, BUTTON);
        let left_clear = if show_sidebar {
            l.sidebar_button.x = l.app_menu_button.right() + BUTTON_GAP;
            l.sidebar_button.right() + TAB_GAP
        } else {
            l.app_menu_button.right() + TAB_GAP
        };
        let right = l.tabs.right();
        l.tabs.x = (l.top_bar.x + tabs_inset).max(left_clear);
        l.tabs.w = (right - l.tabs.x).max(0.0);
    }

    /// 单文档极简模式下将 `doc_actions`（`⋯`）固定在顶栏右端，使终端按钮在其左侧悬停显现时不造成飘移。
    fn place_top_doc_actions(&mut self) {
        use crate::app::workspace::doc_chrome::{DOC_ACTIONS_H, DOC_ACTIONS_W};

        let show_doc = !self.settings.standalone
            && self.writing_workspace()
            && !self.tab_strip_shown()
            && self
                .editor
                .active()
                .is_some_and(|d| d.reading.is_none() && d.diff.is_none());
        let l = &mut self.layout;
        l.doc_actions = Rect::default();
        if !show_doc {
            return;
        }
        let right =
            if l.right_sidebar_button.w > 0.0 && l.right_sidebar_button.x < l.top_bar.right() {
                l.right_sidebar_button.x - BUTTON_GAP
            } else if l.title_menu.height == 0.0
                && l.controls.w > 0.0
                && l.controls.x < l.top_bar.right()
            {
                l.controls.x - 12.0
            } else {
                #[cfg(target_arch = "wasm32")]
                if self.palette.window_controls == plinth_theme::WindowControlsStyle::Classic {
                    (l.top_bar.right() - 72.0).max(l.tabs.x)
                } else {
                    l.top_bar.right() - 8.0
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    l.top_bar.right() - 8.0
                }
            };
        if right - l.tabs.x >= DOC_ACTIONS_W + BUTTON {
            let x = right - DOC_ACTIONS_W;
            let y = l.top_bar.y + (l.top_bar.h - DOC_ACTIONS_H) / 2.0;
            l.doc_actions = Rect::new(x, y, DOC_ACTIONS_W, DOC_ACTIONS_H);
            if l.tabs.right() > x - BUTTON_GAP {
                l.tabs.w = (x - BUTTON_GAP - l.tabs.x).max(0.0);
            }
        }
    }

    /// 写作工作区打开文档且处于标签页模式时，在编辑区上方划出 36 px 二级导航条（前进/后退 + 相对路径面包屑 + 右上角操作）。
    fn place_view_header(&mut self) {
        use crate::app::workspace::doc_chrome::{DOC_ACTIONS_H, DOC_ACTIONS_W, VIEW_HEADER_H};

        let has_doc = !self.settings.standalone
            && self
                .editor
                .active()
                .is_some_and(|d| d.reading.is_none() && d.diff.is_none());
        let tabbed = self.tab_strip_shown();
        let show_doc = has_doc && self.writing_workspace();
        let l = &mut self.layout;
        l.view_header = Rect::default();
        if !tabbed {
            if !show_doc {
                l.doc_actions = Rect::default();
            }
            return;
        }
        l.doc_actions = Rect::default();
        if show_doc && l.editor.h > 120.0 {
            let vh = Rect::new(l.editor.x, l.editor.y, l.editor.w, VIEW_HEADER_H);
            l.view_header = vh;
            l.editor.y += VIEW_HEADER_H;
            l.editor.h = (l.editor.h - VIEW_HEADER_H).max(0.0);
            l.gutter.y = l.editor.y;
            l.gutter.h = l.editor.h;
            l.text.y = l.editor.y;
            l.text.h = l.editor.h;
            if l.search.h > 0.0 {
                l.search.y = l.editor.y + 8.0;
            }
            if vh.w >= DOC_ACTIONS_W + 96.0 {
                let x = vh.right() - 12.0 - DOC_ACTIONS_W;
                let y = vh.y + (vh.h - DOC_ACTIONS_H) * 0.5;
                l.doc_actions = Rect::new(x, y, DOC_ACTIONS_W, DOC_ACTIONS_H);
            }
        }
    }

    /// 终端模块启用时，在顶栏右端留出终端面板开关按钮，标签栏让出这一块。
    fn place_terminal_button(&mut self) {
        let enabled = self.terminal_enabled();
        let share =
            self.motion.module_fx.terminal.share(enabled) * self.terminal_button_hover_share();
        let l = &mut self.layout;
        l.terminal_button = Rect::default();
        if share <= 0.0 || l.tabs.w < BUTTON * 2.0 {
            return;
        }
        let (tabs, w) = (l.tabs, BUTTON * share);
        l.terminal_button = Rect::new(
            tabs.right() - w,
            tabs.y + (tabs.h - BUTTON) / 2.0,
            w,
            BUTTON,
        );
        l.tabs.w = (l.tabs.w - (BUTTON + TAB_GAP) * share).max(0.0);
    }

    /// 在顶栏右上角放置右侧边栏开关按钮，并在侧栏展开/收起时在卡片顶栏与外层顶栏间平滑插值。
    fn place_right_sidebar_button(&mut self) {
        let show = self.right_sidebar_button_shown();
        let writing = self.writing_workspace();
        let tabbed = self.tab_strip_shown();
        let right_shown = self.right_sidebar_shown().clamp(0.0, 1.0);
        let l = &mut self.layout;
        l.right_sidebar_button = Rect::default();
        if !show || l.window.w < BUTTON * 3.0 {
            return;
        }
        let ctrl_gap = if writing { 12.0 } else { TAB_GAP };
        let in_card = l.card.w > 0.0 && l.top_bar.y >= l.card.y;
        let shared_row = l.controls.w > 0.0 && l.title_menu.height == 0.0;
        let y = if shared_row {
            l.controls.y
        } else {
            l.sidebar_button.y
        };
        let closed_right = if shared_row {
            l.controls.x - ctrl_gap
        } else if in_card {
            let inset = if tabbed { 6.0 } else { 8.0 };
            l.top_bar.right() - inset
        } else if l.top_bar.w > 0.0 && l.top_bar.right() < l.window.right() - 0.5 {
            l.top_bar.right()
        } else if l.top_bar.w > 0.0 {
            l.top_bar.right() - 8.0
        } else {
            l.window.right() - 8.0
        };
        let closed_x = closed_right - BUTTON;

        let open_right = if shared_row {
            l.controls.x - ctrl_gap
        } else {
            l.window.right() - 10.0
        };
        let open_x = open_right - BUTTON;

        let x = (closed_x + (open_x - closed_x) * right_shown).round();
        l.right_sidebar_button = Rect::new(x, y, BUTTON, BUTTON);
        if x < l.top_bar.right() && l.tabs.right() > x - TAB_GAP {
            l.tabs.w = (x - TAB_GAP - l.tabs.x).max(0.0);
        }
    }

    /// 当前文件能切换预览时，在标签栏右端留出「源代码 / 分栏 / 预览」三个按钮，标签栏
    /// 让出这一块。
    ///
    /// 在可预览与不可预览的文件之间切换时，按钮组按比例从右侧展开或收起，标签栏随之让出或
    /// 收回空间。
    fn place_preview_button(&mut self) {
        let present = self.preview_switch_available();
        let share = self.motion.module_fx.preview.share(present);
        let l = &mut self.layout;
        l.preview = Rect::default();
        let full = crate::layout::PREVIEW_GROUP_W;
        if share <= 0.0 || l.tabs.w < full * 2.0 {
            return;
        }
        let (tabs, w, h) = (l.tabs, full * share, BUTTON * share);
        l.preview = Rect::new(tabs.right() - w, tabs.y + (tabs.h - h) / 2.0, w, h);
        l.tabs.w -= (full + TAB_GAP) * share;
    }

    /// 当前文件是网页（`App::browser_page`）时，在标签栏右端留出「在浏览器中打开」按钮，标签栏
    /// 让出该处；出现、消失的动画同预览切换。
    fn place_browser_button(&mut self) {
        let share = self
            .motion
            .module_fx
            .browser
            .share(self.browser_page().is_some());
        let l = &mut self.layout;
        l.browser = Rect::default();
        if share <= 0.0 || l.tabs.w < BUTTON * 4.0 {
            return;
        }
        let (tabs, w) = (l.tabs, BUTTON * share);
        l.browser = Rect::new(
            tabs.right() - w,
            tabs.y + (tabs.h - BUTTON) / 2.0,
            w,
            BUTTON,
        );
        l.tabs.w -= (BUTTON + TAB_GAP) * share;
    }

    /// 分栏预览中间的分隔线是否正被悬停或拖动。
    pub(crate) fn split_divider_active(&self) -> bool {
        self.pointer.hover == Hover::Editor(EditorHover::SplitDivider)
            || matches!(self.pointer.drag, Drag::Divider(DividerDrag::Split { .. }))
    }

    /// 分栏预览：编辑区左右分开，左边是行号栏和文字，右边画预览，中间一道分隔线。
    ///
    /// 左边占的比例按 `split_share`（默认各占一半），两边都至少留 `SPLIT_MIN`；编辑区太窄、
    /// 两边都放不下 `SPLIT_MIN` 时不分，只显示源代码。
    fn place_minimap(&mut self) {
        // 编辑区窄于该宽度时不显示（逻辑像素，经验值）：优先留给代码。
        const MINIMAP_MIN: f32 = 480.0;
        // 缩略图占的宽度（逻辑像素，经验值），右边一段让给滚动条。
        const MINIMAP_W: f32 = 84.0;
        self.layout.minimap = Rect::default();
        let shows_code = self.editor.active().is_some_and(|doc| {
            doc.shows_text()
                && doc.diff.is_none()
                && doc.preview_mode() != plinth_editor::PreviewMode::Preview
        });
        let l = &mut self.layout;
        if self.config.minimap != Some(true) || !shows_code || l.editor.w < MINIMAP_MIN {
            return;
        }
        l.text.w = (l.text.w - MINIMAP_W).max(0.0);
        l.minimap = Rect::new(
            l.text.right(),
            l.editor.y,
            MINIMAP_W - SCROLLBAR_HIT,
            l.editor.h,
        );
    }

    fn place_split(&mut self) {
        // 分隔线两侧各放宽的可拖动范围（逻辑像素，经验值）。
        const GRIP: f32 = 4.0;
        let share = self.preview.split_share.unwrap_or(0.5);
        let l = &mut self.layout;
        l.split = Rect::default();
        l.split_divider = Rect::default();
        let split = self.editor.active().map(|d| d.preview_mode());
        if split != Some(plinth_editor::PreviewMode::Split) || l.editor.w < SPLIT_MIN * 2.0 {
            return;
        }
        let left = (l.editor.w * share)
            .round()
            .clamp(SPLIT_MIN, l.editor.w - SPLIT_MIN);
        l.split_divider = Rect::new(
            l.editor.x + left - GRIP,
            l.editor.y,
            2.0 * GRIP + 1.0,
            l.editor.h,
        );
        let shrink = l.editor.w - left;
        l.split = Rect::new(
            l.editor.x + left + 1.0,
            l.editor.y,
            shrink - 1.0,
            l.editor.h,
        );
        l.editor.w = left;
        l.text.w = (l.text.w - shrink).max(0.0);
        // 查找条贴着编辑区右边。
        l.search.x -= shrink;
    }

    /// 整个编辑区（分栏时含左右两半）是否放得下分栏预览。
    pub(crate) fn markdown_split_fits(&self) -> bool {
        let full_w = if self.layout.split.w > 0.0 {
            self.layout.split.right() - self.layout.editor.x
        } else {
            self.layout.editor.w
        };
        full_w >= SPLIT_MIN * 2.0
    }

    /// 右上角的提示、冲突卡片和输入条所在的区域：平常是编辑区；面板铺满编辑区一栏时是面板
    /// 标签栏以下的内容区域。最大化、还原途中按同一进度在两者之间过渡，不随面板的边移动。
    pub(crate) fn overlay_area(&self) -> Rect {
        if self.settings.standalone {
            return self.layout.window;
        }
        if self.settings.open {
            return self.settings_layout().card;
        }
        let editor = self.layout.editor;
        let fill = match self.terminal.grow {
            Some(_) => self.terminal_fill(),
            None if editor.w <= 0.0 => 1.0,
            None => 0.0,
        };
        let card = self.terminal_content_card_in(self.layout.column);
        if fill <= 0.0 || self.layout.terminal.w <= 0.0 || card.w <= 0.0 || card.h <= 0.0 {
            return editor;
        }
        let top = card.y + terminal::header_height(card);
        let full = Rect::new(card.x, top, card.w, card.bottom() - top);
        if fill >= 1.0 {
            return full;
        }
        let mix = |a: f32, b: f32| (a + (b - a) * fill).round();
        let (x, y) = (mix(editor.x, full.x), mix(editor.y, full.y));
        let (right, bottom) = (
            mix(editor.right(), full.right()),
            mix(editor.bottom(), full.bottom()),
        );
        Rect::new(x, y, right - x, bottom - y)
    }

    /// 右上角浮层的上边界（不含留白）：编辑区或面板的查找条打开时是查找条的下边；最大化、
    /// 还原途中是区域的上边。
    pub(crate) fn overlay_top(&self) -> f32 {
        if self.settings.standalone {
            return self.layout.window.y;
        }
        if self.settings.open {
            return self.settings_layout().header.bottom();
        }
        let area = self.overlay_area();
        if area != self.layout.editor {
            if self.terminal.grow.is_some() {
                return area.y;
            }
            return self.terminal_find_bar().map_or(area.y, |bar| bar.bottom());
        }
        if self.layout.search.h > 0.0 {
            self.layout.search.bottom()
        } else {
            area.y
        }
    }
}
