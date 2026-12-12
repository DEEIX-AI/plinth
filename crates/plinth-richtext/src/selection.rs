//! 无窗口鼠标选区单位、拖拽扩展、空行归属与文末虚拟空行坐标计算。
//!
//! 将可编辑 Markdown 指针选区计算与文档光标判断从 `plinth-app` 中剥离，只依赖
//! `plinth-core`、[`Rope`] 与 [`Laid`]。

use std::ops::Range;

use plinth_core::{Lines, Selection, movement};
use ropey::Rope;

use crate::{Point, layout::Laid, layout::line_box};

const TAIL_DEADZONE_PX: f32 = 2.0;

/// 鼠标单/双/三击触发的文本选择粒度。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionUnit {
    /// 单击：按字素簇（字符）定位与拖选。
    Character,
    /// 双击：按词选择与扩展。
    Word,
    /// 三击：按 Markdown 段落边界选择与扩展。
    Paragraph,
    /// 段落边界尚未就绪时，本次手势按原文行扩选。
    Line,
}

/// 指针命中转换后的选区目标位置与选区范围（字符偏移）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionTarget {
    /// 命中位置对应的字符偏移（已对齐字素簇边界）。
    pub position: usize,
    /// 对应选区粒度计算出的初始/目标选区。
    pub selection: Selection,
}

/// 实时编辑模式下的一次鼠标拖选状态（保留起选时的粒度、版本与表格锚点）。
#[derive(Clone, Debug)]
pub struct LiveDrag<D> {
    /// 按下时决定的起始锚定选区。
    pub origin: Selection,
    /// 整次拖选过程保持的粒度单位。
    pub unit: SelectionUnit,
    /// 发起拖选的文档标识。
    pub document: D,
    /// 发起拖选时的文档版本号。
    pub revision: u64,
    /// 文末空白区单击落点；微小抖动在阈值内不激活拖选。
    pub tail_click: Option<(f32, f32)>,
    /// 拖选起始若位于某表格单元格内：`(block, table_range, row, col)`。
    pub table_anchor: Option<(usize, Range<usize>, usize, usize)>,
}

impl<D: Copy + Eq> LiveDrag<D> {
    /// 判断本次拖拽状态是否仍属于当前文档与版本。
    pub fn matches_doc(&self, document: D, revision: u64) -> bool {
        self.document == document && self.revision == revision
    }

    /// 按当前拖动落点 `target` 与起始 `origin` 合成向前后扩展的新选区。
    pub fn extend_to(&self, target: SelectionTarget) -> Selection {
        if self.unit != SelectionUnit::Character && target.position < self.origin.anchor {
            Selection::new(self.origin.head, target.selection.anchor)
        } else {
            Selection::new(self.origin.anchor, target.selection.head)
        }
    }

    /// 检查指针是否仍处于文末单击的防抖盲区内；超出盲区后清除 `tail_click` 并返回 `false`。
    pub fn consume_tail_deadzone(&mut self, x: f32, y: f32) -> bool {
        let Some((a, b)) = self.tail_click else {
            return false;
        };
        if (x - a).abs().max((y - b).abs()) <= TAIL_DEADZONE_PX {
            true
        } else {
            self.tail_click = None;
            false
        }
    }
}

/// 按点击次数确定默认选区粒度（1 -> 字符，2 -> 词，3 -> 段落）。
pub fn selection_unit_for_click(count: u8) -> SelectionUnit {
    match count {
        2 => SelectionUnit::Word,
        3 => SelectionUnit::Paragraph,
        _ => SelectionUnit::Character,
    }
}

/// 根据源码字节位置 `source` 与指定选区单位 `unit` 计算字符坐标 [`SelectionTarget`]。
pub fn selection_target(
    lines: &impl Lines,
    rope: &Rope,
    source: usize,
    unit: SelectionUnit,
    paragraph: impl FnOnce(usize) -> Option<Selection>,
) -> Option<SelectionTarget> {
    let source = source.min(rope.len_bytes());
    let position = movement::snap_to_grapheme(lines, rope.byte_to_char(source));
    let selection = match unit {
        SelectionUnit::Character => Selection::point(position),
        SelectionUnit::Word => {
            let (start, end) = movement::word_at(lines, position);
            Selection::new(start, end)
        }
        SelectionUnit::Paragraph => paragraph(source)?,
        SelectionUnit::Line => {
            let span = lines.line_span(rope.char_to_line(position));
            Selection::new(span.start, span.end)
        }
    };
    Some(SelectionTarget {
        position,
        selection,
    })
}

