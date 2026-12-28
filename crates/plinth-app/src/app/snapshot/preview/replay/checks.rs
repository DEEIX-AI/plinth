//! 回放失败时只缩短能复现同类偏差的操作。原始路径始终完整执行，
//! 删除操作后的试探可以失败，不能抢走最初的错误。

use super::*;

mod roundtrip;

#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Input(Vec<&'static str>),
    Settlement {
        expected: (u32, u32),
        actual: (u32, u32),
    },
    AcrossSchedules(&'static str),
    Rebuild(&'static str),
    History(&'static str),
}

struct Drift {
    kind: Kind,
    step: Option<usize>,
    detail: String,
}

impl Drift {
    fn rebuilt(label: &'static str, detail: String) -> Self {
        Self {
            kind: Kind::Rebuild(label),
            step: None,
            detail,
        }
    }

    fn between(a: &Replay, b: &Replay, ops: &[ReplayAction<'_>]) -> Option<Self> {
        assert_eq!(a.states.len(), b.states.len());
        for (i, (x, y)) in a.states.iter().zip(&b.states).enumerate() {
            let fields = [
                x.text != y.text,
                x.selection != y.selection,
                x.paragraph_starts != y.paragraph_starts,
                a.evidence[i] != b.evidence[i],
            ];
            if fields.contains(&true) {
                return Some(Self {
                    kind: Kind::Input(
                        ["原文", "选区", "段首", "编辑经历"]
                            .into_iter()
                            .zip(fields)
                            .filter_map(|(field, changed)| changed.then_some(field))
                            .collect(),
                    ),
                    step: (i < ops.len()).then_some(i + 1),
                    detail: format!(
                        "expected={x:?}\nactual={y:?}\nexpected_input={:?}\nactual_input={:?}",
                        a.evidence[i], b.evidence[i]
                    ),
                });
            }
        }
        a.view.first_difference(&b.view).map(|label| Self {
            kind: Kind::AcrossSchedules(label),
            step: None,
            detail: a.view.difference(&b.view),
        })
    }

    fn location(&self) -> String {
        self.step
            .map_or_else(|| "稳定后".into(), |i| format!("step={i}"))
    }

    fn action<'a>(&self, ops: &[ReplayAction<'a>]) -> Option<ReplayAction<'a>> {
        self.step.map(|i| ops[i - 1])
    }

    /// 仅诊断阶段接住候选路径的断言失败。主路径的断言仍直接传播，原失败始终会报告。
    fn reduce<'input>(
        &self,
        actions: &[ReplayAction<'input>],
        replay: impl Fn(&[ReplayAction<'_>]) -> Option<Self>,
    ) -> (Vec<ReplayAction<'input>>, Option<Self>) {
        let mut detail = None;
        let mut matches = |candidate: &[ReplayAction<'_>]| {
            let Ok(Some(next)) =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| replay(candidate)))
            else {
                return false;
            };
            if next.kind != self.kind || next.action(candidate) != self.action(actions) {
                return false;
            }
            detail = Some(next);
            true
        };
        // 删去最早偏差之后的操作有时会暴露另一种重排错误，先验证前缀。
        let source = match self.step {
            Some(end) if end < actions.len() && matches(&actions[..end]) => &actions[..end],
            _ => actions,
        };
        (shrink(source, matches), detail)
    }

    fn report(
        self,
        name: &str,
        schedule: Schedule,
        actions: &[ReplayAction<'_>],
        replay: impl Fn(&[ReplayAction<'_>]) -> Option<Self>,
    ) -> ! {
        let label = format!(
            "{name} {schedule:?} {} action={:?} cause={:?}",
            self.location(),
            self.action(actions),
            self.kind
        );
        eprintln!("{label}\n{}", self.detail);
        let (minimal, detail) = self.reduce(actions, replay);
        let reduced = detail.as_ref().unwrap_or(&self);
        panic!(
            "{label} ops={minimal:?} reduced_{}\n{}",
            reduced.location(),
            reduced.detail
        )
    }
}

pub(super) fn run(
    source: &str,
    anchor: &str,
    actions: &[ReplayAction<'_>],
    schedule: Schedule,
) -> Replay {
    run_with_ending(source, anchor, actions, schedule, None)
}

fn run_with_ending(
    source: &str,
    anchor: &str,
    actions: &[ReplayAction<'_>],
    schedule: Schedule,
    first_break: Option<plinth_core::LineEnding>,
) -> Replay {
    let attempt = |ops: &[ReplayAction<'_>]| play(source, anchor, ops, schedule, first_break);
    attempt(actions).unwrap_or_else(|drift| {
        drift.report("重新排版", schedule, actions, |ops| attempt(ops).err())
    })
}

pub(super) fn compare(
    name: &str,
    source: &str,
    anchor: &str,
    actions: &[ReplayAction<'_>],
) -> Replay {
    compare_with_ending(name, source, anchor, actions, None)
}

/// 单行或空文件没有可检测的换行符。指定首个换行的风格，
// 失败时的缩短回放也使用完全相同的初始条件。
pub(super) fn compare_with_ending(
    name: &str,
    source: &str,
    anchor: &str,
    actions: &[ReplayAction<'_>],
    first_break: Option<plinth_core::LineEnding>,
) -> Replay {
    let reference = run_with_ending(source, anchor, actions, Schedule::Frame, first_break);
    for schedule in [
        Schedule::Burst,
        Schedule::Background,
        Schedule::PendingFrame,
        Schedule::Interrupted,
    ] {
        let observed = run_with_ending(source, anchor, actions, schedule, first_break);
        if let Some(drift) = Drift::between(&reference, &observed, actions) {
            drift.report(name, schedule, actions, |ops| {
                let a = play(source, anchor, ops, Schedule::Frame, first_break).ok()?;
                let b = play(source, anchor, ops, schedule, first_break).ok()?;
                Drift::between(&a, &b, ops)
            });
        }
    }
    reference
}

/// 先试短的结尾。最后一笔输入可能单独触发问题，后面也可能跟着一两次
/// 移动。然后删相互重叠的区间，照顾跨分割点的一组按键。原始复现保留在
/// 日志中，限制失败后的额外执行次数，不能让 512 步的长例无限拖延报告。
fn shrink<T: Copy>(trace: &[T], mut fails: impl FnMut(&[T]) -> bool) -> Vec<T> {
    if trace.len() <= 1 {
        return trace.to_vec();
    }
    let mut kept = trace.to_vec();
    let mut remaining = 512;
    'tail: for size in 1..=8.min(trace.len() - 1) {
        for skip in 0..=2.min(trace.len() - size) {
            let end = trace.len() - skip;
            let candidate = &trace[end - size..end];
            remaining -= 1;
            if fails(candidate) {
                kept = candidate.to_vec();
                break 'tail;
            }
        }
    }
    let mut width = kept.len().div_ceil(2);
    while width > 0 {
        let mut start = 0;
        while start + width <= kept.len() && width < kept.len() {
            if remaining == 0 {
                return kept;
            }
            remaining -= 1;
            let mut candidate = kept.clone();
            candidate.drain(start..start + width);
            if fails(&candidate) {
                kept = candidate;
                start = 0;
            } else {
                start += (width / 2).max(1);
            }
        }
        width = width * 2 / 3;
    }
    kept
}

#[test]
fn a_short_suffix_can_reproduce_the_bug_after_an_unrelated_prefix() {
    let trace: Vec<_> = (0..48).collect();
    let fails = |ops: &[u8]| ops.len() >= 46 || ops == [44, 45, 46];
    assert_eq!(shrink(&trace, fails), [44, 45, 46]);
}

#[test]
fn a_long_irreducible_trace_has_a_bounded_cost() {
    let mut tries = 0;
    let trace = [0; 512];
    assert_eq!(
        shrink(&trace, |_ops| {
            tries += 1;
            false
        }),
        trace
    );
    assert!(tries <= 512);
}

#[test]
fn shrinks_a_500_step_repro_to_the_two_required_events() {
    let mut actions = vec![Type("a"); 500];
    actions[104] = Commit("中");
    actions[499] = Key(NamedKey::Delete);
    let reproduces =
        |ops: &[Action]| ops.contains(&Commit("中")) && ops.last() == Some(&Key(NamedKey::Delete));
    assert!(reproduces(&actions));
    let result = shrink(&actions, reproduces);
    assert_eq!(result, [Commit("中"), Key(NamedKey::Delete)]);
}

#[test]
fn reduction_cannot_exchange_a_caret_regression_for_a_scroll_error() {
    let actions = [
        Type("x"),
        Commit("中"),
        Type("b"),
        Key(NamedKey::ArrowDown),
        Undo,
    ];
    let same = || Drift::rebuilt("光标", "原始失败".into());
    let (reduced, detail) = same().reduce(&actions, |ops| {
        if ops.contains(&Commit("中")) && ops.contains(&Key(NamedKey::ArrowDown)) {
            Some(same())
        } else {
            Some(Drift::rebuilt("滚动", "缩短后新出现的另一处问题".into()))
        }
    });
    assert_eq!(reduced, [Commit("中"), Key(NamedKey::ArrowDown)]);
    assert_eq!(detail.unwrap().kind, same().kind);
}

#[test]
fn reduction_preserves_the_first_differing_input_even_when_text_is_borrowed() {
    let value = String::from("拼");
    let actions = [Undo, Type(&value), Commit(&value), Key(NamedKey::Enter)];
    let drift = |step| Drift {
        kind: Kind::Input(vec!["选区"]),
        step: Some(step),
        detail: String::new(),
    };
    let (minimal, _) = drift(3).reduce(&actions, |ops| {
        let i = ops
            .iter()
            .rposition(|op| matches!(op, Type(_) | Commit(_)))?;
        Some(drift(i + 1))
    });
    assert_eq!(minimal, [Commit("拼")]);
}

// 只在回放结束后重建，避免清空中途的缓存，让真实的连续编辑走完增量路径。
// 不重开文件，保留同一选区、会话段首、视口和输入法状态。
fn check_rebuild(
    app: &mut App,
    state: &State,
    initial_revision: u64,
    view: &settlement::Observation,
) -> Result<(), Drift> {
    // 从实际提交日志独立重建最后一次单处替换的终点。不能读待验树的
    // 临时标记，也不能用导航后的光标替代当时的输入位置。
    let doc = app.editor.active().unwrap();
    let last = doc
        .revision
        .checked_sub(1)
        .filter(|&revision| revision >= initial_revision)
        .and_then(|v| doc.byte_changes_since(v));
    let at = match last.as_deref() {
        Some(&[(start, _, added)]) => Some(plinth_richtext::ByteOffset(start + added)),
        _ => None,
    };
    let parsed = reparse::check_parsed(app, at)
        .map_err(|error| Drift::rebuilt(error.label, error.detail))?;
    let evidence = app.edit_evidence();
    let md = &mut app.preview.markdown;
    let warm = md.session.unmount_view().unwrap();
    md.memo = Default::default();
    md.session.parsed = Some(std::sync::Arc::new(parsed));
    let rebuilt = assert_live_settled(app);
    if let Some(label) = view.first_difference(&rebuilt) {
        return Err(Drift::rebuilt(label, view.difference(&rebuilt)));
    }
    let fresh = app.preview.markdown.session.layout.as_ref().unwrap();
    let doc = app.editor.active().unwrap();
    assert_eq!(
        app.edit_evidence(),
        evidence,
        "重建布局不能改变下一步可用的操作"
    );
    assert_eq!(doc.selection, state.selection);
    assert_eq!(doc.paragraph_starts(), state.paragraph_starts);
    assert_eq!(doc.text().rope().unwrap(), &state.text);
    assert!(!warm.pending() && !fresh.pending());
    if warm.full_text() != fresh.full_text() {
        return Err(Drift::rebuilt(
            "可见文字",
            format!("{:?} vs {:?}", warm.full_text(), fresh.full_text()),
        ));
    }
    // 数量和总体高度已在 view 核对。这里逐块检查原文归属与块内的可见起点。
    if warm.block_count() != fresh.block_count() {
        return Err(Drift::rebuilt(
            "块数",
            format!("{} → {}", warm.block_count(), fresh.block_count()),
        ));
    }
    if !warm.height().is_finite()
        || !fresh.height().is_finite()
        || (warm.height() - fresh.height()).abs() >= 0.5
    {
        return Err(Drift::rebuilt(
            "排版高度",
            format!("{} → {}", warm.height(), fresh.height()),
        ));
    }
    for (i, top, block) in warm.iter_blocks() {
        if warm.block_range(i) != fresh.block_range(i)
            || warm.block_start(i) != fresh.block_start(i)
        {
            return Err(Drift::rebuilt(
                "块起点",
                format!(
                    "块 {i} 原文 {:?} → {:?}，可见起点 {} → {}",
                    warm.block_range(i),
                    fresh.block_range(i),
                    warm.block_start(i),
                    fresh.block_start(i)
                ),
            ));
        }
        let next_top = fresh.tops()[i];
        if !top.is_finite() || !next_top.is_finite() || (top - next_top).abs() >= 0.5 {
            return Err(Drift::rebuilt(
                "块顶部",
                format!("块 {i} 顶部 {top} → {next_top}"),
            ));
        }
        let h = fresh.block_at(i).unwrap().height;
        if (block.height - h).abs() >= 0.5 || !block.height.is_finite() || !h.is_finite() {
            return Err(Drift::rebuilt(
                "块高度",
                format!("块 {i} 高度 {} → {h}", block.height),
            ));
        }
    }
    let point = |kind, a: Option<(f32, f32, f32)>, b: Option<(f32, f32, f32)>, at| match (a, b) {
        (Some((x, y, h)), Some((u, v, k)))
            if (x - u).abs() < 0.5 && (y - v).abs() < 0.5 && (h - k).abs() < 0.5 =>
        {
            Ok(())
        }
        (None, None) => Ok(()),
        _ => Err(Drift::rebuilt(
            kind,
            format!(
                "原文位置 {at} 增量 {a:?} 全量 {b:?}，空行 {:?} vs {:?}，段首 {:?}，原文 {:?}",
                warm.blank_point(at),
                fresh.blank_point(at),
                state.paragraph_starts,
                state.text
            ),
        )),
    };
    // 遍历合法字符边界，包括被折叠的标记、空行和文末。
    for c in 0..=state.text.len_chars() {
        let at = state.text.char_to_byte(c);
        point("空行坐标", warm.blank_point(at), fresh.blank_point(at), at)?;
        for upstream in [false, true] {
            point(
                if upstream {
                    "上游光标"
                } else {
                    "下游光标"
                },
                warm.caret_point_with_affinity(at, upstream),
                fresh.caret_point_with_affinity(at, upstream),
                at,
            )?;
        }
    }
    Ok(())
}

impl State {
    pub(super) fn read(app: &App) -> Self {
        let doc = app.editor.active().unwrap();
        Self {
            text: doc.text().rope().unwrap().clone(),
            selection: doc.selection,
            paragraph_starts: doc.paragraph_starts().to_vec(),
        }
    }
}

pub(super) fn open_replay(
    source: &str,
    anchor: &str,
    first_break: Option<plinth_core::LineEnding>,
) -> (App, std::path::PathBuf) {
    let (mut app, dir) = live_editing_doc("md-replay", source, anchor, |app| {
        app.config.ui_animations = Some(false);
        if let Some(ending) = first_break {
            let doc = app.editor.active_mut().unwrap();
            if source.contains(['\r', '\n']) {
                assert_eq!(doc.line_ending, ending);
            } else {
                doc.line_ending = ending;
            }
        }
    });
    // 五种时序只改变解析和绘制。无显式间隔的操作属于同一段连打。
    app.editor
        .active_mut()
        .unwrap()
        .history
        .advance_replay_time(0);
    (app, dir)
}

fn play(
    source: &str,
    anchor: &str,
    actions: &[ReplayAction<'_>],
    schedule: Schedule,
    first_break: Option<plinth_core::LineEnding>,
) -> Result<Replay, Drift> {
    let (mut app, dir) = open_replay(source, anchor, first_break);
    app.preview.markdown.background_only = schedule.delayed();
    let doc = app.editor.active().unwrap();
    let initial_revision = doc.revision;
    let mut journal = roundtrip::Journal::opened(doc.text().rope().unwrap());
    let mut states = Vec::new();
    let mut evidence = Vec::new();
    let mut record = |app: &App| {
        states.push(State::read(app));
        evidence.push(app.edit_evidence());
    };
    for (step, action) in actions.iter().enumerate() {
        // 测试用修订号和两端选择推导应有次数，不能从命令类型猜，
        // 也不能调用产品里的 change_to 给同一个实现判分。
        let start = app.markdown_point().expect("编辑开始时应有实时文档");
        let counts = app.settlements();
        if let Err(reason) = action.try_apply(&mut app) {
            std::fs::remove_dir_all(dir).unwrap();
            panic!("{schedule:?} 第 {} 步 {action:?}，{reason}", step + 1);
        }
        let point = app.markdown_point();
        let end = point.expect("单篇回放不应离开实时编辑");
        assert_eq!(start.document, end.document, "单篇回放不能切走文档");
        let edited = start.revision != end.revision;
        let moved =
            !edited && (start.selection != end.selection || start.virtual_tail != end.virtual_tail);
        let after = app.settlements();
        let actual = (
            after.commits - counts.commits,
            after.movement - counts.movement,
        );
        let expected = (u32::from(edited), u32::from(moved));
        if actual != expected {
            std::fs::remove_dir_all(dir).unwrap();
            return Err(Drift {
                kind: Kind::Settlement { expected, actual },
                step: Some(step + 1),
                detail: format!(
                    "按键 {action:?} 收尾（提交，移动）应有 {expected:?}，实际 {actual:?}，{start:?} → {end:?}"
                ),
            });
        }
        let text = app.editor.active().unwrap().text().rope().unwrap();
        if let Err(error) = journal.observe(end.history, text, Some(step + 1), "按键") {
            std::fs::remove_dir_all(dir).unwrap();
            return Err(error);
        }
        let evidence = app.edit_evidence();
        schedule.refresh(&mut app, step);
        assert_eq!(
            app.markdown_point(),
            point,
            "{schedule:?} {action:?} 后续刷新改变选区或历史"
        );
        assert_eq!(
            app.edit_evidence(),
            evidence,
            "{schedule:?} {action:?} 后续刷新改变编辑经历"
        );
        record(&app);
    }
    // 保留按实际节奏执行后、清空缓存重排前的测量。
    let view = assert_live_settled(&mut app);
    record(&app);
    let last = states.last().unwrap();
    let result = check_rebuild(&mut app, last, initial_revision, &view).and_then(|()| {
        let doc = app.editor.active_mut().unwrap();
        journal.verify(&mut doc.history, last.text.clone())
    });
    std::fs::remove_dir_all(dir).unwrap();
    result.map(|()| Replay {
        states,
        evidence,
        view,
    })
}
