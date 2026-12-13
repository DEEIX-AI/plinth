//! 多层级和谐随机器各维度生成器及 [`ThemeDraft`] 的分层随机与摘要接口。

use crate::draft::{ThemeDraft, format_color, parse_color_literal};
use crate::{
    BLACK, CodeStyle, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, QuoteStyle, Rgba,
    TableStyle, WHITE, contrast, readable,
};

use super::fonts::{FontCandidate, font_pool_from_candidates};
use super::{ACCENT_FAMILIES, SURFACE_FAMILIES, SplitMix, ThemeDimension, ThemeLocks, oklch};

pub(super) fn current_card_rgb(draft: &ThemeDraft) -> Rgba {
    parse_color_literal(&draft.card).unwrap_or_else(|| {
        if draft.dark {
            Rgba::hex(0x1B1F27)
        } else {
            Rgba::hex(0xFAF8F5)
        }
    })
}

pub(super) fn current_accent_rgb(draft: &ThemeDraft) -> Rgba {
    parse_color_literal(&draft.accent).unwrap_or_else(|| {
        if draft.dark {
            Rgba::hex(0x78AEF2)
        } else {
            Rgba::hex(0x2557A7)
        }
    })
}

pub(super) fn roll_surface_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    let family = rng.choose(&SURFACE_FAMILIES);
    let hue = (family.hue + rng.range(-10.0, 10.0)).rem_euclid(360.0);
    let (card_l, card_c, frame, card, popup, text, text_muted, text_dim) = if draft.dark {
        let cl = (family.dark_l + rng.range(-0.025, 0.025)).clamp(0.15, 0.24);
        let cc = (family.dark_c + rng.range(-0.004, 0.005)).clamp(0.003, 0.024);
        let card = oklch(cl, cc, hue);
        let frame = oklch((cl - 0.042).max(0.11), (cc * 0.9).clamp(0.002, 0.02), hue);
        let popup = oklch((cl + 0.042).min(0.29), (cc * 1.05).clamp(0.003, 0.026), hue);
        let raw_text = oklch(0.915, (cc * 0.55).clamp(0.002, 0.012), hue);
        let text = readable(readable(raw_text, card, 7.6), frame, 5.2);
        let raw_muted = oklch(0.72, (cc * 0.8).clamp(0.003, 0.018), hue);
        let text_muted = readable(raw_muted, card, 4.9);
        let text_dim = oklch(0.54, (cc * 0.7).clamp(0.002, 0.015), hue);
        (cl, cc, frame, card, popup, text, text_muted, text_dim)
    } else {
        let cl = (family.light_l + rng.range(-0.018, 0.01)).clamp(0.945, 0.99);
        let cc = (family.light_c + rng.range(-0.003, 0.004)).clamp(0.002, 0.02);
        let card = oklch(cl, cc, hue);
        let frame = oklch((cl - 0.048).max(0.89), (cc * 1.15).clamp(0.003, 0.024), hue);
        let popup = oklch((cl + 0.018).min(0.996), (cc * 0.7).clamp(0.001, 0.012), hue);
        let raw_text = oklch(0.25, (cc * 0.75).clamp(0.002, 0.014), hue);
        let text = readable(readable(raw_text, card, 8.0), frame, 5.5);
        let raw_muted = oklch(0.46, (cc * 0.9).clamp(0.003, 0.016), hue);
        let text_muted = readable(raw_muted, card, 4.9);
        let text_dim = oklch(0.66, (cc * 0.8).clamp(0.002, 0.014), hue);
        (cl, cc, frame, card, popup, text, text_muted, text_dim)
    };
    let _ = (card_l, card_c);

    draft.frame = format_color(frame);
    draft.card = format_color(card);
    draft.popup = Some(format_color(popup));
    draft.text = format_color(text);
    draft.text_muted = format_color(text_muted);
    draft.text_dim = Some(format_color(text_dim));

    // 表格与高亮浅底与纸面协调
    let head_bg = if draft.dark {
        WHITE.mix(card, 0.07)
    } else {
        BLACK.mix(card, 0.045)
    };
    let stripe_bg = if draft.dark {
        WHITE.mix(card, 0.03)
    } else {
        BLACK.mix(card, 0.02)
    };
    let mark_bg = if draft.dark {
        oklch(0.36, 0.07, 78.0)
    } else {
        oklch(0.93, 0.09, 92.0)
    };
    draft.table.header_bg = Some(format_color(head_bg));
    draft.table.stripe_bg = Some(format_color(stripe_bg));
    draft.mark.bg = Some(format_color(mark_bg));
    draft.mark.color = Some("$text".to_owned());

    // 若之前已固定了高亮或强调色，根据新纸面保证 contrast >= 4.5
    let old_accent = current_accent_rgb(draft);
    let safe_accent = readable(old_accent, card, 4.7);
    draft.accent = format_color(safe_accent);
    if let Some(sel) = parse_color_literal(draft.selection.as_deref().unwrap_or("")) {
        let adjusted = ensure_selection_contrast(sel, card, text);
        draft.selection = Some(format_color(adjusted));
    }

    (family.name_zh.to_owned(), family.name_en.to_owned())
}

