//! 滚动条上的标注，以及选中文字在文件中和屏幕上的其他出现。

use super::*;
use crate::layout::hscrollbar_thumb;
use memchr::memmem::Finder;
use plinth_core::movement::{WordClass, is_word_boundary_at};

/// 绘制编辑区的滚动条，同时是概览标尺。
///
/// 标出查找结果或选中文字的其他出现，以及书签；半透明的滑块绘制在标记之上，可滚动时还标出光标所在的行。
///
/// # Panics
///
/// `index` 超出 `documents` 的范围时 panic。
pub(super) fn draw_editor_scrollbar(app: &mut App, frame: &mut Frame<'_>, index: usize) {
    let doc = &app.editor.documents[index];
    let show_matches = app.layout.search.h > 0.0;
    let occurrences = if show_matches {
        None
    } else {
        occurrence_lines(doc, &mut app.caches.ruler_cache)
    };

    let (p, layout) = (&app.palette.clone(), app.layout);
    let lh = app.editor_line_height();
    let scroll = (doc.scroll_line * f64::from(lh)) as f32;
    let owner = doc.id.0;
    let total = doc.row_count();
    let content = editor_content_height(total, layout.editor.h, lh);
    let track = layout.editor;
    let ruler = Ruler::new(track, total);

    // 按行号换算为显示行并直接绘制，不另行收集：查找结果的数量可能很大。
    let mut marks = |lines: &[usize], color: Color| {
        let rows = lines.iter().map(|&line| doc.row_of(line));
        ruler.runs(frame, MARK_LANE, rows, color);
    };
    if show_matches {
        marks(app.bars.search.lines(), p.search_current);
    } else if let Some(lines) = occurrences {
        marks(&lines, p.ruler_occurrence);
    }
    marks(doc.bookmark_lines(), p.accent);

    // 滑块半透明，绘制在标记之上：标记密集时仍可辨认滑块的位置。
    let caret = doc.row_of(doc.text().line_of(doc.selection.head));
    let look = draw_scrollbar(
        app,
        frame,
        ScrollArea::Editor,
        owner,
        track,
        scroll,
        content,
    );

    // 光标所在行的标记只是滑块位置的参照，随滑块一起隐藏；其余标记一直显示。
    if look.opacity > 0.0 {
        let color = p.ruler_caret.alpha(p.ruler_caret.a * look.opacity);
        ruler.line(frame, caret, color);
    }

    let max_x = app.text_max_scroll_x();
    let track = app.text_hscroll_track();
    app.text_content_w = if max_x > 0.0 { track.w + max_x } else { 0.0 };
    let scroll_x = app.editor.documents[index].scroll_x;
    let thumb = hscrollbar_thumb(track, scroll_x, app.text_content_w);
    let look = app.scrollbar_look(
        ScrollArea::EditorHorizontal,
        owner,
        scroll_x,
        thumb.map(|_| track),
    );
    if let Some(thumb) = thumb {
        draw_thumb(frame, p, thumb, look);
    }
}

/// 同一选区滚动时直接复用行号。选中另一个相同的词时也不必重扫。
#[derive(Debug)]
pub(crate) struct RulerCache {
    doc: plinth_editor::DocumentId,
    revision: u64,
    selection: (usize, usize),
    needle: String,
    lines: Option<Arc<[usize]>>,
}

/// 返回选中的文本在整个文件中出现的行号（从 0 起）；没有选区、只出现一次时返回 `None`。
///
/// 只依据选区，不依据光标所在的词：按光标所在的词标记时，整列标记随光标移动频繁变化，
/// 光标停在 `self`、`return` 等常见词上时整列布满标记。
///
/// 结果按（文档、版本号、查找内容）缓存，选区不变时滚动不重新计算。每次修改都需要重新搜索
/// 整个文件，因此文件超过 [`RULER_SCAN_MAX`] 时不查找。
fn occurrence_lines(
    doc: &plinth_editor::Document,
    cache: &mut Option<RulerCache>,
) -> Option<Arc<[usize]>> {
    if doc
        .text()
        .rope()
        .is_none_or(|rope| rope.len_bytes() > RULER_SCAN_MAX)
    {
        return None;
    }
    if doc.selection.is_empty() {
        return None;
    }
    let selection = (doc.selection.from(), doc.selection.to());
    let cached = cache
        .as_mut()
        .filter(|c| c.doc == doc.id && c.revision == doc.revision);
    if let Some(cache) = &cached
        && cache.selection == selection
    {
        return cache.lines.clone();
    }
    let occurrences = Occurrences::of(doc)?;
    if let Some(cache) = cached
        && cache.needle == occurrences.needle
    {
        cache.selection = selection;
        return cache.lines.clone();
    }

    let mut lines = Vec::new();
    let mut count = 0;
    let finder = Finder::new(&occurrences.needle);
    doc.text()
        .visit_lines(0, MAX_LINE_BYTES, |line, _, content| {
            // 首个命中行可能已有两处。之后只关心这一行有没有命中。
            let found = occurrences.count_in(&finder, content, if count == 0 { 2 } else { 1 });
            if found > 0 {
                count += found;
                lines.push(line);
            }
            ControlFlow::Continue(())
        });
    let lines: Option<Arc<[usize]>> = (count >= 2).then(|| lines.into());
    *cache = Some(RulerCache {
        doc: doc.id,
        revision: doc.revision,
        selection,
        needle: occurrences.needle,
        lines: lines.clone(),
    });
    lines
}

