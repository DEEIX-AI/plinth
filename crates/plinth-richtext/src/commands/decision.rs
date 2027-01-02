//! 按键路由完成后，在同一份原文和解析快照上选择一个操作。
//! `None` 交还普通编辑器，`Some(Consume)` 明确吞键。执行失败不能再尝试其他规则。

mod indentation;

use super::*;
use crate::{
    TableStep,
    input_rules::{self, FenceEnterRule, InputRulePlan},
};

/// 一次结构按键的只读上下文。未取得当前文档的解析时仍可执行纯文本规则。
pub struct KeyContext<'a> {
    rope: &'a Rope,
    source: Option<SourceBridge<'a>>,
    selection: Selection,
    ending: LineEnding,
    caret_byte: ByteOffset,
    leaf: Option<LiveLeaf>,
    ascii_prose_tab: bool,
}

/// 已选定的操作。宿主只负责提交事务和更新交互状态。
#[derive(Debug)]
pub enum KeyPlan {
    /// 已到结构边界，不改变原文或光标。
    Consume,
    /// 跳过行内标记或已存在的配对符号。
    Move(Selection),
    /// 按正文或块边界创建段落。
    Enter(EnterPlan),
    /// 缩进或围栏内换行。
    Edit(EditPlan),
    /// 空子项需要额外的分隔行，保留同一位置反缩进的逆操作。
    NestEmpty {
        /// 插入分隔行并缩进空项。
        plan: EditPlan,
        /// 原文成功写入后，可用撤销单元的前缀与选区还原此范围。
        separator: CharRange,
    },
    /// 原样替换，禁止再次触发输入规则。
    Replace {
        /// 字符范围。
        range: CharRange,
        /// 替换文本。
        insert: String,
        /// 显式落点，省略时落在替换末尾。
        caret: Option<CharOffset>,
        /// 去掉空项的前缀后，保留原来的可写行。
        paragraph_start: Option<CharOffset>,
    },
    /// 纯净模式的行内删除，提交后需重算光标的折行归属。
    Inline(EditPlan),
    /// 收回刚创建的空段，成功后清掉本次回车记录。
    Retract(ParagraphRetraction),
    /// 删除空的成对符号。
    Pair(Transaction),
    /// 只调整可见正文缩进，选区方向、行尾与结构标记保持不变。
    Indent {
        /// 缩进变更和对应的选区。
        tx: Transaction,
        /// 仅单光标正文 Tab 可通过一次退格撤回。
        prose_tab: Option<CharRange>,
    },
    /// 单元格内换行。
    TableEdit(EditPlan),
    /// 移除空尾行并在表后建立正文，保留表格结构变动的刷新语义。
    TableExit(EnterPlan),
    /// 切换单元格，目标可能还没有原文。
    TableStep {
        /// 步进及可选的插行事务。
        plan: TableStepPlan,
        /// 当前表格的顶层块号。
        block: usize,
        /// 表格叶子的原文字节范围。
        range: ByteRange,
    },
    /// 原始输入与自动转换分两次撤销。可选段首只属于转换后的一步。
    Rule(Box<InputRulePlan>, Option<CharOffset>),
}

impl KeyPlan {
    fn rule(rule: InputRulePlan) -> Self {
        Self::Rule(Box::new(rule), None)
    }

    pub(crate) fn erase(range: Range<usize>) -> Self {
        Self::Replace {
            range: CharOffset::range(range),
            insert: String::new(),
            caret: None,
            paragraph_start: None,
        }
    }
}

impl<'a> KeyContext<'a> {
    /// 直接从坐标桥取得当前原文，避免把另一份原文和解析快照拼在一起。
    pub fn new(source: SourceBridge<'a>, selection: Selection, ending: LineEnding) -> Self {
        let mut ctx = Self::unparsed(source.rope, selection, ending);
        ctx.leaf = source.command_leaf_at(ctx.caret_byte.0);
        ctx.source = Some(source);
        ctx
    }

    /// 解析尚未到达时，仅依据原文决策。选区使用字符偏移，块定位使用字节偏移。
    pub fn unparsed(rope: &'a Rope, selection: Selection, ending: LineEnding) -> Self {
        let len = rope.len_chars();
        let selection = Selection::new(selection.anchor.min(len), selection.head.min(len));
        Self {
            rope,
            source: None,
            selection,
            ending,
            caret_byte: SourceBridge::to_byte(rope, CharOffset(selection.head)),
            leaf: None,
            ascii_prose_tab: false,
        }
    }

