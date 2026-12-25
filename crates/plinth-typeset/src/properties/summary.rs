//! Collapsed single-line summary strip for the soft-surface Plinth front matter card.

use super::{draw_pastel_chip, draw_soft_pill, draw_toggle_switch};
use crate::{Cx, FontKind, Inline, Item, Rect};
use plinth_markdown::properties::{Kind, YAML_NODE, YamlNode};

enum SummaryToken {
    PrimaryText(String),
    TagChip(String),
    TextPair { key: String, val: String },
    BoolFlag { key: String, checked: bool },
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let single = s.replace(['\r', '\n'], " ");
    let trimmed = single.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_owned()
    } else {
        let head: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

impl Cx<'_, '_> {
    /// Draw a condensed single-line preview strip inside the collapsed soft card header.
    pub(super) fn draw_collapsed_summary(
        &mut self,
        rows: &[Vec<Inline>],
        summary: &Inline,
        header: Rect,
        title_right: f32,
        size: f32,
        items: &mut Vec<Item>,
    ) {
        let mut x = title_right + 6.0;
        let max_right = header.right() - 14.0;
        if max_right - x < 48.0 {
            return;
        }

        // Whisper vertical separator between title+count and preview strip.
        items.push(Item::Fill {
            rect: Rect::new(x, header.y + (header.h - 12.0) * 0.5, 1.0, 12.0),
            color: self.colors.text.alpha(if self.dark { 0.12 } else { 0.10 }),
            radius: 0.0,
        });
        x += 10.0;

        let tokens = collect_summary_tokens(rows, summary);
        if tokens.is_empty() {
            return;
        }

        let s = size * 0.90;
        let chip_s = size * 0.88;
        let chip_h = (size + 5.5).round().max(19.0);
        let sep = "·";
        let sep_w = (self.fonts.measure(FontKind::Ui, s, sep) + 14.0).ceil();
        let mut drawn = 0usize;
        let mut skipped = 0usize;

        for token in &tokens {
            let need_sep = drawn > 0;
            let sep_cost = if need_sep { sep_w } else { 0.0 };
            let token_w = match token {
                SummaryToken::PrimaryText(text) => self.fonts.measure(FontKind::Ui, s, text),
                SummaryToken::TagChip(tag) => {
                    let hash_w = self.fonts.measure(FontKind::Ui, chip_s, "#");
                    let label_w = self.fonts.measure(FontKind::Ui, chip_s, tag);
                    (hash_w + label_w + 15.0).ceil()
                }
                SummaryToken::TextPair { key, val } => {
                    self.fonts
                        .measure(FontKind::Ui, chip_s, &format!("{key}: {val}"))
                }
                SummaryToken::BoolFlag { key, checked } => {
                    let text = format!("{key}: {}", if *checked { "true" } else { "false" });
                    let control_w = match self.style.frontmatter.bool_style {
                        plinth_theme::FrontmatterBoolStyle::Switch => 34.0,
                        plinth_theme::FrontmatterBoolStyle::Checkbox => 20.0,
                        plinth_theme::FrontmatterBoolStyle::Text => 0.0,
                    };
                    (control_w + self.fonts.measure(FontKind::Ui, chip_s, &text)).ceil()
                }
            };

            let reserve_more = if drawn + skipped + 1 < tokens.len() {
                34.0
            } else {
                0.0
            };
            if x + sep_cost + token_w > max_right - reserve_more {
                skipped += 1;
                continue;
            }

            if need_sep {
                self.property_text_inset(
                    sep,
                    Rect::new(x, header.y, sep_w, header.h),
                    5.0,
                    s,
                    self.colors.muted.alpha(0.45),
                    items,
                );
                x += sep_w;
            }

            match token {
                SummaryToken::PrimaryText(text) => {
                    let rect = Rect::new(x, header.y, token_w + 6.0, header.h);
                    self.property_text_inset(
                        text,
                        rect,
                        0.0,
                        s,
                        self.colors.text.alpha(0.84),
                        items,
                    );
                }
                SummaryToken::TagChip(tag) => {
                    let chip = Rect::new(x, header.y + (header.h - chip_h) * 0.5, token_w, chip_h);
                    let fg = draw_pastel_chip(self, tag, chip, 5.5, items);
                    let hash_w = self.fonts.measure(FontKind::Ui, chip_s, "#");
                    self.property_text_inset(
                        "#",
                        Rect::new(chip.x + 5.5, chip.y, hash_w + 4.0, chip.h),
                        0.0,
                        chip_s,
                        fg.alpha(0.55),
                        items,
                    );
                    self.property_text_inset(
                        tag,
                        Rect::new(
                            chip.x + 6.5 + hash_w,
                            chip.y,
                            (chip.w - 11.0 - hash_w).max(0.0),
                            chip.h,
                        ),
                        0.0,
                        chip_s,
                        fg,
                        items,
                    );
                }
                SummaryToken::TextPair { key, val } => {
                    let pair = format!("{key}: {val}");
                    self.property_text_inset(
                        &pair,
                        Rect::new(x, header.y, token_w + 6.0, header.h),
                        0.0,
                        chip_s,
                        self.colors.muted.alpha(0.80),
                        items,
                    );
                }
                SummaryToken::BoolFlag { key, checked } => {
                    let cy = header.y + header.h * 0.5;
                    let label = format!("{key}: {}", if *checked { "true" } else { "false" });
                    let label_color = if *checked {
                        self.colors.text.alpha(0.82)
                    } else {
                        self.colors.muted.alpha(0.72)
                    };
                    let text_offset = match self.style.frontmatter.bool_style {
                        plinth_theme::FrontmatterBoolStyle::Switch => {
                            draw_toggle_switch(
                                self,
                                (x + 1.0, cy),
                                *checked,
                                false,
                                size * 0.80,
                                items,
                            );
                            31.0
                        }
                        plinth_theme::FrontmatterBoolStyle::Checkbox => {
                            draw_toggle_switch(
                                self,
                                (x + 1.0, cy),
                                *checked,
                                false,
                                size * 0.80,
                                items,
                            );
                            18.0
                        }
                        plinth_theme::FrontmatterBoolStyle::Text => 0.0,
                    };
                    self.property_text_inset(
                        &label,
                        Rect::new(
                            x + text_offset,
                            header.y,
                            (token_w - text_offset + 4.0).max(0.0),
                            header.h,
                        ),
                        0.0,
                        chip_s,
                        label_color,
                        items,
                    );
                }
            }
            x += token_w;
            drawn += 1;
        }

        if skipped > 0 && max_right - x >= 22.0 {
            let badge = format!("+{skipped}");
            let bw = (self.fonts.measure(FontKind::Ui, chip_s, &badge) + 12.0).ceil();
            if x + 6.0 + bw <= max_right {
                let rect = Rect::new(x + 6.0, header.y + (header.h - chip_h) * 0.5, bw, chip_h);
                let pill_r = self
                    .style
                    .frontmatter
                    .radius
                    .unwrap_or(
                        if self.style.frontmatter.style == plinth_theme::FrontmatterStyle::Pill {
                            5.0
                        } else {
                            0.0
                        },
                    )
                    .min(5.0);
                if self.style.frontmatter.style != plinth_theme::FrontmatterStyle::Minimal {
                    draw_soft_pill(
                        rect,
                        pill_r,
                        self.colors.text.alpha(if self.dark { 0.06 } else { 0.045 }),
                        items,
                    );
                }
                self.property_text_inset(
                    &badge,
                    rect,
                    4.0,
                    chip_s,
                    self.colors.muted.alpha(0.76),
                    items,
                );
            }
        }
    }
}

fn collect_summary_tokens(rows: &[Vec<Inline>], summary: &Inline) -> Vec<SummaryToken> {
    if rows.is_empty() {
        return summary
            .links
            .iter()
            .skip(1)
            .take(5)
            .map(|name| SummaryToken::TextPair {
                key: truncate_chars(name, 14),
                val: "…".into(),
            })
            .collect();
    }

    let mut primary: Option<SummaryToken> = None;
    let mut tags: Vec<SummaryToken> = Vec::new();
    let mut pairs: Vec<SummaryToken> = Vec::new();

    for row in rows {
        let [label, value] = row.as_slice() else {
            continue;
        };
        let key = truncate_chars(&label.text, 14);
        if let Some(encoded) = value.links.first().and_then(|u| u.strip_prefix(YAML_NODE))
            && let Some(node) = YamlNode::decode(encoded)
        {
            match node {
                YamlNode::Seq { items, .. }
                    if items.iter().all(YamlNode::is_scalar) && tags.is_empty() =>
                {
                    for item in items.into_iter().take(3) {
                        if let YamlNode::Text(t) | YamlNode::Number(t) = item
                            && !t.trim().is_empty()
                        {
                            tags.push(SummaryToken::TagChip(truncate_chars(&t, 14)));
                        }
                    }
                }
                YamlNode::Seq { items, .. } => {
                    pairs.push(SummaryToken::TextPair {
                        key,
                        val: format!("[{}]", items.len()),
                    });
                }
                YamlNode::Map { entries, .. } => {
                    pairs.push(SummaryToken::TextPair {
                        key,
                        val: format!("{{{}}}", entries.len()),
                    });
                }
                YamlNode::Bool(b) => pairs.push(SummaryToken::BoolFlag { key, checked: b }),
                YamlNode::Number(n) => pairs.push(SummaryToken::TextPair {
                    key,
                    val: truncate_chars(&n, 16),
                }),
                YamlNode::Text(t) if !t.trim().is_empty() => {
                    if primary.is_none() {
                        primary = Some(SummaryToken::PrimaryText(truncate_chars(&t, 22)));
                    } else {
                        pairs.push(SummaryToken::TextPair {
                            key,
                            val: truncate_chars(&t, 16),
                        });
                    }
                }
                _ => {}
            }
            continue;
        }

        let kind_token = label.links.first().map(String::as_str).unwrap_or("text");
        let kind = Kind::from_id(kind_token).unwrap_or(Kind::Text);
        match kind {
            Kind::List | Kind::MultiSelect => {
                if tags.is_empty() {
                    for tag in value.links.iter().skip(1).take(3) {
                        if !tag.trim().is_empty() {
                            tags.push(SummaryToken::TagChip(truncate_chars(tag, 14)));
                        }
                    }
                } else {
                    let count = value.links.len().saturating_sub(1);
                    if count > 0 {
                        pairs.push(SummaryToken::TextPair {
                            key,
                            val: format!("[{count}]"),
                        });
                    }
                }
            }
            Kind::Checkbox => {
                pairs.push(SummaryToken::BoolFlag {
                    key,
                    checked: value.text == "☑",
                });
            }
            Kind::Select => {
                if let Some(choice) = value.links.get(1)
                    && !choice.trim().is_empty()
                {
                    pairs.push(SummaryToken::TextPair {
                        key,
                        val: truncate_chars(choice, 14),
                    });
                }
            }
            Kind::Number | Kind::Date => {
                if !value.text.trim().is_empty() {
                    pairs.push(SummaryToken::TextPair {
                        key,
                        val: truncate_chars(&value.text, 16),
                    });
                }
            }
            _ => {
                if !value.text.trim().is_empty() {
                    if primary.is_none() {
                        primary = Some(SummaryToken::PrimaryText(truncate_chars(&value.text, 22)));
                    } else {
                        pairs.push(SummaryToken::TextPair {
                            key,
                            val: truncate_chars(&value.text, 16),
                        });
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    if let Some(p) = primary {
        out.push(p);
    }
    out.extend(tags);
    out.extend(pairs.into_iter().take(4));
    out
}
