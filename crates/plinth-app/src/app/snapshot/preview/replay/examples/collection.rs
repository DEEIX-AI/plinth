//! 只有仓库约定的样例目录会自动收集。显式传入的文件独立检查，不查找相邻笔记。
//! 先把所有文件读完并核对标题，再执行第一步，避免漏掉最后一份样稿。
use super::{Example, GUIDE, MAX_BYTES, validation};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::Path;

pub(super) fn single(path: &Path) -> Result<Vec<Example>, String> {
    let error = |e: std::io::Error| format!("读取示例文件失败，{e}");
    if !fs::metadata(path).map_err(error)?.is_file() {
        return Err("需要一个普通文件".into());
    }
    let mut source = Vec::new();
    fs::File::open(path)
        .map_err(error)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut source)
        .map_err(error)?;
    validation::parse(source)
}

fn collect(dir: &Path, mut cases: Vec<Example>) -> Result<Vec<Example>, String> {
    let error = |e: std::io::Error| format!("无法读取写作样例目录，{e}");
    if !dir.symlink_metadata().map_err(error)?.is_dir() {
        return Err("写作样例目录需要是普通目录".into());
    }
    let mut titles: HashSet<_> = cases.iter().map(|case| case.title.clone()).collect();
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(error)? {
        let entry = entry.map_err(error)?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            if !entry.file_type().map_err(error)?.is_file() {
                return Err("写作样例需要是普通 Markdown 文件".into());
            }
            files.push(path);
        }
    }
    files.sort();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy();
        for case in single(&path).map_err(|why| format!("{name}，{why}"))? {
            if !titles.insert(case.title.clone()) {
                return Err(format!("{name} 与另一份样稿标题重复，{}", case.title));
            }
            cases.push(case);
        }
    }
    Ok(cases)
}

pub(super) fn built_in() -> Result<Vec<Example>, String> {
    let guide = validation::parse(GUIDE)?;
    if guide.len() < 29 {
        return Err("请保留回归手册里的写作示例".into());
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/markdown-cases");
    let minimum = guide.len() + 6;
    let cases = collect(&dir, guide)?;
    if cases.len() < minimum {
        return Err("请保留测试目录里的写作示例".into());
    }
    Ok(cases)
}

#[test]
fn discover_sheets_in_order_and_validate_every_file_before_replay() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let first = r#"```plinth-case
{"title":"甲","initial":"│","steps":[{"key":"7","expect":"7│"}]}
```"#;
    let a = root.join("a.md");
    let b = root.join("b.md");
    fs::write(root.join("note.txt"), "不执行").unwrap();
    fs::write(&b, first.replace('甲', "乙")).unwrap();
    fs::write(&a, first).unwrap();
    let read = || collect(root, Vec::new());
    let cases = read().unwrap();
    assert_eq!(
        cases.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(),
        ["甲", "乙"]
    );
    assert!(
        collect(root, validation::parse(first).unwrap())
            .err()
            .unwrap()
            .contains("重复")
    );
    fs::write(&b, first).unwrap();
    assert!(read().err().unwrap().contains("重复"));
    fs::write(&b, "```plinth-case\n{}").unwrap();
    assert!(read().err().unwrap().contains("b.md"));
    assert_eq!(single(&a).unwrap().len(), 1);
    fs::write(&b, "x".repeat(MAX_BYTES + 1)).unwrap();
    assert!(read().err().unwrap().contains("64 KiB"));

    let exact = format!("{first}\n{}", " ".repeat(MAX_BYTES - first.len() - 1));
    fs::write(&b, &exact).unwrap();
    assert_eq!(single(&b).unwrap().len(), 1);
    // 上限后的第一个字节可能只是汉字开头。先报超长，不能误报编码损坏。
    fs::write(&b, exact + "字").unwrap();
    assert!(single(&b).err().unwrap().contains("64 KiB"));
    fs::write(&b, [0xff]).unwrap();
    assert!(single(&b).err().unwrap().contains("UTF-8"));
}

#[cfg(unix)]
#[test]
fn automatic_examples_do_not_follow_links_to_other_notes() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link.md")).unwrap();
    assert!(
        collect(dir.path(), Vec::new())
            .err()
            .unwrap()
            .contains("普通 Markdown 文件")
    );
}
