//! 一行在行号栏里的部分：行号、Git 改动标记、逐行追溯、书签和折叠箭头。

use super::*;

impl Screen<'_> {
    /// 行号；有光标的行颜色深一些。
    ///
    /// `number` 是复用的缓冲区。
    pub(super) fn draw_number(&self, frame: &mut Frame<'_>, row: &Row<'_>, number: &mut String) {
        let mode = self.app.line_numbers_mode();
        if mode == plinth_config::LineNumbers::Off {
            return;
        }
        let (p, gutter, line) = (&self.app.palette, self.gutter, row.line);
        let is_caret = line == self.caret_line || self.extra_carets.iter().any(|c| c.0 == line);
        let is_hovered = self.app.motion.gutter_hover_line == Some(line);
        let number_color = if self.app.writing_markdown_source() {
            match mode {
                plinth_config::LineNumbers::Sparse => {
                    let reveal = self.app.gutter_reveal();
                    let is_anchor = (line + 1).is_multiple_of(10);
                    if !is_caret && !is_anchor && reveal <= 0.001 {
                        return;
                    }
                    if is_hovered {
                        p.gutter_text_current
                    } else if is_caret {
                        p.gutter_text_current
                            .alpha(p.gutter_text_current.a * (0.85 + 0.15 * reveal))
                    } else if is_anchor {
                        p.gutter_text
                            .alpha(p.gutter_text.a * (0.48 + 0.24 * reveal))
                    } else {
                        p.gutter_text.alpha(p.gutter_text.a * 0.72 * reveal)
                    }
                }
                plinth_config::LineNumbers::All => {
                    if is_caret || is_hovered {
                        p.gutter_text_current
                    } else {
                        p.gutter_text.alpha(p.gutter_text.a * 0.65)
                    }
                }
                plinth_config::LineNumbers::Off => return,
            }
        } else if is_caret || is_hovered {
            p.gutter_text_current
        } else {
            p.gutter_text
        };
        number.clear();
        let shown = line + 1;
        #[expect(
            clippy::let_underscore_must_use,
            reason = "writing to String is infallible"
        )]
        let _ = write!(number, "{shown}");
        let number_x = gutter.right() - GUTTER_PADDING - number.len() as f32 * self.cell;
        frame.text(
            FontKind::Mono,
            self.app.fonts.code,
            number_x,
            row.gutter_baseline,
            number,
            number_color,
            gutter,
        );
    }

    /// 书签绘制在行号左侧的空白处。
    pub(super) fn draw_bookmark(&self, frame: &mut Frame<'_>, row: &Row<'_>) {
        if self.doc.bookmarks().contains(row.line) {
            let gutter = self.gutter;
            let center = (
                gutter.x + GUTTER_PADDING / 2.0 + 1.0,
                row.gutter_y + self.lh / 2.0,
            );
            icons::bookmark(frame, center, self.app.palette.accent, gutter);
        }
    }

    /// 折叠箭头：已折叠的行、鼠标在行号栏上时可折叠的行，以及动画中转动的那一个。
    pub(super) fn draw_fold_arrow(&self, frame: &mut Frame<'_>, row: &Row<'_>) {
        let line = row.line;
        let turn = self
            .turning
            .filter(|&(at, _)| at == line)
            .map(|(_, open)| open);
        if row.collapsed || turn.is_some() || self.foldable.contains(&line) {
            let gutter = self.gutter;
            let column = fold_column(gutter);
            // 折叠箭头位于行号栏中靠近文本的一侧，远离行号。
            let center = (
                column.x + column.w / 2.0 + 1.0,
                row.gutter_y + self.lh / 2.0,
            );
            // 展开时朝下，折叠时朝右，动画中在两者之间转动。
            let open = turn.unwrap_or(if row.collapsed { 0.0 } else { 1.0 });
            let angle = open * std::f32::consts::FRAC_PI_2;
            icons::chevron_turned(frame, center, 6.0, angle, self.app.palette.text_dim, gutter);
        }
    }
}
