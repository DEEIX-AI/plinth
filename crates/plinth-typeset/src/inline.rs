//! 行内文字的排版：拆成一个个字、量宽度、按规则换行，再按样式合成一段段文字。
//!
//! [`Cx::flow_at`] 排一段行内文字（段落、标题、表格单元格都走这里），图片、行内公式、
//! 行内代码的留白各是一个不可再分的单位；换行规则见 [`break_lines`]。坐标和尺寸都是逻辑像素。

use std::path::PathBuf;
use std::sync::Arc;

use crate::TextDirection;
use plinth_markdown::{
    Align, IMAGE_MARK, Inline, Length, Style, is_cjk, is_cjk_letter as is_cjk_ideograph,
};
use plinth_render::{Color, Faux, FontKind, Rect, Stroke};
use unicode_bidi::{BidiInfo, Level};
use unicode_segmentation::UnicodeSegmentation;

use super::math::MathBox;
use super::{Cx, Flow, Item, Para, Span, TextLine};
use crate::ImageStatus;

mod paragraph;

/// 行内文字拆出的一个单位（一个字、图片、行内代码两边的留白）。
/// 查找 emoji 序列的起点时向前看的字符数上限（个）：Unicode 推荐的 emoji 序列最长 10 个
/// 字符（带肤色的多人组合），取 16 留有余量。
const SEQUENCE_LOOKBACK: usize = 16;

/// 字符 `c` 接在 `atoms` 末尾的若干字符之后组成 emoji 序列时，返回序列第一个字符在 `atoms`
/// 中的下标；只看样式 `run` 相同的连续字符，取最长的一个序列。
fn sequence_start(atoms: &[Atom], c: char, run: usize) -> Option<usize> {
    let tail: Vec<char> = atoms
        .iter()
        .rev()
        .take(SEQUENCE_LOOKBACK)
        .map_while(|a| match a.kind {
            AtomKind::Char(p) if a.run == run => Some(p),
            _ => None,
        })
        .collect();
    (1..=tail.len()).rev().find_map(|count| {
        let unit = tail[..count].iter().rev().copied().chain([c]);
        (plinth_emoji::sequence_len(unit) == count + 1).then(|| atoms.len() - count)
    })
}

struct Atom {
    kind: AtomKind,
    /// 宽度（逻辑像素，含排版阶段施加的字距、混排留白或标点挤压）。
    width: f32,
    /// 仅因与后一原子相邻而附加在末尾的视觉留白（如中西文混排间距）；若在该原子后折行则去掉。
    trailing_gap: f32,
    /// 行首开括号挤压时字形相对 `x` 的左移量（逻辑像素）。
    lead_shift: f32,
    /// 在样式表（`atoms` 返回的第二项）中的序号。
    run: usize,
    /// 这一个前面能不能换行。
    brk: bool,
    /// 字素与不可断空格相连的字符，紧急折行也不拆开。
    attached: bool,
    /// 是否空格：折行时行首的空格去掉，行尾的空格不算进底色和链接范围。
    space: bool,
    /// 在原文中的位置（字节偏移，相对顶层块）；由原文生成的文字为 `None`。
    source: Option<u32>,
}

mod note;
use note::NoteCard;

enum AtomKind {
    /// 一个字符（制表符已换成空格）。
    Char(char),
    /// 行内代码或双链按钮两边的留白。
    Pad,
    /// 行内图片。
    Image {
        /// 图片文件的路径。
        path: PathBuf,
        source_len: u32,
        /// 显示高度（逻辑像素），宽度记在同名的 `width` 字段。
        h: f32,
    },
    Remote {
        state: Box<crate::RemoteImage>,
        alt: Arc<str>,
        h: f32,
    },
    /// 笔记嵌入不会进入图片加载或缩放流程。
    Note { card: Box<NoteCard>, h: f32 },
    /// 行内公式：排好的结果和原文（复制、查找用）。
    Math { b: Arc<MathBox>, tex: Arc<str> },
    /// 原文里的硬换行（`<br>`、行尾两个空格）。
    Newline,
}

/// 一段样式解析好以后的字体、字号和颜色。
#[derive(Clone, Copy)]
struct RunStyle {
    /// 字体（正文用界面字体，行内代码用等宽字体）。
    font: FontKind,
    /// 模拟粗体、斜体。
    faux: Faux,
    /// 字号（逻辑像素）。
    size: f32,
    /// 文字颜色。
    color: Color,
    /// 样式位（`Style` 的位或）：决定底色、下划线、删除线、链接。
    flags: u16,
    /// 链接在 `Inline::links` 中的序号，从 1 起；不是链接时为 0。
    link: u16,
    /// 是否为 `[[WikiLink]]` 双向链接（按内联按钮绘制）。
    wiki: bool,
    /// 基线上移多少（脚注编号是上标）。
    rise: f32,
    /// 图片加载失败时的替代文字胶囊样式。
    broken: bool,
}

fn link_group_has_image(
    runs_list: &[(std::ops::Range<usize>, Style)],
    text: &str,
    ri: usize,
) -> bool {
    let link = runs_list[ri].1.link;
    if link == 0 {
        return false;
    }
    let mut start = ri;
    while start > 0 && runs_list[start - 1].1.link == link {
        start -= 1;
    }
    runs_list[start..]
        .iter()
        .take_while(|(_, s)| s.link == link)
        .any(|(r, _)| text[r.clone()].contains(IMAGE_MARK))
}

/// 两个相邻 `Style` 是否属于同一个行内代码胶囊（展开的反引号与正文合并，紧邻的两个独立行内代码分开）。
fn same_code_capsule_style(a: Style, b: Style) -> bool {
    a.has(Style::CODE)
        && b.has(Style::CODE)
        && (a.has(Style::SYNTAX) || b.has(Style::SYNTAX) || a == b)
}

/// 两个相邻 `RunStyle` 是否属于同一个行内代码胶囊。
fn same_code_capsule_run(a: RunStyle, b: RunStyle) -> bool {
    !a.wiki
        && !b.wiki
        && (a.flags & Style::CODE != 0)
        && (b.flags & Style::CODE != 0)
        && ((a.flags & Style::SYNTAX != 0)
            || (b.flags & Style::SYNTAX != 0)
            || (a.flags == b.flags && a.link == b.link))
}

/// Frozen clean upstream line break above the active editing line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PinnedBreak {
    /// Exclusive block-relative source byte end of the last mapped atom on this clean line.
    end_source: u32,
    /// Number of `Style::SYNTAX` atoms present on this clean line.
    syntax_atoms: u32,
    /// Whether this clean line terminated at an explicit hard [`AtomKind::Newline`].
    hard_break: bool,
}

fn atom_source_end(atom: &Atom) -> Option<u32> {
    let start = atom.source?;
    let len = match &atom.kind {
        AtomKind::Char(c) => c.len_utf8() as u32,
        AtomKind::Image { source_len, .. } => *source_len,
        AtomKind::Newline => 1,
        _ => 1,
    };
    Some(start.saturating_add(len))
}

fn apply_pinned_breaks(
    atoms: &[Atom],
    runs: &[RunStyle],
    width: f32,
    first_indent: f32,
    align: Align,
    para: Para,
    pins: &[PinnedBreak],
) -> Option<Vec<std::ops::Range<usize>>> {
    if pins.is_empty() || atoms.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(pins.len() + 2);
    let mut r_start = 0usize;
    for pin in pins {
        if r_start >= atoms.len() {
            break;
        }
        if pin.hard_break {
            let Some(nl_rel) = atoms[r_start..]
                .iter()
                .position(|a| matches!(a.kind, AtomKind::Newline))
            else {
                break;
            };
            let at = r_start + nl_rel;
            let slice = &atoms[r_start..at];
            let syntax_count = slice
                .iter()
                .filter(|a| runs[a.run].flags & Style::SYNTAX != 0)
                .count() as u32;
            let has_preedit = slice
                .iter()
                .any(|a| runs[a.run].flags & Style::PREEDIT != 0);
            let inset = if r_start == 0 { first_indent } else { 0.0 };
            if syntax_count != pin.syntax_atoms
                || has_preedit
                || inset + paragraph::visible_width(slice) > width + FIT_EPSILON
            {
                break;
            }
            out.push(r_start..at);
            r_start = at + 1;
            continue;
        }
        let Some(rel) = atoms[r_start..]
            .iter()
            .position(|a| a.source.is_some_and(|s| s >= pin.end_source))
        else {
            break;
        };
        let mut at = r_start + rel;
        while at > r_start && atoms[at].attached && atoms[at - 1].source.is_none() {
            at -= 1;
        }
        if at <= r_start {
            break;
        }
        let slice = &atoms[r_start..at];
        if slice.iter().any(|a| matches!(a.kind, AtomKind::Newline)) {
            break;
        }
        let syntax_count = slice
            .iter()
            .filter(|a| runs[a.run].flags & Style::SYNTAX != 0)
            .count() as u32;
        let has_preedit = slice
            .iter()
            .any(|a| runs[a.run].flags & Style::PREEDIT != 0);
        let inset = if r_start == 0 { first_indent } else { 0.0 };
        if syntax_count != pin.syntax_atoms
            || has_preedit
            || inset + paragraph::visible_width(slice) > width + FIT_EPSILON
        {
            break;
        }
        out.push(r_start..at);
        r_start = at;
        while r_start < atoms.len() && atoms[r_start].space {
            r_start += 1;
        }
    }
    if out.is_empty() {
        return None;
    }
    if r_start < atoms.len()
        || atoms
            .last()
            .is_some_and(|a| matches!(a.kind, AtomKind::Newline) && a.source.is_some())
    {
        let tail = &atoms[r_start..];
        let mut tail_lines = break_lines(tail, width, 0.0);
        if para.balance && matches!(align, Align::None | Align::Left | Align::Center) {
            paragraph::balance(tail, width, &mut tail_lines);
        } else if para.prose && matches!(align, Align::None | Align::Left) {
            paragraph::optimize(tail, width, 0.0, &mut tail_lines);
        }
        out.extend(
            tail_lines
                .into_iter()
                .map(|r| (r.start + r_start)..(r.end + r_start)),
        );
    }
    Some(out)
}