/// 光标所在的词（或选中的一小段文字）在屏幕上其他出现位置的查找条件；这些位置铺一层淡底色，
/// 便于辨认同一标识符的使用位置。
///
/// 没有选区时取光标两侧的标识符，按整词查找（`id` 不会命中 `width`）；有选区时（不跨行、
/// 不超过 `OCCURRENCE_MAX`、不全是空白）查找完全相同的文字，选区本身不再标注。纯数字不标注，
/// 避免大量 `0`、`1` 的标记造成干扰。
pub(super) struct Occurrences {
    /// 要查找的字符序列。
    needle: String,
    /// 只有绘制时才需要字符列，纯计数直接在 UTF-8 文本中查找。
    chars: std::cell::OnceCell<Vec<char>>,
    /// 是否按光标所在词的边界匹配。
    whole_word: bool,
    /// 选区本身的范围（字符偏移，起止）；该处已有选区底色，不再标注。
    pub(super) skip: Option<(usize, usize)>,
}

/// 查找其他出现时选中文字或光标所在词的最大长度（字符）。
///
/// 超过该长度时不再查找，限定每个可见行逐处比较的开销。
const OCCURRENCE_MAX: usize = 200;

/// 在滚动条上标注选中文字的其他出现时的文件大小上限（字节，512 KiB）。
///
/// 每次修改都需要搜索整个文件（release 构建下 1 MB 约 5 ms，512 KiB 约 2.5 ms，远小于输入时
/// 一帧的预算）。超过上限时只在屏幕上标注，不在滚动条上标注。
const RULER_SCAN_MAX: usize = 512 << 10;

impl Occurrences {
    /// 按当前选区或光标位置确定要标注的内容；无需标注时返回 `None`。
    pub(super) fn of(doc: &plinth_editor::Document) -> Option<Occurrences> {
        let text = doc.text();
        let selection = doc.selection;

        if !selection.is_empty() {
            let (from, to) = (selection.from(), selection.to());
            if to - from > OCCURRENCE_MAX || text.line_of(from) != text.line_of(to) {
                return None;
            }
            let needle = text.substring(from, to);
            // 单个字符的出现过于普遍，标注不提供有效信息。
            if to - from < 2 || needle.trim().is_empty() {
                return None;
            }
            return Some(Occurrences {
                needle,
                chars: Default::default(),
                whole_word: false,
                skip: Some((from, to)),
            });
        }

        // 只读取光标两侧的标识符，不读取整行（行可能很长）：该逻辑每帧执行。
        let (line, col) = text.pos_to_line_col(selection.head);
        let content = text.line_content(line);
        let slice = content.slice();
        let col = col.min(slice.len_chars()).min(MAX_LINE_CHARS);
        // 与选中文字相同，最多取 `OCCURRENCE_MAX` 个字符：光标位于数 MB 长、无分隔的字符串中时，
        // 每个可见行都需要逐处比较；计数超过上限即停止，不遍历整串。
        let limit = OCCURRENCE_MAX + 1;
        let mut left = slice.chars_at(col).reversed().take(limit).peekable();
        let mut right = slice
            .chars_at(col)
            .take((MAX_LINE_CHARS - col).min(limit))
            .peekable();
        // 与双击一致：中英文交界取右边的词，空白、标点和行末取左边的词。
        let word = |c: &char| WordClass::of(*c).is_word();
        let at = right
            .peek()
            .copied()
            .filter(word)
            .or_else(|| left.peek().copied().filter(word))?;
        let class = WordClass::of(at);
        let same = |c: &char| WordClass::of(*c) == class;
        let before = left.take_while(same).count();
        let after = right.take_while(same).count();
        if before + after > OCCURRENCE_MAX {
            return None;
        }
        let needle = slice.slice(col - before..col + after).to_string();

        if needle.is_empty() || needle.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(Occurrences {
            needle,
            chars: Default::default(),
            whole_word: true,
            skip: None,
        })
    }

