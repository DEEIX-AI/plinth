//! 针对 `plinth-richtext::SourceBridge` 在解析滞后与多字节 UTF-8 编辑下的安全边界属性测试。

use plinth_markdown::parse;
use plinth_richtext::SourceBridge;
use proptest::prelude::*;
use proptest::test_runner::Config as ProptestConfig;
use ropey::Rope;

fn prop_config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(64);
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn is_rope_char_boundary(rope: &Rope, byte: usize) -> bool {
    byte <= rope.len_bytes() && rope.try_byte_to_char(byte).is_ok()
}

fn check_bridge(bridge: &SourceBridge<'_>, rope: &Rope, queries: &[usize]) {
    let len = rope.len_bytes();
    for &raw_pos in queries {
        let pos = raw_pos % (len + 1);
        let snapped = bridge.snap_byte(pos);
        assert!(snapped <= len, "snapped {snapped} > len {len}");
        assert!(
            is_rope_char_boundary(rope, snapped),
            "snapped {snapped} splits UTF-8 char"
        );

        let shifted = bridge.shift_parsed(pos);
        assert!(shifted <= len, "shifted {shifted} > len {len}");

        if let Some(leaf) = bridge.leaf_at(pos) {
            assert!(
                leaf.at <= len && is_rope_char_boundary(rope, leaf.at),
                "leaf.at invalid: {} (len={len})",
                leaf.at
            );
            assert!(
                leaf.leaf.start <= leaf.leaf.end && leaf.leaf.end <= len,
                "leaf.leaf out of bounds: {:?} (len={len})",
                leaf.leaf
            );
            assert!(
                is_rope_char_boundary(rope, leaf.leaf.start)
                    && is_rope_char_boundary(rope, leaf.leaf.end),
                "leaf.leaf splits UTF-8 char: {:?}",
                leaf.leaf
            );
            assert!(
                leaf.range.start <= leaf.range.end && leaf.range.end <= len,
                "leaf.range out of bounds: {:?} (len={len})",
                leaf.range
            );
            assert!(
                is_rope_char_boundary(rope, leaf.range.start)
                    && is_rope_char_boundary(rope, leaf.range.end),
                "leaf.range splits UTF-8 char: {:?}",
                leaf.range
            );

            if let Some(img_range) = bridge.image_range_at(&leaf, leaf.at) {
                assert!(
                    img_range.start <= img_range.end && img_range.end <= len,
                    "image range out of bounds: {img_range:?} (len={len})"
                );
                assert!(
                    is_rope_char_boundary(rope, img_range.start)
                        && is_rope_char_boundary(rope, img_range.end),
                    "image range splits UTF-8 char: {img_range:?}"
                );
            }
        }
    }
}

proptest! {
    #![proptest_config(prop_config())]

    #[test]
    fn stale_parse_source_bridge_never_panics_on_multibyte_edits(
        blocks in proptest::collection::vec(
            prop_oneof![
                Just("# 标题 Title"),
                Just("正文中文与 **粗体** 和 🚀"),
                Just("![图片](pic.png) 与 [链接](https://example.com)"),
                Just("```rust\nlet x = \"你好\";\n```"),
                Just("> 引用\n> 第二行"),
            ],
            1..=6,
        ),
        crlf in any::<bool>(),
        edits in proptest::collection::vec(
            (
                any::<usize>(),
                0usize..=6,
                prop_oneof![
                    Just(""),
                    Just("x"),
                    Just("新"),
                    Just("🎉"),
                    Just("中文\n"),
                    Just("![新](b.png)"),
                ],
            ),
            1..=5,
        ),
        queries in proptest::collection::vec(any::<usize>(), 4..=16),
    ) {
        let nl = if crlf { "\r\n" } else { "\n" };
        let sep = if crlf { "\r\n\r\n" } else { "\n\n" };
        let initial = format!("{}{nl}", blocks.join(sep).replace('\n', nl));
        let parsed = parse(&initial);
        let mut rope = Rope::from_str(&initial);
        let mut byte_changes = Vec::with_capacity(edits.len());

        for (start_pick, del_chars, ins) in edits {
            let total_chars = rope.len_chars();
            let start_char = start_pick % (total_chars + 1);
            let end_char = (start_char + del_chars).min(total_chars);
            let start_byte = rope.char_to_byte(start_char);
            let old_len = rope.char_to_byte(end_char) - start_byte;
            rope.remove(start_char..end_char);
            rope.insert(start_char, ins);
            byte_changes.push((start_byte, old_len, ins.len()));
        }

        let with_changes = SourceBridge::new(&rope, &parsed, 2, Some(1))
            .with_byte_changes(byte_changes);
        check_bridge(&with_changes, &rope, &queries);

        let without_changes = SourceBridge::new(&rope, &parsed, 2, Some(1));
        check_bridge(&without_changes, &rope, &queries);
    }
}