impl Cx<'_, '_> {
    /// Computes frozen upstream line breaks from the clean (unrevealed, non-preedit) `Inline`
    /// for all lines strictly above `caret` (block-relative byte offset).
    pub(crate) fn clean_upstream_breaks(
        &mut self,
        clean: &Inline,
        width: f32,
        para: Para,
        caret: usize,
    ) -> Vec<PinnedBreak> {
        let align = match para.align {
            Align::None => clean.align,
            align => align,
        };
        let first_indent =
            if para.first_line_indent > 0.0 && matches!(align, Align::None | Align::Left) {
                para.first_line_indent.min((width - para.size).max(0.0))
            } else {
                0.0
            };
        let (atoms, runs, _, _) = self.atoms(clean, para, width);
        let mut lines = break_lines(&atoms, width, first_indent);
        if para.balance && matches!(align, Align::None | Align::Left | Align::Center) {
            paragraph::balance(&atoms, width, &mut lines);
        } else if para.prose && matches!(align, Align::None | Align::Left) {
            paragraph::optimize(&atoms, width, first_indent, &mut lines);
        }
        if lines.len() <= 1 {
            return Vec::new();
        }
        let mut pins = Vec::new();
        for m in 0..(lines.len() - 1) {
            let range = &lines[m];
            let hard_nl = atoms
                .get(range.end)
                .filter(|a| matches!(a.kind, AtomKind::Newline));
            let end_source = if let Some(nl) = hard_nl {
                atoms[lines[m + 1].start..]
                    .iter()
                    .find_map(|a| a.source)
                    .or_else(|| nl.source.map(|s| s.saturating_add(1)))
            } else {
                atoms[range.clone()].iter().rev().find_map(atom_source_end)
            };
            let Some(end_source) = end_source else {
                break;
            };
            if caret < end_source as usize {
                break;
            }
            let syntax_atoms = atoms[range.clone()]
                .iter()
                .filter(|a| runs[a.run].flags & Style::SYNTAX != 0)
                .count() as u32;
            pins.push(PinnedBreak {
                end_source,
                syntax_atoms,
                hard_break: hard_nl.is_some(),
            });
        }
        pins
    }

    /// Lays out `inline` while pinning clean upstream line breaks strictly above the live caret.
    #[allow(
        clippy::too_many_arguments,
        reason = "internal helper mirrors flow_at with explicit upstream break pins"
    )]
    pub(crate) fn flow_pinned(
        &mut self,
        inline: &Inline,
        x: f32,
        y: f32,
        width: f32,
        para: Para,
        pins: &[PinnedBreak],
        out: &mut Vec<Item>,
    ) -> Flow {
        self.flow_at_inner(inline, x, y, width, para, pins, out)
    }
}

impl Cx<'_, '_> {
    fn style_of(
        &self,
        style: Style,
        para: Para,
        link_target: Option<&plinth_markdown::note_links::LinkTarget>,
    ) -> RunStyle {
        let code = style.has(Style::CODE);
        let note = style.has(Style::NOTE);
        let (sup, sub) = (style.has(Style::SUP), style.has(Style::SUB));
        let size = if code {
            para.size * self.style.inline_code_scale
        } else if note || sup || sub {
            para.size * 0.75
        } else if style.has(Style::SMALL) {
            para.size * 0.85
        } else {
            para.size
        };
        let emphatic = style.has(Style::EMPHASIS);
        let strong = style.has(Style::STRONG);
        let mark = style.has(Style::MARK);
        let elements = &self.colors.elements;
        let font = if code {
            FontKind::Mono
        } else if emphatic && self.style.em_font {
            FontKind::BodyEmphasis
        } else {
            para.font
        };
        let weight = if code {
            None
        } else if strong {
            let base_strong = self.style.strong_weight.or(para.weight);
            match (base_strong, para.weight) {
                (Some(sw), Some(pw)) if pw >= 400 => Some(sw.max(pw.saturating_add(150).min(800))),
                (sw, _) => sw,
            }
        } else {
            para.weight
        };
        let is_button_link = style.link != 0 && link_target.is_some_and(|t| t.is_button());
        let wiki = is_button_link && self.style.wikilink_style != plinth_theme::WikilinkStyle::Text;
        RunStyle {
            font,
            faux: Faux {
                bold: !code && (para.bold || strong),
                italic: emphatic && !self.style.em_font,
                weight,
            },
            size,
            color: if style.has(Style::SYNTAX) {
                self.colors
                    .elements
                    .syntax_marker
                    .unwrap_or(self.colors.muted)
            } else if style.link != 0 || note {
                if wiki {
                    self.colors.wikilink_text
                } else if is_button_link {
                    self.colors.elements.wikilink.unwrap_or(self.colors.link)
                } else {
                    self.colors.link
                }
            } else {
                let mut color = para.color;
                for override_color in [
                    strong.then_some(elements.strong).flatten(),
                    emphatic.then_some(elements.em).flatten(),
                    mark.then_some(elements.mark_text).flatten(),
                    code.then_some(elements.inline_code_text).flatten(),
                ]
                .into_iter()
                .flatten()
                {
                    color = override_color;
                }
                color
            },
            flags: if para.strike && !style.has(Style::SYNTAX) {
                style.flags | Style::STRIKE
            } else {
                style.flags
            },
            link: style.link,
            wiki,
            rise: if note || sup {
                para.size * 0.35
            } else if sub {
                -para.size * 0.15
            } else {
                0.0
            },
            broken: false,
        }
    }

    /// 返回图片 `url` 的本地路径（网址的图片是下载到的缓存文件）和显示大小（逻辑像素）。
    ///
    /// 无法显示（读不了、下载不了、不让联网）时返回 `None`；还在读时大小为 0。
    fn image(
        &mut self,
        image: &plinth_markdown::Image,
        room: f32,
        url: &str,
        mut path: PathBuf,
    ) -> Option<(PathBuf, f32, f32)> {
        let mut status = self.images.image_status(&path);
        if image.wiki
            && matches!(status, Some(ImageStatus::Failed))
            && let Some(other) = self.images.wiki_image_fallback(url)
        {
            path = other.to_owned();
            status = self.images.image_status(&path);
        }
        let (width, height) = match status {
            Some(ImageStatus::Ready {
                width,
                height,
                density,
            }) => (width / density.max(1), height / density.max(1)),
            Some(ImageStatus::Failed) => return None,
            Some(ImageStatus::Loading) => return Some((path, 0.0, 0.0)),
            None => {
                self.wanted.push((path.clone(), url.to_owned()));
                return Some((path, 0.0, 0.0));
            }
        };
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        // 百分比按一行的宽度算（README 里 `width="49.45%"` 的几张图并排）。
        // 只量宽度、不限行宽时（`room` 无穷大）按原图大小。
        let width = image.width.and_then(|width| match width {
            Length::Px(px) => Some(px),
            Length::Percent(p) if room.is_finite() => {
                Some((room * p as f32 / 10000.0).floor().max(1.0) as u32)
            }
            Length::Percent(_) => None,
        });
        // HTML 写了宽或高时按它，只写其中一项时另一项按比例计算。
        let zoom = image.zoom.map_or(1.0, |z| z as f32 / 100.0);
        let (w, h) = match (width, image.height) {
            (Some(ww), Some(hh)) => (ww as f32, hh as f32),
            (Some(ww), None) => (ww as f32, h * ww as f32 / w),
            (None, Some(hh)) => (w * hh as f32 / h, hh as f32),
            (None, None) => (w * zoom, h * zoom),
        };
        // 不超过一行的宽度，按比例缩小。
        let fit = (room / w).min(1.0);
        Some((path, (w * fit).floor().max(1.0), (h * fit).floor().max(1.0)))
    }

