use super::*;

#[test]
fn unwrapped_long_code_block_emits_clipped_scroller_without_wrapping() {
    let source = "```rust\nlet very_long_identifier_line = \"alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi\";\n```\n";
    let parsed = plinth_markdown::parse(source);
    let block = &parsed.blocks[0];
    let images = ();
    crate::tests::draw_typeset(
        &images,
        0.0,
        &plinth_theme::TypesetStyle::BUILTIN,
        |cx, env| {
            cx.line_numbers = true;
            let wrapped = cx.layout_block_with(block, 240.0, env, None, true);
            let unwrapped = cx.layout_block_with(block, 240.0, env, None, false);
            assert!(
                wrapped.height > unwrapped.height,
                "wrapped height ({}) should exceed single-line unwrapped height ({})",
                wrapped.height,
                unwrapped.height
            );
            assert!(wrapped.scrollers().is_empty());
            assert_eq!(unwrapped.scrollers().len(), 1);
            let scroller = &unwrapped.scrollers()[0];
            assert!(scroller.clip_to_rect);
            assert!(scroller.content > scroller.rect.w);
            assert!(scroller.rect.x > cx.base);
            let range = scroller.items.start as usize..scroller.items.end as usize;
            assert!(!range.is_empty());
            assert!(
                unwrapped.items[range]
                    .iter()
                    .all(|item| matches!(item, Item::Text { span: Some(_), .. })),
                "code scroller should only contain selectable code text items, excluding line numbers and background"
            );
        },
    );
}

#[test]
fn block_layout_options_control_mermaid_task_strike_math_align_and_table_scroll() {
    let images = ();
    crate::tests::draw_typeset(
        &images,
        0.0,
        &plinth_theme::TypesetStyle::BUILTIN,
        |cx, env| {
            let mermaid_doc = plinth_markdown::parse("```mermaid\nflowchart LR\nA --> B\n```\n");
            let fallback = cx.layout_block_with_options(
                &mermaid_doc.blocks[0],
                320.0,
                env,
                None,
                BlockLayoutOptions {
                    mermaid_enabled: false,
                    ..BlockLayoutOptions::default()
                },
            );
            assert!(
                fallback
                    .items
                    .iter()
                    .any(|item| matches!(item, Item::Code { diagram: false, .. }))
            );
            assert!(
                !fallback
                    .items
                    .iter()
                    .any(|item| matches!(item, Item::Code { diagram: true, .. }))
            );

            let task_doc = plinth_markdown::parse("- [x] Done task\n");
            let strike_on = cx.layout_block_with_options(
                &task_doc.blocks[0],
                320.0,
                env,
                None,
                BlockLayoutOptions::default(),
            );
            let strike_off = cx.layout_block_with_options(
                &task_doc.blocks[0],
                320.0,
                env,
                None,
                BlockLayoutOptions {
                    task_strikethrough: false,
                    ..BlockLayoutOptions::default()
                },
            );
            let fill_count = |laid: &LaidBlock| {
                laid.items
                    .iter()
                    .filter(|item| matches!(item, Item::Fill { .. }))
                    .count()
            };
            assert!(fill_count(&strike_on) > fill_count(&strike_off));

            let math_doc = plinth_markdown::parse("$$\nx + y\n$$\n");
            let centered = cx.layout_block_with_options(
                &math_doc.blocks[0],
                400.0,
                env,
                None,
                BlockLayoutOptions::default(),
            );
            let left_aligned = cx.layout_block_with_options(
                &math_doc.blocks[0],
                400.0,
                env,
                None,
                BlockLayoutOptions {
                    math_left_align: true,
                    ..BlockLayoutOptions::default()
                },
            );
            let first_text_x = |laid: &LaidBlock| {
                laid.items
                    .iter()
                    .find_map(|item| match item {
                        Item::Text { x, .. } => Some(*x),
                        _ => None,
                    })
                    .unwrap()
            };
            assert!(first_text_x(&left_aligned) < first_text_x(&centered) - 20.0);

            let table_doc = plinth_markdown::parse(
                "| ColOneWithLongHeader | ColTwoWithLongHeader | ColThreeWithLongHeader | ColFourWithLongHeader |\n| --- | --- | --- | --- |\n| AlphaBetaGammaDelta | EpsilonZetaEtaTheta | IotaKappaLambdaMu | NuXiOmicronPi |\n",
            );
            let scrollable = cx.layout_block_with_options(
                &table_doc.blocks[0],
                220.0,
                env,
                None,
                BlockLayoutOptions::default(),
            );
            let wrapped = cx.layout_block_with_options(
                &table_doc.blocks[0],
                220.0,
                env,
                None,
                BlockLayoutOptions {
                    table_horizontal_scroll: false,
                    ..BlockLayoutOptions::default()
                },
            );
            assert!(!scrollable.scrollers().is_empty());
            assert!(wrapped.scrollers().is_empty());
        },
    );
}