fn ensure_selection_contrast(selection: Rgba, card: Rgba, text: Rgba) -> Rgba {
    for alpha in [0.24_f32, 0.20, 0.16, 0.12] {
        let cand = selection.alpha(alpha);
        if contrast(text, cand.over(card)) >= 3.5 {
            return cand;
        }
    }
    selection.alpha(0.14)
}

pub(super) fn roll_accent_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    let card = current_card_rgb(draft);
    let text = parse_color_literal(&draft.text).unwrap_or(if draft.dark { WHITE } else { BLACK });
    let family = rng.choose(&ACCENT_FAMILIES);
    let hue = (family.hue + rng.range(-12.0, 12.0)).rem_euclid(360.0);
    let raw = if draft.dark {
        oklch(
            (family.dark_l + rng.range(-0.03, 0.03)).clamp(0.70, 0.84),
            (family.dark_c + rng.range(-0.015, 0.015)).clamp(0.04, 0.16),
            hue,
        )
    } else {
        oklch(
            (family.light_l + rng.range(-0.03, 0.03)).clamp(0.38, 0.54),
            (family.light_c + rng.range(-0.015, 0.015)).clamp(0.04, 0.17),
            hue,
        )
    };
    let accent = readable(raw, card, 4.7);
    let fill_base = if draft.dark {
        oklch(0.46, (family.dark_c * 0.95).clamp(0.04, 0.15), hue)
    } else {
        accent
    };
    let accent_fill = if contrast(fill_base, WHITE) >= 4.6 {
        fill_base
    } else {
        readable(fill_base, WHITE, 4.6)
    };
    let selection = ensure_selection_contrast(accent, card, text);
    draft.accent = format_color(accent);
    draft.accent_fill = Some(format_color(accent_fill));
    draft.selection = Some(format_color(selection));

    (family.name_zh.to_owned(), family.name_en.to_owned())
}

pub(super) fn roll_syntax_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    let card = current_card_rgb(draft);
    let shift = rng.range(-18.0, 18.0);
    let (base_l, base_c, comment_l) = if draft.dark {
        (rng.range(0.76, 0.82), rng.range(0.10, 0.135), 0.62)
    } else {
        (rng.range(0.42, 0.48), rng.range(0.11, 0.145), 0.50)
    };

    let hues = [
        ("keyword", 26.0),
        ("builtin", 195.0),
        ("string", 142.0),
        ("number", 302.0),
        ("function", 248.0),
        ("decorator", 78.0),
        ("property", 342.0),
    ];
    draft.syntax.clear();
    draft.syntax.insert("text".to_owned(), "$text".to_owned());
    for (key, h) in hues {
        let color = readable(
            oklch(base_l, base_c, (h + shift).rem_euclid(360.0)),
            card,
            4.8,
        );
        draft.syntax.insert(key.to_owned(), format_color(color));
    }
    let comment = readable(
        oklch(comment_l, 0.02, (230.0 + shift).rem_euclid(360.0)),
        card,
        3.8,
    );
    draft
        .syntax
        .insert("comment".to_owned(), format_color(comment));

    // 5 级 Alert 语义色与错误/警告色
    let alert_hues = [250.0, 155.0, 295.0, 68.0, 22.0];
    for (i, h) in alert_hues.iter().enumerate() {
        let color = readable(
            oklch(base_l, base_c, (h + shift * 0.4).rem_euclid(360.0)),
            card,
            4.6,
        );
        draft.alerts[i] = Some(format_color(color));
    }
    let err = readable(oklch(base_l, base_c + 0.02, 24.0), card, 4.6);
    let warn = readable(oklch(base_l, base_c, 68.0), card, 4.6);
    draft.error = Some(format_color(err));
    draft.warning = Some(format_color(warn));

    if shift < -6.0 {
        ("冷萃光谱".to_owned(), "Cool Prism".to_owned())
    } else if shift > 6.0 {
        ("暖阳光谱".to_owned(), "Warm Prism".to_owned())
    } else {
        ("均衡光谱".to_owned(), "Balanced Prism".to_owned())
    }
}

