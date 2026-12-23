use super::super::{EDGE_THICK, EDGE_WIDTH};
use super::*;
use plinth_render::Stroke;

const NESTED: &str = include_str!("../../../testdata/mermaid-nested-routing.md");

fn on_border(r: Rect, (x, y): Point) -> bool {
    r.inset(-0.1, -0.1).contains(x, y) && !r.inset(0.1, 0.1).contains(x, y)
}

fn overlaps(a: Rect, b: Rect) -> bool {
    let intersection = a.intersect(b);
    intersection.w > 0. && intersection.h > 0.
}

#[test]
fn nested_mermaid_routes_keep_arrowheads_separate() {
    for width in [660., 360., 960.] {
        check_routes(NESTED, width);
    }
}

#[test]
fn nested_mermaid_routes_follow_the_flow_direction() {
    for dir in ["BT", "LR", "RL"] {
        check_routes(&NESTED.replace(" TB", &format!(" {dir}")), 960.);
    }
}

fn check_routes(source: &str, width: f32) {
    let laid = crate::tests::lay(source, width);
    let items = &laid[0].0.items;
    // 通过文字找最内层的框，不依赖字体度量、节点顺序或固定坐标。
    let boxes: Vec<_> = items
        .iter()
        .filter_map(|item| match item {
            Item::Fill { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    let enclosing = |name: char| {
        let (x, y) = items
            .iter()
            .find_map(|item| match item {
                Item::Text {
                    x, baseline, text, ..
                } if text.ends_with(name) => Some((*x, *baseline)),
                _ => None,
            })
            .unwrap();
        *boxes
            .iter()
            .filter(|r| r.contains(x, y))
            .min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
            .unwrap()
    };
    let mut heads = Vec::new();
    let mut edges = Vec::new();
    let mut tracks = Vec::new();
    for pair in items.windows(2) {
        let [
            Item::Polygon { rect, points, .. },
            Item::Path {
                strokes,
                width: weight,
                ..
            },
        ] = pair
        else {
            continue;
        };
        let Stroke::Line(x, y, ..) = strokes[0] else {
            panic!("missing first segment")
        };
        assert!(
            heads.iter().all(|&head| !overlaps(*rect, head)),
            "{width}: {rect:?} covers another arrowhead"
        );
        heads.push(*rect);
        let from = "BCD"
            .chars()
            .find(|&id| on_border(enclosing(id), (x, y)))
            .unwrap();
        let to = "DFGHJ"
            .chars()
            .find(|&id| on_border(enclosing(id), points[0]))
            .unwrap();
        assert_eq!(*weight, if from == 'D' { EDGE_WIDTH } else { EDGE_THICK });
        edges.push((from, to));

        let segments = strokes
            .iter()
            .filter_map(|stroke| {
                let Stroke::Line(a, b, c, d) = *stroke else {
                    return None;
                };
                Some(Rect::new(a.min(c), b.min(d), (a - c).abs(), (b - d).abs()))
            })
            .collect::<Vec<_>>();
        // 交叉点允许通过，两条边不能沿同一个方向重叠。
        for &line in &segments {
            if line.w.max(line.h) < 5. {
                continue;
            }
            let ink = line.inset(-weight / 2., -weight / 2.);
            for &previous in &tracks {
                let overlap = ink.intersect(previous);
                assert!(
                    overlap.w.max(overlap.h) < 5. || overlap.w.min(overlap.h) == 0.,
                    "{width}: {from}->{to} shares {line:?} with {previous:?}"
                );
            }
            tracks.push(ink);
        }

        let label = match (from, to) {
            ('B', _) => '1',
            ('C', 'G') => '2',
            ('C', 'D') => '3',
            _ => '4',
        };
        let mut labels = 0;
        for item in items {
            let Item::Text { text, .. } = item else {
                continue;
            };
            let (x0, x1) = item.span_x();
            let (y0, y1) = item.span_y();
            let text_box = Rect::new(x0, y0, x1 - x0, y1 - y0);
            assert!(
                !overlaps(*rect, text_box),
                "{width}: {from}->{to} arrow covers {text}"
            );
            if segments
                .iter()
                .any(|line| overlaps(line.inset(-weight / 2., -weight / 2.), text_box))
            {
                assert!(
                    text.ends_with(label),
                    "{width}: {from}->{to} crosses {text}"
                );
                labels += 1;
            }
        }
        assert_eq!(labels, 1, "{width}: {from}->{to}");
    }
    edges.sort_unstable();
    assert_eq!(
        edges,
        [
            ('B', 'F'),
            ('B', 'H'),
            ('B', 'J'),
            ('C', 'D'),
            ('C', 'G'),
            ('D', 'H'),
            ('D', 'J')
        ]
    );
}