    /// 返回 `chars`（一行）中每一处出现的列范围（字符偏移，从 0 起，左闭右开）。
    pub(super) fn find<'a>(
        &'a self,
        chars: &'a [char],
    ) -> impl Iterator<Item = (usize, usize)> + 'a {
        let needle = self.chars.get_or_init(|| self.needle.chars().collect());
        line_occurrences(chars, needle, self.whole_word)
    }

    /// 字节位置只用于检查相邻字符，不传给绘制。整词来自连续的词内字符，
    /// 因而与被拒绝的候选重叠的下一处也必然没有左边界。
    fn count_in(&self, finder: &Finder<'_>, mut line: &str, limit: usize) -> usize {
        if line.len() > MAX_LINE_CHARS
            && let Some((end, _)) = line.char_indices().nth(MAX_LINE_CHARS)
        {
            line = &line[..end];
        }
        finder
            .find_iter(line.as_bytes())
            .filter(|&at| {
                !self.whole_word
                    || (is_word_boundary_at(line, at)
                        && is_word_boundary_at(line, at + self.needle.len()))
            })
            .take(limit)
            .count()
    }

    /// 返回 `segments` 所指的屏幕行范围内的出现次数；计数到 2 即停止，因此结果最大为 2。
    pub(super) fn count(&self, text: &impl Lines, segments: &[Range<usize>]) -> usize {
        let mut count = 0;
        let finder = Finder::new(&self.needle);
        for range in segments {
            text.visit_lines(range.start, MAX_LINE_BYTES, |line, _, content| {
                if line >= range.end {
                    return ControlFlow::Break(());
                }
                count += self.count_in(&finder, content, 2 - count);
                if count >= 2 {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            });
            if count == 2 {
                break;
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_editor::{Document, DocumentId};

    #[test]
    fn mixed_script_word_marks_match_the_caret_and_ruler() {
        let line = "我在用Plinth写作，也用Plinth阅读。Plinth2 _Plinth Plinth_var";
        let mut doc = Document::from_text(DocumentId(1), line);
        let chars: Vec<_> = line.chars().collect();
        for col in [3, 5, 19] {
            doc.selection = plinth_core::Selection::point(col);
            let query = Occurrences::of(&doc).unwrap();
            assert_eq!(query.needle, "Plinth");
            assert_eq!(query.find(&chars).collect::<Vec<_>>(), [(3, 9), (14, 20)]);
            assert_eq!(query.count_in(&Finder::new(&query.needle), line, 10), 2);
        }
        doc.selection = plinth_core::Selection::point(9);
        assert_eq!(Occurrences::of(&doc).unwrap().needle, "写作");
    }

    #[test]
    fn counts_match_character_highlights_at_word_and_line_boundaries() {
        let long = format!("{}id中 id", "🙂".repeat(MAX_LINE_CHARS - 2));
        for needle in ["id", "width", "中文id", "aa", "aaaa", "🙂id", "a🙂"] {
            for selected in [false, true] {
                if !selected && !needle.chars().all(|c| WordClass::of(c).is_word()) {
                    continue;
                }
                let mut doc = Document::from_text(DocumentId(1), needle);
                if selected {
                    doc.selection.head = needle.chars().count();
                }
                let query = Occurrences::of(&doc).unwrap();
                assert_eq!(query.skip, selected.then_some((0, needle.chars().count())));
                for line in [
                    "width id _id id1 id 中文id 🙂id🙂",
                    "aaaa aaaaaaaa aaa aa",
                    "🙂id🙂id a🙂a🙂 中文id 中文id",
                    &long,
                ] {
                    let chars: Vec<_> = line.chars().take(MAX_LINE_CHARS).collect();
                    let expected = query.find(&chars).take(2).count();
                    let text = ropey::Rope::from_str(line);
                    assert_eq!(
                        query.count(&text, std::slice::from_ref(&(0..1))),
                        expected,
                        "{needle} {selected}"
                    );
                }
            }
        }
    }

    #[test]
    fn ruler_reuses_equal_selections_but_respects_revisions_and_the_size_limit() {
        let mut cache = None;
        let mut doc = Document::from_text(DocumentId(1), "id id\n中文id");
        doc.selection = plinth_core::Selection::new(0, 2);
        let first = occurrence_lines(&doc, &mut cache).unwrap();
        assert_eq!(&*first, &[0, 1]);
        doc.selection = plinth_core::Selection::new(5, 3);
        let next = occurrence_lines(&doc, &mut cache).unwrap();
        assert!(Arc::ptr_eq(&first, &next));
        let mut changed = Document::from_text(doc.id, "id id");
        changed.revision = doc.revision + 1;
        changed.selection = doc.selection;
        assert_eq!(
            occurrence_lines(&changed, &mut cache).as_deref(),
            Some(&[0][..])
        );
        let mut large = Document::from_text(DocumentId(2), &"id ".repeat(RULER_SCAN_MAX / 3 + 1));
        large.selection = plinth_core::Selection::new(0, 2);
        assert!(occurrence_lines(&large, &mut cache).is_none());
    }

    #[test]
    fn visible_count_stops_at_two_across_folded_segments() {
        let doc = Document::from_text(DocumentId(1), "id id\nhidden\nid id\n");
        let query = Occurrences::of(&doc).unwrap();
        assert_eq!(query.count(doc.text(), &[0..1, 2..3]), 2);
    }
}
