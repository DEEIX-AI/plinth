//! 东亚不确定宽度标点（`“ ” ‘ ’ — … ·` 等）的上下文选字：
//! 在比例字体下优先跟随前后邻接文字（中日韩或西文）选用配套字体，保证混排引号、
//! 破折号与省略号风格与基线一致；跨范围切片测量和绘制（[`Frame::text_in`] 等）共用完整上下文。

use std::ops::Range;

use harfrust::Script;

use crate::text::font::Fonts;
use crate::text::unicode::{in_cjk_block, is_letter_or_digit, script};
use crate::{Faux, FontKind};

/// 东亚宽度为 A（Ambiguous）且脚本为 Common 的非 ASCII 标点字符。
pub(super) fn contextual(c: char) -> bool {
    let code = c as u32;
    (0xA1..=0x203E).contains(&code)
        && matches!(
            code,
            0xA1
                | 0xA7
                | 0xB6..=0xB7
                | 0xBF
                | 0x2010
                | 0x2013..=0x2016
                | 0x2018..=0x2019
                | 0x201C..=0x201D
                | 0x2020..=0x2022
                | 0x2024..=0x2027
                | 0x2030
                | 0x2032..=0x2033
                | 0x2035
                | 0x203B
                | 0x203E
        )
}

/// 汉字、假名、谚文、注音以及中日韩标点和全角字符。
pub(super) fn is_cjk(c: char) -> bool {
    let s = script(c);
    [
        Script::HAN,
        Script::HIRAGANA,
        Script::KATAKANA,
        Script::HANGUL,
        Script::BOPOMOFO,
    ]
    .contains(&s)
        || in_cjk_block(c)
        || matches!(c as u32, 0xFF01..=0xFF9F | 0xFFE0..=0xFFE6)
}

/// 向前后最多扫描的非上下文字符距离，避免超长段落 O(n²) 扫描。
const SCAN_LIMIT: usize = 256;

/// `(slot, glyph, faux_bold)`。
pub(crate) type ContextGlyph = (u8, u16, bool);

fn line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn cjk(c: char) -> bool {
    !c.is_ascii() && is_cjk(c)
}

fn letter_or_digit(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    is_letter_or_digit(c)
}

struct Neighbour {
    character: Option<char>,
    distance: usize,
    repeated: usize,
}

fn neighbour(chars: impl Iterator<Item = char>, mark: char) -> Neighbour {
    let mut distance = 0;
    let mut repeated = 0;
    for c in chars.take(SCAN_LIMIT) {
        distance += 1;
        if line_break(c) {
            return Neighbour {
                character: None,
                distance,
                repeated,
            };
        }
        if !contextual(c) && !c.is_whitespace() {
            return Neighbour {
                character: Some(c),
                distance,
                repeated,
            };
        }
        if c == mark && repeated == distance - 1 {
            repeated += 1;
        }
    }
    Neighbour {
        character: None,
        distance: distance + 1,
        repeated,
    }
}

/// 整行/整段文本的标点选字上下文，成对引号互看彼此，连续破折号/省略号复用同一次判定。
pub(crate) struct PunctuationContext<'a> {
    text: &'a str,
    repeated: Range<usize>,
    repeated_glyph: Option<ContextGlyph>,
}