    /// 把行内文字拆成一个个字，量好宽度、标好哪里能换行。
    fn atoms(
        &mut self,
        inline: &Inline,
        para: Para,
        room: f32,
    ) -> (
        Vec<Atom>,
        Vec<RunStyle>,
        Option<Directions>,
        Option<ShapedPool>,
    ) {
        let mut atoms: Vec<Atom> = Vec::with_capacity(inline.text.len());
        let mut runs = Vec::new();
        let mut images = inline.images.iter();
        let runs_list: Vec<(std::ops::Range<usize>, Style)> = inline.runs().collect();
        for (ri, (range, style)) in runs_list.iter().enumerate() {
            let range = range.clone();
            let style = *style;
            let link_target = inline.link_target(style.link);
            let mut st = self.style_of(style, para, link_target.as_ref());
            if st.wiki && link_group_has_image(&runs_list, &inline.text, ri) {
                st.wiki = false;
            }
            let run = runs.len();
            runs.push(st);
            if style.has(Style::MATH) {
                let tex = &inline.text[range.clone()];
                let math_color = self.colors.elements.math.color.unwrap_or(st.color);
                let params = crate::math::MathParams {
                    scale: self.style.math.scale,
                    rule_thickness: self.style.math.rule_thickness,
                };
                let b = crate::math::layout_with_params(
                    self.fonts, self.dark, tex, st.size, false, math_color, params,
                );
                let width = b.w;
                let brk = !atoms.is_empty() && !prev_forbids_break_after(&atoms);
                atoms.push(Atom {
                    kind: AtomKind::Math {
                        b: Arc::new(b),
                        tex: tex.into(),
                    },
                    width,
                    trailing_gap: 0.0,
                    lead_shift: 0.0,
                    run,
                    brk,
                    attached: false,
                    space: false,
                    source: source_of(inline, range.start),
                });
                continue;
            }
            let wiki = st.wiki;
            let prev_is_wiki = wiki && ri > 0 && runs_list[ri - 1].1.link == style.link;
            let next_is_wiki =
                wiki && ri + 1 < runs_list.len() && runs_list[ri + 1].1.link == style.link;
            let wiki_inner_pad = self.style.wikilink_padding_x.map_or_else(
                || (st.size * 0.38).round().max(5.0),
                |em| (st.size * em).round(),
            );
            let wiki_outer_gap = (st.size * 0.14).round().max(2.0);
            let code = style.has(Style::CODE) && !wiki;
            let prev_is_code =
                code && ri > 0 && same_code_capsule_style(runs_list[ri - 1].1, style);
            let next_is_code = code
                && ri + 1 < runs_list.len()
                && same_code_capsule_style(style, runs_list[ri + 1].1);
            let slot_w = if code {
                self.fonts
                    .advance_faux(FontKind::Mono, Faux::default(), st.size, '`')
            } else {
                0.0
            };
            let inner_pad = self.style.inline_code_padding_x.map_or_else(
                || (st.size * 0.28).round().max(3.0),
                |em| (st.size * em).round(),
            );
            let margin_st = RunStyle {
                flags: st.flags & !(Style::CODE | Style::MARK | Style::STRIKE),
                link: 0,
                wiki: false,
                ..st
            };
            if wiki && !prev_is_wiki {
                push_wiki_open_pads(
                    &mut atoms,
                    &mut runs,
                    run,
                    margin_st,
                    wiki_inner_pad,
                    wiki_outer_gap,
                );
            } else if code && !prev_is_code {
                let open_w = if style.has(Style::SYNTAX) {
                    inline.text[range.clone()]
                        .chars()
                        .map(|c| {
                            let c = if c == '\t' { ' ' } else { c };
                            self.fonts.advance_faux(st.font, st.faux, st.size, c)
                        })
                        .sum()
                } else {
                    0.0
                };
                let outer_left = (slot_w - open_w).max(0.0);
                let can_brk = !atoms.is_empty() && !prev_forbids_break_after(&atoms);
                if outer_left > 0.01 {
                    let margin_run = runs.len();
                    runs.push(margin_st);
                    atoms.push(Atom {
                        kind: AtomKind::Pad,
                        width: outer_left,
                        trailing_gap: 0.0,
                        lead_shift: 0.0,
                        run: margin_run,
                        brk: can_brk,
                        attached: false,
                        space: false,
                        source: None,
                    });
                }
                atoms.push(Atom {
                    kind: AtomKind::Pad,
                    width: inner_pad,
                    trailing_gap: 0.0,
                    lead_shift: 0.0,
                    run,
                    brk: outer_left <= 0.01 && can_brk,
                    attached: outer_left > 0.01,
                    space: false,
                    source: None,
                });
            }
            let start = range.start;
            for (i, c) in inline.text[range.clone()].char_indices() {
                let source = inline
                    .char_source_of(start + i)
                    .and_then(|s| u32::try_from(s).ok());
                if c == IMAGE_MARK {
                    let source = source.or_else(|| source_of(inline, start + i));
                    let Some(image) = images.next() else { continue };
                    if image.wiki
                        && let Some(note) = self.images.note_embed(&image.url)
                    {
                        let card = NoteCard::new(note, image);
                        let w = self
                            .fonts
                            .measure(FontKind::Ui, st.size * 0.92, &card.title)
                            .max(
                                self.fonts
                                    .measure(FontKind::Ui, st.size * 0.78, &card.detail),
                            );
                        atoms.push(Atom {
                            kind: AtomKind::Note {
                                h: st.size * if card.found { 3.05 } else { 1.9 },
                                card: Box::new(card),
                            },
                            width: (w + st.size * 4.5)
                                .clamp(st.size * 9., st.size * 22.)
                                .min(room.max(0.)),
                            trailing_gap: 0.,
                            lead_shift: 0.,
                            run,
                            brk: !atoms.is_empty() && !prev_forbids_break_after(&atoms),
                            attached: false,
                            space: false,
                            source,
                        });
                        continue;
                    }
                    let url = image
                        .dark
                        .as_deref()
                        .filter(|_| self.dark)
                        .unwrap_or(&image.url);
                    let path = (self.image_path)(url);
                    if let Some(state) = self.images.remote_placeholder(url, path.as_deref()) {
                        if let crate::RemoteImage::Loading(key) = &state
                            && self.images.image_status(key).is_none()
                        {
                            self.wanted.push((key.clone(), url.to_owned()));
                        }
                        let (status, action) = state.labels();
                        let alt = image.alt.trim();
                        let w = self.fonts.measure(FontKind::Ui, 13., status)
                            + self.fonts.measure(FontKind::Ui, 13., action)
                            + if alt.is_empty() {
                                0.
                            } else {
                                self.fonts.measure(FontKind::Ui, 13., alt).min(148.) + 12.
                            };
                        // Leave room for the image icon and a separate source toggle.
                        atoms.push(Atom {
                            kind: AtomKind::Remote {
                                state: Box::new(state),
                                alt: alt.into(),
                                h: 36.,
                            },
                            width: (w.ceil() + 92.).min(room.max(0.)),
                            trailing_gap: 0.,
                            lead_shift: 0.,
                            run,
                            brk: !atoms.is_empty() && !prev_forbids_break_after(&atoms),
                            attached: false,
                            space: false,
                            source,
                        });
                        continue;
                    }
                    match path.and_then(|path| self.image(image, room, url, path)) {
                        Some((path, w, h)) => {
                            let brk = !atoms.is_empty() && !prev_forbids_break_after(&atoms);
                            atoms.push(Atom {
                                kind: AtomKind::Image {
                                    path,
                                    h,
                                    source_len: image.source_len,
                                },
                                width: w,
                                trailing_gap: 0.0,
                                lead_shift: 0.0,
                                run,
                                brk,
                                attached: false,
                                space: false,
                                source,
                            });
                        }
                        // 无法显示时以淡色胶囊占位展示替代文字，并与原文位置保持对齐。
                        None => {
                            let broken_st = RunStyle {
                                font: para.font,
                                faux: Faux::default(),
                                size: st.size,
                                color: self.colors.muted,
                                flags: st.flags & !Style::CODE,
                                link: st.link,
                                wiki: false,
                                rise: st.rise,
                                broken: true,
                            };
                            let broken_run = runs.len();
                            runs.push(broken_st);
                            let pad = (broken_st.size * 0.3).round();
                            let brk = !atoms.is_empty() && !prev_forbids_break_after(&atoms);
                            atoms.push(Atom {
                                kind: AtomKind::Pad,
                                width: pad,
                                trailing_gap: 0.0,
                                lead_shift: 0.0,
                                run: broken_run,
                                brk,
                                attached: false,
                                space: false,
                                source: None,
                            });
                            // 短名定位失败时保留路径和可选别名，尺寸不参与占位文案。
                            let alt = if image.wiki
                                && image.alt != image.url
                                && !image.alt.is_empty()
                            {
                                std::borrow::Cow::Owned(format!("{} ({})", image.url, image.alt))
                            } else if image.wiki {
                                std::borrow::Cow::Borrowed(image.url.as_str())
                            } else if self.missing_image.is_none() && image.alt.is_empty() {
                                std::borrow::Cow::Borrowed(plinth_i18n::t!(
                                    "preview-markdown-image-alt"
                                ))
                            } else {
                                std::borrow::Cow::Borrowed(image.alt.as_str())
                            };
                            if let Some(label) = self.missing_image {
                                for c in label.chars().chain((!alt.is_empty()).then_some(' ')) {
                                    self.push_char(&mut atoms, c, broken_run, broken_st, source);
                                }
                            }
                            for c in alt.chars() {
                                self.push_char(&mut atoms, c, broken_run, broken_st, source);
                            }
                            atoms.push(Atom {
                                kind: AtomKind::Pad,
                                width: pad,
                                trailing_gap: 0.0,
                                lead_shift: 0.0,
                                run: broken_run,
                                brk: false,
                                attached: true,
                                space: false,
                                source: None,
                            });
                        }
                    }
                    continue;
                }
                if c == '\n' {
                    atoms.push(Atom {
                        kind: AtomKind::Newline,
                        width: 0.0,
                        trailing_gap: 0.0,
                        lead_shift: 0.0,
                        run,
                        brk: true,
                        attached: false,
                        space: false,
                        // 显式换行保存的是下一行的起点，不能用 "\n" 的字节数推算 HTML 长度。
                        source: inline
                            .char_source_of(start + i + 1)
                            .and_then(|s| u32::try_from(s).ok()),
                    });
                    continue;
                }
                self.push_char(&mut atoms, c, run, st, source);
            }
            if wiki && !next_is_wiki {
                let next_run = runs_list
                    .get(ri + 1)
                    .map(|(r, s)| (&inline.text[r.clone()], *s));
                push_wiki_close_pads(
                    &mut atoms,
                    &mut runs,
                    run,
                    margin_st,
                    next_run,
                    wiki_inner_pad,
                    wiki_outer_gap,
                );
            } else if code && !next_is_code {
                let close_w = if style.has(Style::SYNTAX) && prev_is_code {
                    inline.text[range.clone()]
                        .chars()
                        .map(|c| {
                            let c = if c == '\t' { ' ' } else { c };
                            self.fonts.advance_faux(st.font, st.faux, st.size, c)
                        })
                        .sum()
                } else {
                    0.0
                };
                let outer_right = (slot_w - close_w).max(0.0);
                atoms.push(Atom {
                    kind: AtomKind::Pad,
                    width: inner_pad,
                    trailing_gap: 0.0,
                    lead_shift: 0.0,
                    run,
                    brk: false,
                    attached: true,
                    space: false,
                    source: None,
                });
                if outer_right > 0.01 {
                    let margin_run = runs.len();
                    runs.push(margin_st);
                    atoms.push(Atom {
                        kind: AtomKind::Pad,
                        width: outer_right,
                        trailing_gap: 0.0,
                        lead_shift: 0.0,
                        run: margin_run,
                        brk: false,
                        attached: true,
                        space: false,
                        source: None,
                    });
                }
            }
        }
        // 图片与公式后面可以换行，但附属原子与禁则行首标点应跟随前文。
        for i in 1..atoms.len() {
            if atoms[i].attached {
                continue;
            }
            let allows = match atoms[i].kind {
                AtomKind::Char(c) => {
                    !no_break_before(c) && !matches!(c, '\u{00a0}' | '\u{202f}' | '\u{2060}')
                }
                _ => true,
            };
            if allows
                && matches!(
                    atoms[i - 1].kind,
                    AtomKind::Image { .. }
                        | AtomKind::Remote { .. }
                        | AtomKind::Note { .. }
                        | AtomKind::Math { .. }
                )
            {
                atoms[i].brk = true;
            }
        }
        let directions = self.apply_unicode_layout(&mut atoms, &runs, para.direction);
        let spacing = para.letter_spacing.unwrap_or(self.letter_spacing);
        let shaped_pool =
            self.apply_proportional_shaping(&mut atoms, &runs, spacing == 0.0, directions.as_ref());
        self.apply_typography(&mut atoms, &runs);
        if spacing != 0.0 {
            apply_letter_spacing(&mut atoms, &runs, spacing);
        }
        (atoms, runs, directions, shaped_pool)
    }

