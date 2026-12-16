//! `graph` 模块的测试：直线历史、分支与合并、多父提交、车道复用与分批推算的一致性。

use super::*;

/// 按给定顺序把 `(oid, 父提交)` 逐个推入新图，返回每行的画法。
fn rows(commits: &[(&str, &[&str])]) -> Vec<GraphRow> {
    let mut graph = Graph::new();
    commits
        .iter()
        .map(|(oid, parents)| graph.push(oid, parents))
        .collect()
}

/// 返回以起止车道表示的线段，便于在断言中写出期望值。
fn seg(from: usize, to: usize) -> (usize, usize) {
    (from, to)
}

/// 返回按起止车道排序的线段，使断言的结果与 `push` 中的添加顺序无关。
fn lines(segments: &[Segment]) -> Vec<(usize, usize)> {
    let mut out: Vec<_> = segments.iter().map(|s| (s.from, s.to)).collect();
    out.sort_unstable();
    out
}

#[test]
fn a_branch_and_its_merge_take_a_second_lane() {
    // `m` 把分支 `f` 合并进主线 `c`；`f` 和 `c` 都从 `b` 分出来。
    let rows = rows(&[("m", &["c", "f"]), ("f", &["b"]), ("c", &["b"]), ("b", &[])]);
    // 合并提交：圆点在 0 号车道，下半行分成两条。
    assert_eq!(rows[0].lane, 0);
    assert_eq!(lines(&rows[0].down), [seg(0, 0), seg(0, 1)]);
    // `f` 在 1 号车道，颜色与主线不同；主线直着穿过。
    assert_eq!(rows[1].lane, 1);
    assert_ne!(rows[1].color, rows[0].color);
    assert_eq!(lines(&rows[1].up), [seg(0, 0), seg(1, 1)]);
    // `c` 在主线上；`f` 那条线还等着 `b`，直着穿过。
    assert_eq!(rows[2].lane, 0);
    assert_eq!(lines(&rows[2].down), [seg(0, 0), seg(1, 1)]);
    // `b`：两条线在这里汇合，汇合以后只剩一条。
    assert_eq!(rows[3].lane, 0);
    assert_eq!(lines(&rows[3].up), [seg(0, 0), seg(1, 0)]);
    assert!(rows[3].down.is_empty());
    assert_eq!(rows[3].width, 2);
}

#[test]
fn batches_continue_where_the_last_one_stopped() {
    let all = [("c", &["b"][..]), ("b", &["a"][..]), ("a", &[][..])];
    let mut whole = Graph::new();
    let expected: Vec<GraphRow> = all.iter().map(|(o, p)| whole.push(o, p)).collect();
    let mut graph = Graph::new();
    let mut got: Vec<GraphRow> = all[..2].iter().map(|(o, p)| graph.push(o, p)).collect();
    got.extend(all[2..].iter().map(|(o, p)| graph.push(o, p)));
    assert_eq!(got, expected);
}

/// 只列出部分提交时连到最近的列出祖先：跨过提交的连线标记出来，能经另一条线到达的不单独画。
#[test]
fn filtered_history_links_the_nearest_shown_ancestors() {
    // `m` 把分支 `f` 合并进主线 `b`，`f` 与 `b` 都从 `a` 分出。
    let history = [
        ("c", vec!["m"]),
        ("m", vec!["b", "f"]),
        ("f", vec!["a"]),
        ("b", vec!["a"]),
        ("a", vec![]),
    ];
    let link = |oid: &str, skips| Link {
        oid: oid.to_owned(),
        skips,
    };
    let found = links(&history, &["c", "b", "a"].into_iter().collect());
    // `a` 是 `b` 的祖先，`c` 只连到 `b`。
    assert_eq!(found["c"], [link("b", true)]);
    assert_eq!(found["b"], [link("a", false)]);
    assert_eq!(found["a"], []);
    // 两个互不包含的祖先各连一条。
    let found = links(&history, &["c", "b", "f"].into_iter().collect());
    assert_eq!(found["c"], [link("b", true), link("f", true)]);

    let mut graph = Graph::new();
    let row = graph.push_links("c", &found["c"]);
    assert!(row.down.iter().all(|s| s.skips));
}