pub(super) fn roll_fonts_layer(
    draft: &mut ThemeDraft,
    rng: &mut SplitMix,
    fonts: &[FontCandidate<'_>],
) -> (String, String) {
    let pool = font_pool_from_candidates(fonts);
    let pairing = rng.choose(&pool);
    draft.body_font = pairing.body_latin.iter().cloned().collect();
    draft.body_cjk_font = pairing.body_cjk.iter().cloned().collect();
    draft.heading_font = pairing.heading_latin.iter().cloned().collect();
    draft.heading_cjk_font = pairing.heading_cjk.iter().cloned().collect();
    draft.mono_font = pairing.mono_latin.iter().cloned().collect();
    draft.emphasis_font = pairing.emphasis.iter().cloned().collect();
    if let Some(em_font) = draft.em.em_font {
        draft.em.em_font = Some(em_font && pairing.has_kai_emphasis);
    }
    (pairing.label_zh.clone(), pairing.label_en.clone())
}

pub(super) fn roll_headings_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    #[derive(Clone, Copy)]
    struct HeadingArchetype {
        name_zh: &'static str,
        name_en: &'static str,
        weight: u16,
        scales: [f32; 6],
        h1_rule: HeadingRule,
        h2_rule: HeadingRule,
        h1_align: HeadingAlign,
        accent_title: bool,
        accent_rule: bool,
        top_margin_base: f32,
    }
    const ARCHETYPES: [HeadingArchetype; 7] = [
        HeadingArchetype {
            name_zh: "刊物白描",
            name_en: "Editorial",
            weight: 600,
            scales: [1.9, 1.45, 1.22, 1.05, 0.94, 0.88],
            h1_rule: HeadingRule::None,
            h2_rule: HeadingRule::None,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: false,
            top_margin_base: 1.5,
        },
        HeadingArchetype {
            name_zh: "经典底线",
            name_en: "Classic",
            weight: 700,
            scales: [2.0, 1.5, 1.25, 1.06, 0.95, 0.88],
            h1_rule: HeadingRule::Below,
            h2_rule: HeadingRule::Below,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: false,
            top_margin_base: 1.45,
        },
        HeadingArchetype {
            name_zh: "居中题头",
            name_en: "Centered",
            weight: 600,
            scales: [1.95, 1.42, 1.2, 1.04, 0.94, 0.88],
            h1_rule: HeadingRule::LeftBar,
            h2_rule: HeadingRule::None,
            h1_align: HeadingAlign::Center,
            accent_title: false,
            accent_rule: true,
            top_margin_base: 1.55,
        },
        HeadingArchetype {
            name_zh: "左侧色条",
            name_en: "Ribbon",
            weight: 600,
            scales: [1.86, 1.42, 1.2, 1.04, 0.94, 0.88],
            h1_rule: HeadingRule::LeftBar,
            h2_rule: HeadingRule::LeftBar,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: true,
            top_margin_base: 1.4,
        },
        HeadingArchetype {
            name_zh: "学术双线",
            name_en: "Academic",
            weight: 700,
            scales: [1.92, 1.46, 1.22, 1.05, 0.94, 0.88],
            h1_rule: HeadingRule::Double,
            h2_rule: HeadingRule::Below,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: false,
            top_margin_base: 1.5,
        },
        HeadingArchetype {
            name_zh: "点睛强调",
            name_en: "Accent",
            weight: 600,
            scales: [1.86, 1.44, 1.2, 1.04, 0.94, 0.88],
            h1_rule: HeadingRule::None,
            h2_rule: HeadingRule::Below,
            h1_align: HeadingAlign::Left,
            accent_title: true,
            accent_rule: true,
            top_margin_base: 1.45,
        },
        HeadingArchetype {
            name_zh: "紧凑技术",
            name_en: "Tech",
            weight: 600,
            scales: [1.74, 1.36, 1.18, 1.04, 0.93, 0.86],
            h1_rule: HeadingRule::Below,
            h2_rule: HeadingRule::None,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: false,
            top_margin_base: 1.25,
        },
    ];

    let arch = rng.choose(&ARCHETYPES);
    let scale_jitter = rng.range(-0.04, 0.05);
    draft.headings_weight = Some(arch.weight);
    draft.headings_line_height = Some(1.28);
    draft.headings_color = Some("$text".to_owned());

    for i in 0..6 {
        let factor = (1.0 - (i as f32) * 0.14).max(0.25);
        let h = &mut draft.headings[i];
        h.scale = Some((arch.scales[i] + scale_jitter * factor).clamp(0.8, 2.4));
        h.weight = Some(arch.weight);
        h.line_height = Some(if i < 2 { 1.24 } else { 1.3 });
        h.margin_top = Some((arch.top_margin_base - (i as f32) * 0.13).max(0.75));
        h.margin_bottom = Some((0.55 - (i as f32) * 0.06).max(0.2));
        h.align = Some(if i == 0 {
            arch.h1_align
        } else {
            HeadingAlign::Left
        });
        h.rule = Some(match i {
            0 => arch.h1_rule,
            1 => arch.h2_rule,
            _ => HeadingRule::None,
        });
        h.color = if i < 2 && arch.accent_title {
            Some("$accent".to_owned())
        } else {
            None
        };
        h.rule_color = if i < 2 && arch.accent_rule {
            Some("$accent".to_owned())
        } else {
            None
        };
    }

    (arch.name_zh.to_owned(), arch.name_en.to_owned())
}