    /// 对比例字体、非等宽、非 RTL、非复杂脚本的连续字符段执行缓存化的 `harfrust` 整形，
    /// 同步更新原子宽度、连写不可断标记并填充旁路预整形字形池。
    fn apply_proportional_shaping(
        &mut self,
        atoms: &mut [Atom],
        runs: &[RunStyle],
        ligatures: bool,
        directions: Option<&Directions>,
    ) -> Option<ShapedPool> {
        let is_proportional_run = |st: RunStyle| {
            st.flags & Style::CODE == 0
                && matches!(
                    st.font,
                    FontKind::Body
                        | FontKind::Heading
                        | FontKind::BodyEmphasis
                        | FontKind::Ui
                        | FontKind::Math
                )
        };
        let has_candidate = atoms.iter().enumerate().any(|(idx, atom)| {
            matches!(atom.kind, AtomKind::Char(c) if !plinth_render::needs_shaping(c))
                && is_proportional_run(runs[atom.run])
                && directions.is_none_or(|d| !d.levels[idx].is_rtl())
        });
        if !has_candidate {
            return None;
        }
        let mut para_text = String::with_capacity(atoms.len());
        let mut byte_starts = Vec::with_capacity(atoms.len() + 1);
        for atom in atoms.iter() {
            byte_starts.push(para_text.len());
            match atom.kind {
                AtomKind::Char(c) => para_text.push(c),
                AtomKind::Newline => para_text.push('\n'),
                _ => para_text.push('\u{fffc}'),
            }
        }
        byte_starts.push(para_text.len());

        let mut pool = ShapedPool {
            glyphs: Vec::with_capacity(atoms.len()),
            atoms: vec![(ATOM_UNSHAPED, 0, 0.0); atoms.len()],
        };
        let mut i = 0;
        while i < atoms.len() {
            let AtomKind::Char(c) = atoms[i].kind else {
                i += 1;
                continue;
            };
            let run = atoms[i].run;
            let st = runs[run];
            let rtl = directions.is_some_and(|d| d.levels[i].is_rtl());
            if !is_proportional_run(st) || rtl || plinth_render::needs_shaping(c) {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < atoms.len() {
                let AtomKind::Char(nc) = atoms[j].kind else {
                    break;
                };
                let next_rtl = directions.is_some_and(|d| d.levels[j].is_rtl());
                if atoms[j].run != run || next_rtl || plinth_render::needs_shaping(nc) {
                    break;
                }
                j += 1;
            }
            let byte_range = byte_starts[i]..byte_starts[j];
            let shaped = self.fonts.shape_proportional_in(
                st.font, st.faux, st.size, &para_text, byte_range, ligatures,
            );
            let count = j - i;
            if shaped.advances.len() != count {
                i = j;
                continue;
            }
            let mut orig_x = vec![0.0f32; count];
            let mut acc = 0.0f32;
            for (k, &w) in shaped.advances.iter().enumerate() {
                orig_x[k] = acc;
                atoms[i + k].width = w;
                acc += w;
            }
            for &cont in &shaped.ligature_continuations {
                let idx = i + cont as usize;
                if idx < j {
                    atoms[idx].brk = false;
                    atoms[idx].attached = true;
                }
            }
            // `shaped.glyphs` 已按 `char_index` 单调递增排列。
            let base_g = pool.glyphs.len() as u32;
            pool.glyphs.extend(shaped.glyphs);
            let end_g = pool.glyphs.len() as u32;
            let mut cursor = base_g;
            for (k, &ox) in orig_x.iter().enumerate().take(count) {
                let start = cursor;
                while cursor < end_g && pool.glyphs[cursor as usize].char_index as usize == k {
                    cursor += 1;
                }
                pool.atoms[i + k] = (start, cursor, ox);
            }
            i = j;
        }
        Some(pool)
    }

    fn apply_unicode_layout(
        &mut self,
        atoms: &mut [Atom],
        runs: &[RunStyle],
        direction: TextDirection,
    ) -> Option<Directions> {
        let special = atoms.iter().any(|atom| match atom.kind {
            AtomKind::Char(c) => {
                plinth_render::needs_shaping(c)
                    || plinth_render::needs_bidi(c)
                    || plinth_render::has_complex_line_breaks(c)
                    || matches!(c, '\u{00a0}' | '\u{202f}' | '\u{2060}')
            }
            _ => false,
        });
        if !special && direction != TextDirection::Rtl {
            return None;
        }

        let text: String = atoms
            .iter()
            .map(|atom| match atom.kind {
                AtomKind::Char(c) => c,
                AtomKind::Newline => '\n',
                _ => '\u{fffc}',
            })
            .collect();
        let directions = Directions::new(&text, direction);
        let mut offset = 0;
        for grapheme in text.graphemes(true) {
            let end = offset + grapheme.chars().count();
            for atom in &mut atoms[offset + 1..end] {
                atom.attached = true;
                atom.brk = false;
            }
            offset = end;
        }
        let characters: Vec<char> = text.chars().collect();
        for (i, allowed) in plinth_render::line_breaks(&text).enumerate().skip(1) {
            let (before, after) = (characters[i - 1], characters[i]);
            if matches!(before, '\u{00a0}' | '\u{202f}' | '\u{2060}')
                || matches!(after, '\u{00a0}' | '\u{202f}' | '\u{2060}')
            {
                atoms[i].brk = false;
                atoms[i].attached = true;
            } else if allowed
                && !atoms[i].attached
                && (plinth_render::has_complex_line_breaks(before)
                    || plinth_render::has_complex_line_breaks(after))
            {
                atoms[i].brk = !no_break_before(after) && !no_break_after(before);
            }
        }
        let mut i = 0;
        while i < atoms.len() {
            if !matches!(atoms[i].kind, AtomKind::Char(_)) {
                i += 1;
                continue;
            }
            let run = atoms[i].run;
            let level = directions.as_ref().map(|d| d.levels[i]);
            let end = i + atoms[i..]
                .iter()
                .enumerate()
                .take_while(|(n, atom)| {
                    matches!(atom.kind, AtomKind::Char(_))
                        && atom.run == run
                        && directions.as_ref().map(|d| d.levels[i + n]) == level
                })
                .count();
            let rtl = level.is_some_and(|level| level.is_rtl());
            if rtl
                || characters[i..end]
                    .iter()
                    .copied()
                    .any(plinth_render::needs_shaping)
            {
                let st = runs[run];
                let text: String = characters[i..end].iter().collect();
                let widths = self
                    .fonts
                    .shaped_advances(st.font, st.faux, st.size, &text, rtl);
                for (atom, width) in atoms[i..end].iter_mut().zip(widths) {
                    atom.width = width;
                }
            }
            i = end;
        }
        directions
    }

    /// 排版微调：中西文/数字混排自动视觉留白与连续全角标点挤压（拉丁字偶字距已由
    /// [`Self::apply_proportional_shaping`] 统一交给 `harfrust` 处理）。
    ///
    /// 所有调整仅体现在 `Atom::width` 与 `Span::advances` 中，绝不改写 Markdown 原文，
    /// 并由 `Frame::paint_shaped_span` / `Frame::text_faux_advances` 按同一份宽度绘制，确保光标、命中与选区完全精确。
    fn apply_typography(&mut self, atoms: &mut [Atom], runs: &[RunStyle]) {
        // 中西文视觉留白严格窄于当前字体的真实空格宽（上限 0.16 em、约 CSS text-autospace 的 1/7 em），
        // 既提供柔和的视觉呼吸感，又让用户可分辨是否手打了真实空格，并保证在中西文交界键入空格时光标单调右移。
        const CJK_LATIN_MAX_EM: f32 = 0.16;
        const CJK_LATIN_SPACE_RATIO: f32 = 0.60;
        const CJK_MATH_EM: f32 = 0.16;
        for i in 1..atoms.len() {
            let st0 = runs[atoms[i - 1].run];
            let st1 = runs[atoms[i].run];
            if (st0.flags | st1.flags) & Style::CODE != 0 {
                continue;
            }
            match (&atoms[i - 1].kind, &atoms[i].kind) {
                (AtomKind::Char(a), AtomKind::Char(b)) => {
                    let (a, b) = (*a, *b);
                    // 1. 中日韩文字与拉丁字母/ASCII 数字之间的自动视觉间距（仅显示层）。
                    // 拉丁字偶调整与支持 `chws` 字体的全角标点挤压已由统一的 `harfrust` 整形完成。
                    if (is_cjk_ideograph(a) && is_latin_or_digit(b))
                        || (is_latin_or_digit(a) && is_cjk_ideograph(b))
                    {
                        let sz = st0.size.min(st1.size);
                        let space = self.fonts.advance_faux(
                            para_font(st0.font, st1.font),
                            Faux::default(),
                            sz,
                            ' ',
                        );
                        let gap = (sz * CJK_LATIN_MAX_EM)
                            .min(space * CJK_LATIN_SPACE_RATIO)
                            .max(0.0);
                        atoms[i - 1].width += gap;
                        atoms[i - 1].trailing_gap += gap;
                        continue;
                    }
                    // 2. 连续全角标点挤压（仅针对未由 `chws` 收紧、实际宽度仍接近 1em 的全角字形）。
                    // 优先按字形真实水平墨迹框计算多余留白，无法取到墨迹框时退回固定比例。
                    if atoms[i - 1].width >= st0.size * 0.85 && atoms[i].width >= st1.size * 0.85 {
                        let pair_kind = if is_cjk_close_or_stop(a) && is_cjk_open(b) {
                            Some(true)
                        } else if (is_cjk_close_or_stop(a) && is_cjk_close_or_stop(b))
                            || (is_cjk_open(a) && is_cjk_open(b))
                        {
                            Some(false)
                        } else {
                            None
                        };
                        if let Some(close_open) = pair_kind {
                            let ink_a = self.fonts.glyph_ink_x_em(st0.font, st0.faux, a);
                            let ink_b = self.fonts.glyph_ink_x_em(st1.font, st1.faux, b);
                            if let (Some((_, right_a_em)), Some((left_b_em, _))) = (ink_a, ink_b) {
                                let sz = st0.size.min(st1.size);
                                let current_gap = (atoms[i - 1].width - right_a_em * st0.size)
                                    + (left_b_em * st1.size);
                                let target_gap = if close_open { 0.24 * sz } else { 0.14 * sz };
                                let squeeze = (current_gap - target_gap)
                                    .clamp(0.0, atoms[i - 1].width * 0.48);
                                atoms[i - 1].width -= squeeze;
                            } else {
                                atoms[i - 1].width *= if close_open { 0.55 } else { 0.58 };
                            }
                        }
                    }
                }
                (AtomKind::Char(a), AtomKind::Math { .. }) if is_cjk_ideograph(*a) => {
                    let gap = (st0.size.min(st1.size) * CJK_MATH_EM).max(0.0);
                    atoms[i - 1].width += gap;
                    atoms[i - 1].trailing_gap += gap;
                }
                (AtomKind::Math { .. }, AtomKind::Char(b)) if is_cjk_ideograph(*b) => {
                    let gap = (st0.size.min(st1.size) * CJK_MATH_EM).max(0.0);
                    atoms[i - 1].width += gap;
                    atoms[i - 1].trailing_gap += gap;
                }
                _ => {}
            }
        }
    }

    fn push_char(
        &mut self,
        atoms: &mut Vec<Atom>,
        c: char,
        run: usize,
        st: RunStyle,
        source: Option<u32>,
    ) {
        let c = if c == '\t' { ' ' } else { c };
        let prev = atoms.last().and_then(|a| match a.kind {
            AtomKind::Char(p) => Some(p),
            _ => None,
        });
        // 与前面的字符组成 emoji 序列：整个序列的宽度记在第一个字符上，其余为 0，中间不换行。
        if prev.is_some_and(|p| plinth_emoji::may_join(p, c))
            && let Some(start) = sequence_start(atoms, c, run)
        {
            let chars: Vec<char> = atoms[start..]
                .iter()
                .filter_map(|a| match a.kind {
                    AtomKind::Char(p) => Some(p),
                    _ => None,
                })
                .chain([c])
                .collect();
            let widths = self.fonts.advances_faux(st.font, st.faux, st.size, &chars);
            for (atom, &width) in atoms[start..].iter_mut().zip(&widths) {
                atom.width = width;
            }
            for atom in &mut atoms[start + 1..] {
                atom.brk = false;
                atom.attached = true;
            }
            atoms.push(Atom {
                kind: AtomKind::Char(c),
                width: 0.0,
                trailing_gap: 0.0,
                lead_shift: 0.0,
                run,
                brk: false,
                attached: true,
                space: false,
                source,
            });
            return;
        }
        let width = self.fonts.advance_faux(st.font, st.faux, st.size, c);
        let (brk, attached) = match atoms.last() {
            None => (false, false),
            Some(last) => match last.kind {
                // 行内代码 / 占位胶囊前导留白后的连续空格继续与首个可见字符绑定，避免折行时切出空白行。
                AtomKind::Char(p) if is_space(p) && last.attached && last.run == run => {
                    (false, true)
                }
                AtomKind::Char(p) => (can_break(p, c), false),
                // 行内代码 / 占位胶囊的左侧留白必须紧贴首字，不能单独留在上一行形成孤立灰条。
                AtomKind::Pad if last.run == run => (false, true),
                AtomKind::Newline => (false, false),
                // 行内代码尾部留白、公式或图片后的字符仍须遵守行首禁则（如 `、`、`。`、`）`）。
                AtomKind::Pad
                | AtomKind::Note { .. }
                | AtomKind::Image { .. }
                | AtomKind::Remote { .. }
                | AtomKind::Math { .. } => (
                    !no_break_before(c) && !matches!(c, '\u{00a0}' | '\u{202f}' | '\u{2060}'),
                    false,
                ),
            },
        };
        atoms.push(Atom {
            kind: AtomKind::Char(c),
            width,
            trailing_gap: 0.0,
            lead_shift: 0.0,
            run,
            brk,
            attached,
            space: is_space(c),
            source,
        });
    }

    /// 排一段行内文字：左上角在 `(x, y)`，最宽 `width`。
    ///
    /// 不经过缓存，见 [`Cx::flow`]。
    pub(crate) fn flow_at(
        &mut self,
        inline: &Inline,
        x: f32,
        y: f32,
        width: f32,
        para: Para,
        out: &mut Vec<Item>,
    ) -> Flow {
        self.flow_at_inner(inline, x, y, width, para, &[], out)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal inline layout implementation shared by flow_at and flow_pinned"
    )]
    fn flow_at_inner(
        &mut self,
        inline: &Inline,
        x: f32,
        y: f32,
        width: f32,
        para: Para,
        pins: &[PinnedBreak],
        out: &mut Vec<Item>,
    ) -> Flow {
        let align = match para.align {
            Align::None => inline.align,
            align => align,
        };
        let first_indent =
            if para.first_line_indent > 0.0 && matches!(align, Align::None | Align::Left) {
                para.first_line_indent.min((width - para.size).max(0.0))
            } else {
                0.0
            };
        let (mut atoms, runs, directions, shaped_pool) = self.atoms(inline, para, width);
        let lines = apply_pinned_breaks(&atoms, &runs, width, first_indent, align, para, pins)
            .unwrap_or_else(|| {
                let mut lines = break_lines(&atoms, width, first_indent);
                if para.balance && matches!(align, Align::None | Align::Left | Align::Center) {
                    paragraph::balance(&atoms, width, &mut lines);
                } else if para.prose && matches!(align, Align::None | Align::Left) {
                    paragraph::optimize(&atoms, width, first_indent, &mut lines);
                }
                lines
            });
        // 没有文字的段落（只有记号的列表项）仍记下原文位置，可编辑的预览中光标落在该行。
        // 光标所在的空段落按原文重新生成，没有对照，取段落的起点。
        let anchor = atoms
            .is_empty()
            .then(|| source_of(inline, 0).or_else(|| u32::try_from(inline.source).ok()))
            .flatten();
        let mut top = y;
        let mut first_baseline = None;
        let mut first_marker_baseline = None;
        self.fonts.prepare_font(para.font);
        let main = self.fonts.metrics(para.font, para.size);
        let mut prev_end = 0;
        let total_atoms = atoms.len();
        for line in lines {
            // 块文字里：`<br>`、硬换行处换行，自动折行处不插入字符。
            if atoms[prev_end..line.start]
                .iter()
                .any(|a| matches!(a.kind, AtomKind::Newline))
            {
                self.text.push('\n');
                self.chars += 1;
            }
            prev_end = line.end;
            // 行尾折行处去掉只因后一原子而附加的混排间距，避免右对齐或末字留白虚长。
            if line.start < line.end && line.end < total_atoms {
                let last = &mut atoms[line.end - 1];
                if last.trailing_gap != 0.0 {
                    last.width = (last.width - last.trailing_gap).max(0.0);
                    last.trailing_gap = 0.0;
                }
            }
            // 行首全角开括号挤压（左移左侧空边，使墨迹与正文左边缘视觉对齐，同时光标仍在左边界内）。
            if line.start < line.end
                && let AtomKind::Char(c) = atoms[line.start].kind
            {
                let st = runs[atoms[line.start].run];
                if st.flags & (Style::CODE | Style::SYNTAX) == 0
                    && is_cjk_open(c)
                    && atoms[line.start].width >= st.size * 0.85
                {
                    let squeeze = match self.fonts.glyph_ink_x_em(st.font, st.faux, c) {
                        Some((ink_left_em, _)) => (ink_left_em * st.size - st.size * 0.06)
                            .clamp(0.0, atoms[line.start].width * 0.45),
                        None => atoms[line.start].width * 0.35,
                    };
                    atoms[line.start].width -= squeeze;
                    atoms[line.start].lead_shift = squeeze;
                }
            }
            let anchor = anchor.or_else(|| {
                if !line.is_empty() {
                    return None;
                }
                let previous = atoms.get(line.start.checked_sub(1)?)?;
                matches!(previous.kind, AtomKind::Newline)
                    .then_some(previous.source)
                    .flatten()
            });
            let line_start = line.start;
            let atoms = &atoms[line.clone()];
            // 行高取正文的行距，图片较高时增加该行的高度；基线以下保留正文的下行高度。
            let (mut ascent, mut descent) = (main.ascent, main.descent);
            let mut image_h: f32 = 0.0;
            let mut math_below: f32 = 0.0;
            let mut line_h = para.size * para.line;
            for atom in atoms {
                match &atom.kind {
                    AtomKind::Note { h, .. } | AtomKind::Remote { h, .. } => {
                        let mid = runs[atom.run].size * 0.35;
                        image_h = image_h.max(h / 2. + mid);
                        math_below = math_below.max(h / 2. - mid);
                    }
                    AtomKind::Image { h, .. } => image_h = image_h.max(*h),
                    // 公式较高时增加该行的高度，上下各保留少量间距。
                    AtomKind::Math { b, .. } => {
                        image_h = image_h.max(b.asc + para.size * 0.15);
                        math_below = math_below.max(b.desc + para.size * 0.15);
                    }
                    AtomKind::Char(_) => {
                        let st = runs[atom.run];
                        if st.size > para.size {
                            let m = self.fonts.metrics(st.font, st.size);
                            ascent = ascent.max(m.ascent);
                            descent = descent.max(m.descent);
                            line_h = line_h.max(st.size * para.line);
                        }
                    }
                    _ => {}
                }
            }
            let first_line = first_baseline.is_none();
            let text_line = TextLine::new(ascent, descent, line_h);
            let above = text_line.above.max(image_h);
            let below = text_line.below.max(math_below);
            let baseline = top + above;
            first_baseline.get_or_insert(baseline);
            if first_line && image_h > text_line.above {
                let has_non_space_text = atoms.iter().any(|a| match &a.kind {
                    AtomKind::Char(_) => !a.space,
                    AtomKind::Math { .. } => true,
                    _ => false,
                });
                if !has_non_space_text {
                    first_marker_baseline = Some(top + text_line.above);
                }
            }
            let height = above + below;

            let used: f32 = atoms
                .iter()
                .rev()
                .skip_while(|a| a.space)
                .map(|a| a.width)
                .sum();
            let line_indent = if first_line { first_indent } else { 0.0 };
            let paragraph_rtl = directions.as_ref().is_some_and(|d| d.is_rtl(line.start));
            let code_hang = if para.flush_leading_code
                && !paragraph_rtl
                && matches!(align, Align::None | Align::Left)
            {
                Self::leading_code_overflow(atoms, &runs)
            } else {
                0.0
            };
            let mut pen = x + match align {
                Align::Center => ((width - used) / 2.0).max(0.0),
                Align::Right => (width - used).max(0.0),
                Align::None if paragraph_rtl => (width - used - line_indent).max(0.0),
                Align::None | Align::Left => line_indent - code_hang,
            };
            if let Some(directions) = &directions {
                for mut piece in directions.line_pieces(line_start, atoms, pen) {
                    let slice_base = line_start + piece.range.start;
                    self.emit_line(
                        &atoms[piece.range],
                        &runs,
                        &mut piece.pen,
                        baseline,
                        (top, height, para.size),
                        inline,
                        para.keep_spaces,
                        piece.rtl,
                        shaped_pool.as_ref().map(|p| (p, slice_base)),
                        out,
                    );
                }
            } else {
                self.emit_line(
                    atoms,
                    &runs,
                    &mut pen,
                    baseline,
                    (top, height, para.size),
                    inline,
                    para.keep_spaces,
                    false,
                    shaped_pool.as_ref().map(|p| (p, line_start)),
                    out,
                );
            }
            if let Some(source) = anchor {
                out.push(Item::Text {
                    x: pen,
                    baseline,
                    text: "".into(),
                    font: FontKind::Body,
                    faux: Faux::default(),
                    size: para.size,
                    color: para.color,
                    span: Some(Span {
                        line: TextLine { above, below },
                        rise: 0.0,
                        row_size: para.size,
                        preedit: false,
                        start: self.chars,
                        advances: Arc::from([]),
                        lead_shift: 0.0,
                        rtl: false,
                        source: Some(source),
                        jumps: None,
                        shaped: None,
                    }),
                });
            }
            top += height;
        }
        self.end_paragraph();
        Flow {
            height: top - y,
            first_baseline,
            first_marker_baseline,
        }
    }