    /// 只指定正文段首的空格类型，不影响代码或列表的缩进宽度。
    #[must_use]
    pub fn with_ascii_prose_tab(mut self, enabled: bool) -> Self {
        self.ascii_prose_tab = enabled;
        self
    }

    /// 查询本次意图的光标端，原文、选区和叶子均来自同一份操作前快照。
    ///
    /// # Errors
    /// 当前位置在列表外、受块级保护或缺少足够上文时，返回对应的 `ItemBoundary`。
    pub fn item_path(&self) -> Result<enter::ItemPath, enter::ItemBoundary> {
        item_path_at(self.rope, self.caret_byte.0, self.leaf.as_ref())
    }

    fn fenced(&self) -> Option<Fenced> {
        self.leaf.as_ref()?.fenced(self.rope)
    }

    /// 普通单元格和省略格共用步进规则。空尾行的回车先尝试退表。
    pub fn table_step(&self, step: TableStep, missing_col: Option<usize>) -> Option<KeyPlan> {
        let leaf = self.leaf.as_ref().filter(|l| l.kind.is_table())?;
        if step == TableStep::Down
            && let Some(plan) = plan_table_empty_last_row_exit(
                self.rope,
                leaf,
                self.caret_byte.0,
                self.ending == LineEnding::CrLf,
            )
        {
            return Some(KeyPlan::TableExit(plan));
        }
        let plan = plan_table_step_from(self.rope, leaf, self.caret_byte.0, step, missing_col)?;
        Some(KeyPlan::TableStep {
            plan,
            block: leaf.block,
            range: ByteOffset::range(leaf.leaf.clone()),
        })
    }

    /// Setext 标题的可见尾部在末行文字之后，结构尾部还包括同一叶子的下划线。
    /// 只移动本次编辑的插入点，保留真实选区作为撤销落点。
    fn setext_end(&self) -> Option<usize> {
        use plinth_markdown::Block;
        let leaf = self
            .leaf
            .as_ref()
            .filter(|l| l.kind.is_prose() && !l.blank)?;
        let block = self.source.as_ref()?.parsed.blocks.get(leaf.block)?;
        if !matches!(
            block,
            Block::Heading(1 | 2, _)
                | Block::Quote(..)
                | Block::Footnote(..)
                | Block::Details { .. }
        ) {
            return None;
        }
        let line = self.rope.char_to_line(self.selection.head);
        let next = self.rope.try_line_to_byte(line + 1).ok()?;
        if !leaf.leaf.contains(&next)
            || !self
                .rope
                .get_slice(self.selection.head..line_end(self.rope, line))
                .is_some_and(|suffix| suffix.chars().all(|c| matches!(c, ' ' | '\t')))
        {
            return None;
        }
        let underline = line_text(self.rope, line + 1);
        let mark = underline.trim_start_matches([' ', '\t', '>']).trim_end();
        let ch = *mark.as_bytes().first()?;
        if !matches!(ch, b'=' | b'-') || !mark.bytes().all(|b| b == ch) {
            return None;
        }
        Some(line_end(self.rope, line + 1))
    }

    /// 回车依次处理表格、围栏、行级输入规则和正文。Shift 只允许显式换行。
    pub fn enter(&self, shift: bool, operation: Option<Range<usize>>) -> Option<KeyPlan> {
        self.enter_after(shift, operation, None)
    }

