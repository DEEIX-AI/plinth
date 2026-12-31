//! 公式解析的测试：上下标、分式与根号、环境与多行公式排成的表格。

use super::*;

#[test]
fn fractions_roots_fences_and_ops() {
    let Node::Row(nodes) =
        parse("\\frac{a}{b} \\sqrt[3]{x} \\left( y \\right] \\sum_{i=1}^n \\int \\lim \\foo")
    else {
        panic!();
    };
    assert!(matches!(&nodes[0], Node::Frac(_, _, true, None)));
    assert!(matches!(&nodes[1], Node::Sqrt(Some(_), _)));
    assert!(matches!(&nodes[2], Node::Fenced(l, _, r) if l == "(" && r == "]"));
    assert!(
        matches!(&nodes[3], Node::Scripts(op, Some(_), Some(_)) if **op == Node::Op("∑".into(), true, None))
    );
    assert_eq!(nodes[4], Node::Op("∫".into(), true, Some(false)));
    assert_eq!(nodes[5], Node::Op("lim".into(), false, None));
    assert_eq!(nodes[6], Node::Error("\\foo".into()));
}

/// 在与后台线程相同大小（2 MB）的栈上解析并释放公式，返回最内层无法解析的原文。
///
/// 栈大小取后台解析线程的配置，用于复现深嵌套引起的栈溢出。
fn parse_on_small_stack(tex: String) -> Option<String> {
    fn error(node: &Node) -> Option<String> {
        match node {
            Node::Error(text) => Some(text.clone()),
            Node::Row(nodes) => nodes.iter().find_map(error),
            Node::Frac(a, b, ..) => error(a).or_else(|| error(b)),
            Node::Accent(_, n) | Node::Fenced(_, n, _) | Node::Style(_, n) => error(n),
            _ => None,
        }
    }
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || error(&parse(&tex)))
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn deep_nesting_stops_and_shows_the_rest_as_is() {
    // 回归：数万层 `{`、`\hat`、`\left(`、`\frac` 在解析和释放时栈溢出、进程中止。
    // 超过上限后必须返回错误节点，而不是继续下行递归。
    for tex in [
        format!("{}x", "{".repeat(50_000)),
        format!("{} x", "\\hat".repeat(50_000)),
        "\\left(".repeat(50_000),
        "\\frac{".repeat(50_000),
    ] {
        assert!(parse_on_small_stack(tex).is_some());
    }
    // 超过上限的部分原样显示为红色文字，未超过上限的部分正常解析。
    // 断言里的 50 来自 `MAX_DEPTH`：第 51 层起未解析，原文保留第 51 至 150 层的反括号。
    let rest = parse_on_small_stack(format!("{}x{}", "{".repeat(150), "}".repeat(150))).unwrap();
    assert_eq!(rest, format!("{}x{}", "{".repeat(50), "}".repeat(150)));
    assert_eq!(
        parse_on_small_stack(format!("{}x{}", "{".repeat(90), "}".repeat(90))),
        None
    );
}

#[test]
fn tex_macros_expand_safely_and_respect_word_boundaries() {
    let macros = BTreeMap::from([
        ("RR".to_owned(), "\\mathbb{R}".to_owned()),
        ("argmin".to_owned(), "\\operatorname*{arg\\,min}".to_owned()),
        ("loop".to_owned(), "\\loop\\loop".to_owned()),
    ]);

    assert_eq!(
        expand_macros("\\RR^2 + \\R", &macros),
        "\\mathbb{R}^2 + \\R"
    );
    assert_eq!(
        expand_macros("x \\in \\RR \\\\ y = \\argmin_z", &macros),
        "x \\in \\mathbb{R} \\\\ y = \\operatorname*{arg\\,min}_z"
    );
    assert_eq!(parse_with_macros("\\RR", &macros), parse("\\mathbb{R}"));

    // 循环宏在步数/体积上限处安全停止，不触发无限循环。
    let looped = expand_macros("\\loop", &macros);
    assert!(looped.len() <= MAX_MACRO_BYTES);

    // 全局宏表切换与清空（thread_local 在测试下互不干扰）。
    let rev0 = macros_rev();
    set_macros(macros);
    assert!(macros_rev() > rev0);
    assert_eq!(parse("\\RR"), parse("\\mathbb{R}"));

    set_macros(BTreeMap::new());
    assert_eq!(parse("\\RR"), Node::Error("\\RR".into()));
}

#[test]
fn array_parses_column_rules_and_hlines_without_touching_ket_bars() {
    let tex = r"M=\frac1{\sqrt{20}}\begin{array}{c|cc} & |0\rangle_B & |1\rangle_B\\ \hline |0\rangle_A&3&1\\ |1\rangle_A&1&3 \end{array}.";
    let parsed = parse(tex);
    let Node::Row(items) = parsed else {
        panic!("expected top-level row");
    };
    let Some(Node::Grid(grid)) = items.iter().find(|n| matches!(n, Node::Grid(_))) else {
        panic!("expected array grid");
    };
    assert_eq!(grid.align, vec!['c', 'c', 'c']);
    assert_eq!(grid.col_rules, vec![0, 1, 0, 0]);
    assert_eq!(grid.row_rules, vec![0, 1, 0, 0]);
    assert_eq!(grid.rows.len(), 3);
    // 左标签和表头里的 ket 竖线 `|` 仍为普通符号。
    let Node::Row(header_ket) = &grid.rows[0][1] else {
        panic!("expected header ket cell");
    };
    assert!(matches!(header_ket.first(), Some(Node::Sym(s, ..)) if s == "|"));
    let Node::Row(row_ket) = &grid.rows[1][0] else {
        panic!("expected row ket cell");
    };
    assert!(matches!(row_ket.first(), Some(Node::Sym(s, ..)) if s == "|"));

    // 外框线、双竖线及首尾/双 `\hline`。
    let Node::Grid(bordered) =
        parse(r"\begin{array}{|c||r|} \hline a & b \\ \hline\hline c & d \\ \hline \end{array}")
    else {
        panic!("expected bordered array");
    };
    assert_eq!(bordered.align, vec!['c', 'r']);
    assert_eq!(bordered.col_rules, vec![1, 2, 1]);
    assert_eq!(bordered.row_rules, vec![1, 2, 1]);
    assert_eq!(bordered.rows.len(), 2);
}

#[test]
fn ams_commands_keep_their_spacing_classes_and_integral_limits() {
    use table::Kind;
    assert!(matches!(
        table::lookup("restriction"),
        Some(("↾", Kind::Sym(Class::Rel, _)))
    ));
    assert!(matches!(
        table::lookup("iiiint"),
        Some(("⨌", Kind::BigOp(false)))
    ));
    assert!(matches!(
        table::lookup("oiiint"),
        Some(("∰", Kind::BigOp(false)))
    ));
    assert!(matches!(
        table::lookup("Alpha"),
        Some(("Α", Kind::Sym(Class::Ord, _)))
    ));
}
