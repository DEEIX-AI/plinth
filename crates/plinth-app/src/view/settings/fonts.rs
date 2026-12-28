//! 字体链与本机、在线、已下载字体。应用前用同一句样文比较常规体和回退字形。

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect, find_installed_family, installed_fonts};

use super::super::*;
use super::widgets;
use crate::app::Focus;
use crate::app::settings::{FontFilter, FontTab, missing_count};
use crate::icons::Direction;
mod panel;
use crate::layout::{FontSubpageLayout, Setting, SettingsLayout, SettingsPart, settings_thumb};

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    _layout: &SettingsLayout,
    sub: &FontSubpageLayout,
) -> Option<Rect> {
    let chain = app.active_font_chain();
    let clip = sub.scroll_body;
    let mut hits = plinth_cpui::HitMap::new();
    let caret = frame.within(sub.body, |frame| {
        if !chain.is_empty() {
            draw_chain_section(app, frame, sub, &chain, &mut hits);
        }
        let caret = if let Some(state) = app.settings.font_subpage_mut() {
            let mut search = std::mem::take(&mut state.search);
            let mut sample = std::mem::take(&mut state.sample);
            let placeholder = state.default_sample();
            let caret = draw_inputs(
                app,
                frame,
                sub,
                &mut FontInputs {
                    search: &mut search,
                    sample: &mut sample,
                    placeholder,
                },
                &mut hits,
            );
            if let Some(state) = app.settings.font_subpage_mut() {
                state.search = search;
                state.sample = sample;
                state.mark_catalog_drawn();
            }
            caret
        } else {
            None
        };
        panel::bar(app, frame, sub);
        widgets::card_surface(frame, &app.palette, sub.catalog_card, sub.body);
        if let Some(state) = app.settings.font_subpage() {
            frame.within(clip, |frame| {
                draw_catalog_rows(app, frame, sub, state, clip, &mut hits)
            });
        }
        caret
    });
    if let Some(panel) = &sub.panel {
        // Keep only sample clear active behind the backdrop; clicks elsewhere outside the panel dismiss filters.
        hits.retain(|p| matches!(p, SettingsPart::FontSampleClear));
        hits.push_occlude(panel.rect);
        frame.within(sub.body, |frame| {
            panel::draw(app, frame, sub, panel, &mut hits)
        });
        app.hits.settings_parts.merge(hits);
        return None;
    }
    app.hits.settings_parts.merge(hits);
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
    caret
}

struct FontInputs<'a> {
    search: &'a mut TextField,
    sample: &'a mut TextField,
    placeholder: &'a str,
}

fn draw_inputs(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    inputs: &mut FontInputs<'_>,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) -> Option<Rect> {
    let caret = widgets::search_field(
        app,
        frame,
        inputs.search,
        widgets::SearchField {
            palette: &app.palette,
            rect: sub.search,
            placeholder: if sub.tab == FontTab::Online {
                t!("settings-font-online-search")
            } else {
                t!("settings-font-search-placeholder")
            },
            focused: app.focus == Focus::FontSearch,
            clear: sub.search_clear,
            trailing_limit: sub.search.right() - 8.,
        },
    );
    if sub.tab == FontTab::Online {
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
            sub.body,
        );
        caret
    } else {
        draw_sample_field(
            app,
            frame,
            sub,
            sub.body,
            inputs.sample,
            inputs.placeholder,
            hits,
        )
        .or(caret)
    }
}

