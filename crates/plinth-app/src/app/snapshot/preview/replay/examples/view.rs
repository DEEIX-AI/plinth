//! 样例可直接写下排版文字和光标的独立预期。单开一次有焦点的回放，
//! 避免为了观察中间画面，给连打、后台解析等原有路径偷偷增加一帧。
use super::*;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Caret {
    Hit,
    SameLine,
    SamePoint,
    Above,
    Below,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct View {
    #[serde(default, deserialize_with = "present")]
    shows: Option<String>,
    #[serde(default, deserialize_with = "present")]
    hides: Option<String>,
    #[serde(default, deserialize_with = "present")]
    caret: Option<Caret>,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    x: f32,
    center: f32,
}

impl Point {
    // 使用实际交给输入法的矩形，不能只向排版问“理论上应该画在哪”。
    // 纵向滚动只改变视口，不应使同一行的文字看起来换了行。
    fn read(app: &App) -> Option<Self> {
        if !app.editor.active()?.selection.is_empty() || app.edit_evidence().composing() {
            return None;
        }
        let cursor = app.ime.cursor?;
        let md = &app.preview.markdown;
        let layout = md.session.layout.as_ref()?;
        let x = cursor.x - layout.left();
        let center = cursor.y + cursor.h / 2. - md.area.y + md.scroll();
        (x.is_finite() && center.is_finite() && cursor.h > 0.).then_some(Self { x, center })
    }
}

impl Caret {
    fn accepts(self, before: Option<Point>, now: Point) -> bool {
        let Some(prev) = before else {
            return matches!(self, Self::Hit);
        };
        let dy = now.center - prev.center;
        match self {
            Self::Hit => true,
            Self::SameLine => dy.abs() < 0.5,
            Self::SamePoint => dy.abs() < 0.5 && (now.x - prev.x).abs() < 0.5,
            Self::Above => dy <= -0.5,
            Self::Below => dy >= 0.5,
        }
    }
}

impl View {
    pub(super) fn validate(&self, expected: &str) -> Result<(), String> {
        if self.caret.is_some() && !expected.contains('│') {
            return Err("测光标时 expect 需要一个插入点".into());
        }
        if self.caret.is_none() && self.shows.is_none() && self.hides.is_none() {
            return Err("画面预期至少包含 shows、hides 或 caret 中的一项".into());
        }
        if self
            .shows
            .iter()
            .chain(&self.hides)
            .any(|s| s.trim().is_empty() || s.contains('\r'))
        {
            return Err("排版文字不能为空或包含回车符，换行统一用 \\n".into());
        }
        if let (Some(show), Some(hide)) = (&self.shows, &self.hides)
            && show.contains(hide.as_str())
        {
            return Err("要求出现的文字包含了禁止出现的文字".into());
        }
        Ok(())
    }

    fn check_text(&self, text: &str) -> Result<(), String> {
        if let Some(show) = &self.shows
            && !text.contains(show.as_str())
        {
            return Err(format!("找不到 {show:?}，排版文字 {text:?}"));
        }
        if let Some(hide) = &self.hides
            && text.contains(hide.as_str())
        {
            return Err(format!("多出 {hide:?}，排版文字 {text:?}"));
        }
        Ok(())
    }

    fn check(&self, app: &App, previous: Option<Point>) -> Result<(), String> {
        let md = &app.preview.markdown;
        let layout = md.session.layout.as_ref().ok_or("没有排版")?;
        if self.shows.is_some() || self.hides.is_some() {
            self.check_text(&layout.full_text())?;
        }
        let Some(caret) = self.caret else {
            return Ok(());
        };
        let doc = app.editor.active().ok_or("没有当前文档")?;
        let at = doc
            .text()
            .rope()
            .ok_or("没有可编辑原文")?
            .char_to_byte(doc.selection.head);
        let point =
            Point::read(app).ok_or("没有可测量的输入光标，光标命中要求单一插入点且已结束组字")?;
        let hit = layout.source_at(0., 0., point.x + layout.left() + 0.5, point.center);
        if hit != Some(at) {
            return Err(format!(
                "在光标中心 {point:?} 命中原文字节 {hit:?}，应为 {at}"
            ));
        }
        if !caret.accepts(previous, point) {
            return Err(format!(
                "光标预期 {caret:?}，上一步 {previous:?}，当前 {point:?}"
            ));
        }
        Ok(())
    }
}

impl Example {
    pub(super) fn verify_views(
        &self,
        source: &str,
        anchor: &str,
        ending: plinth_core::LineEnding,
        actions: &[ReplayAction<'_>],
        reference: &Replay,
    ) -> Result<(), String> {
        let Some(last) = self
            .steps
            .iter()
            .rposition(|s| s.first_view.is_some() || s.view.is_some())
        else {
            return Ok(());
        };
        let (mut app, dir) = checks::open_replay(source, anchor, Some(ending));
        app.window.focused = true;
        let mut run = || -> Result<(), String> {
            settlement::converge(&mut app, 8)?;
            for (i, (step, action)) in self.steps.iter().zip(actions).take(last + 1).enumerate() {
                let before = Point::read(&app);
                let context = || format!("第 {} 步 {action:?}", i + 1);
                action
                    .try_apply(&mut app)
                    .map_err(|s| format!("{}，{s}", context()))?;
                if let Some(view) = &step.first_view {
                    paint_once(&mut app);
                    view.check(&app, before)
                        .map_err(|s| format!("{} 首帧，{s}", context()))?;
                }
                settlement::converge(&mut app, 8).map_err(|s| format!("{}，{s}", context()))?;
                let state = State::read(&app);
                if state != reference.states[i] || app.edit_evidence() != reference.evidence[i] {
                    return Err(format!(
                        "{} 观察画面时改变了编辑结果，预期 {:?}，实际 {:?}",
                        context(),
                        marked(&reference.states[i]),
                        marked(&state)
                    ));
                }
                if let Some(view) = &step.view {
                    view.check(&app, before)
                        .map_err(|s| format!("{} 稳定帧，{s}", context()))?;
                }
            }
            Ok(())
        };
        let result = run();
        std::fs::remove_dir_all(dir).unwrap();
        result
    }
}

#[test]
fn text_and_point_expectations_can_fail_independently() {
    let view: View = serde_json::from_str(r#"{"shows":"后文","hides":"[^1]:"}"#).unwrap();
    assert!(view.check_text("甲乙[1]丙\n后文\n↩\n").is_ok());
    assert!(view.check_text("甲乙[1]丙\n后文\n[^1]: \n↩\n").is_err());
    assert!(view.check_text("甲乙[1]丙\n↩\n").is_err());
    let p = Point {
        x: 22.,
        center: 80.,
    };
    let q = Point {
        x: 50.,
        center: 80.25,
    };
    assert!(Caret::SameLine.accepts(Some(p), q));
    assert!(!Caret::SamePoint.accepts(Some(p), q));
    assert!(!Caret::SameLine.accepts(None, q));
    assert!(!Caret::SameLine.accepts(Some(q), Point { center: 110., ..q }));
    assert!(Caret::Below.accepts(Some(q), Point { center: 110., ..q }));
    assert!(!Caret::Above.accepts(Some(q), Point { center: 110., ..q }));
}

// 反例要穿过整个回放入口。如果将来漏掉某一次画面核对，文件正确也不能算通过。
#[test]
#[should_panic(expected = "首帧，多出 \"---\"")]
fn an_incorrect_first_frame_fails_even_when_the_source_is_right() {
    let input = r#"```plinth-case
{"title":"手写中的横线","initial":"--│\n\n后文","steps":[
    {"key":"-","expect":"---│\n\n后文","firstView":{"hides":"---"}}
]}
```"#;
    validation::parse(input).unwrap()[0].run("\n");
}

#[test]
#[should_panic(expected = "稳定帧，光标预期 SameLine")]
fn a_matching_file_alone_cannot_satisfy_a_view_check() {
    let input = r#"```plinth-case
{"title":"上下移动","initial":"│甲\n乙","steps":[
    {"key":"ArrowLeft","expect":"│甲\n乙","firstView":{"caret":"samePoint"}},
    {"key":"ArrowDown","expect":"甲\n│乙","view":{"caret":"sameLine"}}
]}
```"#;
    validation::parse(input).unwrap()[0].run("\r\n");
}