    /// 计算行首行内代码的左侧溢出量（逻辑像素）：
    /// 包含外侧反引号预留槽 `outer_left`、胶囊左内边距 `inner_pad`，
    /// 以及实时编辑态下显露的开启反引号 `Style::CODE | Style::SYNTAX` 宽度。
    fn leading_code_overflow(atoms: &[Atom], runs: &[RunStyle]) -> f32 {
        let mut i = 0;
        let mut hang = 0.0;
        if let Some(first) = atoms.get(i)
            && matches!(first.kind, AtomKind::Pad)
            && runs[first.run].flags & Style::CODE == 0
            && !runs[first.run].broken
            && let Some(next) = atoms.get(i + 1)
            && matches!(next.kind, AtomKind::Pad)
            && runs[next.run].flags & Style::CODE != 0
        {
            hang += first.width;
            i += 1;
        }
        let Some(inner_pad) = atoms.get(i) else {
            return 0.0;
        };
        if !matches!(inner_pad.kind, AtomKind::Pad) || runs[inner_pad.run].flags & Style::CODE == 0
        {
            return 0.0;
        }
        let capsule_st = runs[inner_pad.run];
        hang += inner_pad.width;
        i += 1;
        if let Some(sym) = atoms.get(i)
            && matches!(sym.kind, AtomKind::Char(_))
            && runs[sym.run].flags & (Style::CODE | Style::SYNTAX) == (Style::CODE | Style::SYNTAX)
        {
            let syntax_run = sym.run;
            let mut j = i;
            let mut syntax_w = 0.0;
            while let Some(a) = atoms.get(j)
                && a.run == syntax_run
                && matches!(a.kind, AtomKind::Char(_))
            {
                syntax_w += a.width;
                j += 1;
            }
            let has_code_after = atoms[j..]
                .iter()
                .take_while(|a| same_code_capsule_run(capsule_st, runs[a.run]))
                .any(|a| {
                    matches!(a.kind, AtomKind::Char(_)) && runs[a.run].flags & Style::SYNTAX == 0
                });
            if has_code_after {
                hang += syntax_w;
                i = j;
            }
        }
        let has_visible = atoms[i..]
            .iter()
            .take_while(|a| same_code_capsule_run(capsule_st, runs[a.run]))
            .any(|a| matches!(a.kind, AtomKind::Char(_)));
        if has_visible { hang } else { 0.0 }
    }

