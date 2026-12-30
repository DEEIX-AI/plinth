//! 只读取顶层、显式标记且闭合的示例。整份文件先验完再回放，防止漏读后半段。
use super::{Example, MAX_BYTES, MAX_STEPS};
use plinth_preview::markdown::{Block, parse as markdown};
use std::collections::HashSet;

fn markers(text: &str, initial: bool) -> Result<(), String> {
    if text.contains('\r') {
        return Err("原文和预期统一用 \\n 表示换行".into());
    }
    let marks: Vec<_> = text.match_indices(['│', '⟦', '⟧']).collect();
    match marks.as_slice() {
        [(_, "│")] => Ok(()),
        [(a, "⟦"), (b, "⟧")] | [(a, "⟧"), (b, "⟦")] if !initial && *b > a + '⟦'.len_utf8() => {
            Ok(())
        }
        _ if initial => Err("初稿需要一个光标 │".into()),
        _ => Err("预期需要一个光标 │ 或一段非空选区 ⟦…⟧、⟧…⟦".into()),
    }
}

fn validate(case: &Example) -> Result<(), String> {
    if case.title.trim().is_empty() || case.title.chars().any(char::is_control) {
        return Err("标题需要写在一行内且不能为空".into());
    }
    markers(&case.initial, true)?;
    if case.steps.is_empty() {
        return Err("至少写一步操作".into());
    }
    for (i, step) in case.steps.iter().enumerate() {
        step.action()
            .and_then(|_| markers(&step.expect, false))
            .and_then(|_| {
                step.first_view
                    .iter()
                    .chain(&step.view)
                    .try_for_each(|v| v.validate(&step.expect))
            })
            .map_err(|reason| format!("第 {} 步，{reason}", i + 1))?;
    }
    Ok(())
}

pub(super) fn parse(source: impl AsRef<[u8]>) -> Result<Vec<Example>, String> {
    let source = source.as_ref();
    if source.len() > MAX_BYTES {
        return Err("示例文件不能超过 64 KiB".into());
    }
    let source =
        std::str::from_utf8(source).map_err(|e| format!("读取 UTF-8 示例文件失败，{e}"))?;
    if source.replace("\r\n", "").contains('\r') {
        return Err("示例文件请使用 LF 或 CRLF 行尾".into());
    }
    let mut titles = HashSet::new();
    let mut cases = Vec::new();
    let mut count = 0;
    let parsed = markdown(source);
    let lines: Vec<_> = source.lines().collect();
    for (block, i) in parsed.blocks.into_iter().zip(parsed.lines) {
        let Block::Code {
            lang,
            fence: Some(_),
            ..
        } = block
        else {
            continue;
        };
        if lang != "plinth-case" {
            continue;
        }
        let start = i + 1;
        if lines.get(i) != Some(&"```plinth-case") {
            return Err(format!("第 {start} 行需要独占一行的 ```plinth-case"));
        }
        let n = lines[start..]
            .iter()
            .position(|&line| line == "```")
            .ok_or_else(|| format!("第 {start} 行的示例没有闭合"))?;
        let json = lines[start..start + n].join("\n");
        let case: Example = serde_json::from_str(&json)
            .map_err(|err| format!("示例第 {} 行，{err}", start + err.line()))?;
        if !titles.insert(case.title.clone()) {
            return Err(format!("第 {start} 行的标题重复了"));
        }
        count += case.steps.len();
        if count > MAX_STEPS {
            return Err(format!("每份示例文件合计最多 {MAX_STEPS} 步"));
        }
        validate(&case).map_err(|reason| format!("第 {start} 行，{}，{reason}", case.title))?;
        cases.push(case);
    }
    let marked = lines
        .iter()
        .filter(|&&line| line == "```plinth-case")
        .count();
    if cases.is_empty() || cases.len() != marked {
        return Err("需要独立、闭合的顶层 ```plinth-case 代码块，请检查是否被其他围栏包住".into());
    }
    Ok(cases)
}

