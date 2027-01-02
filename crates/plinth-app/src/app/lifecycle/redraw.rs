//! 每帧的绘制管线调度、提交与基准测量步进。

use super::*;
use crate::app::scroll::set_scroll_line;

/// 全局兜底开关：设置非零环境变量 `PLINTH_FULL_REDRAW` 时强制每帧整窗重绘。
fn full_redraw_forced() -> bool {
    static FORCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FORCED.get_or_init(|| {
        std::env::var_os("PLINTH_FULL_REDRAW").is_some_and(|v| !v.is_empty() && v != "0")
    })
}

/// 预览滚动测量中每帧滚动的距离（逻辑像素）。
///
/// 取默认字号下约三行的高度：文本的滚动测量每帧滚动三行。
const BENCH_PREVIEW_STEP: f32 = 60.0;

impl App {
    /// 系统「降低透明度」优先于应用偏好，全屏等临时状态不改变开关的显示。
    pub(crate) fn sidebar_vibrancy_on(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            !self.window.reduce_transparency && self.config.ui_sidebar_vibrancy == Some(true)
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// 绘制期间只读本帧已应用的状态，避免逐行查询系统或在一帧内混用两种背景。
    pub(crate) fn sidebar_vibrancy_active(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.window.vibrancy.is_active()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    #[cfg(target_os = "macos")]
    pub(in crate::app) fn wants_sidebar_vibrancy(&self) -> bool {
        let l = &self.layout;
        // 独立设置窗口始终有分类栏，与工作区侧栏的展开状态无关。
        let exposed = if self.settings.standalone {
            l.window.w > 0.0 && l.window.h > 0.0
        } else if l.card.w > 0.0 && l.card.h > 0.0 {
            // 侧栏收起后，连体标签仍露出顶部条带，单文档和胶囊标签则贴满窗口。
            l.card != l.window
        } else {
            l.sidebar.right() > 0.0 && !self.panels.sidebar.peek
        };
        exposed
            && !self.unseen()
            && !self.frame.bench.silent()
            && self.sidebar_vibrancy_on()
            && self.sidebar_transparency() > 0
            && !self.is_fullscreen()
    }

    #[cfg(target_os = "macos")]
    fn sync_sidebar_vibrancy(&mut self, renderer: &mut Renderer) {
        let Some(window) = &self.window.handle else {
            return;
        };
        if self.link.display_options.is_none() {
            self.window.reduce_transparency = crate::macos::reduce_transparency();
        }
        let requested = self.wants_sidebar_vibrancy();
        let previous = self.sidebar_vibrancy_active();
        self.window.vibrancy.set_visible(window, requested);
        let active = self.sidebar_vibrancy_active();
        if previous != active {
            self.frame.backdrop.clear();
            self.settings.snapshots.invalidate_all();
        }
        renderer.set_window_opaque(!active);
    }

    /// 向渲染器声明下一帧的底色矩形（`view::base`），使其随窗口背景色一趟绘制。
    pub(in crate::app) fn declare_base(&mut self, renderer: &mut plinth_render::Renderer) {
        #[cfg(target_os = "macos")]
        self.sync_sidebar_vibrancy(renderer);
        if self.settings.standalone {
            renderer.cover_next_frame(self.layout.window);
            return;
        }
        let (window, scale) = (self.layout.window, renderer.scale_factor());
        if self.settings_reuses_base(window, scale)
            || (self.sidebar_vibrancy_active()
                && self.layout.card.w > 0.0
                && self.layout.card.h > 0.0)
        {
            // 滚动设置页或卡片模式毛玻璃全窗自绘底色时，无需渲染器先预填整窗不透明背景。
            renderer.cover_next_frame(window);
        } else {
            renderer.base_next_frame(&view::base(self));
        }
    }

    /// 默认基准独立于桌面设置，仅在显式测量面板开销时打开。
    fn developer_mode(&self) -> bool {
        !cfg!(target_arch = "wasm32")
            && if self.frame.bench.silent() {
                self.frame.bench.hud
            } else {
                self.config.ui_developer_mode == Some(true)
            }
    }

    /// 诊断层只读已排版的预览，不进入导出、无头基准或源码视图。
    pub(crate) fn markdown_layout_guides(&self) -> bool {
        self.developer_mode()
            && !self.frame.bench.silent()
            && self.config.ui_markdown_layout_guides == Some(true)
            && self.markdown_shown_area().is_some()
    }

    /// 右下角只读操作记录。与性能面板同时开启时给它留出空间。
    pub(crate) fn input_trace_bounds(&self) -> Option<Rect> {
        if self.config.ui_markdown_input_trace != Some(true)
            || !self.developer_mode()
            || self.frame.bench.silent()
            || self.settings.standalone
            || self.settings.open
            || self.settings.motion.is_some()
            || !self.markdown_live()
        {
            return None;
        }
        const WIDTH: f32 = 316.0;
        const HEIGHT: f32 = 137.0;
        const PAD: f32 = 12.0;
        let area = self.layout.editor;
        let right = area.right() - PAD - SCROLLBAR_HIT;
        let y = area.bottom() - PAD - HEIGHT;
        (right - area.x >= WIDTH + PAD && y >= area.y + PAD)
            .then(|| Rect::new(right - WIDTH, y, WIDTH, HEIGHT))
    }

    /// 绘制、滚动搬移和空闲刷新使用同一外框。避开滚动条，在过小的窗格中隐藏。
    pub(crate) fn performance_bounds(&self) -> Option<Rect> {
        const WIDTH: f32 = 252.0;
        const HEIGHT: f32 = 236.0;
        const PAD: f32 = 12.0;
        if !self.developer_mode()
            || self.markdown_layout_guides()
            || self.settings.standalone
            || self.settings.open
            || self.settings.motion.is_some()
            || self.editor.active().is_none()
        {
            return None;
        }
        let area = self.layout.editor;
        let margin = PAD + SCROLLBAR_HIT;
        // 小窗优先显示用户单独打开的操作记录，避免两层叠在一起。
        let bottom = self
            .input_trace_bounds()
            .map_or(area.bottom(), |trace| trace.y);
        (area.w >= WIDTH + 2.0 * margin && bottom - area.y >= HEIGHT + 2.0 * PAD)
            .then(|| Rect::new(area.right() - WIDTH - margin, area.y + PAD, WIDTH, HEIGHT))
    }

    /// 绘制一帧并提交。
    ///
    /// 窗口看不见时跳过绘制；当前标签还在后台读取时保留上一帧；绘制后重新判断悬停目标，
    /// 并安排下一帧。
    pub(in crate::app) fn redraw(&mut self) {
        // 看不见时不画（`dirty` 留着），又看得见时再画。
        if self.unseen() {
            return;
        }
        // 切换标签的路径很多，个别没经过 `activate_tab` 的也在绘制之前开始读（见
        // `Document::pending`）。
        self.load_active_in_background();
        // 当前标签已读好但尚未拿到首次预览结果时，立即同步解析（常规文档）或发起后台任务；
        // 若进入后台加载，下方的 `holding_frame` 会继续保留上一帧，避免切页闪出一帧空白。
        self.prepare_previews_after_switch(None);
        // 当前标签在读或等待首次预览就绪：先不画，屏幕上留着上一帧，就绪或到时再画
        // （见 `App::holding_frame`）。
        if self.holding_frame(Instant::now()).is_some() {
            self.disk.loads.held = true;
            self.frame.dirty = false;
            return;
        }
        self.disk.loads.held = false;
        self.settle_animations();
        self.advance_wheel_glide();
        self.advance_fling(Instant::now());
        self.continue_drag_scroll();
        self.track_modules();
        self.track_search_rows();
        self.track_words();
        self.track_suggest();
        // 仅刷新闪烁光标或面板空闲状态时不采样，避免统计行为自行触发下一轮重绘。
        let measure =
            self.developer_mode() && !matches!(self.frame.damage, FrameDamage::Partial(_));
        let timed = self.frame.frame_log.enabled() || self.frame.bench.silent() || measure;
        crate::frame_log::begin_frame(timed);
        crate::frame_log::time_layout(|| self.relayout());
        self.run_when_loaded();
        let panel = self.performance_bounds();
        if panel.is_some() {
            let view = self
                .editor
                .active()
                .map(|doc| (doc.id, self.markdown_shown_area().is_some()));
            let monitor = self.frame.monitor.get_or_insert_with(Default::default);
            if monitor.view != view {
                **monitor = Default::default();
                monitor.view = view;
                self.frame.panel_cache.invalidate();
            }
        } else if self.frame.monitor.take().is_some() {
            self.frame.panel_cache.clear();
        }
        let measure = measure && panel.is_some();
        // 搜索面板展开时，重绘可能先于后台唤醒事件到达。绘制空列表前先收取已送达的
        // 首批结果，后续增量仍由 Searched 和定时轮询合并，避免每帧重排长列表。
        if self.panels.sidebar.view == SidebarView::Search
            && self.panels.global.engine.is_running()
            && self.panels.global.engine.results.is_empty()
        {
            self.poll_global();
        }
        self.advance_search();
        self.advance_images();

        self.caches.highlight_pending = false;
        self.ime.cursor = None;
        // 此前的重画请求由这一帧满足；绘制之后（例如 `refresh_hover`）再提出的请求留到下一帧。
        self.frame.dirty = false;

        let Some(mut renderer) = self.frame.renderer.take() else {
            crate::frame_log::cancel_frame();
            return;
        };
        let started = Instant::now();
        self.declare_base(&mut renderer);
        renderer.prepare_hardware_caret_visible(self.blink.visible);
        // Wayland 上随本帧向合成器请求帧回调：之后的重画在合成器发出帧回调后进行，动画跟随
        // 合成器的刷新，而不是计时器。本帧在 `renderer.draw` 中绘制并提交，因此在调用它之前请求。
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(window) = &self.window.handle {
            window.pre_present_notify();
        }
        let scrolled = self.begin_scroll_frame();
        let pending_damage = std::mem::replace(&mut self.frame.damage, FrameDamage::Idle);
        let scale = renderer.scale_factor();
        // 标尺读数固定在视口，不能随已绘制的正文像素一起搬移。
        let cur_scroll = if self.stretched()
            || self.markdown_layout_guides()
            || self.input_trace_bounds().is_some()
        {
            None
        } else {
            self.clean_editor_scroll_snapshot(scale)
                .map(ScrollSnapshot::Text)
                .or_else(|| {
                    self.clean_markdown_scroll_snapshot(scale)
                        .map(ScrollSnapshot::Markdown)
                })
        };
        let mut scroll_delta = None;
        if !full_redraw_forced() && !renderer.is_invalidated() {
            if let FrameDamage::Partial(rects) = pending_damage {
                for rect in rects {
                    renderer.damage_next_frame(rect);
                }
            } else if let (Some(ScrollSnapshot::Text(prev)), Some(ScrollSnapshot::Text(cur))) =
                (&self.frame.scroll_snapshot, &cur_scroll)
            {
                scroll_delta = self.prepare_text_scroll_damage(&mut renderer, prev, cur);
            } else if let (
                Some(ScrollSnapshot::Markdown(prev)),
                Some(ScrollSnapshot::Markdown(cur)),
            ) = (&self.frame.scroll_snapshot, &cur_scroll)
            {
                scroll_delta = self.prepare_markdown_scroll_damage(&mut renderer, prev, cur);
            }
        }
        if let (Some(rect), Some(dy)) = (panel, scroll_delta) {
            // 上一帧面板的像素也会被搬走。重画原位和搬移后的区域，保留其余正文的滚动优化。
            renderer.damage_next_frame(rect);
            renderer.damage_next_frame(Rect {
                y: rect.y + dy,
                ..rect
            });
        }
        let present = if timed {
            crate::frame_log::in_draw_phase(|| {
                renderer.draw_timed(|frame| {
                    view::draw(self, frame);
                    view::draw_window_frame(self, frame);
                })
            })
        } else {
            renderer
                .draw(|frame| {
                    view::draw(self, frame);
                    view::draw_window_frame(self, frame);
                })
                .then_some(Duration::ZERO)
        };
        let scroll_y = if measure {
            self.scroll_pixels().round()
        } else {
            0.0
        };
        let moved = measure && scroll_delta.is_some() && renderer.last_frame_moved();
        let (preview_gen, preview_specs) = renderer.take_pending_preview_fonts();
        self.end_scroll_frame(scrolled);
        let elapsed = started.elapsed();
        self.frame.renderer = Some(renderer);
        #[cfg(not(target_arch = "wasm32"))]
        if !preview_specs.is_empty()
            && let Some(proxy) = self.link.proxy.clone()
        {
            plinth_editor::background::spawn_blocking(move || {
                let faces = preview_specs
                    .into_iter()
                    .map(|spec| plinth_render::load_preview_face(&spec))
                    .collect();
                let _ = proxy.send_event(
                    crate::app::SettingsEvent::PreviewFacesLoaded {
                        generation: preview_gen,
                        faces,
                    }
                    .into(),
                );
            });
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (preview_gen, preview_specs);
        let Some(present) = present else {
            crate::frame_log::cancel_frame();
            self.frame.frame_log.frame_skipped();
            if measure && let Some(monitor) = self.frame.monitor.as_mut() {
                monitor.skipped += 1;
            }
            self.frame.scroll_snapshot = None;
            self.frame.damage = FrameDamage::Full;
            #[cfg(target_os = "macos")]
            self.retry_failed_draw(
                started,
                self.frame
                    .renderer
                    .as_ref()
                    .and_then(Renderer::allocation_retry_at),
            );
            #[cfg(not(target_os = "macos"))]
            self.retry_frame(started);
            return;
        };
        self.frame.scroll_snapshot = cur_scroll;
        let phases = crate::frame_log::finish_frame(elapsed, present);
        if measure || self.frame.frame_log.enabled() {
            let submitted = Instant::now();
            let refresh = || {
                self.window
                    .handle
                    .as_deref()
                    .map_or(self.frame.frame_interval, super::window::frame_interval)
            };
            let logging = self.frame.frame_log.enabled();
            let budget = if measure && let Some(monitor) = self.frame.monitor.as_mut() {
                let budget = if logging {
                    refresh()
                } else {
                    monitor.budget(submitted, refresh)
                };
                monitor.presented(submitted, phases, budget, scroll_y, moved);
                budget
            } else {
                refresh()
            };
            if logging && let Some(window) = &self.window.handle {
                let size = window.inner_size();
                let reclaimed = self
                    .frame
                    .renderer
                    .as_mut()
                    .map_or(0, Renderer::take_reclaimed);
                self.frame
                    .frame_log
                    .record(phases, budget, (size.width, size.height), reclaimed);
            }
        }
        self.refresh_hover();
        // 命中测试区域随本帧的布局更新；两帧之间的落指与抬手由 `on_touch` 另行同步。
        #[cfg(windows)]
        self.sync_window_input();

        // 高亮状态尚未推算完、大文件尚未搜完时，马上绘制下一帧，不按刷新率等：每帧本身有预算
        // （高亮 `HIGHLIGHT_BUDGET` 行、查找一个 8 ms 的时间片），已经不比刷新间隔短，按刷新率
        // 等反而常常错过一次刷新。
        let searching = self.bars.find.open || self.bars.find.pending_jump.is_some();
        self.frame.dirty |=
            self.caches.highlight_pending || (searching && !self.bars.search.is_complete());
        // 终端查找同样按时间片进行：这一帧之后再找一个时间片，没找完就马上绘制下一帧。
        self.frame.dirty |= self.terminal_find_tick();
        // 动画帧按显示器的刷新率安排。winit 在 macOS 上请求重画后立即绘制，不等待屏幕刷新，
        // 因此不能直接置 `dirty`，否则绘制频率会远高于刷新率。
        self.schedule_frame(started);
        self.update_ime_area();
        self.after_terminal_frame();
        self.frame.presented += 1;

        self.step_bench_after_present(phases);
    }

    fn prepare_text_scroll_damage(
        &self,
        renderer: &mut Renderer,
        prev: &TextScrollSnapshot,
        cur: &TextScrollSnapshot,
    ) -> Option<f32> {
        if prev.doc_id != cur.doc_id
            || prev.revision != cur.revision
            || prev.selection != cur.selection
            || prev.extra_selections_len != cur.extra_selections_len
            || prev.scroll_x != cur.scroll_x
            || prev.text_area != cur.text_area
            || prev.gutter_area != cur.gutter_area
            || prev.editor_area != cur.editor_area
            || prev.window_area != cur.window_area
            || prev.scale != cur.scale
            || prev.blink_visible != cur.blink_visible
            || prev.editor_focused != cur.editor_focused
            || prev.dark != cur.dark
            || prev.hover != cur.hover
            || self.window_frame_chrome().is_some()
        {
            return None;
        }
        let dy = prev.scroll_y - cur.scroll_y;
        let corner_r = if self.layout.card.w > 0.0 && self.layout.card_radius > 0.25 {
            self.layout.card_radius.ceil()
        } else {
            0.0
        };
        let mut safe_top = cur.text_area.y + crate::theme::SCROLL_VEIL;
        if corner_r > 0.0 {
            safe_top = safe_top.max(self.layout.card.y + corner_r);
        }
        let mut safe_bottom = cur.text_area.bottom();
        if corner_r > 0.0 {
            safe_bottom = safe_bottom.min(self.layout.card.bottom() - corner_r);
        }
        let top_trim = (safe_top - cur.text_area.y).clamp(0.0, cur.text_area.h);
        let bottom_trim = (cur.text_area.bottom() - safe_bottom)
            .clamp(0.0, (cur.text_area.h - top_trim).max(0.0));
        let scroll_y = cur.text_area.y + top_trim;
        let scroll_h = (cur.text_area.h - top_trim - bottom_trim).max(0.0);
        if dy.abs() <= 0.0 || dy.abs() >= scroll_h {
            return None;
        }
        let right_pad = crate::theme::SCROLLBAR_HIT + 4.0;
        let scroll_w = (cur.text_area.right() - right_pad - cur.gutter_area.x).max(0.0);
        if scroll_w <= 0.0 {
            return None;
        }
        renderer.scroll_next_frame(
            Rect::new(cur.gutter_area.x, scroll_y, scroll_w, scroll_h),
            0.0,
            dy,
        );
        if top_trim > 0.0 {
            renderer.damage_next_frame(Rect::new(
                cur.gutter_area.x,
                cur.text_area.y,
                scroll_w,
                top_trim,
            ));
        }
        if bottom_trim > 0.0 {
            renderer.damage_next_frame(Rect::new(
                cur.gutter_area.x,
                scroll_y + scroll_h,
                scroll_w,
                bottom_trim,
            ));
        }
        renderer.damage_next_frame(Rect::new(
            cur.editor_area.right() - right_pad,
            cur.editor_area.y,
            right_pad,
            cur.editor_area.h,
        ));
        if self.layout.minimap.w > 0.0 {
            renderer.damage_next_frame(self.layout.minimap);
        }
        Some(dy)
    }

    fn prepare_markdown_scroll_damage(
        &self,
        renderer: &mut Renderer,
        prev: &MarkdownScrollSnapshot,
        cur: &MarkdownScrollSnapshot,
    ) -> Option<f32> {
        if prev.doc_id != cur.doc_id
            || prev.revision != cur.revision
            || prev.parse_serial != cur.parse_serial
            || prev.theme_rev != cur.theme_rev
            || prev.font_rev != cur.font_rev
            || prev.images_paint_rev != cur.images_paint_rev
            || prev.table_widths_rev != cur.table_widths_rev
            || prev.folded_headings_rev != cur.folded_headings_rev
            || prev.decorations_rev != cur.decorations_rev
            || prev.layout_flags_hash != cur.layout_flags_hash
            || prev.hscroll_hash != cur.hscroll_hash
            || prev.last_table != cur.last_table
            || prev.live_editing != cur.live_editing
            || prev.live_caret != cur.live_caret
            || prev.selection != cur.selection
            || prev.content_height != cur.content_height
            || prev.area != cur.area
            || prev.window_area != cur.window_area
            || prev.scale != cur.scale
            || prev.status_mode != cur.status_mode
            || prev.blink_visible != cur.blink_visible
            || prev.editor_focused != cur.editor_focused
            || prev.dark != cur.dark
            || prev.hover != cur.hover
            || self.window_frame_chrome().is_some()
        {
            return None;
        }
        let dy = prev.scroll_y - cur.scroll_y;
        let floating_h = if cur.status_mode == plinth_config::StatusBarMode::Floating {
            48.0
        } else {
            0.0
        };
        let left_split_x = match self.preview.markdown.toc.painted_right() {
            Some(toc_right) if toc_right > cur.area.x => {
                ((toc_right * cur.scale).ceil() / cur.scale).clamp(cur.area.x, cur.area.right())
            }
            _ => cur.area.x,
        };
        let left_w = (left_split_x - cur.area.x).max(0.0);
        let right_pad = crate::theme::SCROLLBAR_HIT + 4.0;
        let split_x = (((cur.area.right() - right_pad) * cur.scale).floor() / cur.scale)
            .clamp(left_split_x, cur.area.right());
        let scroll_w = (split_x - left_split_x).max(0.0);
        let bar_w = (cur.area.right() - split_x).max(0.0);
        let split_y = if floating_h > 0.0 {
            (((cur.area.bottom() - floating_h) * cur.scale).floor() / cur.scale)
                .clamp(cur.area.y, cur.area.bottom())
        } else {
            cur.area.bottom()
        };
        let corner_r = if self.layout.card.w > 0.0 && self.layout.card_radius > 0.25 {
            self.layout.card_radius.ceil()
        } else {
            0.0
        };
        let mut safe_top_raw = cur.area.y + crate::theme::SCROLL_VEIL;
        if corner_r > 0.0 {
            safe_top_raw = safe_top_raw.max(self.layout.card.y + corner_r);
        }
        let safe_top =
            ((safe_top_raw * cur.scale).ceil() / cur.scale).clamp(cur.area.y, cur.area.bottom());
        let safe_bottom_raw = if corner_r > 0.0 {
            (self.layout.card.bottom() - corner_r).min(split_y)
        } else {
            split_y
        };
        let safe_bottom =
            ((safe_bottom_raw * cur.scale).floor() / cur.scale).clamp(safe_top, cur.area.bottom());
        let scroll_h = (safe_bottom - safe_top).max(0.0);
        let top_damage_h = (safe_top - cur.area.y).max(0.0);
        let bottom_damage_h = (cur.area.bottom() - safe_bottom).max(0.0);
        if dy.abs() <= 0.0
            || dy.abs() >= scroll_h
            || scroll_w <= 0.0
            || !self.markdown_hover_clear_for_scroll(cur.area, dy)
        {
            return None;
        }
        renderer.scroll_next_frame(
            Rect::new(left_split_x, safe_top, scroll_w, scroll_h),
            0.0,
            dy,
        );
        if left_w > 0.0 {
            renderer.damage_next_frame(Rect::new(cur.area.x, cur.area.y, left_w, cur.area.h));
        }
        if bar_w > 0.0 {
            renderer.damage_next_frame(Rect::new(split_x, cur.area.y, bar_w, cur.area.h));
        }
        if top_damage_h > 0.0 {
            renderer.damage_next_frame(Rect::new(left_split_x, cur.area.y, scroll_w, top_damage_h));
        }
        if bottom_damage_h > 0.0 {
            renderer.damage_next_frame(Rect::new(
                left_split_x,
                safe_bottom,
                scroll_w,
                bottom_damage_h,
            ));
        }
        Some(dy)
    }

    fn step_bench_after_present(&mut self, phases: crate::frame_log::FramePhases) {
        if self.closing.quit_requested && self.frame.bench.silent() {
            return;
        }
        let live_ready = self.frame.bench.silent()
            && self.markdown_live()
            && self
                .preview
                .markdown
                .session
                .layout
                .as_ref()
                .is_some_and(|laid| !laid.pending());
        match self
            .frame
            .bench
            .on_present(self.frame.presented, phases, live_ready)
        {
            Next::Continue => {}
            Next::Redraw => self.request_redraw(),
            // 应用层看到以后结束事件循环（测量时只有一个窗口）。
            Next::Exit => self.closing.quit_requested = true,
            // 当前显示 Markdown 预览时滚动预览，到达末尾后回到开头。
            Next::Scroll if self.preview.markdown.area.h > 0.0 => {
                let before = self.preview.markdown.scroll();
                self.scroll_markdown(-BENCH_PREVIEW_STEP);
                if self.preview.markdown.scroll() == before {
                    self.scroll_markdown_to(0.0);
                }
                self.request_redraw();
            }
            Next::Scroll => {
                let max = self.max_scroll_line();

                if let Some(doc) = self.editor.active_mut() {
                    let row = if doc.scroll_line + 3.0 > max {
                        0.0
                    } else {
                        doc.scroll_line + 3.0
                    };
                    set_scroll_line(doc, row);
                }

                self.request_redraw();
            }
            Next::Key { step, list_item } => {
                if list_item
                    && step == 0
                    && let Some(doc) = self.editor.active_mut()
                    && let Some(rope) = doc.text().rope()
                {
                    let middle = rope.len_lines() / 2;
                    let at = plinth_richtext::line_end(rope, middle);
                    doc.selection = plinth_core::Selection::point(at);
                }
                let started = Instant::now();
                self.track_editor_input(|app| {
                    if app.markdown_live() {
                        app.start_live_editing();
                    }
                    if !list_item && step % 40 == 39 {
                        app.run(Command::Newline);
                    } else {
                        app.run(Command::Insert("x".into()));
                    }
                });
                self.frame.bench.key_handled(started.elapsed());
                self.request_redraw();
            }
            Next::Ime(step) => {
                use winit::event::Ime;
                let event = match step % 5 {
                    0 => Ime::Preedit("z".into(), Some((1, 1))),
                    1 => Ime::Preedit("zh".into(), Some((2, 2))),
                    2 => Ime::Preedit("zhong".into(), Some((5, 5))),
                    3 => Ime::Preedit(String::new(), None),
                    _ => Ime::Commit("中".into()),
                };
                let started = Instant::now();
                self.track_editor_input(|app| {
                    if step == 0 {
                        app.start_live_editing();
                    }
                    app.on_ime(event);
                });
                self.frame.bench.key_handled(started.elapsed());
                self.request_redraw();
            }
            Next::Paste => {
                self.track_editor_input(|app| {
                    app.start_live_editing();
                    let paragraph =
                        "## 观察记录\n\n写作时先记下想法，再补充证据，最后整理段落。\n\n";
                    app.paste_text(paragraph.repeat(400));
                });
                self.request_redraw();
            }
            Next::Move { step, continuous } => {
                // 连续移动与旧的每 10 帧一次分开统计，均先向下 8 次，再向上 8 次。
                let started = Instant::now();
                let interval = if continuous { 1 } else { 10 };
                if step % interval == 0 {
                    self.start_live_editing();
                    let down = (step / interval / 8) % 2 == 0;
                    let key = match down {
                        true => winit::keyboard::NamedKey::ArrowDown,
                        false => winit::keyboard::NamedKey::ArrowUp,
                    };
                    self.markdown_key(&winit::keyboard::Key::Named(key), false);
                }
                self.frame.bench.key_handled(started.elapsed());
                self.request_redraw();
            }
            Next::Preview => {
                self.set_preview_mode(plinth_editor::PreviewMode::Preview);
                self.request_redraw();
            }
            Next::Terminal => self.toggle_terminal(),
            Next::Search(query) => {
                self.open_global_search(false);
                self.panels.global.query.set_text(&query);
                self.global_changed(true);
            }
            Next::QuickOpen => self.open_picker(),
            Next::Find(query) => {
                self.open_search(false);
                self.bars.find.input.set_text(&query);
                self.bars.search.set_query(query);
                self.search_changed();
            }
            Next::Highlight => {
                let max = self.max_scroll_line();
                if let Some(doc) = self.editor.active_mut() {
                    set_scroll_line(doc, max);
                }
                self.request_redraw();
            }
        }
        let ready = self.terminal_ready();
        if let Some(command) = self.frame.bench.terminal_command(ready) {
            self.terminal_input(format!("{command}\n").into_bytes());
        }
        let searching = self.bars.find.open || self.bars.find.pending_jump.is_some();
        let done = !self.caches.highlight_pending && (!searching || self.bars.search.is_complete());
        if self.frame.bench.on_progress(crate::bench::ProgressState {
            done,
            has_results: !self.panels.global.engine.results.is_empty(),
        }) {
            self.closing.quit_requested = true;
        }
        let scroll = self.scroll_pixels();
        if self.frame.bench.on_wheel_frame(scroll, Some(phases.total)) {
            if let Some(monitor) = &self.frame.monitor {
                println!(
                    "PLINTH hud_cache_hits={} scroll_moves={} reused_moves={} long_gaps={} scroll_intervals={}",
                    self.frame.panel_cache.reuses(),
                    monitor.scroll_frames,
                    monitor.reused,
                    monitor.long_gaps,
                    monitor.scroll_intervals,
                );
            }
            self.closing.quit_requested = true;
        }
    }

    /// 判断当前全局界面是否存在浮层、面板或过渡动画等会妨碍编辑区像素搬运的状态。
    fn clean_scroll_chrome(&self) -> bool {
        !self.settings.standalone
            && !self.settings.open
            && self.settings.motion.is_none()
            && self.overlays.form_dialog.is_none()
            && self.overlays.alert.is_none()
            && self.popup().is_none()
            && !self.overlays.picker.open
            && self.overlays.picker.property.is_none()
            && self.overlays.picker.places_out.is_none()
            && self.overlays.context_menu.is_none()
            && !self.overlays.tooltip.shown
            && self.overlays.tooltip.leaving.is_none()
            && self.overlays.tooltip.link.borrow().is_none()
            && self.bars.goto_input.is_none()
            && self.layout.search.h == 0.0
            && self.notice.text.is_none()
            && self.notice.leaving.is_none()
            && self.terminal.grow.is_none()
            && self.terminal.motion.is_none()
            && self.panes.card.is_none()
            && self.panes.dividers.is_empty()
            && self.motion.fold_motion.is_none()
            && self.panels.sidebar.motion.is_none()
            && self.panels.tree.motion.is_none()
            && self.tabs.slides.is_empty()
            && self.tabs.closing.is_empty()
            && self.tabs.opening.is_empty()
            && !self.status.motion.moving()
            && self.status.floating_fade_at.is_none()
            && self.active_conflict().is_none()
            && self.file_hover().is_none()
            && self.tree_dragging().is_none()
            && self.tabs_dragged_out().is_empty()
            && self.panels.tree.overflow.is_none()
            && self.panels.global.overflow.is_none()
            && self.panes.drop.is_none()
            && self.ime.preedit.is_empty()
    }

    /// 采集当前处于干净纯文本编辑态时的滚动快照；若存在浮层、分栏、折行动画、粘滞行或水平滚动条
    /// 等不满足像素搬运条件的界面元素则返回 `None`。
    fn clean_editor_scroll_snapshot(&mut self, scale: f32) -> Option<TextScrollSnapshot> {
        let clean_ui = self.clean_scroll_chrome()
            && !self.markdown_focus()
            && self.pointer.hover != Hover::Editor(EditorHover::Gutter)
            && self.motion.source_hover_fence.is_none()
            && !self.caches.source_preview.last_visible
            && self.motion.focus_hover_line.is_none()
            && self.hits.source_table_actions.is_empty()
            && self.text_content_w == 0.0
            && self.sticky_rows().is_empty();
        if !clean_ui {
            return None;
        }
        let doc = self.editor.active()?;
        if !matches!(doc.tab_surface(), plinth_editor::TabSurface::Text) {
            return None;
        }
        let lh = self.editor_line_height();
        let scroll_y =
            (crate::layout::drawn_scroll_line(doc.scroll_line, lh) * f64::from(lh)) as f32;
        Some(TextScrollSnapshot {
            doc_id: doc.id,
            revision: doc.revision,
            selection: doc.selection,
            extra_selections_len: doc.extra_selections().len(),
            scroll_y,
            scroll_x: doc.scroll_x,
            text_area: self.layout.text,
            gutter_area: self.layout.gutter,
            editor_area: self.layout.editor,
            window_area: self.layout.window,
            scale,
            blink_visible: self.blink.visible,
            editor_focused: self.window.focused && self.focus == Focus::Editor,
            dark: self.palette.dark,
            hover: self.pointer.hover,
        })
    }

    /// 滚动前后光标均未落在 Markdown 交互命中区（代码块、链接、图片、表格或控件）上时返回 `true`。
    fn markdown_hover_clear_for_scroll(&self, area: Rect, dy: f32) -> bool {
        let (mx, my) = self.mouse();
        if !area.contains(mx, my) {
            return true;
        }
        let image_passive = self.pointer.hover == Hover::Markdown(MarkdownHover::Image)
            && self.preview.markdown.image_hover.is_none();
        if self.pointer.hover != Hover::None && !image_passive {
            return false;
        }
        let touches = |px: f32, py: f32| {
            self.hits.markdown_codes.iter().any(|r| r.contains(px, py))
                || self
                    .hits
                    .markdown_links
                    .iter()
                    .any(|(r, _)| r.contains(px, py))
                || self
                    .hits
                    .markdown_remote_images
                    .iter()
                    .any(|(r, _)| r.contains(px, py))
                || (self.preview.markdown.image_hover.is_some()
                    && self
                        .hits
                        .markdown_images
                        .iter()
                        .any(|img| img.rect.contains(px, py)))
                || self
                    .hits
                    .markdown_tables
                    .iter()
                    .any(|tbl| tbl.visible.contains(px, py))
                || self
                    .hits
                    .markdown_widget_actions
                    .iter()
                    .any(|(r, _)| r.contains(px, py))
                || self
                    .hits
                    .markdown_property_rows
                    .iter()
                    .any(|r| r.contains(px, py))
                || self
                    .hits
                    .markdown_source_targets
                    .iter()
                    .any(|t| t.rect.inset(-4.0, -4.0).contains(px, py))
        };
        !touches(mx, my) && !touches(mx, my - dy)
    }

    /// 采集当前处于干净全文 Markdown 预览态时的滚动快照；若存在浮层、块动画、交互挂件或即将触发
    /// 窗口范围重排则退回全量重绘（返回 `None`）。
    fn clean_markdown_scroll_snapshot(&mut self, scale: f32) -> Option<MarkdownScrollSnapshot> {
        if !self.clean_scroll_chrome() || self.dragging() || self.has_seamless_popover() {
            return None;
        }
        let area = self.markdown_shown_area()?;
        if area != self.layout.editor || area.w <= 0.0 || area.h <= 0.0 {
            return None;
        }
        let live_caret = (self.markdown_live() && self.live_caret_shown())
            .then(|| self.live_caret_source())
            .flatten();
        let live_editing = self.live_editing();
        let status_mode = self.status_bar_mode();
        let theme_rev = self.theme.rev;
        let font_rev = self.font_rev;
        let dark = self.palette.dark;
        let window_area = self.layout.window;
        let blink_visible = self.blink.visible;
        let editor_focused = self.window.focused && self.focus == Focus::Editor;
        let hover = if self.pointer.hover == Hover::Markdown(MarkdownHover::Image)
            && self.preview.markdown.image_hover.is_none()
        {
            Hover::None
        } else {
            self.pointer.hover
        };
        let doc = self.editor.active()?;
        let doc_id = doc.id;
        let revision = doc.revision;
        let selection = doc.selection;

        let md = &self.preview.markdown;
        if md.area != area
            || !md.is_checked(doc)
            || md.pending.is_some()
            || md.animating()
            || md.toc.floating_open()
            || md.toc.has_pending_jump()
            || md.motion.is_some()
            || md.toggled_now.is_some()
            || md.property_layout_dirty
            || md.images.has_pending_loaded()
            || md.diagram.is_some()
            || md.toolbar.is_some()
            || md.link_hover.is_some()
            || md.link_popover.is_some()
            || md.math_popover.is_some()
            || md.table_col_resize.is_some()
            || md.table_drag.is_some()
            || md.table_selection.is_some()
            || md.selection.is_some()
            || md.live_drag.is_some()
            || md.suggest.at.is_some()
            || md.blocks.selection.is_some()
            || md.blocks.drag.is_some()
            || md.blocks.marquee.is_some()
            || md.blocks.fx.animating()
            || md.table_drag_fx.animating()
            || md.blocks.hover_unit.is_some()
            || md.code_hover.is_some()
            || md.source_hover.is_some()
            || md.image_hover.is_some()
            || md.table_hover.is_some()
        {
            return None;
        }

        let scroll_y = crate::layout::drawn_scroll(md.scroll().min(md.max_scroll()));
        let pad = self.markdown_column(area).padding_y;
        let near = crate::app::preview::markdown::laid::Near {
            rows: (scroll_y - pad - area.h, scroll_y - pad + area.h * 2.0),
            blocks: Vec::new(),
        };
        if md.session.layout.as_ref().is_none_or(|laid| {
            laid.pending() || laid.near().is_some_and(|kept| !kept.covers(&near, area.h))
        }) {
            return None;
        }

        self.sync_markdown_decorations();
        let layout_flags_hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.markdown_content_width().to_bits().hash(&mut h);
            self.markdown_base_size().to_bits().hash(&mut h);
            self.markdown_line_height().to_bits().hash(&mut h);
            self.markdown_paragraph_gap().to_bits().hash(&mut h);
            self.markdown_first_line_indent().hash(&mut h);
            self.markdown_letter_spacing().to_bits().hash(&mut h);
            std::mem::discriminant(&self.markdown_text_direction()).hash(&mut h);
            self.markdown_code_line_numbers_on().hash(&mut h);
            self.editor.active_tab_width().hash(&mut h);
            self.markdown_line_numbers_on().hash(&mut h);
            self.markdown_diagram_collapse_tall_on().hash(&mut h);
            self.markdown_code_word_wrap_on().hash(&mut h);
            self.markdown_table_horizontal_scroll_on().hash(&mut h);
            self.markdown_task_strikethrough_on().hash(&mut h);
            self.markdown_mermaid_enabled_on().hash(&mut h);
            (self.markdown_math_align() == plinth_config::MathAlign::Left).hash(&mut h);
            std::mem::discriminant(&self.markdown_front_matter_view()).hash(&mut h);
            self.markdown_hide_empty_front_matter_on().hash(&mut h);
            self.markdown_hide_syntax().hash(&mut h);
            self.markdown_collapsible_headings_on().hash(&mut h);
            self.markdown_focus().hash(&mut h);
            (self.markdown_focus_mode() == plinth_config::FocusMode::Sentence).hash(&mut h);
            self.markdown_outline_on().hash(&mut h);
            self.state.markdown_toc_pinned.hash(&mut h);
            self.preview.base.embed_rev.hash(&mut h);
            h.finish()
        };

        let md = &self.preview.markdown;
        let laid = md.session.layout.as_ref()?;
        Some(MarkdownScrollSnapshot {
            doc_id,
            revision,
            parse_serial: md.session.parse_serial,
            theme_rev,
            font_rev,
            images_paint_rev: md.images.paint_rev(),
            table_widths_rev: md.table_widths_rev,
            folded_headings_rev: md.session.folds.rev(),
            decorations_rev: md.session.decorations.revision(),
            layout_flags_hash,
            hscroll_hash: laid.hscroll_fingerprint(),
            last_table: md.last_table,
            live_editing,
            live_caret,
            selection,
            scroll_y,
            content_height: md.height,
            area,
            window_area,
            scale,
            status_mode,
            blink_visible,
            editor_focused,
            dark,
            hover,
        })
    }

    fn scroll_pixels(&self) -> f64 {
        if self.markdown_shown_area().is_some() {
            f64::from(self.preview.markdown.scroll())
        } else {
            self.editor.active().map_or(0.0, |doc| {
                doc.scroll_line * f64::from(self.editor_line_height())
            })
        }
    }

    /// 滚轮测量：到达送出时刻时，在编辑区上送出一格向下的鼠标滚轮滚动；返回之后需要唤醒的时刻。
    ///
    /// 文件尚未读完时不送出：总行数未定，滚动会停在已读到的末尾。
    pub(in crate::app) fn bench_wheel_tick(&mut self, now: Instant) -> Option<Instant> {
        let (send, next) = self.frame.bench.wheel_due(now);
        let loading = self.editor.active().is_some_and(|doc| doc.is_pending());
        if send && !loading {
            let preview = self.markdown_shown_area();
            let text = preview.unwrap_or(self.layout.text);
            self.pointer.mouse = (text.x + text.w / 2.0, text.y + text.h / 2.0);
            let limit = if preview.is_some() {
                f64::from(self.preview.markdown.max_scroll())
            } else {
                self.max_scroll_line() * f64::from(self.editor_line_height())
            };
            self.frame
                .bench
                .wheel_sent(self.scroll_pixels(), self.wheel_step().1, limit);
            self.on_wheel(winit::event::MouseScrollDelta::LineDelta(0.0, -1.0));
            self.request_redraw();
        }
        if let Some(deadline) = self.frame.bench.wheel_deadline() {
            if now >= deadline {
                if self.frame.bench.on_wheel_frame(self.scroll_pixels(), None) {
                    self.closing.quit_requested = true;
                }
                return None;
            }
            return Some(deadline);
        }
        next
    }
}
