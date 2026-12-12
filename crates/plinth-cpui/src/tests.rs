//! `plinth-cpui` 命中测试单元测试。

use plinth_render::Rect;

use crate::HitMap;

#[test]
fn hit_map_prefers_topmost_entry() {
    let mut hits = HitMap::new();
    hits.push(Rect::new(0.0, 0.0, 100.0, 100.0), "outer");
    hits.push(Rect::new(20.0, 20.0, 40.0, 40.0), "inner");

    assert_eq!(hits.at(10.0, 10.0), Some(&"outer"));
    assert_eq!(hits.at(30.0, 30.0), Some(&"inner"));
    assert_eq!(hits.at(150.0, 10.0), None);
    assert_eq!(
        hits.rect_of(&"inner"),
        Some(Rect::new(20.0, 20.0, 40.0, 40.0))
    );
}
