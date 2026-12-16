//! 字体链与本机、在线、已下载字体。应用前用同一句样文比较常规体和回退字形。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect, find_installed_family, installed_fonts};

use super::super::*;
use super::widgets;
use crate::app::Focus;
use crate::app::settings::{FontFilter, FontTab, missing_count};
use crate::icons::Direction;
use crate::layout::{FontSubpageLayout, Setting, SettingsLayout, settings_thumb};

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    _layout: &SettingsLayout,
    sub: &FontSubpageLayout,
) -> Option<Rect> {
    let chain = app.active_font_chain();
    let clip = sub.scroll_body;
    let caret = frame.within(sub.body, |frame| {
        draw_chain_summary(app, frame, sub, &chain);
        let caret = draw_catalog_section(app, frame, sub, sub.body);
        frame.within(clip, |frame| {
            if !sub.chain_rows.is_empty() {
                draw_chain_section(app, frame, sub, &chain, clip);
            }
            if let Some(state) = app.settings.font_subpage() {
                draw_catalog_rows(app, frame, sub, state, clip);
            }
        });
        caret
    });

    let thumb = settings_thumb(clip, app.settings.scroll, sub.max_scroll());
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        sub.setting.scroll_key(),
        app.settings.scroll,
        thumb.map(|_| clip),
    );
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }
    caret.filter(|r| r.bottom() >= sub.body.y && r.y <= sub.body.bottom())
}

fn draw_chain_summary(app: &App, frame: &mut Frame<'_>, sub: &FontSubpageLayout, chain: &[String]) {
    let p = &app.palette;
    let rect = sub.chain_summary;
    let clip = sub.body;
    let left = rect.x + 6.0;
    if chain.is_empty() {
        let hint = truncate_end(
            frame,
            match sub.tab {
                FontTab::Online => t!("settings-font-online-summary"),
                FontTab::Downloaded => t!("settings-font-downloaded-summary"),
                FontTab::Local => t!("settings-font-chain-empty"),
            },
            app.fonts.ui_small,
            rect.w - 12.0,
        );
        ui_text_small(frame, app, left, rect, &hint, p.text_muted, clip);
        return;
    }
    let expanded = !sub.chain_rows.is_empty();
    let hovered = widgets::hovered_rect(app, rect, clip, None);
    let colors = p.controls().ghost.resolve(true, hovered, false);
    frame.rect_clipped(rect, colors.background, RADIUS_ROW, clip);
    let action = if expanded {
        t!("settings-font-chain-collapse")
    } else {
        t!("settings-font-chain-manage")
    };
    let right = rect.right() - 22.0 - frame.measure(FontKind::Ui, app.fonts.ui_small, action);
    let caption = t!("settings-font-chain-count", count = chain.len().to_string());
    let x = ui_text_small(frame, app, left, rect, &caption, p.text_muted, clip) + 10.0;
    let joined = chain.join("  →  ");
    let summary = truncate_end(
        frame,
        &joined,
        app.fonts.ui_small,
        (right - x - 12.0).max(0.0),
    );
    ui_text_small(frame, app, x, rect, &summary, colors.foreground, clip);
    ui_text_small(frame, app, right, rect, action, colors.foreground, clip);
    icons::chevron(
        frame,
        (rect.right() - 10.0, center(rect).1),
        6.0,
        if expanded {
            Direction::Up
        } else {
            Direction::Down
        },
        colors.foreground,
        clip,
    );
}