impl<'a> PunctuationContext<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            text,
            repeated: 0..0,
            repeated_glyph: None,
        }
    }

    fn apostrophe(&self, at: usize) -> bool {
        self.text[..at]
            .chars()
            .next_back()
            .is_some_and(letter_or_digit)
            && self.text[at + '’'.len_utf8()..]
                .chars()
                .next()
                .is_some_and(letter_or_digit)
    }

    fn mate(
        &self,
        chars: impl Iterator<Item = (usize, char)>,
        c: char,
        mate: char,
    ) -> Option<usize> {
        let mut depth = 0;
        for (at, near) in chars.take(SCAN_LIMIT) {
            if line_break(near) {
                break;
            }
            if near == '’' && (near == c || near == mate) && self.apostrophe(at) {
                continue;
            }
            if near == c {
                depth += 1;
            } else if near == mate {
                if depth == 0 {
                    return Some(at);
                }
                depth -= 1;
            }
        }
        None
    }

    /// 按完整 `text` 的上下文在字节偏移 `at` 处为标点 `c` 选字；无需覆盖主链选字时返回 `None`。
    pub(super) fn glyph(
        &mut self,
        fonts: &mut Fonts,
        kind: FontKind,
        faux: Faux,
        at: usize,
        c: char,
    ) -> Option<ContextGlyph> {
        if self.repeated.contains(&at) {
            return self.repeated_glyph;
        }
        let end = at + c.len_utf8();
        let before = self.text[..at].chars().rev();
        let after = self.text[end..].chars();
        let mut from_font = |near: char, mark: char, other: Option<char>| {
            let (slot, id, faux_bold) = if let Some(weight) = faux.weight {
                let (slot, id) = fonts.resolve_weight(kind, near, weight);
                (slot, id, false)
            } else if faux.bold {
                fonts.resolve_bold(kind, near)
            } else {
                let (slot, id) = fonts.resolve(kind, near);
                (slot, id, false)
            };
            if id == 0 {
                return None;
            }
            let face = fonts.face(slot)?;
            let glyph = face.glyph(mark);
            (glyph != 0 && other.is_none_or(|other| face.glyph(other) != 0))
                .then_some((slot, glyph, faux_bold))
        };
        let quote = match c {
            '‘' => Some(('’', true)),
            '“' => Some(('”', true)),
            '’' if !self.apostrophe(at) => Some(('‘', false)),
            '”' => Some(('“', false)),
            _ => None,
        };
        if let Some((other, opening)) = quote {
            let mate = if opening {
                self.mate(
                    self.text[end..].char_indices().map(|(i, ch)| (end + i, ch)),
                    c,
                    other,
                )
            } else {
                self.mate(self.text[..at].char_indices().rev(), c, other)
            };
            if let Some(mate) = mate {
                let (left, inside, right) = if opening {
                    (at, end..mate, mate + other.len_utf8())
                } else {
                    (mate, mate + other.len_utf8()..at, end)
                };
                let outer = [
                    neighbour(self.text[..left].chars().rev(), c).character,
                    neighbour(self.text[right..].chars(), c).character,
                ];
                let mut select = |near| from_font(near, c, Some(other));
                return if outer == [None, None] {
                    self.text[inside]
                        .chars()
                        .filter(|&near| cjk(near))
                        .find_map(&mut select)
                } else {
                    outer
                        .into_iter()
                        .flatten()
                        .filter(|&near| cjk(near))
                        .find_map(select)
                };
            }
            let neighbours = (
                neighbour(before, c).character,
                neighbour(after, c).character,
            );
            let near = if opening {
                neighbours.0.or(neighbours.1)
            } else {
                neighbours.1.or(neighbours.0)
            };
            return near
                .filter(|&near| cjk(near))
                .and_then(|near| from_font(near, c, None));
        }

        let before = neighbour(before, c);
        let after = neighbour(after, c);
        let repeated =
            matches!(c, '–' | '—' | '―' | '‥' | '…') && (before.repeated > 0 || after.repeated > 0);
        let any_cjk = repeated || matches!(c, '·' | '‧');
        let glyph = if !any_cjk
            && [before.character, after.character]
                .into_iter()
                .flatten()
                .any(|ch| !cjk(ch))
        {
            None
        } else {
            [before.character, after.character]
                .into_iter()
                .flatten()
                .filter(|&near| cjk(near))
                .find_map(|near| from_font(near, c, None))
        };
        if after.distance <= SCAN_LIMIT && after.repeated > 0 {
            let extra = after
                .repeated
                .min(SCAN_LIMIT.saturating_sub(before.distance));
            self.repeated = at..end + extra * c.len_utf8();
            self.repeated_glyph = glyph;
        }
        glyph
    }
}