/// 根据连续点击次数计算本次手势的选区粒度与起始 [`SelectionTarget`]；段落边界不可用时回退至原文行。
pub fn selection_from_click(
    lines: &impl Lines,
    rope: &Rope,
    source: usize,
    count: u8,
    paragraph: impl FnOnce(usize) -> Option<Selection>,
) -> Option<(SelectionUnit, SelectionTarget)> {
    let unit = selection_unit_for_click(count);
    match unit {
        SelectionUnit::Paragraph => match selection_target(lines, rope, source, unit, paragraph) {
            Some(target) => Some((unit, target)),
            None => {
                let target = selection_target(lines, rope, source, SelectionUnit::Line, |_| None)?;
                Some((SelectionUnit::Line, target))
            }
        },
        _ => selection_target(lines, rope, source, unit, paragraph).map(|target| (unit, target)),
    }
}

/// 返回单光标是否正停留在空白行（含段间空行与显式空行），用于专注模式判断。
pub fn caret_on_blank_line(rope: &Rope, selection: Selection) -> bool {
    if !selection.is_empty() {
        return false;
    }
    let caret = selection.head.min(rope.len_chars());
    let line = rope.char_to_line(caret);
    let is_blank = |l: usize| rope.line(l).chars().all(char::is_whitespace);
    if !is_blank(line) {
        return false;
    }
    line + 1 < rope.len_lines() || (line > 0 && is_blank(line - 1)) || rope.len_chars() == 0
}

