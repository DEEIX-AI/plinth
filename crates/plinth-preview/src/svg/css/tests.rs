//! `<style>` 中 CSS 的测试：规则索引与层叠顺序、各种选择器的匹配、非法选择器不 panic。

use super::*;

fn matching<'s>(sheet: &'s Sheet, node: Node) -> Vec<(&'s str, &'s str)> {
    sheet.matching(node).collect()
}

#[test]
fn selectors_match_by_specificity_and_structure() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><g class="a"><path id="p" class="x y" data-k="v"/></g><path class="x"/></svg>"#;
    let doc = roxmltree::Document::parse(svg).unwrap();
    let paths: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("path"))
        .collect();
    let mut sheet = Sheet::default();
    let unknown = sheet.add(
        "/* c */ path { fill: red } .a > .x { fill: blue } #p { stroke: green }
             .a path.x.y[data-k=v] { opacity: .5 } @media (x) { path { fill: pink } }
             path:first-child { fill: gold } path ~ path { fill: none } svg :hover { x: y }
             path:nth-child(2n) { stroke-width: 3 }",
    );
    assert!(unknown);
    let first = matching(&sheet, paths[0]);
    assert!(first.contains(&("fill", "blue")));
    assert_eq!(first.last(), Some(&("stroke", "green")));
    assert!(first.contains(&("opacity", ".5")));
    let second = matching(&sheet, paths[1]);
    assert_eq!(second, vec![("fill", "red"), ("stroke-width", "3")]);
    assert_eq!(
        (nth("odd"), nth("-n+3"), nth("4")),
        (Some((2, 1)), Some((-1, 3)), Some((0, 4)))
    );
}
