//! 从明确指定的合成示例读操作和独立预期。只用于离屏测试，不给编辑器增加命令。
use super::*;
use crate::app::preview::markdown::test_evidence::TaskStage;
use serde::Deserialize;
use std::io::Read;

mod keys;
mod validation;
mod view;

const GUIDE: &str = include_str!("../../../../../../../docs/zh-CN/markdown-editing-regressions.md");
const MAX_BYTES: usize = 64 * 1024;
const MAX_STEPS: usize = 128;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Example {
    title: String,
    initial: String,
    steps: Vec<Step>,
}

// 允许省略断言，但显式的 null 不能悄悄关掉检查。
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<T>, D::Error> {
    match Option::<T>::deserialize(de)? {
        Some(value) => Ok(Some(value)),
        None => Err(serde::de::Error::custom("不接受 null，不检查的字段请省略")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Step {
    #[serde(default)]
    after_ms: u32,
    #[serde(default, deserialize_with = "present")]
    key: Option<String>,
    #[serde(default, deserialize_with = "present")]
    click: Option<pointer::Target>,
    #[serde(default, deserialize_with = "present")]
    paste: Option<String>,
    #[serde(default, deserialize_with = "present")]
    paste_plain: Option<String>,
    #[serde(default, deserialize_with = "present")]
    commit: Option<String>,
    #[serde(default, deserialize_with = "present")]
    preedit: Option<String>,
    #[serde(default, deserialize_with = "present")]
    ime_commit: Option<String>,
    #[serde(default, deserialize_with = "present")]
    ime: Option<String>,
    expect: String,
    #[serde(default, deserialize_with = "present")]
    composing: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    rule_selected: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    heading_draft: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    task: Option<TaskStage>,
    #[serde(default, deserialize_with = "present")]
    first_view: Option<view::View>,
    #[serde(default, deserialize_with = "present")]
    view: Option<view::View>,
}

impl Step {
    fn action(&self) -> Result<ReplayAction<'_>, String> {
        let inputs = [
            ("key", self.key.as_deref()),
            ("paste", self.paste.as_deref()),
            ("pastePlain", self.paste_plain.as_deref()),
            ("commit", self.commit.as_deref()),
            ("preedit", self.preedit.as_deref()),
            ("imeCommit", self.ime_commit.as_deref()),
            ("ime", self.ime.as_deref()),
        ];
        let mut actions = inputs
            .into_iter()
            .filter_map(|(name, value)| value.map(|s| (name, s)));
        let (name, value) = match (actions.next(), actions.next(), self.click) {
            (Some(action), None, None) => action,
            (None, None, Some(target)) => return Ok(Click(target)),
            _ => {
                return Err(
                    "每步只写一种操作（key、click、paste、pastePlain、commit、preedit、imeCommit 或 ime）"
                        .into(),
                );
            }
        };
        match name {
            "key" => keys::key(value).ok_or_else(|| format!("未知按键 {value:?}")),
            "paste" if !value.is_empty() => Ok(Clipboard(value)),
            "pastePlain" if !value.is_empty() => Ok(PlainClipboard(value)),
            "commit" if !value.is_empty() => Ok(Commit(value)),
            "preedit" if !value.chars().any(char::is_control) => Ok(Preedit(value)),
            "imeCommit" if !value.is_empty() => Ok(ImeCommit(value)),
            "ime" if value == "restart" => Ok(RestartIme),
            "ime" => Err("ime 只接受 restart".into()),
            "preedit" => Err("preedit 不能含控制字符".into()),
            _ => Err(format!("{name} 不能为空")),
        }
    }

    fn verify(&self, context: &str, state: &State, edit: &EditEvidence, eol: &str) {
        let actual = marked(state);
        let expected = self.expect.replace('\n', eol);
        assert!(
            actual == expected,
            "{context}\n预期 {expected:?}\n实际 {actual:?}\n{edit}"
        );
        if let Some(want) = self.composing {
            assert_eq!(edit.composing(), want, "{context} 候选显示\n{edit}");
        }
        if let Some(want) = self.rule_selected {
            assert_eq!(edit.rule_selected(), want, "{context} 整线选中\n{edit}");
        }
        if let Some(want) = self.heading_draft {
            assert_eq!(edit.drafting_heading(), want, "{context} 标题起草\n{edit}");
        }
        if let Some(want) = &self.task {
            assert_eq!(&edit.task_stage(), want, "{context} 任务阶段\n{edit}");
        }
    }
}

fn marked(state: &State) -> String {
    let mut text = state.text.to_string();
    let sel = state.selection;
    let start = state.text.char_to_byte(sel.from());
    if sel.is_empty() {
        text.insert(start, '│');
    } else {
        let (a, b) = if sel.anchor < sel.head {
            ('⟦', '⟧')
        } else {
            ('⟧', '⟦')
        };
        text.insert(state.text.char_to_byte(sel.to()), b);
        text.insert(start, a);
    }
    text
}

impl Example {
    fn run(&self, eol: &str) {
        let initial = self.initial.replace('\n', eol);
        let (left, right) = initial.split_once('│').unwrap();
        let title = format!(
            "{} ({})",
            self.title,
            if eol == "\n" { "LF" } else { "CRLF" }
        );
        let inputs: Vec<_> = self
            .steps
            .iter()
            .map(|step| step.action().unwrap())
            .collect();
        let actions: Vec<_> = self
            .steps
            .iter()
            .zip(&inputs)
            .map(|(step, action)| match step.after_ms {
                0 => *action,
                millis => After(millis, action),
            })
            .collect();
        eprintln!("回放 {title}，共 {} 步", actions.len());
        let ending = if eol == "\r\n" {
            plinth_core::LineEnding::CrLf
        } else {
            plinth_core::LineEnding::Lf
        };
        let source = format!("{left}{right}");
        let result = checks::compare_with_ending(&title, &source, left, &actions, Some(ending));
        for (i, (step, action)) in self.steps.iter().zip(&actions).enumerate() {
            let label = format!("{title} 第 {} 步 {action:?}", i + 1);
            step.verify(&label, &result.states[i], &result.evidence[i], eol);
        }
        let n = self.steps.len();
        self.steps[n - 1].verify(
            &format!("{title} 稳定后"),
            &result.states[n],
            &result.evidence[n],
            eol,
        );
        self.verify_views(&source, left, ending, &actions, &result)
            .unwrap_or_else(|why| panic!("{title} {why}"));
    }
}

#[test]
fn writing_examples_match_every_step() {
    let path = std::env::var_os("PLINTH_MARKDOWN_CASE");
    let mut file = String::new();
    let source = if let Some(path) = &path {
        let input = std::fs::File::open(path).expect("无法打开示例文件");
        assert!(input.metadata().unwrap().is_file(), "需要一个普通文件");
        input
            .take((MAX_BYTES + 1) as u64)
            .read_to_string(&mut file)
            .expect("需要 UTF-8 文件");
        file.as_str()
    } else {
        GUIDE
    };
    let examples = validation::parse(source).unwrap_or_else(|reason| panic!("{reason}"));
    if path.is_none() {
        assert!(examples.len() >= 29, "请保留内建的写作示例");
    }
    for example in &examples {
        example.run("\n");
        example.run("\r\n");
    }
    eprintln!(
        "核对完成，共 {} 个写作示例，每个示例均检查五种时序。",
        examples.len()
    );
}