fn draw_chain_section(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    chain: &[String],
    clip: Rect,
) {
    let p = &app.palette;
    frame.rect_clipped(sub.chain_card, widgets::canvas_bg(p), 0.0, clip);
    let divider = widgets::row_divider(p);
    for &sep in &sub.chain_separators {
        frame.rect_clipped(sep, divider, 0.0, clip);
    }

    if sub.chain_preview.bottom() >= clip.y && sub.chain_preview.y <= clip.bottom() {
        let (kind, size, bold) = match sub.setting {
            Setting::UiFont => (FontKind::Ui, 14.0, false),
            Setting::BodyFont => (FontKind::Body, 14.5, false),
            Setting::HeadingFont => (FontKind::Heading, 16.0, true),
            _ => (FontKind::Mono, 13.0, false),
        };
        let Some(state) = app.settings.font_subpage() else {
            return;
        };
        let sample = state.specimen();
        let preview_room =
            (sub.reset_button.x - 12.0 - (sub.chain_preview.x + SETTINGS_INSET)).max(0.0);
        let specimen_rect = Rect::new(
            sub.chain_preview.x + SETTINGS_INSET,
            sub.chain_preview.y,
            preview_room,
            sub.chain_preview.h,
        );
        let metrics = frame.metrics(kind, size);
        let baseline = baseline_in(specimen_rect, metrics.ascent, metrics.descent);
        let shown = ellipsize(frame, sample, size, specimen_rect.w);
        frame.text_faux(
            kind,
            Faux {
                bold,
                italic: false,
                weight: None,
            },
            size,
            specimen_rect.x,
            baseline,
            &shown,
            widgets::title_color(p),
            specimen_rect.intersect(clip),
        );

        widgets::button_sized(
            app,
            frame,
            sub.reset_button,
            t!("settings-font-reset"),
            app.fonts.ui_small,
            ButtonRole::Normal,
            true,
            clip,
        );
    }

    let len = chain.len();
    for (i, (entry, row_layout)) in chain.iter().zip(&sub.chain_rows).enumerate() {
        let row = row_layout.row;
        if row.bottom() < clip.y || row.y > clip.bottom() {
            continue;
        }
        let rank_label = format!("#{}", i + 1);
        let rank_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &rank_label) + 12.0;
        let rank_rect = Rect::new(
            row.x + SETTINGS_INSET,
            row.y + (row.h - 20.0) / 2.0,
            rank_w,
            20.0,
        );
        draw_rank_pill(app, frame, rank_rect, &rank_label, i == 0, clip);

        draw_chain_icon_btn(
            app,
            frame,
            row_layout.up,
            i > 0,
            clip,
            |frame, center, color, clip| {
                icons::chevron(frame, center, 6.0, Direction::Up, color, clip);
            },
        );
        draw_chain_icon_btn(
            app,
            frame,
            row_layout.down,
            i + 1 < len,
            clip,
            |frame, center, color, clip| {
                icons::chevron(frame, center, 6.0, Direction::Down, color, clip);
            },
        );
        draw_chain_icon_btn(
            app,
            frame,
            row_layout.remove,
            true,
            clip,
            |frame, center, color, clip| {
                icons::close(frame, center, 6.0, color, clip);
            },
        );

        let name_x = rank_rect.right() + 10.0;
        let name_room = (row_layout.up.x - 10.0 - name_x).max(0.0);
        let installed = installed_fonts();
        let latin_name = find_installed_family(entry)
            .and_then(|idx| installed.get(idx))
            .is_none_or(|fam| fam.latin);
        draw_family_label(
            app,
            frame,
            entry,
            latin_name,
            name_x,
            row,
            name_room,
            widgets::title_color(p),
            clip,
        );
    }
}

fn draw_rank_pill(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    primary: bool,
    clip: Rect,
) {
    let p = &app.palette;
    let radius = rect.h / 2.0;
    if primary {
        frame.rect_clipped(
            rect,
            p.accent.alpha(if p.dark { 0.18 } else { 0.11 }),
            radius,
            clip,
        );
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
        frame.stroke(&outline, 1.0, p.accent.alpha(0.38), clip);
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
        let x = rect.x + ((rect.w - w) / 2.0).max(0.0);
        ui_text_small(frame, app, x, rect, label, p.accent, clip);
    } else {
        widgets::badge(app, frame, rect, label, widgets::BadgeTone::Neutral, clip);
    }
}