    /// 同一样式连着的字合成一段文字，行内代码铺底色，删除线、链接范围一起记下。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    fn emit_line(
        &mut self,
        atoms: &[Atom],
        runs: &[RunStyle],
        pen: &mut f32,
        baseline: f32,
        (top, height, row_size): (f32, f32, f32),
        inline: &Inline,
        keep_spaces: bool,
        rtl: bool,
        pool: Option<(&ShapedPool, usize)>,
        out: &mut Vec<Item>,
    ) {
        let revision = self.fonts.font_revision();
        let mut code_capsule: Option<(usize, f32, f32, bool, FontKind, f32)> = None;
        let mut wiki_capsule: Option<WikiCapsule> = None;
        let mut i = 0;
        while i < atoms.len() {
            let run = atoms[i].run;
            let st = runs[run];
            let canonical_row_size = row_size.max(st.size);
            let group = out.len();
            let start = *pen;
            let at = baseline - st.rise;
            let line = TextLine {
                above: at - top,
                below: height - (at - top),
            };
            let mut text = Pending::default();
            let at_char = self.chars;
            let mut j = i;
            while j < atoms.len() && atoms[j].run == run {
                let atom = &atoms[j];
                if rtl {
                    *pen -= atom.width;
                }
                match &atom.kind {
                    AtomKind::Char(c) => {
                        if !text.text.is_empty() && text.source.is_some() != atom.source.is_some() {
                            flush_text(
                                out,
                                &mut text,
                                at,
                                (line, canonical_row_size),
                                st,
                                keep_spaces,
                                revision,
                            );
                        }
                        if text.text.is_empty() {
                            text.x = *pen;
                            text.start = self.chars;
                            text.lead_shift = atom.lead_shift;
                            text.source = atom.source;
                            text.rtl = rtl;
                            text.pen_x = 0.0;
                            text.all_shaped = !rtl && pool.is_some();
                        } else if let (Some(at), Some(source)) = (text.source, atom.source)
                            && source != text.next
                        {
                            let k = text.advances.len() as u32;
                            text.jumps.push((k, source.saturating_sub(at)));
                        }
                        let k = text.advances.len();
                        if text.all_shaped
                            && let Some((pool, base)) = pool
                            && let Some(&(g0, g1, orig_x)) = pool.atoms.get(base + j)
                            && g0 != ATOM_UNSHAPED
                        {
                            let visual_x = if k == 0 { -atom.lead_shift } else { text.pen_x };
                            let shift_x = visual_x - orig_x;
                            for g in &pool.glyphs[g0 as usize..g1 as usize] {
                                text.glyphs.push(g.shifted(shift_x, k as u32));
                            }
                        } else {
                            text.all_shaped = false;
                        }
                        if rtl {
                            text.x = *pen;
                        }
                        text.next = atom.source.map_or(text.next, |s| s + c.len_utf8() as u32);
                        text.text.push(*c);
                        text.advances.push(atom.width);
                        text.pen_x += atom.width;
                        self.text.push(*c);
                        self.chars += 1;
                    }
                    AtomKind::Note { card, h } => {
                        flush_text(
                            out,
                            &mut text,
                            at,
                            (line, canonical_row_size),
                            st,
                            keep_spaces,
                            revision,
                        );
                        let r = Rect::new(*pen, baseline - st.size * 0.35 - h / 2., atom.width, *h);
                        self.draw_note_card(card, r, st.size, out);
                        if let Some(source) = atom.source {
                            out.push(Item::Spot {
                                rect: r,
                                at: (self.chars, source),
                            });
                        }
                    }
                    AtomKind::Remote { state, alt, h } => {
                        flush_text(
                            out,
                            &mut text,
                            at,
                            (line, canonical_row_size),
                            st,
                            keep_spaces,
                            revision,
                        );
                        let rect =
                            Rect::new(*pen, baseline - st.size * 0.35 - h / 2., atom.width, *h);
                        out.push(Item::RemoteImage {
                            rect,
                            state: (**state).clone(),
                            alt: Arc::clone(alt),
                        });
                        if let Some(source) = atom.source {
                            out.push(Item::Spot {
                                rect,
                                at: (self.chars, source),
                            });
                        }
                        // Keep the author's caption searchable. UI labels are not document text.
                        self.text.push_str(alt);
                        self.chars += alt.chars().count();
                    }
                    AtomKind::Image {
                        path,
                        h,
                        source_len,
                    } => {
                        flush_text(
                            out,
                            &mut text,
                            at,
                            (line, canonical_row_size),
                            st,
                            keep_spaces,
                            revision,
                        );
                        out.push(Item::Image {
                            rect: Rect::new(*pen, baseline - h, atom.width, *h),
                            path: path.clone(),
                            at: atom.source.map(|s| (self.chars, s)),
                            source_len: *source_len,
                        });
                    }
                    AtomKind::Math { b, tex } => {
                        flush_text(
                            out,
                            &mut text,
                            at,
                            (line, canonical_row_size),
                            st,
                            keep_spaces,
                            revision,
                        );
                        let x = *pen;
                        out.extend(b.items.iter().map(|item| item.moved(x, baseline, 0)));
                        // 公式中没有可定位的字：点击公式时光标移到公式的原文处。
                        if let Some(source) = atom.source {
                            out.push(Item::Spot {
                                rect: Rect::new(x, baseline - b.asc, atom.width, b.asc + b.desc),
                                at: (self.chars, source),
                            });
                        }
                        self.text.push_str(tex);
                        self.chars += tex.chars().count();
                    }
                    AtomKind::Pad | AtomKind::Newline => {
                        flush_text(
                            out,
                            &mut text,
                            at,
                            (line, canonical_row_size),
                            st,
                            keep_spaces,
                            revision,
                        );
                    }
                }
                if !rtl {
                    *pen += atom.width;
                }
                j += 1;
            }
            flush_text(
                out,
                &mut text,
                at,
                (line, canonical_row_size),
                st,
                keep_spaces,
                revision,
            );
            // 末尾的空格不算进底色、删除线和链接的范围。
            let trimmed_end = atoms[i..j]
                .iter()
                .rposition(|a| !a.space)
                .map_or(i, |k| i + k + 1);
            let trailing: f32 = atoms[trimmed_end..j].iter().map(|a| a.width).sum();
            let has_visible = atoms[i..trimmed_end]
                .iter()
                .any(|a| !matches!(a.kind, AtomKind::Pad | AtomKind::Newline));
            let (start, end) = if rtl {
                (*pen + trailing, start)
            } else {
                (start, *pen - trailing)
            };
            if st.broken && has_visible && end > start {
                let m = self.fonts.metrics(st.font, st.size);
                let pad_y = (st.size * 0.15).round();
                let rect = Rect::new(
                    start,
                    baseline - m.ascent - pad_y,
                    end - start,
                    m.ascent + m.descent + pad_y * 2.0,
                );
                if let Some(source) = atoms[i..j].iter().find_map(|a| a.source) {
                    out.push(Item::Spot {
                        rect,
                        at: (at_char, source),
                    });
                }
                out.insert(
                    group,
                    Item::Fill {
                        rect,
                        color: self.colors.muted.alpha(0.08),
                        radius: 4.0,
                    },
                );
                out.insert(
                    group + 1,
                    Item::path(super::rounded_frame(rect, 4.0), 1.0, self.colors.border),
                );
            }
            if st.flags & Style::CODE != 0 && !st.wiki {
                let (c_group, c_start, c_end, c_vis, c_font, c_size) = match code_capsule {
                    Some((g, cs, ce, cv, cf, csz)) => {
                        (g, cs.min(start), ce.max(end), cv || has_visible, cf, csz)
                    }
                    None => (group, start, end, has_visible, st.font, st.size),
                };
                code_capsule = Some((c_group, c_start, c_end, c_vis, c_font, c_size));
                let next_is_code = j < atoms.len() && same_code_capsule_run(st, runs[atoms[j].run]);
                if !next_is_code
                    && let Some((g, cs, ce, cv, cf, csz)) = code_capsule.take()
                    && cv
                    && ce > cs
                {
                    let m = self.fonts.metrics(cf, csz);
                    let pad = self
                        .style
                        .inline_code_padding_y
                        .map_or(csz * 0.2, |em| csz * em);
                    let rect = Rect::new(
                        cs,
                        baseline - m.ascent - pad,
                        ce - cs,
                        m.ascent + m.descent + pad * 2.0,
                    );
                    // 底色画在整组连续行内代码（含显露的反引号）下方，形成单一胶囊。
                    let fill = Item::Fill {
                        rect,
                        color: self.colors.code_inline,
                        radius: self.style.inline_code_radius,
                    };
                    out.insert(g, fill);
                    if let Some(border) = self.colors.elements.inline_code_border
                        && self.style.inline_code_border_width > 0.0
                    {
                        out.insert(
                            g + 1,
                            Item::path(
                                super::rounded_frame(rect, self.style.inline_code_radius),
                                self.style.inline_code_border_width,
                                border,
                            ),
                        );
                    }
                }
            }
            if st.flags & Style::MARK != 0 && end > start {
                let m = self.fonts.metrics(st.font, st.size);
                let pad_y = self
                    .style
                    .mark_padding_y
                    .map_or(st.size * 0.1, |em| st.size * em);
                let pad_x = self.style.mark_padding_x.map_or(0.0, |em| st.size * em);
                let rect = Rect::new(
                    start - pad_x,
                    baseline - m.ascent - pad_y,
                    end - start + pad_x * 2.0,
                    m.ascent + m.descent + pad_y * 2.0,
                );
                // 高亮底色（经验值）：深色主题用 30% 不透明的暗黄，浅色主题用浅黄。
                let color = self.colors.elements.mark_bg.unwrap_or_else(|| {
                    if self.dark {
                        Color::hex(0xbb8009).alpha(0.3)
                    } else {
                        Color::hex(0xfff8c5)
                    }
                });
                out.insert(
                    group,
                    Item::Fill {
                        rect,
                        color,
                        radius: self.style.mark_radius,
                    },
                );
            }
            if st.flags & Style::UNDERLINE != 0 && end > start {
                let thick = (st.size / 16.0).max(1.0);
                out.push(Item::Fill {
                    rect: Rect::new(start, baseline + st.size * 0.12, end - start, thick),
                    color: st.color,
                    radius: 0.0,
                });
            }
            if st.flags & Style::STRIKE != 0 && end > start {
                let thick = (st.size / 16.0).max(1.0);
                out.push(Item::Fill {
                    rect: Rect::new(start, baseline - st.size * 0.3, end - start, thick),
                    color: st.color,
                    radius: 0.0,
                });
            }
            if st.wiki && !st.broken {
                let next_is_wiki = j < atoms.len()
                    && runs[atoms[j].run].wiki
                    && !runs[atoms[j].run].broken
                    && runs[atoms[j].run].link == st.link;
                let capsule = match wiki_capsule.take() {
                    Some(prev) => WikiCapsule {
                        start: prev.start.min(start),
                        end: prev.end.max(end),
                        visible: prev.visible || has_visible,
                        ..prev
                    },
                    None => WikiCapsule {
                        group,
                        start,
                        end,
                        visible: has_visible,
                        font: st.font,
                        size: st.size,
                        link: st.link,
                    },
                };
                if next_is_wiki {
                    wiki_capsule = Some(capsule);
                } else {
                    self.flush_wiki_capsule(capsule, baseline, inline, out);
                }
            } else if st.link != 0 {
                let has_text = atoms[i..trimmed_end]
                    .iter()
                    .any(|a| matches!(a.kind, AtomKind::Char(_)));
                self.emit_regular_link(
                    st,
                    (start, end, top, height, baseline),
                    has_text,
                    inline,
                    out,
                );
            }
            i = j;
        }
    }

    fn flush_wiki_capsule(
        &mut self,
        capsule: WikiCapsule,
        baseline: f32,
        inline: &Inline,
        out: &mut Vec<Item>,
    ) {
        if !capsule.visible || capsule.end <= capsule.start {
            return;
        }
        let m = self.fonts.metrics(capsule.font, capsule.size);
        let pad_y = self.style.wikilink_padding_y.map_or_else(
            || (capsule.size * 0.16).round().max(2.0),
            |em| (capsule.size * em).round(),
        );
        let rect = Rect::new(
            capsule.start,
            baseline - m.ascent - pad_y,
            capsule.end - capsule.start,
            m.ascent + m.descent + pad_y * 2.0,
        );
        let radius = self.style.wikilink_radius;
        out.insert(
            capsule.group,
            Item::Fill {
                rect,
                color: self.colors.wikilink_bg,
                radius,
            },
        );
        if self.style.wikilink_style == plinth_theme::WikilinkStyle::Button
            && self.style.wikilink_border_width > 0.0
        {
            out.insert(
                capsule.group + 1,
                Item::path(
                    super::rounded_frame(rect, radius),
                    self.style.wikilink_border_width,
                    self.colors.wikilink_border,
                ),
            );
        }
        if let Some(target) = inline.link_target(capsule.link) {
            out.push(Item::Link {
                rect,
                target,
                underline: None,
            });
        }
    }

    fn emit_regular_link(
        &self,
        st: RunStyle,
        (start, end, top, height, baseline): (f32, f32, f32, f32, f32),
        has_text: bool,
        inline: &Inline,
        out: &mut Vec<Item>,
    ) {
        let Some(target) = inline.link_target(st.link) else {
            return;
        };
        let is_note = st.flags & Style::NOTE != 0 || target.is_footnote();
        let underline = if has_text && !is_note && end > start {
            let line = Rect::new(
                start,
                baseline + st.size * 0.14,
                (end - start).max(1.0),
                (st.size / 16.0).max(1.0),
            );
            match self.style.link_underline {
                plinth_theme::LinkUnderline::Default => {
                    out.push(Item::Fill {
                        rect: line,
                        color: st.color.alpha(0.55),
                        radius: 0.0,
                    });
                    Some((line, st.color))
                }
                plinth_theme::LinkUnderline::Always => {
                    out.push(Item::Fill {
                        rect: line,
                        color: st.color,
                        radius: 0.0,
                    });
                    None
                }
                plinth_theme::LinkUnderline::Hover => Some((line, st.color)),
                plinth_theme::LinkUnderline::None => None,
            }
        } else {
            None
        };
        out.push(Item::Link {
            rect: Rect::new(start, top, (end - start).max(1.0), height),
            target,
            underline,
        });
    }

    /// 返回一段行内文字的测量结果：最长的不能断开的一段有多宽、整段不换行有多宽（逻辑像素），
    /// 表格按它分列宽。
    pub(crate) fn measure_raw(&mut self, inline: &Inline, para: Para) -> (f32, f32) {
        let (atoms, _, _, _) = self.atoms(inline, para, f32::INFINITY);
        let (mut longest_word, mut word, mut line, mut longest_line) = (0f32, 0f32, 0f32, 0f32);
        for atom in &atoms {
            if matches!(atom.kind, AtomKind::Newline) {
                longest_line = longest_line.max(line);
                line = 0.0;
                word = 0.0;
                continue;
            }
            if atom.brk {
                word = 0.0;
            }
            if !atom.space {
                let min_width = match atom.kind {
                    // Images scale down to fit available column width during `flow_at`.
                    AtomKind::Image { .. } | AtomKind::Remote { .. } | AtomKind::Note { .. } => {
                        atom.width.min(para.size * 4.0)
                    }
                    _ => atom.width,
                };
                word += min_width;
            }
            longest_word = longest_word.max(word);
            line += atom.width;
        }
        (longest_word, longest_line.max(line))
    }
}

