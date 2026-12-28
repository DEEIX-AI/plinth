//! 可复写的鼠标步骤只接收对象及其可见序号。点击前先等测试窗口稳定，
//! 旧帧与当前原文不一致的竞争条件仍由 `prior_hits` 等专项序列验证。
use super::*;
use crate::app::hits::MarkdownHit;
use plinth_preview::markdown::Block;
use serde::Deserialize;
use std::num::NonZeroUsize;
use winit::event::MouseButton;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Target {
    Task(NonZeroUsize),
    Rule(NonZeroUsize),
    DoubleRule(NonZeroUsize),
}

impl Target {
    pub(super) fn press(self, app: &mut App) -> Result<(), &'static str> {
        assert_live_settled(app);
        let md = &app.preview.markdown;
        let visible = |&(x, y): &(f32, f32)| md.area.contains(x, y);
        let (at, clicks) = match self {
            Self::Task(n) => {
                let mut tasks = app
                    .hits
                    .markdown_links
                    .iter()
                    .filter_map(|(rect, hit)| {
                        let MarkdownHit::Task(offset) = hit else {
                            return None;
                        };
                        let pt = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
                        visible(&pt).then_some((*offset, pt))
                    })
                    .collect::<Vec<_>>();
                tasks.sort_unstable_by_key(|(offset, _)| *offset);
                let &(_, pt) = tasks.get(n.get() - 1).ok_or("找不到对应的可见任务框")?;
                (pt, 1)
            }
            Self::Rule(n) | Self::DoubleRule(n) => {
                let doc = app.editor.active().unwrap();
                let parsed = md.parsed_for(doc.id).unwrap();
                let pt = parsed
                    .blocks
                    .iter()
                    .zip(&parsed.ranges)
                    .filter(|(block, _)| matches!(block, Block::Rule(_)))
                    .map(|(_, range)| rule_pixel(app, range.start, 0.5))
                    .filter(visible)
                    .nth(n.get() - 1)
                    .ok_or("找不到对应的可见顶层分隔线")?;
                (
                    pt,
                    if matches!(self, Self::DoubleRule(_)) {
                        2
                    } else {
                        1
                    },
                )
            }
        };
        point(app, at, clicks);
        Ok(())
    }
}

pub(super) fn rule_pixel(app: &App, start: usize, frac: f32) -> (f32, f32) {
    let md = &app.preview.markdown;
    let l = md.session.layout.as_ref().unwrap();
    let i = l.block_at_source(start).unwrap();
    (
        l.left() + l.width() * frac,
        md.drawn.screen_y(l.top(i) + l.pad() + 0.5),
    )
}

pub(super) fn point(app: &mut App, pt: (f32, f32), clicks: u8) {
    app.on_mouse_move(pt.0, pt.1);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(clicks));
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn a_task_toggle_keeps_the_empty_paragraph_before_the_same_items_body() {
    let task = Click(Target::Task(NonZeroUsize::MIN));
    for eol in ["\n", "\r\n"] {
        let source = "- [ ] 交稿\n- 准备\n\n  7\n\n  说明\n- 验收".replace('\n', eol);
        for history in [vec![], vec![Undo, Redo], vec![Type("字"), Undo]] {
            let mut actions = vec![Key(NamedKey::Enter), task];
            actions.extend(history);
            actions.push(Key(NamedKey::Enter));
            let name = "点完别处的框，仍可在原空段再按回车";
            let replay = compare(name, &source, "7", &actions);
            check_state(
                replay.states.last().unwrap(),
                &"- [x] 交稿\n- 准备\n\n  7\n\n  说明\n- |\n- 验收".replace('\n', eol),
                name,
            );
        }
    }
}

#[test]
fn a_task_toggle_preserves_the_generated_child_but_cannot_revive_a_closed_gap() {
    let task = Click(Target::Task(NonZeroUsize::MIN));
    let enter = Key(NamedKey::Enter);
    for eol in ["\n", "\r\n"] {
        let name = "空子项和勾选标记分别撤回";
        let original = "- [ ] 交稿\n- 计划\n- 后续".replace('\n', eol);
        let replay = compare(
            name,
            &original,
            "计划",
            &[
                enter,
                Key(NamedKey::Tab),
                task,
                Undo,
                Redo,
                Outdent,
                Undo,
                Redo,
            ],
        );
        for i in [5, 7] {
            check_state(
                &replay.states[i],
                &"- [x] 交稿\n- 计划\n- |\n- 后续".replace('\n', eol),
                name,
            );
        }

        let name = "离开空段后，勾选和历史往返均不再认领原分隔";
        let original = "- [ ] 交稿\n- 准备\n\n  7\n\n  说明\n- 验收".replace('\n', eol);
        for actions in [
            [
                enter,
                ExtendLeft,
                Key(NamedKey::ArrowRight),
                task,
                Undo,
                Redo,
                enter,
            ],
            [
                enter,
                task,
                ExtendLeft,
                Key(NamedKey::ArrowRight),
                Undo,
                Redo,
                enter,
            ],
        ] {
            let replay = compare(name, &original, "7", &actions);
            check_state(
                replay.states.last().unwrap(),
                &"- [x] 交稿\n- 准备\n\n  7\n\n\n  说明\n- |\n- 验收".replace('\n', eol),
                name,
            );
        }
    }
}

#[test]
fn a_missing_click_target_cannot_toggle_its_neighbor_or_select_an_underline() {
    let original = "- [ ] 交稿\n\n标题\n---\n\n[文字](#本页)\n";
    let (mut app, dir) = live_editing_doc("missing-target", original, "交稿", |app| {
        app.config.ui_animations = Some(false)
    });
    let point = app.markdown_point().unwrap();
    for target in [
        Target::Task(NonZeroUsize::new(2).unwrap()),
        Target::Rule(NonZeroUsize::MIN),
        Target::DoubleRule(NonZeroUsize::MIN),
    ] {
        assert!(target.press(&mut app).is_err());
        assert_eq!(app.markdown_point(), Some(point));
    }
    std::fs::remove_dir_all(dir).unwrap();
}