fn draw_chain_icon_btn(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    enabled: bool,
    clip: Rect,
    icon: impl FnOnce(&mut Frame<'_>, (f32, f32), Color, Rect),
) {
    let p = &app.palette;
    let hovered = enabled && widgets::hovered_rect(app, rect, clip, None);
    if hovered {
        frame.rect_clipped(rect, p.hover_fill(), RADIUS_ROW, clip);
    }
    let color = if !enabled {
        p.text_dim.alpha(p.text_dim.a * 0.35)
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    icon(frame, center(rect), color, clip);
}

fn draw_catalog_section(
    app: &mut App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    widgets::card_surface(frame, p, sub.catalog_card, clip);

    let caret = if sub.empty_library {
        None
    } else {
        let search_focused = app.focus == Focus::FontSearch;
        let mut search_field = std::mem::take(&mut app.settings.font_subpage_mut()?.search);
        let caret = widgets::search_field(
            app,
            frame,
            &mut search_field,
            widgets::SearchField {
                palette: &app.palette,
                rect: sub.search,
                placeholder: if sub.tab == FontTab::Online {
                    t!("settings-font-online-search")
                } else {
                    t!("settings-font-search-placeholder")
                },
                focused: search_focused,
                clear: sub.search_clear,
                trailing_limit: sub.search.right() - 8.0,
            },
        );
        app.settings.font_subpage_mut()?.search = search_field;
        let sample_caret = if sub.tab == FontTab::Online {
            let hint = truncate_end(
                frame,
                t!("settings-font-online-hint"),
                app.fonts.ui_small,
                sub.sample.w,
            );
            ui_text_small(
                frame,
                app,
                sub.sample.x,
                sub.sample,
                &hint,
                app.palette.text_muted,
                clip,
            );
            None
        } else {
            draw_sample_field(app, frame, sub, clip)
        };
        sample_caret.or(caret)
    };
    let state = app.settings.font_subpage()?;
    draw_catalog_controls(app, frame, sub, state, clip);
    frame.rect_clipped(
        sub.catalog_toolbar_sep,
        widgets::row_divider(&app.palette),
        0.0,
        clip,
    );
    caret
}

fn draw_catalog_controls(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    state: &crate::app::settings::FontSubpageState,
    clip: Rect,
) {
    let p = &app.palette;
    let filters = &state.filters;
    if !sub.tab_rects.is_empty() {
        let labels = [
            t!("settings-font-local"),
            t!("settings-font-online"),
            t!("settings-font-mine"),
        ];
        widgets::segmented_pills(
            app,
            frame,
            sub.tab_track,
            &sub.tab_rects,
            &labels,
            state.tab as usize,
            None,
            None,
            clip,
        );
        let busy = app.link.shared.font_library.borrow().importing;
        widgets::button_sized(
            app,
            frame,
            sub.import,
            if busy {
                t!("settings-font-importing")
            } else {
                t!("settings-font-import")
            },
            app.fonts.ui_small,
            ButtonRole::Normal,
            !busy,
            clip,
        );
    }
    if let (Some(rect), Some(message)) = (
        sub.custom_error_rect,
        state
            .custom_error
            .as_deref()
            .or(state.import_note.as_deref()),
    ) {
        let shown = ellipsize(frame, message, app.fonts.ui_small, rect.w);
        ui_text_small(
            frame,
            app,
            rect.x,
            rect,
            &shown,
            if state.custom_error.is_some() {
                p.error
            } else {
                p.text_muted
            },
            clip,
        );
    }
    if sub.empty_library {
        return;
    }
    let mut label = t!("settings-font-filters").to_owned();
    if !filters.is_empty() {
        label.push_str(&format!("  {}", filters.len()));
    }
    draw_filter(
        app,
        frame,
        sub.filter_toggle,
        &label,
        state.show_filters || !filters.is_empty(),
        Some(if state.show_filters {
            Direction::Up
        } else {
            Direction::Down
        }),
        clip,
    );
    for &(facet, rect) in &sub.facet_rects {
        let selection = filters.selected(facet);
        let expanded = app.font_facet_open(facet);
        let label = selection.map_or_else(|| facet.label(), FontFilter::label);
        draw_filter(
            app,
            frame,
            rect,
            label,
            selection.is_some() || expanded,
            Some(if expanded {
                Direction::Up
            } else {
                Direction::Down
            }),
            clip,
        );
    }
    for &(filter, rect) in &sub.filter_rects {
        draw_filter(
            app,
            frame,
            rect,
            filter.label(),
            filters.active(filter),
            None,
            clip,
        );
    }
    let count = t!(
        "settings-font-results",
        count = sub.catalog_rows.len().to_string()
    );
    ui_text_small(
        frame,
        app,
        sub.count.x,
        sub.count,
        &count,
        p.text_muted,
        clip,
    );
    if sub.tab == FontTab::Local {
        let hover = widgets::hovered_rect(app, sub.refresh, clip, None);
        let colors = p.controls().ghost.resolve(true, hover, false);
        frame.rect_clipped(sub.refresh, colors.background, RADIUS_ROW, clip);
        icons::refresh(frame, center(sub.refresh), colors.foreground, clip);
    }
}

fn size_label(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
}

// 离线字样来自同一批已校验文件。只缓存单色覆盖率，按当前主题着色。
#[cfg(not(target_arch = "wasm32"))]
fn draw_specimen(frame: &mut Frame<'_>, index: usize, row: Rect, color: Color, clip: Rect) {
    static SAMPLES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    const WIDTH: usize = 80;
    const HEIGHT: usize = 48;
    let samples = SAMPLES.get_or_init(|| {
        plinth_preview::image::decode_bytes(include_bytes!("../../font_library/specimens.png"))
            .ok()
            .filter(|p| {
                p.width as usize == WIDTH
                    && p.height as usize == crate::font_library::PACKAGES.len() * HEIGHT
            })
            .map(|p| {
                p.rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pixel| pixel[0])
                    .collect()
            })
            .unwrap_or_default()
    });
    let Some(mask) = samples.get(index * WIDTH * HEIGHT..(index + 1) * WIDTH * HEIGHT) else {
        return;
    };
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let rgb = [channel(color.r), channel(color.g), channel(color.b)];
    let mut rgba = [0u8; WIDTH * HEIGHT * 4];
    for (pixel, &coverage) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(mask) {
        pixel[..3].copy_from_slice(&rgb);
        pixel[3] = (f32::from(coverage) * color.a).round() as u8;
    }
    let rect = Rect::new(row.x + SETTINGS_INSET, center(row).1 - 15., 50., 30.);
    frame.pixels_scaled(rect, WIDTH as u32, HEIGHT as u32, &rgba, clip);
}

fn draw_online_row(app: &App, frame: &mut Frame<'_>, index: usize, row: Rect, clip: Rect) {
    use crate::font_library::{Failure, PACKAGES, Status};
    let Some(pkg) = PACKAGES.get(index) else {
        return;
    };
    let p = &app.palette;
    let button = FontSubpageLayout::package_button(row);
    let installed = find_installed_family(pkg.family).is_some();
    let selected = installed && app.active_font_chain_position(pkg.family).is_some();
    let library = app.link.shared.font_library.borrow();
    let status = library.transfers.get(&index);
    let mut failure = None;
    let mut progress = None;
    let label = match status {
        Some(Status::Progress(percent)) => {
            progress = Some(*percent);
            if *percent == 99 {
                t!("settings-font-preparing").to_string()
            } else {
                format!("{percent}%")
            }
        }
        Some(Status::Failed(err)) => {
            failure = Some(match err {
                Failure::Network => t!("settings-font-failure-network"),
                Failure::Integrity => t!("settings-font-failure-integrity"),
                Failure::Archive => t!("settings-font-failure-archive"),
                Failure::Disk => t!("settings-font-failure-disk"),
                Failure::Unsupported => t!("settings-font-failure-format"),
            });
            t!("settings-font-retry").to_string()
        }
        None if selected => t!("settings-font-unuse").to_string(),
        None if installed => t!("settings-font-use").to_string(),
        None => t!("settings-font-download").to_string(),
    };
    let status_text = if library.installed.contains_key(&index) {
        t!("settings-font-downloaded").to_owned()
    } else if installed && library.imported.contains_key(pkg.family) {
        t!("settings-font-imported").to_owned()
    } else if installed {
        t!("settings-font-here").to_owned()
    } else {
        size_label(pkg.source.bytes)
    };
    let left = row.x + SETTINGS_INSET + 68.;
    let top = Rect::new(left, row.y + 9.0, (button.x - left - 12.0).max(0.0), 24.0);
    let bottom = Rect::new(left, row.y + 35.0, top.w, 22.0);
    let status_x = top.right() - frame.measure(FontKind::Ui, app.fonts.ui_small, &status_text);
    if installed && widgets::hovered_rect(app, row, clip, None) {
        frame.rect_clipped(row, p.hover_fill(), RADIUS_ROW, clip);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let tile = Rect::new(row.x + SETTINGS_INSET, center(row).1 - 23., 50., 46.);
        frame.rect_clipped(
            tile,
            if selected {
                p.accent.alpha(0.12)
            } else {
                p.text.alpha(0.045)
            },
            8.,
            clip,
        );
        draw_specimen(frame, index, row, widgets::title_color(p), clip);
    }
    let name = if plinth_i18n::locale() == plinth_i18n::Locale::ZhCn {
        pkg.label
    } else {
        pkg.family
    };
    let title = truncate_end(frame, name, app.fonts.ui, (status_x - left - 8.0).max(0.0));
    let end = ui_text(frame, app, left, top, &title, widgets::title_color(p), clip);
    if name != pkg.family && status_x - end > 70.0 {
        let alias = truncate_end(frame, pkg.family, app.fonts.ui_small, status_x - end - 14.0);
        ui_text_small(frame, app, end + 6.0, top, &alias, p.text_muted, clip);
    }
    ui_text_small(frame, app, status_x, top, &status_text, p.text_muted, clip);
    if let Some(percent) = progress {
        let track = Rect::new(left, center(bottom).1 - 2.0, bottom.w, 4.0);
        frame.rect_clipped(track, widgets::row_divider(p), 2.0, clip);
        frame.rect_clipped(
            Rect::new(left, track.y, track.w * f32::from(percent) / 100., track.h),
            p.accent,
            2.,
            clip,
        );
    } else if let Some(reason) = failure {
        let message = truncate_end(frame, reason, app.fonts.ui_small, bottom.w);
        ui_text_small(frame, app, left, bottom, &message, p.error, clip);
    } else {
        let uses = pkg.uses();
        let detail = pkg
            .tags
            .iter()
            .take(3)
            .filter(|&&f| f != FontFilter::Proportional)
            .chain(uses.iter().take(2))
            .map(|f| f.label())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let shown = truncate_end(frame, &detail, app.fonts.ui_small, bottom.w);
        ui_text_small(frame, app, left, bottom, &shown, p.text_muted, clip);
    }
    widgets::button_sized(
        app,
        frame,
        button,
        &label,
        app.fonts.ui_small,
        ButtonRole::Normal,
        progress.is_none(),
        clip,
    );
}

fn draw_catalog_rows(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    state: &crate::app::settings::FontSubpageState,
    clip: Rect,
) {
    let p = &app.palette;
    let divider = widgets::row_divider(p);
    for &sep in &sub.catalog_separators {
        frame.rect_clipped(sep, divider, 0.0, clip);
    }

    if sub.catalog_rows.is_empty() {
        let empty = sub.empty_row;
        let msg = truncate_end(
            frame,
            match sub.tab {
                FontTab::Online => t!("settings-font-online-empty"),
                FontTab::Downloaded if sub.empty_library => {
                    t!("settings-font-download-empty")
                }
                _ => t!("settings-font-catalog-empty"),
            },
            app.fonts.ui_small,
            empty.w,
        );
        if let Some(button) = sub.browse {
            widgets::button_sized(
                app,
                frame,
                button,
                t!("settings-font-browse"),
                app.fonts.ui_small,
                ButtonRole::Normal,
                true,
                clip,
            );
        }
        let width = frame.measure(FontKind::Ui, app.fonts.ui_small, &msg);
        ui_text_small(
            frame,
            app,
            empty.x + (empty.w - width).max(0.) / 2.,
            empty,
            &msg,
            widgets::desc_color(p),
            clip,
        );
        return;
    }

    let installed = installed_fonts();
    for &(installed_idx, row) in &sub.catalog_rows {
        if row.bottom() < clip.y || row.y > clip.bottom() {
            continue;
        }
        if sub.tab == FontTab::Online {
            draw_online_row(app, frame, installed_idx, row, clip);
            continue;
        }
        let Some(family) = installed.get(installed_idx) else {
            continue;
        };
        let row = if sub.tab == FontTab::Downloaded {
            let delete = FontSubpageLayout::package_button(row);
            widgets::button_sized(
                app,
                frame,
                delete,
                t!("settings-font-delete"),
                app.fonts.ui_small,
                ButtonRole::Destructive,
                true,
                clip,
            );
            Rect::new(row.x, row.y, delete.x - row.x - 4.0, row.h)
        } else {
            row
        };
        let rank = app.active_font_chain_position(&family.name);
        let hovered = widgets::hovered_rect(app, row, clip, None);
        if hovered {
            frame.rect_clipped(row, p.hover_fill(), RADIUS_ROW, clip);
        } else if rank.is_some() {
            frame.rect_clipped(
                row,
                p.accent.alpha(if p.dark { 0.12 } else { 0.07 }),
                RADIUS_ROW,
                clip,
            );
        }

        let title = Rect::new(
            row.x + SETTINGS_INSET,
            row.y + 5.0,
            row.w - SETTINGS_INSET * 2.0,
            24.0,
        );
        let specimen = Rect::new(title.x, title.bottom(), title.w, 31.0);
        let mut left = title.x;
        if let Some(pos) = rank {
            let label = format!("#{}", pos + 1);
            let pill_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &label) + 12.0;
            let pill = Rect::new(left, title.y + 2.0, pill_w, 20.0);
            draw_rank_pill(app, frame, pill, &label, pos == 0, clip);
            left = pill.right() + 8.0;
        }
        let mut right = title.right();
        let sample = state.specimen();
        let missing = missing_count(family, sample);
        if missing > 0 && !state.sample.text().is_empty() {
            let label = t!("settings-font-missing", count = missing.to_string());
            let width = frame.measure(FontKind::Ui, app.fonts.ui_small, &label);
            right -= width;
            ui_text_small(frame, app, right, title, &label, p.text_muted, clip);
            right -= 10.0;
        }
        let style = state
            .profiles
            .get(installed_idx)
            .and_then(|profile| profile.style());
        let origin = (sub.tab == FontTab::Downloaded).then(|| {
            if app
                .link
                .shared
                .font_library
                .borrow()
                .imported
                .contains_key(&family.name)
            {
                t!("settings-font-imported")
            } else {
                t!("settings-font-downloaded")
            }
        });
        for tag in [
            origin,
            style.map(FontFilter::label),
            family.monospace.then(|| t!("settings-font-tag-mono")),
            family.serif.then(|| t!("settings-font-tag-serif")),
        ]
        .into_iter()
        .flatten()
        {
            let w = frame.measure(FontKind::Ui, app.fonts.ui_small, tag) + 12.0;
            if right - left < w + 134.0 {
                break;
            }
            let badge = Rect::new(right - w, title.y + 2.0, w, 20.0);
            widgets::badge(app, frame, badge, tag, widgets::BadgeTone::Neutral, clip);
            right = badge.x - 6.0;
        }

        let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
        let (name, alias) = match family.localized_name.as_deref() {
            Some(loc) if zh => (loc, Some(family.name.as_str())),
            other => (family.name.as_str(), other),
        };
        let shown = truncate_end(frame, name, app.fonts.ui, (right - left - 4.0).max(0.0));
        let end = ui_text(
            frame,
            app,
            left,
            title,
            &shown,
            widgets::title_color(p),
            clip,
        );
        if let Some(alias) = alias
            && right - end > 76.0
        {
            let alt = truncate_end(frame, alias, app.fonts.ui_small, right - end - 12.0);
            ui_text_small(frame, app, end + 8.0, title, &alt, p.text_muted, clip);
        }

        let size = app.fonts.ui + 3.0;
        let metrics = frame.metrics(FontKind::Ui, size);
        let baseline = baseline_in(specimen, metrics.ascent, metrics.descent);
        // 始终为操作图标保留空间，悬停时样文字宽不变。
        let area = Rect::new(
            specimen.x,
            specimen.y,
            (specimen.w - 26.0).max(0.0),
            specimen.h,
        );
        let point = (specimen.right() - 8.0, center(specimen).1);
        let ink = if hovered {
            p.text
        } else if rank.is_some() {
            p.accent
        } else {
            p.text_muted
        };
        match (rank, hovered) {
            (Some(_), true) => icons::close(frame, point, 8.0, ink, clip),
            (Some(_), false) => icons::check(frame, point, 4.5, ink, clip),
            (None, _) => icons::plus(frame, point, 9.0, ink, clip),
        }
        frame.text_family_with_fallback(
            &family.name,
            size,
            area.x,
            baseline,
            sample,
            p.text,
            widgets::desc_color(p),
            area.intersect(clip),
        );
    }
}

