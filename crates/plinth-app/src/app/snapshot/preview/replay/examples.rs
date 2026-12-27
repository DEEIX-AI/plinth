//! 从明确指定的合成示例读操作和独立预期。只用于离屏测试，不给编辑器增加命令。
use super::*;
use crate::app::preview::markdown::test_evidence::TaskStage;
use serde::Deserialize;
use std::io::Read;

mod keys;
mod validation;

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
    T::deserialize(de).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Step {
    #[serde(default, deserialize_with = "present")]
    key: Option<String>,
    #[serde(default, deserialize_with = "present")]
    paste: Option<String>,
    #[serde(default, deserialize_with = "present")]
    commit: Option<String>,
    expect: String,
    #[serde(default, deserialize_with = "present")]
    rule_selected: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    heading_draft: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    task: Option<TaskStage>,
}

impl Step {
    fn action(&self) -> Result<ReplayAction<'_>, String> {
        match (
            self.key.as_deref(),
            self.paste.as_deref(),
            self.commit.as_deref(),
        ) {
            (Some(name), None, None) => keys::key(name).ok_or_else(|| format!("未知按键 {name:?}")),
            (None, Some(text), None) if !text.is_empty() => Ok(Clipboard(text)),
            (None, None, Some(text)) if !text.is_empty() => Ok(Commit(text)),
            _ => Err("每步只填 key、paste 或 commit 之一，值不能为空".into()),
        }
    }

    fn verify(&self, context: &str, state: &State, edit: &EditEvidence, eol: &str) {
        let actual = marked(state);
        let expected = self.expect.replace('\n', eol);
        assert!(
            actual == expected,
            "{context}\n预期 {expected:?}\n实际 {actual:?}\n{edit}"
        );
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
        let actions: Vec<_> = self
            .steps
            .iter()
            .map(|step| step.action().unwrap())
            .collect();
        eprintln!("回放 {title}，共 {} 步", actions.len());
        let result = compare(&title, &format!("{left}{right}"), left, &actions);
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
        assert!(examples.len() >= 6, "请保留内建的写作示例");
    }
    for example in &examples {
        example.run("\n");
        // 无换行的原文还没有可识别的行尾约定。
        if example.initial.contains('\n') {
            example.run("\r\n");
        }
    }
    eprintln!(
        "核对完成，共 {} 个写作示例，每个示例均检查五种时序。",
        examples.len()
    );
}