/// 段落的逻辑方向与每个字符的嵌入层级，按行转换成视觉排版。
struct Directions {
    levels: Vec<Level>,
    paragraphs: Vec<(usize, Level)>,
    default_base: Level,
}

struct LinePiece {
    range: std::ops::Range<usize>,
    rtl: bool,
    pen: f32,
}

impl Directions {
    fn new(text: &str, dir: TextDirection) -> Option<Self> {
        let has_bidi = text.chars().any(plinth_render::needs_bidi);
        if dir != TextDirection::Rtl && !has_bidi {
            return None;
        }
        let default_level = match dir {
            TextDirection::Auto => None,
            TextDirection::Ltr => Some(Level::ltr()),
            TextDirection::Rtl => Some(Level::rtl()),
        };
        let default_base = default_level.unwrap_or_else(Level::ltr);
        let bidi = BidiInfo::new(text, default_level);
        let mut paragraphs = bidi
            .paragraphs
            .iter()
            .map(|p| (p.range.start, p.level))
            .peekable();
        let mut bases = Vec::new();
        let mut levels = Vec::new();
        for (i, (byte, _)) in text.char_indices().enumerate() {
            if let Some((start, level)) = paragraphs.peek().copied()
                && start == byte
            {
                bases.push((i, level));
                paragraphs.next();
            }
            levels.push(bidi.levels[byte]);
        }
        Some(Self {
            levels,
            paragraphs: bases,
            default_base,
        })
    }

    fn base(&self, offset: usize) -> Level {
        self.paragraphs
            .iter()
            .rev()
            .find(|(from, _)| *from <= offset)
            .map_or(self.default_base, |(_, level)| *level)
    }

    fn is_rtl(&self, offset: usize) -> bool {
        self.base(offset).is_rtl()
    }

    fn line_pieces(&self, start: usize, atoms: &[Atom], x: f32) -> Vec<LinePiece> {
        let mut pieces = Vec::new();
        let mut levels = Vec::new();
        let mut widths = Vec::new();
        let trailing = atoms.iter().rposition(|a| !a.space).map_or(0, |p| p + 1);
        let base = self.base(start);
        let level_at = |i: usize| {
            if i < trailing {
                self.levels[start + i]
            } else {
                base
            }
        };
        let mut i = 0;
        while i < atoms.len() {
            let level = level_at(i);
            let run = atoms[i].run;
            let mut j = i + 1;
            while j < atoms.len() && atoms[j].run == run && level_at(j) == level {
                j += 1;
            }
            pieces.push(LinePiece {
                range: i..j,
                rtl: level.is_rtl(),
                pen: 0.0,
            });
            levels.push(level);
            widths.push(atoms[i..j].iter().map(|a| a.width).sum::<f32>());
            i = j;
        }
        let mut pen = x;
        for index in BidiInfo::reorder_visual(&levels) {
            let width = widths[index];
            pieces[index].pen = if pieces[index].rtl { pen + width } else { pen };
            pen += width;
        }
        pieces
    }
}

/// Adjust adjacent visible graphemes, including across inline formatting runs.
fn apply_letter_spacing(atoms: &mut [Atom], runs: &[RunStyle], spacing: f32) {
    let mut text = String::new();
    for segment in atoms.split_mut(|atom| {
        !matches!(atom.kind, AtomKind::Char(_))
            || runs[atom.run].flags & (Style::CODE | Style::SYNTAX) != 0
    }) {
        if segment.len() < 2 {
            continue;
        }
        text.clear();
        text.extend(segment.iter().filter_map(|atom| match atom.kind {
            AtomKind::Char(c) => Some(c),
            _ => None,
        }));

        let mut end = 0;
        for grapheme in text.graphemes(true) {
            end += grapheme.chars().count();
            if end == segment.len() {
                break;
            }
            let size = runs[segment[end - 1].run]
                .size
                .min(runs[segment[end].run].size);
            let atom = &mut segment[end - 1];
            // Preserve the caret order for graphemes that end in a zero-width scalar.
            let gap = (spacing * size).max(-(atom.width - 0.5).max(0.0));
            atom.width += gap;
            atom.trailing_gap += gap;
        }
    }
}

struct WikiCapsule {
    group: usize,
    start: f32,
    end: f32,
    visible: bool,
    font: FontKind,
    size: f32,
    link: u16,
}