    /// 宿主可提供本次按键前仍有效的自动空段，与退格使用同一个撤回依据。
    pub fn enter_after(
        &self,
        shift: bool,
        operation: Option<Range<usize>>,
        previous: Option<&ParagraphRetraction>,
    ) -> Option<KeyPlan> {
        let (rope, leaf, sel, ending) =
            (self.rope, self.leaf.as_ref(), self.selection, self.ending);
        if !shift
            && sel.is_empty()
            && operation.is_none()
            && let Some(end) = self.setext_end()
        {
            return plan_enter(rope, leaf, sel, Some(end..end), false, ending).map(KeyPlan::Enter);
        }
        if shift {
            if leaf.is_some_and(|l| l.kind.is_table()) {
                // 跨格选区和分隔行不能交给普通换行，否则会删除列或截断整行。
                return Some(
                    plan_table_line_break(rope, leaf, sel)
                        .map_or(KeyPlan::Consume, KeyPlan::TableEdit),
                );
            }
        } else {
            if let Some(plan) = self.table_step(TableStep::Down, None) {
                return Some(plan);
            }
            if let Some(rule) = input_rules::plan_fence_enter_rule(rope, leaf, sel, ending) {
                return match rule {
                    FenceEnterRule::Closed => {
                        // 普通换行只能续上空白，无法补出引用标记或列表内容列。
                        let line = line_text(rope, rope.char_to_line(sel.head));
                        let margin = enter::parse(&line).fence_margin();
                        (!margin.is_empty()).then(|| KeyPlan::Replace {
                            range: CharOffset::range(sel.range()),
                            insert: format!("\n{margin}"),
                            caret: None,
                            paragraph_start: None,
                        })
                    }
                    FenceEnterRule::AutoClose(rule) => Some(KeyPlan::Rule(rule, None)),
                };
            }
        }
        let fenced = self.fenced();
        if let Some(f) = &fenced
            && let Some(plan) = plan_fenced_enter(rope, f, sel, ending == LineEnding::CrLf)
        {
            return Some(KeyPlan::Edit(plan));
        }
        if !shift {
            if let Some(rule) = input_rules::plan_rule_enter_rule(rope, leaf, sel, ending) {
                let start = CharOffset(rule.transform.after.head);
                return Some(KeyPlan::Rule(Box::new(rule), Some(start)));
            }
            if let Some(rule) = input_rules::plan_table_header_enter_rule(rope, leaf, sel, ending) {
                return Some(KeyPlan::rule(rule));
            }
        }
        // 闭围栏末尾已回到正文边界，开围栏和块内仍受非正文保护。
        let after_fence = !shift
            && sel.is_empty()
            && leaf.is_some_and(|l| !l.kind.is_prose())
            && fenced.is_some_and(|f| f.closed && sel.head == line_end(rope, f.last));
        plan_enter_after(
            EnterContext {
                rope,
                leaf: leaf.filter(|_| !after_fence),
                source: self.source.as_ref(),
            },
            sel,
            operation,
            shift,
            ending,
            previous,
        )
        .map(KeyPlan::Enter)
    }

    /// 跨行列表选区整体移动。块内优先步进表格或缩进围栏，再处理列表和正文。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn tab(
        &self,
        reverse: bool,
        indent: &str,
        tab_width: usize,
        escape: bool,
    ) -> Option<KeyPlan> {
        if let Some(plan) = self.multiline_indent(reverse, indent, tab_width) {
            return Some(plan);
        }
        let step = if reverse {
            TableStep::Previous
        } else {
            TableStep::Next
        };
        if let Some(plan) = self.table_step(step, None) {
            return Some(plan);
        }
        if let Some(plan) = self.fenced().and_then(|f| {
            plan_fenced_indent(
                self.rope,
                &f,
                self.selection,
                reverse,
                indent,
                tab_width,
                self.ending == LineEnding::CrLf,
            )
        }) {
            return Some(plan.map_or(KeyPlan::Consume, KeyPlan::Edit));
        }
        // 嵌套列表首项可能只有正文缩进可加。先撤回这一级，再移动子树。
        if reverse
            && self.selection.is_empty()
            && self
                .selection
                .head
                .checked_sub(1)
                .and_then(|i| self.rope.get_char(i))
                == Some(indentation::PROSE_INDENT)
            && let Some(plan) = self.prose_indent(reverse, indent, tab_width)
        {
            return Some(plan);
        }
        let min_indent = if indent == "\t" {
            tab_width
        } else {
            indent.chars().count().max(2)
        };
        let list = list_shift(
            self.rope,
            self.selection,
            self.leaf.as_ref(),
            reverse,
            self.ending,
            min_indent,
        );
        if let Some(Some(ListShift { plan, separator })) = list {
            return Some(match separator {
                Some(separator) => KeyPlan::NestEmpty { plan, separator },
                None => KeyPlan::Edit(plan),
            });
        }
        if list.is_some() && !self.selection.is_empty() {
            return Some(KeyPlan::Consume);
        }
        if escape
            && !reverse
            && self.selection.is_empty()
            && let Some(at) = self
                .source
                .as_ref()
                .and_then(|s| s.reference_exit(self.selection.head))
        {
            return Some(KeyPlan::Move(Selection::point(at)));
        }
        if escape
            && self.selection.is_empty()
            && let Some(at) = input_rules::inline_tab_target_with_options(
                self.rope,
                self.selection.head,
                reverse,
                self.leaf
                    .as_ref()
                    .map(|leaf| leaf.parse_options)
                    .unwrap_or_default(),
            )
        {
            return Some(KeyPlan::Move(Selection::point(at)));
        }
        if let Some(plan) = self.prose_indent(reverse, indent, tab_width) {
            return Some(plan);
        }
        list.map(|_| KeyPlan::Consume)
    }

    /// 空格简写只使用当前叶子和当前文档的换行风格。
    pub fn space(&self, cjk_shortcuts: bool) -> Option<KeyPlan> {
        input_rules::plan_space_input_rule_with(
            self.rope,
            self.selection,
            self.leaf.as_ref(),
            self.ending,
            cjk_shortcuts,
        )
        .map(KeyPlan::rule)
    }

    /// 第三个围栏字符优先于行内配对，已有右定界符优先于新配对。
    pub fn delimiter(&self, ch: char, pair: bool) -> Option<KeyPlan> {
        let (rope, sel, leaf) = (self.rope, self.selection, self.leaf.as_ref());
        if matches!(ch, '`' | '~')
            && let Some(rule) = input_rules::plan_fence_char_rule(
                rope,
                sel,
                leaf,
                ch.encode_utf8(&mut [0; 4]),
                self.ending,
            )
        {
            return Some(KeyPlan::rule(rule));
        }
        if !pair || !sel.is_empty() {
            return None;
        }
        if let Some(next) = input_rules::plan_inline_pair_skip(rope, sel, leaf, ch, true) {
            return Some(KeyPlan::Move(next));
        }
        input_rules::plan_inline_pair_rule(rope, sel, leaf, ch, true).map(KeyPlan::rule)
    }

    /// 在当前围栏下方另起一段。
    pub fn leave_fenced(&self) -> Option<KeyPlan> {
        plan_leave_fenced(self.rope, &self.fenced()?, self.ending == LineEnding::CrLf)
            .map(KeyPlan::Enter)
    }

    /// 在表格下方另起一段。
    pub fn leave_table(&self) -> Option<KeyPlan> {
        plan_leave_table(
            self.rope,
            self.leaf.as_ref()?,
            self.ending == LineEnding::CrLf,
        )
        .map(KeyPlan::Enter)
    }
}