pub(super) fn roll_blocks_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    #[derive(Clone, Copy)]
    struct BlockMood {
        name_zh: &'static str,
        name_en: &'static str,
        quote: QuoteStyle,
        quote_bar_w: f32,
        quote_radius: f32,
        quote_accent: bool,
        code: CodeStyle,
        code_radius: f32,
        inline_scale: f32,
        inline_radius: f32,
        inline_border: bool,
        table: TableStyle,
        table_radius: f32,
        bullet: ListBullet,
        list_accent: bool,
    }
    const MOODS: [BlockMood; 6] = [
        BlockMood {
            name_zh: "GitHub 质感",
            name_en: "GitHub",
            quote: QuoteStyle::Bar,
            quote_bar_w: 4.0,
            quote_radius: 2.0,
            quote_accent: false,
            code: CodeStyle::Outline,
            code_radius: 6.0,
            inline_scale: 0.88,
            inline_radius: 4.0,
            inline_border: true,
            table: TableStyle::GridStriped,
            table_radius: 4.0,
            bullet: ListBullet::Disc,
            list_accent: false,
        },
        BlockMood {
            name_zh: "书卷清雅",
            name_en: "Bookish",
            quote: QuoteStyle::Bar,
            quote_bar_w: 2.0,
            quote_radius: 2.0,
            quote_accent: true,
            code: CodeStyle::Flat,
            code_radius: 4.0,
            inline_scale: 0.85,
            inline_radius: 3.0,
            inline_border: false,
            table: TableStyle::Horizontal,
            table_radius: 2.0,
            bullet: ListBullet::Dash,
            list_accent: true,
        },
        BlockMood {
            name_zh: "柔润卡片",
            name_en: "Soft",
            quote: QuoteStyle::Tinted,
            quote_bar_w: 3.0,
            quote_radius: 8.0,
            quote_accent: true,
            code: CodeStyle::Flat,
            code_radius: 10.0,
            inline_scale: 0.86,
            inline_radius: 5.0,
            inline_border: false,
            table: TableStyle::Striped,
            table_radius: 8.0,
            bullet: ListBullet::Disc,
            list_accent: true,
        },
        BlockMood {
            name_zh: "极简留白",
            name_en: "Minimal",
            quote: QuoteStyle::Plain,
            quote_bar_w: 2.0,
            quote_radius: 0.0,
            quote_accent: false,
            code: CodeStyle::Outline,
            code_radius: 3.0,
            inline_scale: 0.86,
            inline_radius: 2.0,
            inline_border: false,
            table: TableStyle::Horizontal,
            table_radius: 0.0,
            bullet: ListBullet::Dash,
            list_accent: false,
        },
        BlockMood {
            name_zh: "现代方格",
            name_en: "Modern",
            quote: QuoteStyle::Tinted,
            quote_bar_w: 3.0,
            quote_radius: 6.0,
            quote_accent: true,
            code: CodeStyle::Flat,
            code_radius: 8.0,
            inline_scale: 0.86,
            inline_radius: 4.0,
            inline_border: false,
            table: TableStyle::GridStriped,
            table_radius: 8.0,
            bullet: ListBullet::Square,
            list_accent: true,
        },
        BlockMood {
            name_zh: "锐利工程",
            name_en: "Sharp",
            quote: QuoteStyle::Bar,
            quote_bar_w: 3.0,
            quote_radius: 2.0,
            quote_accent: true,
            code: CodeStyle::Outline,
            code_radius: 2.0,
            inline_scale: 0.87,
            inline_radius: 2.0,
            inline_border: true,
            table: TableStyle::Grid,
            table_radius: 2.0,
            bullet: ListBullet::Square,
            list_accent: false,
        },
    ];
    let m = rng.choose(&MOODS);
    draft.blockquote.style = Some(m.quote);
    draft.blockquote.bar_width = Some(m.quote_bar_w);
    draft.blockquote.indent = Some(rng.range(18.0, 26.0).round());
    draft.blockquote.radius = Some(m.quote_radius);
    draft.blockquote.bar_color = Some(if m.quote_accent {
        "$accent".to_owned()
    } else {
        "$border".to_owned()
    });
    draft.blockquote.color = Some("$text_muted".to_owned());

    draft.inline_code.scale = Some(m.inline_scale);
    draft.inline_code.radius = Some(m.inline_radius);
    draft.inline_code.border = m.inline_border.then(|| "$border".to_owned());

    draft.code_block.style = Some(m.code);
    draft.code_block.scale = Some(0.86);
    draft.code_block.line_height = Some(1.48);
    draft.code_block.radius = Some(m.code_radius);
    draft.code_block.border = (m.code == CodeStyle::Outline).then(|| "$border".to_owned());

    draft.table.style = Some(m.table);
    draft.table.scale = Some(0.88);
    draft.table.radius = Some(m.table_radius);

    draft.list.bullet = Some(m.bullet);
    draft.list.indent = Some(1.85);
    draft.list.gap = Some(0.25);
    draft.list.color = m.list_accent.then(|| "$accent".to_owned());

    draft.hr.height = Some(if m.quote_radius > 4.0 { 1.5 } else { 1.0 });
    draft.hr.margin = Some(1.3);

    (m.name_zh.to_owned(), m.name_en.to_owned())
}