fn push_wiki_open_pads(
    atoms: &mut Vec<Atom>,
    runs: &mut Vec<RunStyle>,
    run: usize,
    margin_st: RunStyle,
    inner_pad: f32,
    outer_gap: f32,
) {
    let can_brk = !atoms.is_empty() && !prev_forbids_break_after(atoms);
    let need_left_gap = atoms.last().is_some_and(|last| {
        !last.space
            && !matches!(last.kind, AtomKind::Newline)
            && runs[last.run].flags & Style::SYNTAX == 0
    });
    if need_left_gap {
        let margin_run = runs.len();
        runs.push(margin_st);
        atoms.push(Atom {
            kind: AtomKind::Pad,
            width: outer_gap,
            trailing_gap: 0.0,
            lead_shift: 0.0,
            run: margin_run,
            brk: false,
            attached: false,
            space: true,
            source: None,
        });
    }
    atoms.push(Atom {
        kind: AtomKind::Pad,
        width: inner_pad,
        trailing_gap: 0.0,
        lead_shift: 0.0,
        run,
        brk: can_brk,
        attached: false,
        space: false,
        source: None,
    });
}

fn push_wiki_close_pads(
    atoms: &mut Vec<Atom>,
    runs: &mut Vec<RunStyle>,
    run: usize,
    margin_st: RunStyle,
    next_run: Option<(&str, Style)>,
    inner_pad: f32,
    outer_gap: f32,
) {
    atoms.push(Atom {
        kind: AtomKind::Pad,
        width: inner_pad,
        trailing_gap: 0.0,
        lead_shift: 0.0,
        run,
        brk: false,
        attached: true,
        space: false,
        source: None,
    });
    let need_right_gap = next_run.is_some_and(|(text, style)| {
        !style.has(Style::SYNTAX)
            && !text
                .chars()
                .next()
                .is_some_and(|c| c.is_whitespace() || c == '\n')
    });
    if need_right_gap {
        let margin_run = runs.len();
        runs.push(margin_st);
        atoms.push(Atom {
            kind: AtomKind::Pad,
            width: outer_gap,
            trailing_gap: 0.0,
            lead_shift: 0.0,
            run: margin_run,
            brk: false,
            attached: true,
            space: true,
            source: None,
        });
    }
}

/// 一行里攒着的一段同样式的文字：文字、每个字的宽度、在块文字里的起点、横坐标。
const ATOM_UNSHAPED: u32 = u32::MAX;

/// 比例字体 Run 整形后的旁路字形池：保持 [`Atom`] 体积不变，仅在存在比例文字时分配。
struct ShapedPool {
    glyphs: Vec<plinth_render::ShapedRunGlyph>,
    /// 与 `atoms` 一一对应：`(glyph_start, glyph_end, orig_x)`；未走比例整形时 `glyph_start == ATOM_UNSHAPED`。
    atoms: Vec<(u32, u32, f32)>,
}

#[derive(Default)]
struct Pending {
    text: String,
    advances: Vec<f32>,
    glyphs: Vec<plinth_render::ShapedRunGlyph>,
    pen_x: f32,
    all_shaped: bool,
    start: usize,
    x: f32,
    /// 首字左移量（行首全角开括号挤压）。
    lead_shift: f32,
    rtl: bool,
    /// 第一个字符在原文中的位置、原文不连续之处（见 [`Span`]）。
    source: Option<u32>,
    jumps: Vec<(u32, u32)>,
    /// 下一个字符在原文中紧跟其后的位置（字节偏移）。
    next: u32,
}

/// 攒着的一段文字（同一样式、中间没有图片）推成一项；实时编辑块（`keep_spaces` 为真）
/// 保留带原文位置的纯空格段，以便行尾空格和样式之后的空格能正确推动光标与命中。
fn flush_text(
    out: &mut Vec<Item>,
    text: &mut Pending,
    baseline: f32,
    (line, row_size): (TextLine, f32),
    st: RunStyle,
    keep_spaces: bool,
    revision: u64,
) {
    let pending = std::mem::take(text);
    if pending.text.is_empty()
        || ((!keep_spaces || pending.source.is_none()) && pending.text.trim_end().is_empty())
    {
        return;
    }
    let shaped = (pending.all_shaped && !pending.rtl && !pending.glyphs.is_empty()).then(|| {
        Arc::new(plinth_render::ShapedSpan {
            revision,
            glyphs: pending.glyphs.into_boxed_slice(),
        })
    });
    out.push(Item::Text {
        x: pending.x,
        baseline,
        text: pending.text.into(),
        font: st.font,
        faux: st.faux,
        size: st.size,
        color: st.color,
        span: Some(Span {
            line,
            rise: st.rise,
            row_size,
            preedit: st.flags & Style::PREEDIT != 0,
            start: pending.start,
            advances: pending.advances.into(),
            lead_shift: pending.lead_shift,
            rtl: pending.rtl,
            source: pending.source,
            jumps: (!pending.jumps.is_empty()).then(|| Arc::new(pending.jumps)),
            shaped,
        }),
    });
}

/// `inline` 中第 `at` 个字节在原文中的位置（相对顶层块）。
fn source_of(inline: &Inline, at: usize) -> Option<u32> {
    inline.source_of(at).and_then(|s| u32::try_from(s).ok())
}

// 浮点测量与容器边距换算的误差不应把贴边的末字挤到下一行。
const FIT_EPSILON: f32 = 0.01;

/// 返回各行的范围：按 `width`（逻辑像素）把 `atoms` 分成行；首行起始宽度计入 `first_indent`。
fn break_lines(atoms: &[Atom], width: f32, first_indent: f32) -> Vec<std::ops::Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let mut x = first_indent;
    let mut last_break: Option<usize> = None;
    while i < atoms.len() {
        let atom = &atoms[i];
        if matches!(atom.kind, AtomKind::Newline) {
            lines.push(start..i);
            start = i + 1;
            i = start;
            x = 0.0;
            last_break = None;
            continue;
        }
        if atom.brk && i > start {
            last_break = Some(i);
        }
        // 行末不计入因后一原子附加的 `trailing_gap`。
        if x + (atom.width - atom.trailing_gap) > width + FIT_EPSILON && i > start && !atom.space {
            // 没有可断处、只能在字与字之间强制断行时，若下一行将以不可拆分的附属原子
            // （如字素簇、行内代码或双链留白）或行首禁则标点开头，或上一行将以行尾禁则
            // 开括号结尾，断点向前退至合法位置。
            let forced = |mut at: usize| -> Option<usize> {
                while at > start
                    && (atoms[at].attached
                        || matches!(atoms[at].kind, AtomKind::Char(c) if no_break_before(c))
                        || matches!(atoms[at - 1].kind, AtomKind::Char(p) if no_break_after(p)))
                {
                    at -= 1;
                }
                if at > start {
                    Some(at)
                } else if !atoms[i].attached
                    && ((matches!(atoms[i].kind, AtomKind::Char(c) if no_break_before(c))
                        && atoms[start..i]
                            .iter()
                            .all(|a| matches!(a.kind, AtomKind::Char(c) if no_break_before(c))))
                        || (matches!(atoms[i].kind, AtomKind::Char(c) if no_break_after(c))
                            && atoms[start..i]
                                .iter()
                                .all(|a| matches!(a.kind, AtomKind::Char(c) if no_break_after(c)))))
                {
                    Some(i)
                } else {
                    None
                }
            };
            if let Some(at) = last_break.filter(|&b| b > start).or_else(|| forced(i)) {
                lines.push(start..at);
                start = at;
                while start < atoms.len() && atoms[start].space {
                    start += 1;
                }
                i = start;
                x = 0.0;
                last_break = None;
                continue;
            }
        }
        x += atom.width;
        i += 1;
    }
    // 末尾仍带原文落点的显式换行拥有空的下一行，普通自动折行不增加空行。
    if start < atoms.len()
        || lines.is_empty()
        || atoms
            .last()
            .is_some_and(|a| matches!(a.kind, AtomKind::Newline) && a.source.is_some())
    {
        lines.push(start..atoms.len());
    }
    lines
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// 拉丁字母或 ASCII 数字：与中日韩文字相邻时自动加视觉间距。
fn is_latin_or_digit(c: char) -> bool {
    c.is_ascii_alphanumeric() || (('\u{00C0}'..='\u{024F}').contains(&c) && !matches!(c, '×' | '÷'))
}

/// 全角右括号、顿号与句读标点（墨迹偏左、右半为空白，连续出现时可挤压右侧空白）。
fn is_cjk_close_or_stop(c: char) -> bool {
    matches!(
        c,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '？'
            | '！'
            | '）'
            | '】'
            | '》'
            | '」'
            | '』'
            | '〕'
            | '〉'
            | '｝'
            | '］'
            | '”'
            | '’'
    )
}

/// 全角左括号与开引号（墨迹偏右、左半为空白，行首或连续出现时可挤压左侧空白）。
fn is_cjk_open(c: char) -> bool {
    matches!(
        c,
        '（' | '【' | '《' | '「' | '『' | '〔' | '〈' | '｛' | '［' | '“' | '‘'
    )
}

/// 是否可以在字 `p` 与紧随其后的 `c` 之间换行。
///
/// 空格之后、中日韩文字前后可以换行；`c` 不能出现在行首时不换行；`p` 不能出现在行尾时，除非
/// `p` 是空格，否则不换行。
fn can_break(p: char, c: char) -> bool {
    let is_hangul = |c: char| matches!(c as u32, 0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF);
    (is_space(p) || is_cjk(p) || is_cjk(c))
        && !(is_hangul(p) && is_hangul(c))
        && !no_break_before(c)
        && !matches!(p, '\u{00a0}' | '\u{202f}' | '\u{2060}')
        && !matches!(c, '\u{00a0}' | '\u{202f}' | '\u{2060}')
        && (is_space(p) || !no_break_after(p))
}

/// 标点 `c` 是否不能出现在行首。
///
/// 包括中点 `·`、`・`：用空格隔开的中点作为分隔符时，留在前一个词所在行的末尾。
fn no_break_before(c: char) -> bool {
    "，。．、；：？！）〕］｝」』】》〉〗〙〟…‥—”’»›,.;:?!)]}%·・ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶー".contains(c)
}

/// 标点 `c` 是否不能出现在行尾。
fn no_break_after(c: char) -> bool {
    "（〔［｛「『【《〈〖〘〝“‘«‹([{".contains(c)
}

/// 前一个原子是否禁止在其后换行（如行尾禁则开括号或不可断空格）。
fn prev_forbids_break_after(atoms: &[Atom]) -> bool {
    matches!(
        atoms.last().map(|a| &a.kind),
        Some(AtomKind::Char(p))
            if no_break_after(*p) || matches!(*p, '\u{00a0}' | '\u{202f}' | '\u{2060}')
    )
}

fn para_font(left: FontKind, right: FontKind) -> FontKind {
    if left == right { left } else { FontKind::Body }
}
