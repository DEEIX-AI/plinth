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

#[test]
fn live_fenced_code_block_preserves_line_numbers_and_divider() {
    let source = "```rust\nlet alpha = 1;\nlet beta = 2;\n```\n";
    let parsed = plinth_markdown::parse(source);
    let block = &parsed.blocks[0];
    let images = ();
    crate::tests::draw_typeset(
        &images,
        0.0,
        &plinth_theme::TypesetStyle::BUILTIN,
        |cx, env| {
            cx.line_numbers = true;
            let preview = cx.layout_block(block, 360.0, env, None);
            let preview_code_x = preview
                .items
                .iter()
                .find_map(|item| match item {
                    Item::Text {
                        x,
                        text,
                        span: Some(_),
                        ..
                    } if text.contains("let") => Some(*x),
                    _ => None,
                })
                .unwrap();

            // Caret on opening fence reveals the fence line without numbering it; body starts at "1".
            let fence_raw = Raw::new(
                Arc::from(source),
                0..source.len(),
                source.len(),
                2,
                false,
                None,
            );
            let live_at_fence = cx.layout_block(block, 360.0, env, Some(&fence_raw));
            let fence_x = live_at_fence
                .items
                .iter()
                .find_map(|item| match item {
                    Item::Text {
                        x,
                        text,
                        span: Some(_),
                        ..
                    } if text.contains("```rust") => Some(*x),
                    _ => None,
                })
                .unwrap();
            assert!((fence_x - preview_code_x).abs() < 0.01);

            let numbers: Vec<&str> = live_at_fence
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Text {
                        text, span: None, ..
                    } => Some(text.as_ref()),
                    _ => None,
                })
                .collect();
            assert_eq!(numbers, vec!["1", "2"]);
            assert!(
                live_at_fence
                    .items
                    .iter()
                    .any(|item| matches!(item, Item::Path { .. }))
            );

            // Caret on body line keeps identical x-alignment to preview and body line numbers.
            let body_caret = source.find("beta").unwrap();
            let body_raw = Raw::new(
                Arc::from(source),
                0..source.len(),
                source.len(),
                body_caret,
                false,
                None,
            );
            let live_at_body = cx.layout_block(block, 360.0, env, Some(&body_raw));
            let live_code_x = live_at_body
                .items
                .iter()
                .find_map(|item| match item {
                    Item::Text {
                        x,
                        text,
                        span: Some(_),
                        ..
                    } if text.contains("let") => Some(*x),
                    _ => None,
                })
                .unwrap();
            assert!((live_code_x - preview_code_x).abs() < 0.01);
        },
    );
}

#[test]
fn huge_fenced_code_block_patch_preserves_line_numbers() {
    use std::fmt::Write;
    let mut source = String::from("```rust\n");
    for i in 0..super::block::HUGE_CODE_LINES {
        let _ = writeln!(source, "let v{i} = {i};");
    }
    source.push_str("```\n");
    let parsed = plinth_markdown::parse(&source);
    let block = &parsed.blocks[0];
    let images = ();
    crate::tests::draw_typeset(
        &images,
        0.0,
        &plinth_theme::TypesetStyle::BUILTIN,
        |cx, env| {
            cx.line_numbers = true;
            let caret = source.find("let v10 = 10;").unwrap();
            let raw = Raw::new(
                Arc::from(source.as_str()),
                0..source.len(),
                source.len(),
                caret,
                false,
                None,
            );
            let mut laid = cx.layout_block(block, 420.0, env, Some(&raw));

            let edited = source.replacen("let v10 = 10;", "let v10 = 9999;", 1);
            let edited_parsed = plinth_markdown::parse(&edited);
            let new_raw = Raw::new(
                Arc::from(edited.as_str()),
                0..edited.len(),
                edited.len(),
                caret + 2,
                false,
                None,
            );
            assert!(cx.patch_block(
                &mut laid,
                &edited_parsed.blocks[0],
                false,
                420.0,
                env,
                Some(&new_raw)
            ));

            let has_line_11 = laid.items.iter().any(
                |item| matches!(item, Item::Text { text, span: None, .. } if text.as_ref() == "11"),
            );
            assert!(has_line_11);
            assert!(
                laid.items
                    .iter()
                    .any(|item| matches!(item, Item::Path { .. }))
            );
        },
    );
}