#[test]
fn examples_validate_the_whole_file_and_keep_directional_selections() {
    let source = r#"```plinth-case
{"title":"甲","initial":"😀乙│","steps":[{"key":"Shift+ArrowLeft","expect":"😀⟧乙⟦"}]}
```"#;
    let other = source.replace('甲', "乙");
    let both = format!("# 演示\n\n```json\n{{}}\n```\n\n{source}\n\n{other}").replace('\n', "\r\n");
    let parsed = parse(&both).unwrap();
    assert_eq!(parsed.len(), 2);
    for bad in [
        String::new(),
        "x".repeat(MAX_BYTES + 1),
        source.replace('\n', "\r"),
        source.replace("\"key\":", "\"headingDraft\":null,\"key\":"),
        source.replace("\"key\":", "\"paste\":null,\"key\":"),
        source.replace("\"key\":", "\"pastePlain\":null,\"key\":"),
        source.replace("\"key\":", "\"pastePlain\":\"误入\",\"key\":"),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"pastePlain\":\"\""),
        source.replace("\"key\":", "\"composing\":null,\"key\":"),
        source.replace("\"key\":", r#""firstView":null,"key":"#),
        source.replace("\"key\":", r#""view":{},"key":"#),
        source.replace("\"key\":", r#""view":{"shows":null},"key":"#),
        source.replace("\"key\":", r#""firstView":{"shows":" "},"key":"#),
        source.replace("\"key\":", r#""view":{"caret":"skip"},"key":"#),
        source.replace("\"key\":", r#""view":{"caret":"hit"},"key":"#),
        source.replace("\"key\":", r#""view":{"show":"甲"},"key":"#),
        source.replace(
            "\"key\":",
            r#""firstView":{"shows":"正文","hides":"文"},"key":"#,
        ),
        source.replace("\"key\":", "\"preedit\":\"\",\"key\":"),
        source.replace("\"key\":", "\"imeCommit\":\"错\",\"key\":"),
        source.replace("\"key\":", "\"ime\":\"restart\",\"key\":"),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"preedit\":\"a\\nb\""),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"imeCommit\":\"\""),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"ime\":\"unknown\""),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"preedit\":null"),
        format!("{source}\n\n{source}"),
        format!("{source}\n\n````text\n{other}\n````"),
        format!("{source}\n\n{other}")
            .trim_end_matches('`')
            .to_string(),
        source.replace("plinth-case", "plinth-case extra"),
        source.replace("Shift+ArrowLeft", "WriteToFile"),
        source.replace("乙│", "乙"),
        source.replace("乙│", "│乙│"),
        source.replace("⟧乙⟦", "⟧⟦"),
        source.replace("⟧乙⟦", "⟧乙⟦│"),
        source.replace("⟧乙⟦", "⟧乙"),
        source.replace("\"key\":", "\"key\":\"x\",\"key\":"),
        source.replace("\"key\":", "\"click\":{\"task\":1},\"key\":"),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"click\":{\"task\":0}"),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"click\":{\"rule\":-1}"),
        source.replace(
            "\"key\":\"Shift+ArrowLeft\"",
            "\"click\":{\"task\":1,\"rule\":1}",
        ),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"click\":{\"link\":1}"),
        source.replace("\"key\":\"Shift+ArrowLeft\"", "\"click\":null"),
        source.replace("\"key\":", "\"commit\":\"x\",\"key\":"),
        source.replace("\"key\":", "\"ruleSelcted\":true,\"key\":"),
        source.replace("\"key\":", "\"afterMs\":null,\"key\":"),
        source.replace("\"key\":", "\"afterMs\":-1,\"key\":"),
        source.replace("\"key\":", "\"afterMs\":1.5,\"key\":"),
        source.replace("\"key\":", "\"afterMs\":4294967296,\"key\":"),
        source.replace("\"expect\"", "\"expected\""),
    ] {
        assert!(
            parse(&bad).is_err(),
            "意外接受了 {:?}",
            bad.chars().take(160).collect::<String>()
        );
    }
}
