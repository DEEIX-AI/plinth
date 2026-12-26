//! 块识别与折叠范围的测试：缩进分块、Markdown 标题分节、粘滞滚动的固定行与结果复用。

use ropey::Rope;

use super::*;

fn language(file: &str) -> &'static Language {
    plinth_syntax::detect(file)
}

/// 不复用上一次的结果、不考虑字符串，返回固定的块（最多 5 层，Tab 宽度 4 列）。
fn pin(
    text: &impl Lines,
    language: &Language,
    rows: &[usize],
    partial: bool,
    mut quoted: impl FnMut(usize) -> bool,
) -> Vec<Scope> {
    sticky(
        text,
        language,
        rows,
        partial,
        5,
        4,
        &mut quoted,
        &mut Vec::new(),
    )
}

fn shown(text: &str, file: &str, first: usize) -> Vec<(usize, Option<usize>)> {
    let rope = Rope::from_str(text);
    let rows: Vec<usize> = (first..first + 6).collect();
    pin(&rope, language(file), &rows, false, |_| false)
        .iter()
        .map(|s| (s.start, s.end))
        .collect()
}

const PYTHON: &str = "\
import os

class A:
    # 注释
    def f(self):
        if x:
            a()

            b()
        return 1

    def g(self):
        pass
";

#[test]
fn blocks_come_from_indentation() {
    // 第一行位于最上方：没有固定的块。
    assert_eq!(shown(PYTHON, "a.py", 0), []);
    // 滚过 class 所在行：固定 class；再向下依次固定 def、if，块中间的空行也属于块。
    assert_eq!(shown(PYTHON, "a.py", 3), [(2, Some(12))]);
    // 滚到 if 所在行：if 行被上方固定的两行遮住，于是固定在第三个位置。
    assert_eq!(
        shown(PYTHON, "a.py", 5),
        [(2, Some(12)), (4, Some(9)), (5, Some(8))]
    );
    // 块末尾的空行不属于块：滚到 g 之前的空行时只剩 class。
    assert_eq!(shown(PYTHON, "a.py", 10), [(2, Some(12))]);
    // 顶格的代码外面没有块。
    assert_eq!(
        depth(
            &Rope::from_str(PYTHON),
            language("a.py"),
            0,
            4,
            &mut |_| { false },
            &[]
        ),
        0
    );
    assert_eq!(
        depth(
            &Rope::from_str(PYTHON),
            language("a.py"),
            6,
            4,
            &mut |_| { false },
            &[]
        ),
        3
    );
}

fn folds(text: &str, file: &str) -> Vec<(usize, usize, usize)> {
    let rope = Rope::from_str(text);
    fold_ranges(&rope, language(file), 4, &mut |_| false)
        .iter()
        .map(|r| (r.start, r.end, r.level))
        .collect()
}

#[test]
fn fold_ranges_follow_indentation() {
    // class 到最后一行有内容的行；方法之间的空行不算在前一个方法里；if 在第三层。
    assert_eq!(
        folds(PYTHON, "a.py"),
        [(2, 12, 1), (4, 9, 2), (5, 8, 3), (11, 12, 2)]
    );
    // `}` 留在外面；顶格的 `#ifdef` 不截断函数。
    let c = "void f() {\n    a();\n#ifdef X\n    b();\n#endif\n}\n";
    assert_eq!(folds(c, "a.c"), [(0, 3, 1)]);
    // 注释不开新块：注释下面缩进更深的行不让注释变成一块。
    let rust = "fn f() {\n    // a\n        x();\n}\n";
    assert_eq!(folds(rust, "a.rs"), [(0, 2, 1)]);
    for line in 0..4 {
        let rope = Rope::from_str(rust);
        let starts = starts_block(&rope, language("a.rs"), line, 4, &mut |_| false);
        assert_eq!(starts, line == 0, "第 {line} 行");
    }
    // 字符串内顶格的行不会结束块。
    let py = "def f():\n    q = \"\"\"\nSELECT\n\"\"\"\n    a()\n";
    let rope = Rope::from_str(py);
    let ranges = fold_ranges(&rope, language("a.py"), 4, &mut |l| l == 2 || l == 3);
    assert_eq!(
        ranges,
        [FoldRange {
            start: 0,
            end: 4,
            level: 1
        }]
    );
}

#[test]
fn markdown_folds_by_heading() {
    let md = "# 一\n\n## 二\n\ntext\n```sh\n# 不是标题\n```\nmore\n\n## 三\nx\n## 空\n";
    assert_eq!(
        folds(md, "a.md"),
        [(0, 12, 1), (2, 8, 2), (5, 7, 3), (10, 11, 2)]
    );
    let rope = Rope::from_str(md);
    assert!(starts_block(&rope, language("a.md"), 2, 4, &mut |_| false));
    assert!(starts_block(&rope, language("a.md"), 5, 4, &mut |_| false));
    assert!(!starts_block(&rope, language("a.md"), 12, 4, &mut |_| {
        false
    }));

    // 逐行询问的结果与整个文件一次计算的结果相同；样本覆盖空的节、代码块内的 `#`，
    // 以及紧跟着下一级标题的标题。
    let samples = [
        md,
        "# a\n# b\n\n\n## c\n### d\n```\n# e\n```\n## f\n\n",
        "---\ntitle: Test\ntags: [a]\n---\n\n# Heading\n~~~rs\nfn main() {}\n~~~\n\n# Unclosed\n```\n# still code\n",
        include_str!("sections.md"),
    ];
    for md in samples {
        let rope = Rope::from_str(md);
        let ranges = heading_ranges(&rope);
        for line in 0..rope.len_lines() {
            assert_eq!(
                starts_block(&rope, language("a.md"), line, 4, &mut |_| false),
                ranges.iter().any(|r| r.start == line),
                "第 {line} 行 in {md:?}"
            );
        }
        // 成批询问（中间跳过一些行，如被折叠隐藏的行）与逐行询问的结果相同。
        let lines = (0..rope.len_lines()).filter(|l| l % 3 != 1);
        let single: Vec<usize> = lines
            .clone()
            .filter(|&line| starts_block(&rope, language("a.md"), line, 4, &mut |_| false))
            .collect();
        assert_eq!(
            block_starts(&rope, language("a.md"), lines, 4, &mut |_| false),
            single
        );
    }
}

#[test]
fn markdown_folds_frontmatter_and_fences_and_skips_unclosed() {
    let md = "---\ntitle: Demo\n---\n\n# H1\n```rust\nfn f() {}\n```\n~~~\n# not heading\n~~~\n\n```text\nunclosed\n";
    assert_eq!(
        folds(md, "a.md"),
        [(0, 2, 1), (4, 13, 1), (5, 7, 2), (8, 10, 2)]
    );
    let toml = "+++\ntitle = \"Demo\"\n+++\n\nbody\n";
    assert_eq!(folds(toml, "a.md"), [(0, 2, 1)]);
}