pub(super) fn roll_rhythm_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    #[derive(Clone, Copy)]
    struct RhythmMood {
        name_zh: &'static str,
        name_en: &'static str,
        font_size: f32,
        line_height: f32,
        paragraph_gap: f32,
        content_width: u16,
        letter_spacing: f32,
        link_underline: LinkUnderline,
        prefer_em_font: bool,
    }
    const RHYTHMS: [RhythmMood; 6] = [
        RhythmMood {
            name_zh: "舒朗长文",
            name_en: "Airy",
            font_size: 16.5,
            line_height: 1.68,
            paragraph_gap: 1.2,
            content_width: 680,
            letter_spacing: 0.02,
            link_underline: LinkUnderline::Hover,
            prefer_em_font: true,
        },
        RhythmMood {
            name_zh: "均衡日常",
            name_en: "Balanced",
            font_size: 16.0,
            line_height: 1.55,
            paragraph_gap: 0.95,
            content_width: 760,
            letter_spacing: 0.0,
            link_underline: LinkUnderline::Hover,
            prefer_em_font: false,
        },
        RhythmMood {
            name_zh: "宽幅工作",
            name_en: "Wide",
            font_size: 15.5,
            line_height: 1.52,
            paragraph_gap: 0.9,
            content_width: 960,
            letter_spacing: 0.0,
            link_underline: LinkUnderline::Always,
            prefer_em_font: false,
        },
        RhythmMood {
            name_zh: "紧凑速记",
            name_en: "Compact",
            font_size: 15.0,
            line_height: 1.42,
            paragraph_gap: 0.7,
            content_width: 820,
            letter_spacing: 0.0,
            link_underline: LinkUnderline::Hover,
            prefer_em_font: false,
        },
        RhythmMood {
            name_zh: "文雅书稿",
            name_en: "Literary",
            font_size: 16.5,
            line_height: 1.72,
            paragraph_gap: 1.25,
            content_width: 660,
            letter_spacing: 0.02,
            link_underline: LinkUnderline::None,
            prefer_em_font: true,
        },
        RhythmMood {
            name_zh: "明晰文档",
            name_en: "Crisp",
            font_size: 15.5,
            line_height: 1.55,
            paragraph_gap: 0.85,
            content_width: 860,
            letter_spacing: 0.0,
            link_underline: LinkUnderline::Always,
            prefer_em_font: false,
        },
    ];
    let r = rng.choose(&RHYTHMS);
    draft.font_size = Some(r.font_size);
    draft.line_height = Some((r.line_height + rng.range(-0.04, 0.04)).clamp(1.35, 1.9));
    draft.paragraph_gap = Some((r.paragraph_gap + rng.range(-0.08, 0.08)).clamp(0.55, 1.5));
    draft.letter_spacing = Some(r.letter_spacing);
    draft.content_width = Some(r.content_width);
    draft.link.underline = Some(r.link_underline);
    draft.strong.weight = Some(700);
    draft.em.em_font = Some(r.prefer_em_font && !draft.emphasis_font.is_empty());

    (r.name_zh.to_owned(), r.name_en.to_owned())
}