fn draw_chain_section(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    chain: &[String],
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let p = &app.palette;
    let clip = sub.chain_card;
    let header = sub.chain_header;
    let title = truncate_end(
        frame,
        t!("settings-font-chain-order"),
        app.fonts.ui_small,
        (sub.reset_button.x - header.x - 12.).max(0.),
    );
    ui_text_small(
        frame,
        app,
        header.x + 2.,
        header,
        &title,
        p.text_muted,
        sub.body,
    );
    hits.merge(widgets::button_sized(
        app,
        frame,
        sub.reset_button,
        widgets::ButtonStyle {
            label: t!("settings-font-reset"),
            font_size: app.fonts.ui_small,
            role: ButtonRole::Normal,
            enabled: true,
            action: Some(SettingsPart::FontChainReset),
        },
        sub.body,
    ));
    widgets::card_surface(frame, p, clip, sub.body);
    let fonts = installed_fonts();
    let drag = app.font_chain_drag();
    for (i, (entry, layout)) in chain.iter().zip(&sub.chain_rows).enumerate() {
        let row = layout.row;
        if row.bottom() <= clip.y || row.y >= clip.bottom() {
            continue;
        }
        if i > 0 {
            let sep = Rect::new(
                row.x + SETTINGS_INSET,
                row.y,
                row.w - 2. * SETTINGS_INSET,
                1.,
            );
            frame.rect_clipped(sep, widgets::row_divider(p), 0., clip);
        }
        if drag.is_some_and(|(from, _)| from == i) {
            frame.rect_clipped(row.inset(3., 1.), p.accent.alpha(0.12), RADIUS_ROW, clip);
        }
        let font = find_installed_family(entry).and_then(|idx| fonts.get(idx));
        let x = row.x + SETTINGS_INSET;
        draw_family_label(
            app,
            frame,
            entry,
            font.is_some_and(|f| f.latin),
            LabelBox {
                x,
                row,
                max_w: (layout.remove.x - x - 6.).max(0.),
                clip,
            },
            widgets::title_color(p),
        );
        draw_chain_icon_btn(
            app,
            frame,
            layout.remove,
            true,
            clip,
            |frame, center, color, clip| {
                icons::close(frame, center, 7., color, clip);
            },
        );
        draw_chain_icon_btn(
            app,
            frame,
            layout.grip,
            chain.len() > 1,
            clip,
            |frame, center, color, clip| {
                icons::ui(
                    frame,
                    icons::UiIcon::GripVertical,
                    center,
                    14.0,
                    color,
                    clip,
                );
            },
        );
    }
    if let Some((from, (x, y))) = drag
        && let Some(to) = sub.drop_index(x, y)
        && from != to
    {
        let target = sub.chain_rows[to].row;
        let line_y = if to < from {
            target.y
        } else {
            target.bottom() - 2.
        };
        frame.rect_clipped(
            Rect::new(clip.x + 8., line_y, clip.w - 16., 2.),
            p.accent,
            1.,
            clip,
        );
    }
    if let Some(thumb) = settings_thumb(clip, sub.chain_offset, sub.chain_max_scroll) {
        frame.rounded(thumb, p.scrollbar, 2.);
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
        frame.rect_clipped(rect, p.tint_accent(TintTier::Soft), radius, clip);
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

use crate::font_library::size_label;

// 离线字样来自同一批已校验文件。只缓存单色覆盖率，按当前主题着色。
#[cfg(not(target_arch = "wasm32"))]
fn draw_specimen(frame: &mut Frame<'_>, index: usize, row: Rect, color: Color, clip: Rect) {
    use crate::font_library::specimens::{HEIGHT, WIDTH, mask};
    let Some(mask) = mask(index) else {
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

fn draw_online_row(
    app: &App,
    frame: &mut Frame<'_>,
    index: usize,
    row: Rect,
    clip: Rect,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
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
        let uses = app
            .settings
            .font_subpage()
            .into_iter()
            .flat_map(|state| state.online_tags(index));
        let detail = pkg
            .tags
            .iter()
            .take(3)
            .filter(|&&f| f != FontFilter::Proportional)
            .copied()
            .chain(uses.take(2))
            .map(|f| f.label())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let shown = truncate_end(frame, &detail, app.fonts.ui_small, bottom.w);
        ui_text_small(frame, app, left, bottom, &shown, p.text_muted, clip);
    }
    hits.merge(widgets::button_sized(
        app,
        frame,
        button,
        widgets::ButtonStyle {
            label: &label,
            font_size: app.fonts.ui_small,
            role: ButtonRole::Normal,
            enabled: progress.is_none(),
            action: Some(SettingsPart::FontPackageAction(index)),
        },
        clip,
    ));
}

fn draw_catalog_rows(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    state: &crate::app::settings::FontSubpageState,
    clip: Rect,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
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
            hits.merge(widgets::button_sized(
                app,
                frame,
                button,
                widgets::ButtonStyle {
                    label: t!("settings-font-browse"),
                    font_size: app.fonts.ui_small,
                    role: ButtonRole::Normal,
                    enabled: true,
                    action: Some(SettingsPart::FontTab(FontTab::Online)),
                },
                clip,
            ));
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

    let installed = &state.installed;
    for &(installed_idx, row) in &sub.catalog_rows {
        if row.bottom() < clip.y || row.y > clip.bottom() {
            continue;
        }
        if sub.tab == FontTab::Online {
            draw_online_row(app, frame, installed_idx, row, clip, hits);
            continue;
        }
        let Some(family) = installed.get(installed_idx) else {
            continue;
        };
        let row = if sub.tab == FontTab::Downloaded {
            let delete = FontSubpageLayout::package_button(row);
            hits.merge(widgets::button_sized(
                app,
                frame,
                delete,
                widgets::ButtonStyle {
                    label: t!("settings-font-delete"),
                    font_size: app.fonts.ui_small,
                    role: ButtonRole::Destructive,
                    enabled: state.refresh_request.is_none(),
                    action: Some(SettingsPart::FontPackageAction(installed_idx)),
                },
                clip,
            ));
            Rect::new(row.x, row.y, delete.x - row.x - 4.0, row.h)
        } else {
            row
        };
        let rank = app.active_font_chain_position(&family.name);
        let hovered = !state.show_filters && widgets::hovered_rect(app, row, clip, None);
        if hovered {
            frame.rect_clipped(row, p.hover_fill(), p.control_radius, clip);
        } else if rank.is_some() {
            frame.rect_clipped(row, p.tint_accent(TintTier::Subtle), p.control_radius, clip);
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
        if !state.show_charset()
            && let missing = missing_count(family, sample)
            && missing > 0
        {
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
        let role = match sub.setting {
            Setting::UiFont => FontKind::Ui,
            Setting::HeadingFont => FontKind::Heading,
            Setting::BodyFont => FontKind::Body,
            Setting::TerminalFont => FontKind::Terminal,
            _ => FontKind::Mono,
        };
        frame.preview_family(
            &family.name,
            role,
            size,
            area.x,
            baseline,
            sample,
            p.text,
            widgets::desc_color(p),
            area.intersect(clip),
        );
        if state.show_charset() {
            for (line, text) in crate::app::settings::FontSubpageState::CHARSET
                .iter()
                .enumerate()
            {
                let r = Rect::new(
                    specimen.x,
                    specimen.bottom() + 18. * line as f32,
                    specimen.w,
                    18.,
                );
                if r.bottom() <= clip.y || r.y >= clip.bottom() {
                    continue;
                }
                let width = frame.measure_family(&family.name, app.fonts.ui_small, text);
                let size = app.fonts.ui_small * (r.w / width.max(1.)).min(1.);
                let metrics = frame.metrics(FontKind::Ui, size);
                let baseline = baseline_in(r, metrics.ascent, metrics.descent);
                frame.preview_family(
                    &family.name,
                    role,
                    size,
                    r.x,
                    baseline,
                    text,
                    p.text,
                    widgets::desc_color(p),
                    r.intersect(clip),
                );
            }
        }
    }
}

fn draw_sample_field(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    clip: Rect,
    field: &mut TextField,
    placeholder: &str,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) -> Option<Rect> {
    let p = &app.palette;
    let r = sub.sample;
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
        hits.merge(widgets::close_button(
            app,
            frame,
            clear,
            8.0,
            clip,
            None,
            Some(SettingsPart::FontSampleClear),
        ));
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
    fields::draw_bar_field(app, frame, rect, field, placeholder, focused)
}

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
    if direction.is_some() || active || hovered {
        frame.rect_clipped(rect, colors.background, RADIUS_ROW, clip);
    }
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

struct LabelBox {
    x: f32,
    row: Rect,
    max_w: f32,
    clip: Rect,
}

fn draw_family_label(
    app: &App,
    frame: &mut Frame<'_>,
    family: &str,
    use_family_font: bool,
    bounds: LabelBox,
    color: Color,
) -> f32 {
    let LabelBox {
        x,
        row,
        max_w,
        clip,
    } = bounds;
    let label = family;
    let shown = if label.contains(['/', '\\']) {
        ellipsize(frame, label, app.fonts.ui, max_w)
    } else {
        truncate_end(frame, label, app.fonts.ui, max_w)
    };
    if use_family_font {
        let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
        let y = baseline_in(row, metrics.ascent, metrics.descent);
        frame.text_family(
            family,
            app.fonts.ui,
            x,
            y,
            &shown,
            color,
            clip.intersect(Rect::new(x, row.y, max_w, row.h)),
        )
    } else {
        ui_text(frame, app, x, row, &shown, color, clip)
    }
}
