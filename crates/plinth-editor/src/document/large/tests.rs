//! `LargeText` 的测试：行索引与 `Rope` 逐行对照、随机改动的结果、分段扫描、末尾追加、
//! 整篇重写、超长行、非法 UTF-8 与截短。

use std::fmt::Write as _;
use std::path::PathBuf;

use ropey::Rope;

use std::fs::File;

use super::*;

struct TempFiles(Vec<PathBuf>);

impl Drop for TempFiles {
    fn drop(&mut self) {
        for path in self.0.drain(..) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

std::thread_local! {
    static TEMP_FILES: std::cell::RefCell<TempFiles> =
        const { std::cell::RefCell::new(TempFiles(Vec::new())) };
}

fn write_temp(name: &str, content: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("plinth-large-{name}-{}", std::process::id()));
    std::fs::write(&path, content).unwrap();
    TEMP_FILES.with(|files| files.borrow_mut().0.push(path.clone()));
    path
}

fn open(name: &str, content: &[u8]) -> (LargeText, PathBuf) {
    let path = write_temp(name, content);
    (LargeText::open(File::open(&path).unwrap()).unwrap(), path)
}

/// 长短行混排，既有按行数也有按字节数产生的检查点。
fn sample(lines: usize) -> String {
    let mut content = String::new();

    for i in 0..lines {
        let width = if i % 97 == 0 { 3000 } else { i % 40 };
        writeln!(content, "{i} 中文{}", "x".repeat(width)).unwrap();
    }

    content
}

fn assert_same(large: &LargeText, rope: &Rope, lines: impl Iterator<Item = usize>) {
    assert_eq!(large.end_pos(), rope.end_pos());
    assert_eq!(large.line_count(), rope.line_count());

    for line in lines {
        assert_eq!(
            large.line_start(line),
            rope.line_start(line),
            "第 {line} 行的行首"
        );
        assert_eq!(
            large.line_content(line).slice(),
            rope.line_content(line).slice(),
            "第 {line} 行的内容"
        );
        let pos = rope.line_col_to_pos(line, 3);
        assert_eq!(large.line_of(pos), rope.line_of(pos), "位置 {pos} 所在的行");
    }
}

fn whole(large: &LargeText) -> String {
    let mut out = Vec::new();
    large.write_to(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn matches_rope_line_by_line() {
    let content = sample(3000);
    let (large, path) = open("lines", content.as_bytes());
    let rope = Rope::from_str(&content);

    assert!(large.original.checkpoints.len() > 3000 / 64);
    assert!(large.is_utf8() && !large.has_overlong_lines());
    assert_same(&large, &rope, (0..rope.line_count()).step_by(7));
    assert_eq!(large.substring(10, 5000), rope.substring(10, 5000));
    assert_eq!(large.byte_len(0, large.end_pos()), content.len() as u64);
    std::fs::remove_file(path).unwrap();
}

/// 简单的伪随机数发生器（xorshift），使测试结果可复现。
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

#[test]
fn random_edits_match_rope() {
    let content = sample(2000);
    let (mut large, path) = open("edits", content.as_bytes());
    let mut rope = Rope::from_str(&content);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    // 样本不含单独的 `\r`：`Rope` 把 `\r` 按换行处理，大文件只按 `\n` 分行。
    let snippets = ["a", "中", "\n", "xy\nz", "👍🏽\n\n", "line\n", ""];

    for round in 0..400 {
        let len = rope.end_pos();
        let start = rng.below(len + 1);
        let removed = if rng.below(3) == 0 {
            rng.below((len - start).min(200) + 1)
        } else {
            0
        };
        let inserted = snippets[rng.below(snippets.len())];

        large.replace(start, removed, inserted);
        rope.replace(start, removed, inserted);
        // 只重算改动之后的前缀和，结果与整个重建相同。
        let (chars, lines) = (large.chars_before.clone(), large.lines_before.clone());
        large.rebuild();
        assert_eq!(
            (chars, lines),
            (large.chars_before.clone(), large.lines_before.clone())
        );

        if round % 20 == 0 {
            let lines = rope.line_count();
            assert_same(&large, &rope, (0..8).map(|_| rng.below(lines)));

            let a = rng.below(rope.end_pos() + 1);
            let b = (a + rng.below(500)).min(rope.end_pos());
            assert_eq!(large.substring(a, b), rope.substring(a, b));
        }
    }

    assert_eq!(whole(&large), rope.to_string());
    assert!(large.pieces.len() < 900, "片段数 {}", large.pieces.len());

    let mut visited = Vec::new();
    large.visit_lines(0, usize::MAX, |l, s, t| {
        visited.push((l, s, t.to_owned()));
        ControlFlow::Continue(())
    });
    let expected: Vec<_> = (0..rope.line_count())
        .map(|l| {
            (
                l,
                rope.line_start(l),
                rope.line_content(l).slice().to_string(),
            )
        })
        .collect();
    assert_eq!(visited, expected);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn growing_files_extend_the_index() {
    use std::io::Write as _;

    // 原文件不以换行结尾，新内容接在最后一行之后。
    let mut expected = sample(3000).trim_end_matches('\n').to_owned();
    let (mut large, path) = open("grow", expected.as_bytes());
    let append = |text: &[u8]| {
        let mut file = File::options().append(true).open(&path).unwrap();
        file.write_all(text).unwrap();
    };

    // 再追加 500 行，最后一个字只写入前两个字节。
    let more = format!(" 接着写\n{}", sample(500));
    append(more.as_bytes());
    append(&"末".as_bytes()[..2]);
    let added = large.grow().unwrap();
    expected.push_str(&more);
    assert_eq!(added as usize, more.chars().count());
    let rope = Rope::from_str(&expected);
    assert_same(&large, &rope, (0..rope.line_count()).step_by(3));
    assert_eq!(whole(&large), expected);
    // 末尾有一个不完整的字符尚未接入，但已接入的部分没有变化，仍然可以写出。
    assert!(!large.original_changed());

    // 补全被截断的字「末」：接入索引。
    append(&"末".as_bytes()[2..]);
    assert_eq!(large.grow(), Some(1));
    expected.push('末');
    assert_eq!(whole(&large), expected);
    assert!(!large.original_changed());

    // 文件没有变长，或文档已被修改时，均不接入。
    assert_eq!(large.grow(), None);
    large.replace(0, 1, "x");
    append(b"more\n");
    assert_eq!(large.grow(), None);

    std::fs::remove_file(path).unwrap();

    // 文档内容被全部删除（片段表为空，也没有新增输入）同样视为已修改：
    // 已删除的内容不能随新增部分重新出现。
    let (mut large, path) = open("grow-cleared", sample(100).as_bytes());
    large.replace(0, large.end_pos(), "");
    let mut file = File::options().append(true).open(&path).unwrap();
    file.write_all(b"again\n").unwrap();
    assert_eq!(large.grow(), None);
    assert_eq!(large.end_pos(), 0);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn rewritten_files_are_not_taken_for_appends() {
    use std::io::Write as _;

    // 整个文件被重写一遍（如 shell 重定向 `> log` 或 `cp` 覆盖）且比原来长。
    let (mut large, path) = open("rewrite", sample(2000).as_bytes());
    let rewritten = "y".repeat(4096) + &sample(3000);
    std::fs::write(&path, rewritten.as_bytes()).unwrap();
    assert_eq!(large.grow(), None, "前面变过了，不能当成长了几行");
    assert!(large.original_changed());

    // 只在末尾增长：接入索引。
    let (mut large, path) = open("append", sample(2000).as_bytes());
    let mut file = File::options().append(true).open(&path).unwrap();
    file.write_all(b"tail\n").unwrap();
    assert_eq!(large.grow(), Some(5));
    assert!(whole(&large).ends_with("tail\n"));

    // 修改之后原文件又在末尾追加内容：不再接入索引，但片段引用的部分没有变化，仍然可以写出。
    large.replace(0, 1, "x");
    file.write_all(b"more\n").unwrap();
    assert!(!large.original_changed());
    let text = whole(&large);
    assert!(text.starts_with('x') && text.ends_with("tail\n"));
    // 整个文件被重写为更长的内容：原有的末尾已变化，不能写出。
    std::fs::write(&path, "z".repeat(1 << 20)).unwrap();
    assert!(large.original_changed());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn invalid_utf8_and_truncation_do_not_panic() {
    let (large, path) = open("bad", b"caf\xe9 ok\nline2\nline3\n");
    assert!(!large.is_utf8());
    assert_eq!(large.line_content(0).slice(), "caf\u{fffd} ok");
    assert_eq!(large.line_start(1), 8);
    assert_eq!(large.substring(4, 7), " ok");

    // 打开后文件被截短：读到的行变短，不会出错，并且能检测到原文件已变化。
    std::fs::write(&path, b"caf").unwrap();
    assert!(large.original_changed());
    assert_eq!(large.line_content(2).slice(), "");
    assert_eq!(large.line_count(), 4);
    // 写出时读不全就报错，避免用不完整的内容替换原文件。
    let mut out = Vec::new();
    let error = large.write_to(&mut out).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
    std::fs::remove_file(path).unwrap();
}

/// 回归：后台保存在写出之后、重命名之前不复查原文件时，期间被其他程序修改的原文件会被替换，
/// 该程序的修改随之丢失，写出的内容还可能混有修改前后的字节。
#[test]
fn writing_out_fails_when_the_original_changed_meanwhile() {
    let (large, path) = open("changed-meanwhile", b"0123456789\n");
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    std::io::Write::write_all(&mut &file, b"abcdefghij\n").unwrap();
    let later = web_time::SystemTime::now() + std::time::Duration::from_secs(5);
    file.set_modified(later).unwrap();
    assert!(large.original_changed());
    let error = large.write_to(&mut Vec::new()).unwrap_err();
    assert_eq!(error.to_string(), t!("editor-original-changed"));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn in_place_rewrites_cannot_break_piece_counts_or_publish_stale_edits() {
    for (name, original, replacement) in [
        ("more-lf", b"abcdefghij", b"0\n2\n4\n6789"),
        ("less-lf", b"\n\n\n\n\n\n\n\n89", b"abcdefghij"),
    ] {
        let (mut doc, path) = open(name, original);
        let file = File::options().write(true).open(&path).unwrap();
        let stamp = file.metadata().unwrap().modified().unwrap();
        (&file).write_all(replacement).unwrap();
        file.set_modified(stamp).unwrap();
        doc.replace(6, 0, "Z");
        assert_eq!(doc.substring(6, 7), "Z");
        doc.replace_each(&[(1, 0, "A"), (9, 0, "B")]);
        assert!(doc.lines_before.is_sorted());
        assert!(doc.pieces.iter().all(|p| p.newlines <= p.chars));
        assert_eq!(doc.lines_before.len(), doc.pieces.len() + 1);
        for (i, piece) in doc.pieces.iter().enumerate() {
            assert_eq!(
                doc.lines_before[i + 1] - doc.lines_before[i],
                piece.newlines
            );
        }
        for pos in 0..=doc.end_pos() {
            assert!(doc.line_of(pos) < doc.line_count());
        }
        for line in 0..doc.line_count() {
            assert!(doc.line_start(line) <= doc.end_pos());
        }
        assert!(doc.original_changed());
        let snapshot = doc.try_clone().unwrap();
        assert!(snapshot.original_changed());
        let mut output = Vec::new();
        let error = snapshot.write_to(&mut output).unwrap_err();
        assert!(output.is_empty());
        assert_eq!(error.to_string(), t!("editor-original-changed"));
        assert_eq!(std::fs::read(&path).unwrap(), replacement);
    }
}