pub(super) fn roll_chrome_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    let mode = rng.pick(3, None);
    let tinted_tab = rng.pick(4, None) != 0;
    let accent_caret = rng.pick(2, None) == 0;
    draft.chrome.clear();
    draft.tinted_tab = Some(tinted_tab);
    if accent_caret {
        draft
            .chrome
            .insert("caret".to_owned(), "$accent".to_owned());
    }
    match mode {
        0 => {
            // 统一纸面侧栏
            draft
                .chrome
                .insert("sidebar_bg".to_owned(), "$card".to_owned());
            draft
                .chrome
                .insert("top_bar_bg".to_owned(), "$frame".to_owned());
            ("通透一体化".to_owned(), "Unified".to_owned())
        }
        1 => {
            // 经典窗框分栏
            draft
                .chrome
                .insert("sidebar_bg".to_owned(), "$frame".to_owned());
            draft
                .chrome
                .insert("status_bar_bg".to_owned(), "$frame".to_owned());
            ("分栏窗框".to_owned(), "Framed".to_owned())
        }
        _ => {
            // 柔润微层叠
            draft
                .chrome
                .insert("sidebar_bg".to_owned(), "$frame".to_owned());
            draft
                .chrome
                .insert("top_bar_bg".to_owned(), "$card".to_owned());
            ("轻对比层次".to_owned(), "Layered".to_owned())
        }
    }
}

