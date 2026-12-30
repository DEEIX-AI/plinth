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
            // 两篇稿件有相同数量的引用定义。前者编辑普通段落，后者编辑含引用的段落。
            "definitions" if i > 0 => format!("第{i}段 {marker}，继续编辑。\n\n"),
            "definitions" | "reference" => format!("第{i}段 {marker}，参见 [资料{i}]。\n\n"),
            "nested" => format!(
                "> 9. 父项{i}\n>    - 子项\n>\n>      # 项内标题\n>\n>      说明 {marker}，继续编辑。\n\n"
            ),
            "list" => format!("- 第{i}项 {marker}，继续编辑。\n"),
            "table" => format!("| {i} | {marker}，记录进度。 |\n"),
            "images" => format!("第{i}段 {marker} ![插图](image.png) 后文。\n\n"),
            _ => format!("第{i}段 {marker}，测试中英文 Markdown 的混排与连续输入。\n\n"),
        });
    }
    if matches!(name, "definitions" | "reference") {
        for i in 0..count {
            text.push_str(&format!("[资料{i}]: /ref/{i}\n"));
        }
    }
    text
}

fn check_context(doc: &plinth_preview::markdown::Markdown, name: &str, source: &str) {
    use plinth_preview::note_links::LinkTarget;

    if matches!(name, "definitions" | "reference") {
        let definitions = source.matches("]: /ref/").count();
        let expected = if name == "reference" { definitions } else { 1 };
        let links = doc.links_with_text();
        assert_eq!(links.len(), expected);
        for (i, (span, target, label)) in links.into_iter().enumerate() {
            assert_eq!(label, format!("资料{i}"));
            assert_eq!(&source[span], label);
            assert_eq!(target, LinkTarget::LocalPath(format!("/ref/{i}")));
        }
    }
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
    let mut handling = Vec::with_capacity(rounds * 5);
    let mut total = Vec::with_capacity(rounds * 5);
    let mut commit = Vec::with_capacity(rounds);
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
                if step == 4 {
                    commit.push(elapsed);
                }
                if mode == PreviewMode::Preview && !app.preview.markdown.is_checked(doc) {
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
        let parsed = assert_parsed_matches_full(&app);
        check_context(&parsed, name, &expected);
    }
    // 只在计时结束后输出。保留帧顺序，避免慢上屏被四次预编辑的耗时掩盖。
    if std::env::var_os("PLINTH_MARKDOWN_FRAME_TIMES").is_some() {
        for (n, (input, frame)) in handling.iter().zip(&total).enumerate() {
            eprintln!(
                "markdown_frame {name} {mode:?} {deferred} {n} {} {}",
                input.as_nanos(),
                frame.as_nanos()
            );
        }
    }
    let slow = |hz| total.iter().filter(|t| t.as_secs_f64() > 1.0 / hz).count();
    let (over_120, over_60) = (slow(120.), slow(60.));
    handling.sort_unstable();
    total.sort_unstable();
    commit.sort_unstable();
    let ms = |times: &[Duration], percentile: usize| {
        times[(times.len() * percentile).div_ceil(100) - 1].as_secs_f64() * 1000.0
    };
    eprintln!(
        "{name} {mode:?} deferred={deferred} frames={} input_p95_ms={:.3} frame_p95_ms={:.3} \
         over_120hz={over_120} pending={late} drift_px={max_drift:.2} commit_p95_ms={:.3} \
         frame_p50_ms={:.3} frame_p99_ms={:.3} frame_max_ms={:.3} over_60hz={over_60}",
        total.len(),
        ms(&handling, 95),
        ms(&total, 95),
        ms(&commit, 95),
        ms(&total, 50),
        ms(&total, 99),
        ms(&total, 100),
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
fn ime_keeps_the_same_target_among_references_and_nested_items() {
    for name in ["definitions", "reference", "nested"] {
        let text = sample(name, 20);
        for deferred in [false, true] {
            exercise(name, &text, PreviewMode::Preview, 2, deferred);
        }
    }
}

#[test]
#[ignore = "串行测量 14 组各 300 帧，使用 cargo xtask markdown --latency"]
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
    for (name, count) in [("definitions", 600), ("reference", 600), ("nested", 160)] {
        let text = sample(name, count);
        for deferred in [false, true] {
            exercise(name, &text, PreviewMode::Preview, 60, deferred);
        }
    }
}