fn draw_sample_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    let r = sub.sample;
    let state = app.settings.font_subpage_mut()?;
    let placeholder = state.default_sample();
    let mut field = std::mem::take(&mut state.sample);
    let focused = app.focus == Focus::FontSample;
    let hovered = widgets::hovered_rect(app, r, clip, None);
    frame.rect_clipped(r, widgets::pill_bg(p, hovered), RADIUS_ROW, clip);
    if focused {
        let outline = icons::rounded_outline(r.x, r.y, r.w, r.h, RADIUS_ROW);
        frame.stroke(&outline, 1.0, p.accent, clip);
    }
    let start = ui_text_small(
        frame,
        app,
        r.x + 10.0,
        r,
        t!("settings-font-sample-label"),
        p.text_muted,
        clip,
    ) + 12.0;
    let mut end = r.right() - 10.0;
    if let Some(clear) = sub.sample_clear {
        widgets::close_button(app, frame, clear, 8.0, clip, None);
        end = clear.x - 4.0;
    } else if !focused {
        let hint = t!("settings-font-sample-hint");
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, hint);
        if end - start - w > frame.measure(FontKind::Ui, app.fonts.ui, placeholder) + 14.0 {
            ui_text_small(frame, app, end - w, r, hint, widgets::desc_color(p), clip);
            end -= w + 10.0;
        }
    }
    let rect = Rect::new(start, r.y, (end - start).max(0.0), r.h);
    let caret = fields::draw_bar_field(app, frame, rect, &mut field, placeholder, focused);
    app.settings.font_subpage_mut()?.sample = field;
    caret
}

