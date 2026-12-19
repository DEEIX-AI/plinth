//! 笔记嵌入使用文档内的原子占位。仅绘制标题、目录或定位状态，不读取对方的正文。
use super::{Arc, Cx, Faux, FontKind, Item, Rect, Stroke};
pub(super) struct NoteCard {
    pub(super) title: String,
    pub(super) detail: String,
    link: Option<Arc<str>>,
    pub(super) found: bool,
}

impl NoteCard {
    pub(super) fn new(state: &crate::NoteEmbed, image: &plinth_markdown::Image) -> Self {
        use crate::NoteEmbed;
        use plinth_i18n::t;
        let mut title = image.url.clone();
        let detail = match state {
            NoteEmbed::Pending => t!("preview-markdown-embed-loading").to_owned(),
            NoteEmbed::Missing => t!("preview-markdown-embed-missing").to_owned(),
            NoteEmbed::Ambiguous => t!("preview-markdown-embed-choose").to_owned(),
            NoteEmbed::Found(path) => {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&image.url);
                title = if !image.alt.is_empty() && image.alt != image.url && image.alt != stem {
                    format!("{} · {stem}", image.alt)
                } else {
                    stem.to_owned()
                };
                path.parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| t!("preview-markdown-embed-root").to_owned())
            }
        };
        let link = matches!(state, NoteEmbed::Found(_) | NoteEmbed::Ambiguous)
            .then(|| format!("{}{}", crate::NOTE_EMBED_OPEN, image.url).into());
        let found = matches!(state, NoteEmbed::Found(_));
        let (title, detail) = if found {
            (title, detail)
        } else {
            (format!("{detail} · {title}"), String::new())
        };
        Self {
            title,
            detail,
            link,
            found,
        }
    }
}

impl Cx<'_, '_> {
    pub(super) fn draw_note_card(&mut self, card: &NoteCard, r: Rect, s: f32, out: &mut Vec<Item>) {
        let accent = if card.link.is_some() {
            self.colors.link
        } else {
            self.colors.muted
        };
        out.push(Item::Fill {
            rect: r,
            color: self.colors.code_inline,
            radius: s * 0.44,
        });
        let mut x = r.x + s * 0.6;
        if card.found && r.w >= s * 6. {
            let y = r.y + s * 0.86;
            let right = x + s;
            let bottom = y + s * 1.32;
            let points = [
                (x, y),
                (x + s * 0.65, y),
                (right, y + s * 0.35),
                (right, bottom),
                (x, bottom),
                (x, y),
            ];
            let mut lines: Vec<_> = points
                .windows(2)
                .map(|p| Stroke::Line(p[0].0, p[0].1, p[1].0, p[1].1))
                .collect();
            for dy in [0.62, 0.9] {
                lines.push(Stroke::Line(
                    x + s * 0.22,
                    y + s * dy,
                    right - s * 0.22,
                    y + s * dy,
                ));
            }
            out.push(Item::path(lines, (s * 0.075).max(1.), accent));
            x += s * 1.55;
        }
        let font = FontKind::Ui;
        let title = if card.found { self.colors.text } else { accent };
        for (text, dy, size, bold, color) in [
            (
                &card.title,
                if card.found { 1.0 } else { 0.95 },
                s * 0.92,
                card.found,
                title,
            ),
            (
                &card.detail,
                2.08,
                s * 0.78,
                false,
                if card.found {
                    self.colors.muted
                } else {
                    accent
                },
            ),
        ] {
            if text.is_empty() {
                continue;
            }
            let text = self.fit_embed_text(font, size, text, r.right() - x - s * 2.1);
            let m = self.frame.metrics(font, size);
            out.push(Item::Text {
                x,
                baseline: r.y + dy * s + (m.ascent - m.descent) / 2.,
                text: text.into(),
                font,
                faux: Faux {
                    bold,
                    ..Default::default()
                },
                size,
                color,
                span: None,
            });
        }
        if let Some(url) = &card.link {
            out.push(Item::Link {
                rect: r,
                url: url.clone(),
                underline: None,
            });
        }
    }
}