#[test]
fn focused_code_keeps_content_position_and_copy_without_container_indent() {
    for source in [
        "4. Run\n\n    ```bash\n    python3 工作台/a.py --check\n      echo ok\n    ```",
        "- ```bash\n  python3 工作台/a.py --check\n    echo ok\n  ```",
        ">  ```bash\n>  python3 工作台/a.py --check\n>    echo ok\n>  ```",
        "  ```bash\n  python3 工作台/a.py --check\n    echo ok\n  ```",
    ] {
        let parsed = plinth_markdown::parse(source);
        let leaf = parsed.leaves.iter().find(|l| !l.prose).unwrap();
        let raw = Raw::new(
            source.into(),
            leaf.range.clone(),
            leaf.range.end,
            source.find("python3").unwrap(),
            false,
            None,
        );
        crate::tests::draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
            let mut snapshot = |active: Option<&Raw>| {
                let laid = cx.layout_block_with_options(
                    &parsed.blocks[0],
                    620.0,
                    env,
                    active,
                    BlockLayoutOptions {
                        code_toolbar: true,
                        ..Default::default()
                    },
                );
                let mut spans = Vec::new();
                for item in &laid.items {
                    match item {
                        Item::Code { text, .. } => assert_eq!(
                            text.as_ref(),
                            "python3 工作台/a.py --check\n  echo ok",
                            "{source}"
                        ),
                        Item::Text {
                            text,
                            x,
                            baseline,
                            color,
                            ..
                        } if text.contains("python3") || text.contains("echo") => {
                            spans.push((*x, *baseline, *color))
                        }
                        _ => {}
                    }
                }
                assert_eq!(spans.len(), 2, "{source}");
                spans
            };
            assert_eq!(snapshot(None), snapshot(Some(&raw)), "{source}");
        });
    }
}

#[test]
fn code_toolbar_clears_the_first_line_in_preview_and_live_editing() {
    for source in [
        "```html\n<span style=\"color:red\">正文</span>\n```",
        "- list\n\n  ```html\n  <span style=\"color:red\">正文</span>\n  ```",
        "> ```html\n> <span style=\"color:red\">正文</span>\n> ```",
        "> > ```txt\n> > > color\n> > ```",
    ] {
        let parsed = plinth_markdown::parse(source);
        let leaf = parsed.leaves.iter().find(|l| !l.prose).unwrap();
        let raw = Raw::new(
            source.into(),
            leaf.range.clone(),
            leaf.range.end,
            source.find("color").unwrap(),
            false,
            None,
        );
        crate::tests::draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
            cx.line_numbers = true;
            for active in [None, Some(&raw)] {
                let laid = cx.layout_block_with_options(
                    &parsed.blocks[0],
                    220.0,
                    env,
                    active,
                    BlockLayoutOptions {
                        code_toolbar: true,
                        ..Default::default()
                    },
                );
                let toolbar = laid
                    .items
                    .iter()
                    .find_map(|item| match item {
                        Item::Code { rect, .. } => Some(code_copy_button(*rect)),
                        _ => None,
                    })
                    .unwrap();
                let first = laid
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        Item::Text { baseline, size, .. } if *baseline >= toolbar.y => {
                            Some(baseline - size)
                        }
                        _ => None,
                    })
                    .min_by(f32::total_cmp)
                    .unwrap();
                assert!(first >= toolbar.bottom(), "{first} vs {}", toolbar.bottom());
                if source.starts_with('>') {
                    let expected = if source.starts_with("> >") {
                        "> color"
                    } else {
                        r#"<span style="color:red">正文</span>"#
                    };
                    assert_eq!(laid.text().trim(), expected);
                }
            }
        });
    }
}

#[test]
fn parallel_flow_edges_keep_separate_label_backgrounds() {
    crate::tests::draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        for dir in ["TD", "LR"] {
            let source = format!(
                "```mermaid\nflowchart {dir}\nstart((Lake));\nmiddle[Estuary];\nstart -->|A river| middle;\nstart -->|Another river| middle;\nstart -->|A third river| middle;\nmiddle --> Ocean;\n```"
            );
            let doc = plinth_markdown::parse(&source);
            let laid = cx.layout_block_with_options(
                &doc.blocks[0],
                640.0,
                env,
                None,
                BlockLayoutOptions::default(),
            );
            let labels: Vec<_> = laid
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Fill { rect, radius, .. } if *radius == 2.0 => Some(*rect),
                    _ => None,
                })
                .collect();
            assert_eq!(labels.len(), 3, "{dir}: {labels:?}");
            for (i, a) in labels.iter().enumerate() {
                for b in &labels[..i] {
                    let overlap = a.intersect(*b);
                    assert!(overlap.w <= 0.0 || overlap.h <= 0.0, "{dir}: {labels:?}");
                }
            }
        }
    });
}