#[allow(clippy::too_many_arguments)]
fn draw_filter(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    direction: Option<Direction>,
    clip: Rect,
) {
    let hovered = widgets::hovered_rect(app, rect, clip, None);
    let colors = app
        .palette
        .controls()
        .filter_button(active)
        .resolve(true, hovered, false);
    frame.rect_clipped(rect, colors.background, RADIUS_ROW, clip);
    let trailing = if direction.is_some() { 18.0 } else { 8.0 };
    let room = (rect.w - trailing - 6.0).max(0.0);
    let shown = truncate_end(frame, label, app.fonts.ui_small, room);
    let x = rect.x
        + 6.0
        + ((room - frame.measure(FontKind::Ui, app.fonts.ui_small, &shown)) / 2.0).max(0.0);
    ui_text_small(
        frame,
        app,
        x,
        rect,
        &shown,
        colors.foreground,
        rect.intersect(clip),
    );
    if let Some(dir) = direction {
        icons::chevron(
            frame,
            (rect.right() - 11.0, center(rect).1),
            6.0,
            dir,
            colors.foreground,
            clip,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_family_label(
    app: &App,
    frame: &mut Frame<'_>,
    family: &str,
    use_family_font: bool,
    x: f32,
    row: Rect,
    max_w: f32,
    color: Color,
    clip: Rect,
) -> f32 {
    let label = family;
    let shown = if label.contains(['/', '\\']) {
        ellipsize(frame, label, app.fonts.ui, max_w)
    } else {
        truncate_end(frame, label, app.fonts.ui, max_w)
    };
    if use_family_font {
        let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
        let y = baseline_in(row, metrics.ascent, metrics.descent);
        frame.text_family(family, app.fonts.ui, x, y, &shown, color, clip)
    } else {
        ui_text(frame, app, x, row, &shown, color, clip)
    }
}