impl ThemeDraft {
    /// 按给定种子、锁定状态和全量字库对草稿执行多层和谐随机（仅变更未锁定的维度）。
    pub fn randomize_layers(&mut self, seed: u64, locks: &ThemeLocks, fonts: &[FontCandidate<'_>]) {
        let base_seed = seed ^ if self.dark { 0xD4B0_55AA } else { 0x1A7B_3311 };
        if !locks.surface {
            let mut rng = SplitMix(base_seed ^ 0x1111_2222);
            let _ = roll_surface_layer(self, &mut rng);
        }
        if !locks.accent {
            let mut rng = SplitMix(base_seed ^ 0x3333_4444);
            let _ = roll_accent_layer(self, &mut rng);
        } else {
            // 即便强调色被锁定，新纸面变化时仍保证至少 4.5:1 可读性。
            let card = current_card_rgb(self);
            let acc = readable(current_accent_rgb(self), card, 4.6);
            self.accent = format_color(acc);
        }
        if !locks.syntax {
            let mut rng = SplitMix(base_seed ^ 0x5555_6666);
            let _ = roll_syntax_layer(self, &mut rng);
        }
        if !locks.fonts {
            let mut rng = SplitMix(base_seed ^ 0x7777_8888);
            let _ = roll_fonts_layer(self, &mut rng, fonts);
        }
        if !locks.headings {
            let mut rng = SplitMix(base_seed ^ 0x9999_AAAA);
            let _ = roll_headings_layer(self, &mut rng);
        }
        if !locks.blocks {
            let mut rng = SplitMix(base_seed ^ 0xBBBB_CCCC);
            let _ = roll_blocks_layer(self, &mut rng);
        }
        if !locks.rhythm {
            let mut rng = SplitMix(base_seed ^ 0xDDDD_EEEE);
            let _ = roll_rhythm_layer(self, &mut rng);
        }
        if !locks.chrome {
            let mut rng = SplitMix(base_seed ^ 0xFFFF_1234);
            let _ = roll_chrome_layer(self, &mut rng);
        }
        self.description = Some(format!(
            "Generated in Plinth Theme Studio (seed {:08x}).",
            seed & 0xFFFF_FFFF
        ));
    }

    /// 仅重摇单个指定的和谐维度，保持其余 7 个维度不变。
    pub fn reroll_layer(&mut self, dim: ThemeDimension, seed: u64, fonts: &[FontCandidate<'_>]) {
        let mut locks = ThemeLocks {
            surface: true,
            accent: true,
            syntax: true,
            fonts: true,
            headings: true,
            blocks: true,
            rhythm: true,
            chrome: true,
        };
        locks.toggle(dim);
        self.randomize_layers(seed, &locks, fonts);
    }

    /// 返回当前草稿在指定维度上的本地化摘要文本。
    pub fn layer_summary(&self, dim: ThemeDimension, zh: bool) -> String {
        match dim {
            ThemeDimension::Surface => format!("{} / {}", self.card, self.frame),
            ThemeDimension::Accent => self.accent.clone(),
            ThemeDimension::Syntax => {
                let kw = self.syntax.get("keyword").map_or("auto", String::as_str);
                let st = self.syntax.get("string").map_or("auto", String::as_str);
                format!("{kw} · {st}")
            }
            ThemeDimension::Fonts => {
                let body = self
                    .body_font
                    .first()
                    .or_else(|| self.body_cjk_font.first())
                    .map_or_else(
                        || if zh { "系统默认" } else { "System" }.to_owned(),
                        Clone::clone,
                    );
                let mono = self.mono_font.first().map_or("", String::as_str);
                if mono.is_empty() {
                    body
                } else {
                    format!("{body} · {mono}")
                }
            }
            ThemeDimension::Headings => {
                let h1 = self.headings[0].scale.unwrap_or(2.0);
                let rule = match self.headings[0].rule.unwrap_or(HeadingRule::None) {
                    HeadingRule::None => {
                        if zh {
                            "无装饰线"
                        } else {
                            "Clean"
                        }
                    }
                    HeadingRule::Below => {
                        if zh {
                            "底线"
                        } else {
                            "Underline"
                        }
                    }
                    HeadingRule::Double => {
                        if zh {
                            "双线"
                        } else {
                            "Double"
                        }
                    }
                    HeadingRule::LeftBar => {
                        if zh {
                            "色条"
                        } else {
                            "Ribbon"
                        }
                    }
                };
                format!("H1 {h1:.2}× · {rule}")
            }
            ThemeDimension::Blocks => {
                let q = match self.blockquote.style.unwrap_or(QuoteStyle::Bar) {
                    QuoteStyle::Bar => {
                        if zh {
                            "竖线引用"
                        } else {
                            "Bar"
                        }
                    }
                    QuoteStyle::Plain => {
                        if zh {
                            "纯缩进"
                        } else {
                            "Plain"
                        }
                    }
                    QuoteStyle::Tinted => {
                        if zh {
                            "卡片引用"
                        } else {
                            "Tinted"
                        }
                    }
                };
                let c = match self.code_block.style.unwrap_or(CodeStyle::Flat) {
                    CodeStyle::Flat => {
                        if zh {
                            "平铺代码"
                        } else {
                            "Flat"
                        }
                    }
                    CodeStyle::Outline => {
                        if zh {
                            "描边代码"
                        } else {
                            "Outline"
                        }
                    }
                };
                format!("{q} · {c}")
            }
            ThemeDimension::Rhythm => {
                let lh = self.line_height.unwrap_or(1.5);
                let cw = self.content_width.unwrap_or(720);
                format!("{lh:.2} · {cw} px")
            }
            ThemeDimension::Chrome => {
                let sb = self.chrome.get("sidebar_bg").map_or("auto", String::as_str);
                let custom = self.chrome.len();
                if zh {
                    format!("{sb} ({custom} 项)")
                } else {
                    format!("{sb} ({custom})")
                }
            }
        }
    }
}
