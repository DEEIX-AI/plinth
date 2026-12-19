//! 用真实输入处理和离屏绘制测量中文组字。耗时只报告，断言聚焦原文与光标。
use super::*;
use std::time::{Duration, Instant};
use winit::event::Ime;

fn sample(name: &str, count: usize) -> String {
    let mut text = String::new();
    if name == "table" {
        text.push_str("| 序号 | 记录 |\n| --- | --- |\n");
    }
    for i in 0..count {
        let marker = if i == count / 2 {
            "写作起点"
        } else {
            "样本"
        };
        text.push_str(&match name {
            "list" => format!("- 第{i}项 {marker}，继续编辑。\n"),
            "table" => format!("| {i} | {marker}，记录进度。 |\n"),
            "images" => format!("第{i}段 {marker} ![插图](image.png) 后文。\n\n"),
            _ => format!("第{i}段 {marker}，测试中英文 Markdown 的混排与连续输入。\n\n"),
        });
    }
    text
}

fn exercise(name: &str, source: &str, mode: PreviewMode, rounds: usize, deferred: bool) {
    let dir = sample_folder("md-ime-frames");
    let path = dir.join("writing.md");
    std::fs::write(&path, source).unwrap();
    if name == "images" {
        let png = plinth_editor::paste::encode_png(48, 32, &[100; 48 * 32 * 4]).unwrap();
        std::fs::write(dir.join("image.png"), png).unwrap();
    }
    let mut app = app_with(&path, false);
    app.window.focused = true;
    app.config.ui_animations = Some(false);
    app.focus = Focus::Editor;
    paint(&mut app);
    app.set_preview_mode(mode);
    settle(&mut app);
    let start = source.find("写作起点").unwrap() + "写作起点".len();
    let initial = source[..start].chars().count();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(initial);
    if mode == PreviewMode::Preview {
        app.start_live_editing();
    } else {
        app.ensure_caret_visible();
    }
    settle(&mut app);
    app.preview.markdown.background_only = deferred;
    let mut handling = Vec::new();
    let mut total = Vec::new();
    let mut late = 0;
    let mut max_drift = 0_f32;
    // 预热一次。每次提交后检查刚绘出的候选窗锚点与后台解析追平后的位置。
    for cycle in 0..=rounds {
        for (step, event) in [
            Ime::Preedit("z".into(), Some((1, 1))),
            Ime::Preedit("zh".into(), Some((2, 2))),
            Ime::Preedit("zhong".into(), Some((5, 5))),
            Ime::Preedit(String::new(), None),
            Ime::Commit("中".into()),
        ]
        .into_iter()
        .enumerate()
        {
            let started = Instant::now();
            app.track_editor_input(|app| app.on_ime(event));
            let handled = started.elapsed();
            if !deferred {
                app.poll_markdown();
            }
            app.advance_markdown();
            paint_once(&mut app);
            let elapsed = started.elapsed();
            let doc = app.editor.active().unwrap();
            if cycle > 0 {
                handling.push(handled);
                total.push(elapsed);
                if mode == PreviewMode::Preview && !app.preview.markdown.is_checked(doc.revision) {
                    late += 1;
                }
            }
            let pos = initial + cycle + usize::from(step == 4);
            assert_eq!(
                doc.selection,
                plinth_core::Selection::point(pos),
                "{name} {mode:?} cycle={cycle} step={step}"
            );
            let caret = app.ime.cursor.unwrap_or_else(|| {
                panic!("{name} {mode:?} cycle={cycle} step={step} 光标不在视口内")
            });
            assert!(caret.x.is_finite() && caret.y.is_finite() && caret.h > 0.0);
            if step == 4 {
                app.wait_for_markdown();
                paint_once(&mut app);
                let settled = app.ime.cursor.expect("追平后光标仍可见");
                let drift = (settled.x - caret.x).hypot(settled.y - caret.y);
                max_drift = max_drift.max(drift);
                assert!(
                    drift <= 1.0,
                    "{name} {mode:?} cycle={cycle} 追平时光标移动 {drift}px {caret:?} -> {settled:?}"
                );
            }
        }
    }
    if deferred {
        assert_eq!(late, rounds, "每次提交都要在解析追平之前绘制一次");
    }
    let mut expected = source.to_owned();
    expected.insert_str(start, &"中".repeat(rounds + 1));
    assert_eq!(doc_text(&app), expected);
    if mode == PreviewMode::Preview {
        combination_matrix::assert_parsed_matches_full(&app);
    }
    let slow = total
        .iter()
        .filter(|t| t.as_secs_f64() > 1.0 / 120.0)
        .count();
    let p95 = |times: &mut [Duration]| {
        times.sort_unstable();
        times[(times.len() * 95).div_ceil(100) - 1].as_secs_f64() * 1000.0
    };
    eprintln!(
        "{name} {mode:?} deferred={deferred} frames={} input_p95_ms={:.3} frame_p95_ms={:.3} over_120hz={slow} pending={late} drift_px={max_drift:.2}",
        total.len(),
        p95(&mut handling),
        p95(&mut total)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ime_caret_matches_the_settled_frame() {
    for name in ["prose", "images", "list", "table"] {
        let text = sample(name, 20);
        for deferred in [false, true] {
            exercise(name, &text, PreviewMode::Preview, 2, deferred);
        }
    }
}

#[test]
#[ignore = "串行测量 8 组各 300 帧，使用 scripts/check-markdown-editor.sh --latency"]
fn long_document_ime_latency() {
    for (name, count) in [
        ("prose", 320),
        ("images", 160),
        ("list", 600),
        ("table", 240),
    ] {
        let text = sample(name, count);
        for mode in [PreviewMode::Source, PreviewMode::Preview] {
            exercise(name, &text, mode, 60, false);
        }
    }
}