/// 删除时额外需要的会话信息。宿主只传入与当前文档、版本和光标匹配的空段。
#[derive(Default)]
pub struct DeleteOptions {
    /// 隐藏属性之后的正文起点（字符偏移）。
    pub body_start: Option<usize>,
    /// 仅在原地退格时有效的逆操作。
    pub empty_paragraph: Option<ParagraphRetraction>,
    /// 隐藏语法时使用的解析配置。
    pub seamless: Option<plinth_markdown::ParseOptions>,
    /// 允许退格删除空的行内标记对。
    pub markdown_pair: bool,
    /// 允许退格删除空的中文标点对。
    pub cjk_pair: bool,
}

/// 纯净模式中普通删除即使交还文本编辑器也应结束待输入格式，受保护边界则保留。
pub struct DeleteDecision {
    /// 删除操作，未命中时交给普通编辑器。
    pub plan: Option<KeyPlan>,
    /// 关闭行内浮层并清理待输入格式。
    pub clear_inline: bool,
}

impl KeyContext<'_> {
    /// 退格与向前删除共用边界顺序。选区只参与纯净模式的跨标记删除。
    pub fn delete(&self, forward: bool, options: DeleteOptions) -> DeleteDecision {
        if self.selection.is_empty()
            && let Some(plan) = self.delete_boundary(forward, &options)
        {
            return DeleteDecision {
                plan: Some(plan),
                clear_inline: false,
            };
        }
        let inline = options.seamless.and_then(|opts| {
            let parsed = self.source.as_ref().map(|s| s.parsed);
            let leaf = self.leaf.as_ref();
            if forward {
                crate::seamless::plan_delete(self.rope, parsed, leaf, self.selection, opts)
            } else {
                crate::seamless::plan_backspace(
                    self.rope,
                    parsed,
                    leaf,
                    self.selection,
                    options.body_start.unwrap_or(0),
                    opts,
                )
            }
        });
        DeleteDecision {
            plan: inline
                .map(KeyPlan::Inline)
                .or_else(|| self.delete_content(forward, &options)),
            clear_inline: options.seamless.is_some(),
        }
    }

    fn delete_boundary(&self, forward: bool, options: &DeleteOptions) -> Option<KeyPlan> {
        let head = self.selection.head;
        if !forward {
            if options.body_start.is_some_and(|start| head <= start) {
                return Some(KeyPlan::Consume);
            }
            if let Some(retract) = &options.empty_paragraph {
                return Some(KeyPlan::Retract(retract.clone()));
            }
        }
        let source = self.source.as_ref()?;
        if let Some(plan) = definitions::deletion(source, head, forward) {
            return Some(plan);
        }
        if let Some(plan) = list_boundary::deletion(source, head, forward) {
            return Some(plan);
        }
        if !source.paragraph_starts.is_empty()
            && let Some(action) = plan_delete_paragraph_break(source, head, forward)
        {
            return Some(action.into());
        }
        let fence = self.fenced()?;
        if forward {
            fenced_delete_blocked(self.rope, &fence, head).then_some(KeyPlan::Consume)
        } else {
            plan_fenced_backspace(self.rope, &fence, head).map(KeyPlan::from)
        }
    }

    fn delete_content(&self, forward: bool, options: &DeleteOptions) -> Option<KeyPlan> {
        let (rope, sel, leaf) = (self.rope, self.selection, self.leaf.as_ref());
        if !sel.is_empty() {
            return None;
        }
        if let Some(range) = self.adjacent_image(forward) {
            return Some(KeyPlan::erase(range));
        }
        if !forward
            && let Some(tx) =
                input_rules::plan_inline_pair_backspace(rope, sel, leaf, options.markdown_pair)
                    .or_else(|| crate::plan_cjk_pair_backspace(rope, sel, leaf, options.cjk_pair))
        {
            return Some(KeyPlan::Pair(tx));
        }
        let source = self.source.as_ref();
        let parsed = source.map(|s| s.parsed);
        let (revision, checked) = source.map_or((0, None), SourceBridge::revisions);
        if forward {
            plan_delete(rope, parsed, leaf, sel.head, revision, checked).map(KeyPlan::from)
        } else {
            let action = plan_backspace(rope, parsed, leaf, sel.head, revision, checked)?;
            let mut plan = KeyPlan::from(action);
            // 清空整行结构前缀与合并到上一行的落点不同。重编号可能同时改到下一行。
            if let KeyPlan::Replace {
                range,
                caret: Some(at),
                paragraph_start,
                insert,
            } = &mut plan
            {
                let line = rope.char_to_line(sel.head);
                if range.start.0 == rope.line_to_char(line)
                    && range.start.0 < sel.head
                    && at.0 >= range.start.0
                    && sel.head == line_end(rope, line)
                {
                    // 替换文本还可能含有后续项的编号，只看光标左侧，登记实际行首。
                    let offset = insert
                        .chars()
                        .take(at.0 - range.start.0)
                        .enumerate()
                        .filter_map(|(i, c)| (c == '\n').then_some(i + 1))
                        .last()
                        .unwrap_or(0);
                    *paragraph_start = Some(CharOffset(range.start.0 + offset));
                }
            }
            Some(plan)
        }
    }

    /// 字符边界用于退一格，字节边界用于图片命中。只有紧邻完整图片才允许原子删除。
    fn adjacent_image(&self, forward: bool) -> Option<Range<usize>> {
        let at = self.caret_byte.0;
        let probe = if forward {
            at
        } else {
            self.rope.char_to_byte(self.selection.head.checked_sub(1)?)
        };
        if !matches!(
            (forward, self.rope.get_byte(probe)),
            (true, Some(b'!' | b'<')) | (false, Some(b')' | b']' | b'>'))
        ) {
            return None;
        }
        let source = self.source.as_ref()?;
        let previous;
        let leaf = if forward {
            self.leaf.as_ref()?
        } else {
            previous = source.leaf_at(probe)?;
            &previous
        };
        let image = source.image_range_at(leaf, probe)?;
        if (forward && image.start != at) || (!forward && image.end != at) {
            return None;
        }
        Some(self.rope.byte_to_char(image.start)..self.rope.byte_to_char(image.end))
    }
}

impl From<DeleteAction> for KeyPlan {
    fn from(action: DeleteAction) -> Self {
        match action {
            DeleteAction::Consume => Self::Consume,
            DeleteAction::MoveCaret(at) => Self::Move(Selection::point(at)),
            DeleteAction::Delete(range) => Self::erase(range),
        }
    }
}

impl From<BackspaceAction> for KeyPlan {
    fn from(action: BackspaceAction) -> Self {
        match action {
            BackspaceAction::Consume => Self::Consume,
            BackspaceAction::MoveCaret(at) => Self::Move(Selection::point(at)),
            BackspaceAction::Replace {
                range,
                insert,
                caret,
            } => Self::Replace {
                range: CharOffset::range(range),
                insert,
                caret: caret.map(CharOffset),
                paragraph_start: None,
            },
        }
    }
}
