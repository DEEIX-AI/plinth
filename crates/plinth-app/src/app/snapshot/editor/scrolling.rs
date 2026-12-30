//! 编辑区滚动与焦点的测试：跳转时的平滑滚动、鼠标滚轮的过渡和每格的距离、查找把远处的匹配滚到
//! 正中、拖选停在编辑区外时的持续滚动，以及有无焦点时选区与当前行的绘制。

use super::*;

#[test]
fn opening_find_starts_at_the_word_under_the_caret() {
    let dir = empty_folder("find-current-word");
    let path = dir.join("words.txt");
    std::fs::write(&path, "word rest word\n中文 abc 中文").unwrap();
    let mut app = app_with(&path, false);
    for (caret, replace, first, next) in [
        (2, false, (0, 4), (10, 14)),
        (4, true, (0, 4), (10, 14)),
        (16, false, (15, 17), (22, 24)),
    ] {
        app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(caret);
        app.open_search(replace);
        assert_eq!(app.bars.search.current_match(), Some(first));
        app.find_next(false);
        assert_eq!(app.bars.search.current_match(), Some(next));
        app.close_search();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 打开一个 480 行的文件并绘制一帧，返回界面与目录。
///
/// 文件内容是同构的：60 个 8 行的小函数，第 `i` 个从第 `i * 8` 行开始，每行都短于一屏的宽度。
/// 期望的行号可由序号直接算出；480 行远超一屏高度，跳转需要滚过若干屏才能到达。
fn long_file(name: &str) -> (App, PathBuf) {
    let dir = search_folder(name);
    let mut src = String::new();
    for i in 0..60 {
        src.push_str(&format!(
            "fn item_{i}(config: &Config) -> usize {{\n    if config.enabled {{\n        config.value + {i}\n    }} else {{\n        0\n    }}\n}}\n\n"
        ));
    }
    std::fs::write(dir.join("src/long.rs"), src).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/long.rs"));
    paint(&mut app);
    (app, dir)
}

fn scroll(app: &App) -> f64 {
    app.editor.active().unwrap().scroll_line
}

#[test]
fn find_centres_far_matches_and_keeps_near_ones_still() {
    let (mut app, dir) = long_file("find-centre");
    app.open_search(false);
    app.edit_field(|f| f.insert("item_40"));
    paint(&mut app);
    let visible = app.visible_lines() as f64;

    // 远处的匹配（`item_40` 在第 320 行）滚到编辑区正中，而不是刚刚露出的下边缘：按 0.4 到 0.6
    // 的屏内位置断言，留出预览留白与行高的余量。
    app.find_next(false);
    let line = 40 * 8;
    let row = scroll(&app);
    let at = (line as f64 - row) / visible;
    assert!((0.4..0.6).contains(&at), "匹配在 {at} 高处");

    // 匹配已可见时不滚动：`item_41` 在第 328 行，紧接上一处，仍在同一屏内。
    app.edit_field(|f| {
        f.select_all();
        f.insert("item_41")
    });
    let before = scroll(&app);
    app.find_next(false);
    assert_eq!(scroll(&app), before);

    // 首个可见位置设成第 328 行：下一处 `-> usize`（在 `item_41` 的开头）正好贴到编辑区顶部、
    // 被查找条盖住，视为不可见，编辑区向下滚一行使其露出。光标放在上一块（`item_40`）内，
    // 命中位置因此与光标分开。
    let doc = app.editor.active_mut().unwrap();
    doc.scroll_line = (41 * 8) as f64;
    doc.scroll_x = 0.0;
    app.edit_field(|f| {
        f.select_all();
        f.insert("-> usize")
    });
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(doc.text().line_start(40 * 8 + 4));
    app.find_next(false);
    let doc = app.editor.active().unwrap();
    let (found, _) = doc.text().pos_to_line_col(doc.selection.from());
    assert_eq!(found, 41 * 8);
    assert!(scroll(&app) < found as f64 - 1.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editor_max_scroll_reserves_bottom_whitespace_smoothly_before_page_fills() {
    use crate::layout::{OVERSCROLL, editor_max_scroll};
    let lh = 20.0_f32;
    let view_h = 500.0_f32; // 25 lines per viewport; 60% = 15 lines
    assert_eq!(editor_max_scroll(0, view_h, lh), 0.0);
    assert_eq!(editor_max_scroll(10, view_h, lh), 0.0);
    assert_eq!(editor_max_scroll(15, view_h, lh), 0.0);

    // 将近写满一页（21 行 = 84% 屏高）：可上滚到末行位于 60% 处。
    let nearly_full = editor_max_scroll(21, view_h, lh);
    assert!((nearly_full - 6.0).abs() < 1e-6);

    // 跨越 100% 屏高边界时连续变化，不发生 0 -> 0.4 * view 的跳变。
    let full = editor_max_scroll(25, view_h, lh);
    let just_over = editor_max_scroll(26, view_h, lh);
    assert!((full - (25.0 * f64::from(OVERSCROLL))).abs() < 1e-6);
    assert!((just_over - full - 1.0).abs() < 1e-6);
}