/// 计算文末虚拟空行的光标绘制与滚动锚点 `(x, y, h)`（相对预览内容顶部，含上留白）。
pub fn virtual_tail_caret_point(laid: &Laid) -> Point {
    let (_, body_height) = line_box(0.0, laid.key.base);
    let y = if laid.height > 0.0 {
        laid.body_bottom() + laid.key.base * laid.key.paragraph_gap
    } else {
        laid.origin_y(0.0, 0.0)
    };
    (0.0, y, body_height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Key, LayoutInput, Memo, PAD};
    use plinth_render::{Color, Renderer};
    use plinth_theme::TypesetStyle;
    use plinth_typeset::Colors;
    use std::collections::HashSet;

    #[test]
    fn live_drag_extends_forward_and_backward_and_handles_deadzone() {
        let mut drag = LiveDrag {
            origin: Selection::new(10, 14),
            unit: SelectionUnit::Word,
            document: 1u64,
            revision: 2,
            tail_click: Some((100.0, 200.0)),
            table_anchor: None,
        };
        assert!(drag.matches_doc(1, 2));
        assert!(!drag.matches_doc(1, 3));
        assert!(drag.consume_tail_deadzone(101.5, 201.0));
        assert!(!drag.consume_tail_deadzone(105.0, 200.0));
        assert!(drag.tail_click.is_none());

        assert_eq!(
            drag.extend_to(SelectionTarget {
                position: 20,
                selection: Selection::new(18, 22),
            }),
            Selection::new(10, 22)
        );
        assert_eq!(
            drag.extend_to(SelectionTarget {
                position: 4,
                selection: Selection::new(2, 6),
            }),
            Selection::new(14, 2)
        );
    }

    #[test]
    fn selection_from_click_falls_back_to_line_and_snaps_cjk() {
        let text = "中文 word 测试\n";
        let rope = Rope::from_str(text);
        let word_byte = text.find("word").unwrap();

        let (unit, target) =
            selection_from_click(&rope, &rope, word_byte + 1, 2, |_| None).unwrap();
        assert_eq!(unit, SelectionUnit::Word);
        assert_eq!(
            rope.slice(target.selection.anchor..target.selection.head),
            "word"
        );

        // Paragraph boundary unavailable -> falls back cleanly to Line.
        let (unit, line_target) = selection_from_click(&rope, &rope, 1, 3, |_| None).unwrap();
        assert_eq!(unit, SelectionUnit::Line);
        assert_eq!(line_target.position, 0);
        assert_eq!(
            rope.slice(line_target.selection.anchor..line_target.selection.head),
            "中文 word 测试\n"
        );
    }

    #[test]
    fn caret_on_blank_line_and_virtual_tail_point() {
        assert!(caret_on_blank_line(
            &Rope::from_str(""),
            Selection::point(0)
        ));
        let doc = "alpha\n\nbeta\n";
        let rope = Rope::from_str(doc);
        assert!(!caret_on_blank_line(&rope, Selection::point(1)));
        assert!(!caret_on_blank_line(&rope, Selection::new(6, 7)));
        assert!(caret_on_blank_line(
            &rope,
            Selection::point(rope.line_to_char(1))
        ));
        // Single trailing newline line does not count as blank content line unless preceded by blank.
        assert!(!caret_on_blank_line(
            &rope,
            Selection::point(rope.len_chars())
        ));

        let mut renderer =
            Renderer::offscreen(600.0, 400.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
        let parsed = plinth_markdown::parse(doc);
        let mut memo = Memo::default();
        let toggled = HashSet::new();
        let key = Key {
            width: 536.0,
            base: 16.0,
            line_height: 1.5,
            paragraph_gap: 0.7,
            letter_spacing: 0.0,
            fonts: 1,
            theme_rev: 1,
            text: Color::hex(0x202020),
            background: Color::hex(0xffffff),
            images: 0,
            numbers: false,
            tall: 400.0,
            horizontal_scroll: true,
            code_word_wrap: true,
            table_horizontal_scroll: true,
            task_strikethrough: true,
            mermaid_enabled: true,
            math_left_align: false,
            hide_front_matter: false,
            hide_syntax: false,
            base_embeds_rev: 0,
        };
        let mut laid = None;
        renderer.draw(|frame| {
            let token = |_| Color::hex(0);
            let image_path = |_: &str| None;
            let input = LayoutInput {
                style: &TypesetStyle::BUILTIN,
                rope: Some(&rope),
                preedit: "",
                surface: key.background,
                accent: Color::hex(0x3574f0),
                colors: Colors::new(key.text, Color::hex(0x707070), Color::hex(0x3574f0), false),
                dark: false,
                token: &token,
                images: &(),
                image_path: &image_path,
                memo: &mut memo,
                toggled: &toggled,
                editable: true,
                checked: true,
                properties: None,
                decorations: None,
                table_widths: None,
                table_widths_rev: 0,
                base_embeds: None,
                base_embeds_rev: 0,
            };
            let (mut built, _) =
                Laid::build(input, frame, &parsed, key, 1, None, Vec::new(), None, None);
            built.place(PAD, PAD, None);
            laid = Some(built);
        });
        let laid = laid.unwrap();
        let (tx, ty, th) = virtual_tail_caret_point(&laid);
        assert_eq!(tx, 0.0);
        assert!(ty > laid.body_bottom());
        assert!(th > 0.0);
    }

    #[test]
    fn hide_front_matter_collapses_block_zero_to_zero_height() {
        use plinth_render::{Color, Renderer};
        use plinth_theme::TypesetStyle;

        use crate::Laid;
        use crate::layout::LayoutInput;

        let doc = "---\ntitle: Hello\ntags: [a, b]\n---\n\n# Body Heading\n";
        let rope = ropey::Rope::from_str(doc);
        let parsed = plinth_markdown::parse(doc);
        assert!(parsed.properties.is_some());

        let mut renderer =
            Renderer::offscreen(600.0, 400.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
        let mut memo = plinth_typeset::Memo::default();
        let toggled = std::collections::HashSet::new();
        let key = Key {
            width: 536.0,
            base: 16.0,
            line_height: 1.5,
            paragraph_gap: 0.7,
            letter_spacing: 0.0,
            fonts: 1,
            theme_rev: 1,
            text: Color::hex(0x202020),
            background: Color::hex(0xffffff),
            images: 0,
            numbers: false,
            tall: 400.0,
            horizontal_scroll: true,
            code_word_wrap: true,
            table_horizontal_scroll: true,
            task_strikethrough: true,
            mermaid_enabled: true,
            math_left_align: false,
            hide_front_matter: true,
            hide_syntax: false,
            base_embeds_rev: 0,
        };
        let mut laid = None;
        renderer.draw(|frame| {
            let token = |_| Color::hex(0);
            let image_path = |_: &str| None;
            let input = LayoutInput {
                style: &TypesetStyle::BUILTIN,
                rope: Some(&rope),
                preedit: "",
                surface: key.background,
                accent: Color::hex(0x3574f0),
                colors: plinth_typeset::Colors::new(
                    key.text,
                    Color::hex(0x707070),
                    Color::hex(0x3574f0),
                    false,
                ),
                dark: false,
                token: &token,
                images: &(),
                image_path: &image_path,
                memo: &mut memo,
                toggled: &toggled,
                editable: false,
                checked: true,
                properties: None,
                decorations: None,
                table_widths: None,
                table_widths_rev: 0,
                base_embeds: None,
                base_embeds_rev: 0,
            };
            let (built, _) =
                Laid::build(input, frame, &parsed, key, 1, None, Vec::new(), None, None);
            laid = Some(built);
        });
        let laid = laid.unwrap();
        assert_eq!(laid.block_at(0).unwrap().height, 0.0);
        assert_eq!(laid.top(1), 0.0);
        assert!(laid.block_at(1).unwrap().height > 0.0);
    }
}
