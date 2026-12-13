//! 主题工作室顶部吸顶「双栏应用 UI + 文档解剖预览」卡片及 Token 悬停实时定位高亮。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect};
use plinth_theme::Rgba;

const WHITE: Rgba = Rgba::hex(0xFFFFFF);

use super::super::*;
use super::widgets;
use crate::app::settings::theme_studio::StudioSpotlight;
use crate::app::settings::theme_studio::meta::spotlight_label;

/// 绘制顶部双栏实时解剖预览（左栏整窗 UI 缩略图，右栏 Markdown + 代码缩略图，叠加悬停焦点定位）。
pub(super) fn draw_preview_banner(app: &App, frame: &mut Frame<'_>, card: Rect, clip: Rect) {
    if card.bottom() < clip.y || card.y > clip.bottom() {
        return;
    }
    let Some(studio) = app.settings.theme_studio() else {
        return;
    };
    let theme = studio
        .preview_theme
        .as_deref()
        .unwrap_or(app.active_theme.as_ref());
    let Some(variant) = theme.variant(studio.draft.dark) else {
        widgets::card_surface(frame, &app.palette, card, clip);
        return;
    };
    let p = &variant.palette;
    let c = &variant.colors;
    let s = &variant.style;
    let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;

    let hover_part = match app.settings.hover {
        Some(SettingsPart::ThemeStudio(tp)) => Some(tp),
        _ => None,
    };
    let spot = studio.active_spotlight(hover_part);
    let mut highlight_rects: Vec<Rect> = Vec::new();

    // 卡片底框（`frame_bg` 作为最外层窗口框架底色演示）
    frame.rect_clipped(card, p.frame_bg, SETTINGS_CARD_RADIUS, clip);
    let card_outline = icons::rounded_outline(card.x, card.y, card.w, card.h, SETTINGS_CARD_RADIUS);
    frame.stroke(&card_outline, 1.0, p.border, clip);
    if spot == Some(StudioSpotlight::Frame) {
        highlight_rects.push(card.inset(1.0, 1.0));
    }

    // =========================================================================
    // 左半区：应用整窗 UI 微缩模型 (~46% 宽度)
    // =========================================================================
    let inner_card = card.inset(5.0, 5.0);
    let ui_w = (inner_card.w * 0.45).round();
    let ui_win = Rect::new(inner_card.x, inner_card.y, ui_w, inner_card.h);
    let doc_x = ui_win.right() + 8.0;
    let doc_win = Rect::new(
        doc_x,
        inner_card.y,
        (inner_card.right() - doc_x).max(0.0),
        inner_card.h,
    );

    frame.rect_clipped(ui_win, p.frame_bg, 6.0, clip);
    let ui_outline = icons::rounded_outline(ui_win.x, ui_win.y, ui_win.w, ui_win.h, 6.0);
    frame.stroke(&ui_outline, 1.0, p.group_border, clip);

    // 1. 顶栏 & 标签栏 (`top_bar_bg`, `tab_fill`, `tab_divider`, `tinted_tab`)
    let top_bar = Rect::new(
        ui_win.x + 1.0,
        ui_win.y + 1.0,
        (ui_win.w - 2.0).max(0.0),
        22.0,
    );
    frame.rect_corners(top_bar, p.top_bar_bg, [5.0, 5.0, 0.0, 0.0], clip);
    frame.rect_clipped(
        Rect::new(top_bar.x, top_bar.bottom(), top_bar.w, 1.0),
        p.group_border,
        0.0,
        clip,
    );
    if spot == Some(StudioSpotlight::TopBar) {
        highlight_rects.push(top_bar);
    }

    // 窗口三色灯示意点
    for (i, col) in [p.error, p.warning, p.git_added].iter().enumerate() {
        frame.rect_clipped(
            Rect::new(top_bar.x + 6.0 + i as f32 * 8.0, top_bar.y + 8.0, 5.0, 5.0),
            col.alpha(0.85),
            2.5,
            clip,
        );
    }
    let tab1 = Rect::new(top_bar.x + 34.0, top_bar.y + 3.0, 52.0, 16.0);
    let tinted_tab = studio.draft.tinted_tab.unwrap_or(true);
    let tab_fill = if tinted_tab {
        p.accent
            .alpha(if p.dark { 0.22 } else { 0.14 })
            .over(p.tab_fill)
    } else {
        p.tab_fill
    };
    frame.rect_clipped(tab1, tab_fill, 4.0, clip);
    if tinted_tab {
        frame.rect_clipped(
            Rect::new(tab1.x + 4.0, tab1.bottom() - 2.0, tab1.w - 8.0, 1.5),
            p.accent,
            0.5,
            clip,
        );
    }
    let tab_tm = frame.metrics(FontKind::Ui, 9.5);
    frame.text_faux(
        FontKind::Ui,
        Faux::default(),
        9.5,
        tab1.x + 6.0,
        baseline_in(tab1, tab_tm.ascent, tab_tm.descent),
        "README",
        p.text,
        tab1.intersect(clip),
    );
    let div_x = tab1.right() + 3.0;
    frame.rect_clipped(
        Rect::new(div_x, tab1.y + 3.0, 1.0, 10.0),
        p.tab_divider,
        0.0,
        clip,
    );
    let tab2 = Rect::new(div_x + 4.0, tab1.y, 46.0, 16.0);
    frame.text_faux(
        FontKind::Ui,
        Faux::default(),
        9.5,
        tab2.x + 4.0,
        baseline_in(tab2, tab_tm.ascent, tab_tm.descent),
        "theme",
        p.text_muted,
        tab2.intersect(clip),
    );
    if spot == Some(StudioSpotlight::Tabs) {
        highlight_rects.push(Rect::new(
            tab1.x - 1.0,
            tab1.y - 1.0,
            tab2.right() - tab1.x + 2.0,
            18.0,
        ));
    }

    // 2. 底部状态栏 (`status_bar_bg`)
    let status_bar = Rect::new(
        ui_win.x + 1.0,
        ui_win.bottom() - 16.0,
        (ui_win.w - 2.0).max(0.0),
        15.0,
    );
    frame.rect_corners(status_bar, p.status_bar_bg, [0.0, 0.0, 5.0, 5.0], clip);
    frame.rect_clipped(
        Rect::new(status_bar.x, status_bar.y, status_bar.w, 1.0),
        p.group_border,
        0.0,
        clip,
    );
    let sm = frame.metrics(FontKind::Ui, 8.5);
    frame.text_faux(
        FontKind::Ui,
        Faux::default(),
        8.5,
        status_bar.x + 6.0,
        baseline_in(status_bar, sm.ascent, sm.descent),
        "main · 420 words · Ln 2",
        p.text_muted,
        status_bar.intersect(clip),
    );
    if spot == Some(StudioSpotlight::StatusBar) {
        highlight_rects.push(status_bar);
    }

    // 3. 中部左侧侧栏 (`sidebar_bg`, `folder`, `hover`, `selected`)
    let mid_y = top_bar.bottom() + 1.0;
    let mid_h = (status_bar.y - mid_y).max(0.0);
    let sb_w = (ui_win.w * 0.34).clamp(64.0, 92.0);
    let sb_rect = Rect::new(ui_win.x + 1.0, mid_y, sb_w, mid_h);
    frame.rect_clipped(sb_rect, p.sidebar_bg, 0.0, clip);
    frame.rect_clipped(
        Rect::new(sb_rect.right(), mid_y, 1.0, mid_h),
        p.group_border,
        0.0,
        clip,
    );
    if spot == Some(StudioSpotlight::Sidebar) {
        highlight_rects.push(sb_rect);
    }

    let tree_row1 = Rect::new(sb_rect.x + 4.0, sb_rect.y + 6.0, sb_w - 8.0, 15.0);
    let folder_rect = Rect::new(tree_row1.x + 3.0, tree_row1.y + 4.0, 8.0, 7.0);
    frame.rect_clipped(folder_rect, p.folder, 1.5, clip);
    frame.rect_clipped(
        Rect::new(tree_row1.x + 15.0, tree_row1.y + 5.0, 34.0, 4.0),
        p.text_muted,
        2.0,
        clip,
    );
    let guide_rect = Rect::new(sb_rect.x + 8.0, tree_row1.bottom() + 1.0, 1.0, 32.0);
    frame.rect_clipped(guide_rect, p.indent_guide, 0.0, clip);
    if spot == Some(StudioSpotlight::Folder) {
        highlight_rects.push(tree_row1);
    }

    let tree_row2 = Rect::new(sb_rect.x + 4.0, tree_row1.bottom() + 2.0, sb_w - 8.0, 15.0);
    frame.rect_clipped(tree_row2, p.hover, 3.0, clip);
    frame.rect_clipped(
        Rect::new(tree_row2.x + 10.0, tree_row2.y + 5.0, 38.0, 4.0),
        p.text,
        2.0,
        clip,
    );
    if spot == Some(StudioSpotlight::HoverRow) {
        highlight_rects.push(tree_row2);
    }

    let tree_row3 = Rect::new(sb_rect.x + 4.0, tree_row2.bottom() + 2.0, sb_w - 8.0, 15.0);
    frame.rect_clipped(tree_row3, p.selected, 3.0, clip);
    frame.rect_clipped(
        Rect::new(tree_row3.x + 10.0, tree_row3.y + 5.0, 32.0, 4.0),
        p.accent,
        2.0,
        clip,
    );
    if spot == Some(StudioSpotlight::SelectedRow) {
        highlight_rects.push(tree_row3);
    }

    // 4. 中部右侧微缩编辑区 (`editor_bg`, `gutter`, `git`, `current_line`, `selection`, `search_match`, `caret`, `scrollbar`)
    let ed_x = sb_rect.right() + 1.0;
    let ed_rect = Rect::new(ed_x, mid_y, (ui_win.right() - 1.0 - ed_x).max(0.0), mid_h);
    frame.rect_clipped(ed_rect, p.editor_bg, 0.0, clip);
    if spot == Some(StudioSpotlight::EditorBg) {
        highlight_rects.push(ed_rect);
    }

    let gutter_rect = Rect::new(ed_rect.x + 2.0, ed_rect.y + 4.0, 18.0, 42.0);
    let gm = frame.metrics(FontKind::Mono, 8.5);
    let row_l1 = Rect::new(gutter_rect.x, gutter_rect.y, 14.0, 13.0);
    let row_l2 = Rect::new(gutter_rect.x, row_l1.bottom(), 14.0, 13.0);
    let row_l3 = Rect::new(gutter_rect.x, row_l2.bottom(), 14.0, 13.0);
    frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        8.5,
        row_l1.x + 4.0,
        baseline_in(row_l1, gm.ascent, gm.descent),
        "1",
        p.gutter_text,
        clip,
    );
    frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        8.5,
        row_l2.x + 4.0,
        baseline_in(row_l2, gm.ascent, gm.descent),
        "2",
        p.gutter_text_current,
        clip,
    );
    frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        8.5,
        row_l3.x + 4.0,
        baseline_in(row_l3, gm.ascent, gm.descent),
        "3",
        p.gutter_text,
        clip,
    );
    if spot == Some(StudioSpotlight::Gutter) {
        highlight_rects.push(gutter_rect);
    }
    let git_mod = Rect::new(gutter_rect.right() - 1.0, row_l2.y + 2.0, 2.0, 9.0);
    let git_add = Rect::new(gutter_rect.right() - 1.0, row_l3.y + 2.0, 2.0, 9.0);
    frame.rect_clipped(git_mod, p.diff_modified.mark, 1.0, clip);
    frame.rect_clipped(git_add, p.git_added, 1.0, clip);
    if spot == Some(StudioSpotlight::Git) {
        highlight_rects.push(Rect::new(git_mod.x - 2.0, git_mod.y - 2.0, 6.0, 26.0));
    }

    let line2_bg = Rect::new(
        gutter_rect.right() + 4.0,
        row_l2.y,
        (ed_rect.right() - 10.0 - (gutter_rect.right() + 4.0)).max(0.0),
        13.0,
    );
    frame.rect_clipped(line2_bg, p.current_line, 2.0, clip);
    if spot == Some(StudioSpotlight::CurrentLine) {
        highlight_rects.push(line2_bg);
    }

    let sel_box = Rect::new(line2_bg.x + 4.0, line2_bg.y + 2.0, 34.0, 9.0);
    frame.rect_clipped(sel_box, p.selection, 2.0, clip);
    let caret_rect = Rect::new(sel_box.right() + 1.0, line2_bg.y + 1.5, 1.5, 10.0);
    frame.rect_clipped(caret_rect, p.caret, 0.5, clip);
    let match_box = Rect::new(caret_rect.right() + 5.0, line2_bg.y + 2.0, 22.0, 9.0);
    frame.rect_clipped(match_box, p.search_match, 2.0, clip);
    if spot == Some(StudioSpotlight::Selection) {
        highlight_rects.push(sel_box);
    }
    if spot == Some(StudioSpotlight::Caret) {
        highlight_rects.push(caret_rect.inset(-3.0, -2.0));
    }
    if spot == Some(StudioSpotlight::SearchMatch) {
        highlight_rects.push(match_box);
    }

    // 右边缘滚动条 (`scrollbar`, `scrollbar_active`)
    let sb_thumb = Rect::new(ed_rect.right() - 5.0, ed_rect.y + 5.0, 3.0, 26.0);
    frame.rect_clipped(sb_thumb, p.scrollbar_active, 1.5, clip);
    if spot == Some(StudioSpotlight::Scrollbar) {
        highlight_rects.push(sb_thumb.inset(-2.0, -2.0));
    }

    // 5. 微缩微件卡片 (`group_bg`, `group_border`, `control_bg`, `control_border`, `accent_fill`, `switch_off`, `switch_knob`, `popup_bg`, `popup_border`)
    let widget_card = Rect::new(
        ed_rect.x + 6.0,
        ed_rect.bottom() - 40.0,
        (ed_rect.w - 14.0).max(0.0),
        34.0,
    );
    let wc_bg = if spot == Some(StudioSpotlight::Popup) {
        p.popup_bg
    } else {
        p.group_bg
    };
    let wc_border = if spot == Some(StudioSpotlight::Popup) {
        p.popup_border
    } else {
        p.group_border
    };
    frame.rect_clipped(widget_card, wc_bg, 5.0, clip);
    let wco = icons::rounded_outline(
        widget_card.x,
        widget_card.y,
        widget_card.w,
        widget_card.h,
        5.0,
    );
    frame.stroke(&wco, 1.0, wc_border, clip);
    if matches!(
        spot,
        Some(StudioSpotlight::GroupCard | StudioSpotlight::Popup)
    ) {
        highlight_rects.push(widget_card);
    }

    let ctrl_btn = Rect::new(widget_card.x + 6.0, widget_card.y + 8.0, 42.0, 18.0);
    frame.rect_clipped(ctrl_btn, p.control_bg, 4.0, clip);
    let cbo = icons::rounded_outline(ctrl_btn.x, ctrl_btn.y, ctrl_btn.w, ctrl_btn.h, 4.0);
    frame.stroke(&cbo, 1.0, p.control_border, clip);
    let btm = frame.metrics(FontKind::Ui, 8.5);
    frame.text_faux(
        FontKind::Ui,
        Faux::default(),
        8.5,
        ctrl_btn.x + 8.0,
        baseline_in(ctrl_btn, btm.ascent, btm.descent),
        "Button",
        p.text,
        ctrl_btn.intersect(clip),
    );
    if spot == Some(StudioSpotlight::ControlBtn) {
        highlight_rects.push(ctrl_btn);
    }

    let prim_btn = Rect::new(ctrl_btn.right() + 5.0, ctrl_btn.y, 44.0, 18.0);
    frame.rect_clipped(prim_btn, p.accent_fill, 4.0, clip);
    frame.text_faux(
        FontKind::Ui,
        Faux::default(),
        8.5,
        prim_btn.x + 8.0,
        baseline_in(prim_btn, btm.ascent, btm.descent),
        "Apply",
        WHITE,
        prim_btn.intersect(clip),
    );
    if spot == Some(StudioSpotlight::PrimaryBtn) {
        highlight_rects.push(prim_btn);
    }

    let sw_track = Rect::new(
        (widget_card.right() - 28.0).max(prim_btn.right() + 4.0),
        widget_card.y + 10.0,
        22.0,
        13.0,
    );
    frame.rect_clipped(sw_track, p.switch_off, 6.5, clip);
    frame.rect_clipped(
        Rect::new(sw_track.x + 2.0, sw_track.y + 2.0, 9.0, 9.0),
        p.switch_knob,
        4.5,
        clip,
    );
    if spot == Some(StudioSpotlight::Switch) {
        highlight_rects.push(sw_track);
    }

    // =========================================================================
    // 右半区：Markdown 文档 + 语法 + 元素微缩模型 (~55% 宽度)
    // =========================================================================
    frame.rect_clipped(doc_win, p.editor_bg, 6.0, clip);
    let doc_outline = icons::rounded_outline(doc_win.x, doc_win.y, doc_win.w, doc_win.h, 6.0);
    frame.stroke(&doc_outline, 1.0, p.border, clip);

    let dx = doc_win.x + 10.0;
    let dw = (doc_win.w - 20.0).max(0.0);

    // 顶部 H1 + 状态/定位胶囊
    let h1_rect = Rect::new(dx, doc_win.y + 6.0, (dw * 0.56).max(40.0), 20.0);
    let h1_color = c.headings[0].unwrap_or(p.text);
    let h1_m = frame.metrics(FontKind::Heading, 13.5);
    frame.text_faux(
        FontKind::Heading,
        Faux {
            bold: true,
            italic: false,
            weight: s.headings[0].weight,
        },
        13.5,
        h1_rect.x,
        baseline_in(h1_rect, h1_m.ascent, h1_m.descent),
        &studio.draft.name,
        h1_color,
        h1_rect.intersect(clip),
    );
    if s.headings[0].rule != plinth_theme::HeadingRule::None {
        frame.rect_clipped(
            Rect::new(
                h1_rect.x,
                h1_rect.bottom() - 1.0,
                (dw * 0.44).max(24.0),
                1.0,
            ),
            c.heading_rules[0].unwrap_or(p.border),
            0.0,
            clip,
        );
    }
    if spot == Some(StudioSpotlight::Heading) {
        highlight_rects.push(h1_rect);
    }

    let contrast_ratio = plinth_theme::contrast(p.text, p.editor_bg);
    let (badge_text, badge_col) = if let Some(sp) = spot {
        (spotlight_label(sp, zh).to_owned(), p.accent)
    } else if contrast_ratio >= 7.0 {
        (
            format!(
                "{contrast_ratio:.1}:1 · {}",
                t!("settings-studio-wcag-pass")
            ),
            p.accent,
        )
    } else {
        (
            format!(
                "{contrast_ratio:.1}:1 · {}",
                t!("settings-studio-wcag-warn")
            ),
            p.warning,
        )
    };
    let bw = (frame.measure(FontKind::Ui, 9.5, &badge_text) + 12.0).min(dw * 0.54);
    let badge_rect = Rect::new(doc_win.right() - 8.0 - bw, doc_win.y + 8.0, bw, 17.0);
    frame.rect_clipped(
        badge_rect,
        badge_col.alpha(if p.dark { 0.22 } else { 0.12 }),
        8.5,
        clip,
    );
    let bm = frame.metrics(FontKind::Ui, 9.5);
    let shown_badge = ellipsize(frame, &badge_text, 9.5, (badge_rect.w - 8.0).max(0.0));
    frame.text_faux(
        FontKind::Ui,
        Faux::default(),
        9.5,
        badge_rect.x + 5.0,
        baseline_in(badge_rect, bm.ascent, bm.descent),
        &shown_badge,
        badge_col,
        badge_rect.intersect(clip),
    );

    // 正文行：body + link + mark + muted + inline_code
    let body_row = Rect::new(dx, h1_rect.bottom() + 2.0, dw, 16.0);
    let bdm = frame.metrics(FontKind::Body, 11.0);
    let by = baseline_in(body_row, bdm.ascent, bdm.descent);
    let mut cx = dx;
    cx = frame.text_faux(
        FontKind::Body,
        Faux::default(),
        11.0,
        cx,
        by,
        "正文 ",
        p.text,
        body_row.intersect(clip),
    );
    let link_rect = Rect::new(cx, body_row.y + 1.0, 26.0, 14.0);
    cx = frame.text_faux(
        FontKind::Body,
        Faux::default(),
        11.0,
        cx,
        by,
        "Link",
        c.link.unwrap_or(p.accent),
        body_row.intersect(clip),
    );
    frame.rect_clipped(
        Rect::new(
            link_rect.x,
            body_row.bottom() - 2.0,
            (cx - link_rect.x).max(0.0),
            1.0,
        ),
        c.link.unwrap_or(p.accent),
        0.0,
        clip,
    );
    cx += 5.0;
    let mark_bg_rect = Rect::new(cx, body_row.y + 2.0, 26.0, 12.0);
    frame.rect_clipped(
        mark_bg_rect,
        c.mark_bg.unwrap_or(p.accent.alpha(0.24)),
        3.0,
        clip,
    );
    cx = frame.text_faux(
        FontKind::Body,
        Faux {
            bold: true,
            italic: false,
            weight: None,
        },
        10.5,
        cx + 2.0,
        by,
        "Mark",
        c.mark_text.unwrap_or(p.text),
        body_row.intersect(clip),
    ) + 6.0;
    let ic_rect = Rect::new(cx, body_row.y + 2.0, 34.0, 12.0);
    frame.rect_clipped(
        ic_rect,
        c.inline_code_bg.unwrap_or(p.group_bg),
        s.inline_code_radius.min(5.0),
        clip,
    );
    let ico = icons::rounded_outline(
        ic_rect.x,
        ic_rect.y,
        ic_rect.w,
        ic_rect.h,
        s.inline_code_radius.min(5.0),
    );
    frame.stroke(&ico, 0.8, c.inline_code_border.unwrap_or(p.border), clip);
    cx = frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        9.5,
        ic_rect.x + 3.0,
        by,
        "`var`",
        c.inline_code_text.unwrap_or(p.text),
        ic_rect.intersect(clip),
    ) + 6.0;
    let muted_x = cx;
    let muted_w = (doc_win.right() - 10.0 - muted_x).max(0.0);
    if muted_w > 20.0 {
        let shown = ellipsize(frame, "次要说明", 10.0, muted_w);
        frame.text_faux(
            FontKind::Ui,
            Faux::default(),
            10.0,
            muted_x,
            by,
            &shown,
            p.text_muted,
            body_row.intersect(clip),
        );
    }
    if spot == Some(StudioSpotlight::BodyText) {
        highlight_rects.push(body_row);
    }
    if spot == Some(StudioSpotlight::MutedText) {
        highlight_rects.push(Rect::new(
            muted_x,
            body_row.y,
            muted_w.max(24.0),
            body_row.h,
        ));
    }
    if spot == Some(StudioSpotlight::Link) {
        highlight_rects.push(link_rect);
    }
    if spot == Some(StudioSpotlight::Mark) {
        highlight_rects.push(mark_bg_rect);
    }
    if spot == Some(StudioSpotlight::InlineCode) {
        highlight_rects.push(ic_rect);
    }

    // 中下部：左（引用 + 列表 + 分割线） | 右（代码块 + 动态底部带）
    let col_y = body_row.bottom() + 4.0;
    let half_w = ((dw - 10.0) / 2.0).max(0.0);
    let left_col_x = dx;
    let right_col_x = dx + half_w + 10.0;

    let quote_rect = Rect::new(left_col_x, col_y, half_w, 24.0);
    if s.quote == plinth_theme::QuoteStyle::Tinted {
        frame.rect_clipped(
            quote_rect,
            c.quote_bg.unwrap_or(p.group_bg),
            s.quote_radius.min(6.0),
            clip,
        );
    }
    if s.quote != plinth_theme::QuoteStyle::Plain {
        frame.rect_clipped(
            Rect::new(quote_rect.x, quote_rect.y + 2.0, 2.5, quote_rect.h - 4.0),
            c.quote_bar.unwrap_or(p.accent),
            1.0,
            clip,
        );
    }
    frame.text_faux(
        FontKind::Body,
        Faux::default(),
        10.0,
        quote_rect.x + 8.0,
        baseline_in(quote_rect, bdm.ascent, bdm.descent),
        "引用区块 Blockquote",
        c.quote_text.unwrap_or(p.text_muted),
        quote_rect.intersect(clip),
    );
    if spot == Some(StudioSpotlight::Blockquote) {
        highlight_rects.push(quote_rect);
    }

    let list_rect = Rect::new(left_col_x, quote_rect.bottom() + 4.0, half_w, 16.0);
    frame.rect_clipped(
        Rect::new(list_rect.x + 3.0, list_rect.y + 5.0, 5.0, 5.0),
        c.list_marker.unwrap_or(p.accent),
        if s.list_bullet == plinth_theme::ListBullet::Square {
            0.5
        } else {
            2.5
        },
        clip,
    );
    frame.text_faux(
        FontKind::Body,
        Faux::default(),
        10.0,
        list_rect.x + 12.0,
        baseline_in(list_rect, bdm.ascent, bdm.descent),
        "列表条目",
        p.text,
        list_rect.intersect(clip),
    );
    if spot == Some(StudioSpotlight::List) {
        highlight_rects.push(list_rect);
    }

    let hr_rect = Rect::new(left_col_x, list_rect.bottom() + 5.0, half_w, 1.5);
    frame.rect_clipped(hr_rect, c.hr.unwrap_or(p.border), 0.5, clip);
    if spot == Some(StudioSpotlight::Hr) {
        highlight_rects.push(hr_rect.inset(-2.0, -4.0));
    }

    // 右列：代码块 (`code_bg`, `code_border`, syntax colors)
    let code_rect = Rect::new(right_col_x, col_y, half_w, 28.0);
    frame.rect_clipped(
        code_rect,
        c.code_bg.unwrap_or(p.group_bg),
        s.code_radius.min(6.0),
        clip,
    );
    if s.code == plinth_theme::CodeStyle::Outline {
        let co = icons::rounded_outline(
            code_rect.x,
            code_rect.y,
            code_rect.w,
            code_rect.h,
            s.code_radius.min(6.0),
        );
        frame.stroke(&co, 0.9, c.code_border.unwrap_or(p.border), clip);
    }
    let cm = frame.metrics(FontKind::Mono, 9.5);
    let cy = baseline_in(code_rect, cm.ascent, cm.descent);
    let mut kx = code_rect.x + 6.0;
    kx = frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        9.5,
        kx,
        cy,
        "fn ",
        p.syntax_keyword,
        code_rect.intersect(clip),
    );
    kx = frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        9.5,
        kx,
        cy,
        "ui",
        p.syntax_function,
        code_rect.intersect(clip),
    );
    frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        9.5,
        kx,
        cy,
        "()=42",
        p.syntax_number,
        code_rect.intersect(clip),
    );
    if matches!(
        spot,
        Some(StudioSpotlight::CodeBlock | StudioSpotlight::SyntaxToken)
    ) {
        highlight_rects.push(code_rect);
    }

    // 右下方：根据定位切换 提示框色条 / ANSI 16色 / 错误警告 / Mini Table
    let strip = Rect::new(
        right_col_x,
        code_rect.bottom() + 5.0,
        half_w,
        (doc_win.bottom() - 6.0 - (code_rect.bottom() + 5.0)).max(18.0),
    );
    match spot {
        Some(StudioSpotlight::Alert) => {
            let cw = ((strip.w - 8.0) / 5.0).max(10.0);
            for (i, &col) in c.alerts.iter().enumerate() {
                let r = Rect::new(strip.x + i as f32 * (cw + 2.0), strip.y, cw, strip.h);
                frame.rect_clipped(r, col.unwrap_or(p.accent).alpha(0.28), 3.0, clip);
                frame.rect_clipped(
                    Rect::new(r.x, r.y + 2.0, 2.0, (r.h - 4.0).max(4.0)),
                    col.unwrap_or(p.accent),
                    1.0,
                    clip,
                );
            }
            highlight_rects.push(strip);
        }
        Some(StudioSpotlight::Ansi) => {
            let sw = (strip.w / 16.0).max(5.0);
            for (i, &col) in p.ansi.iter().enumerate() {
                frame.rect_clipped(
                    Rect::new(
                        strip.x + i as f32 * sw,
                        strip.y + 2.0,
                        (sw - 1.5).max(3.0),
                        (strip.h - 4.0).max(6.0),
                    ),
                    col,
                    2.0,
                    clip,
                );
            }
            highlight_rects.push(strip);
        }
        Some(StudioSpotlight::ErrorWarn) => {
            let ew = ((strip.w - 6.0) / 2.0).max(20.0);
            frame.rect_clipped(
                Rect::new(strip.x, strip.y, ew, strip.h),
                p.error.alpha(0.2),
                3.0,
                clip,
            );
            frame.rect_clipped(
                Rect::new(strip.x + ew + 6.0, strip.y, ew, strip.h),
                p.warning.alpha(0.2),
                3.0,
                clip,
            );
            highlight_rects.push(strip);
        }
        _ => {
            // Mini Table
            let row_h = (strip.h / 2.0).max(9.0);
            let hdr = Rect::new(strip.x, strip.y, strip.w, row_h);
            let r2 = Rect::new(strip.x, strip.y + row_h, strip.w, row_h);
            frame.rect_clipped(hdr, c.table_head.unwrap_or(p.group_bg), 2.0, clip);
            frame.rect_clipped(r2, c.table_stripe.unwrap_or(p.editor_bg), 2.0, clip);
            let to = icons::rounded_outline(strip.x, strip.y, strip.w, strip.h, 3.0);
            frame.stroke(&to, 0.8, c.table_border.unwrap_or(p.border), clip);
            frame.rect_clipped(
                Rect::new(strip.x, strip.y + row_h, strip.w, 1.0),
                c.table_line.unwrap_or(p.separator),
                0.0,
                clip,
            );
            if spot == Some(StudioSpotlight::Table) {
                highlight_rects.push(strip);
            }
        }
    }

    // 绘制高对比度定位聚焦框，一眼锁定当前悬停/编辑的 Token 所在位置
    for hr in highlight_rects {
        let glow = icons::rounded_outline(hr.x - 1.5, hr.y - 1.5, hr.w + 3.0, hr.h + 3.0, 5.0);
        frame.stroke(&glow, 2.0, p.accent, clip);
        let crisp = icons::rounded_outline(hr.x - 0.5, hr.y - 0.5, hr.w + 1.0, hr.h + 1.0, 4.0);
        frame.stroke(
            &crisp,
            1.0,
            WHITE.alpha(if p.dark { 0.65 } else { 0.85 }),
            clip,
        );
    }
}
