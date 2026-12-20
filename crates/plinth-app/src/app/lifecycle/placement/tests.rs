//! `placement` 的测试：显示器变化以后窗口的大小和位置，以及新窗口的层叠位置。

use super::*;

const LEFT: Screen = Screen {
    x: -1920.0,
    y: 0.0,
    width: 1920.0,
    height: 1080.0,
    scale: 1.0,
    work: None,
};

fn frame(position: Option<(f64, f64)>, width: f64, height: f64, scale: f64) -> WindowFrame {
    WindowFrame {
        position,
        width,
        height,
        scale,
        maximized: false,
    }
}

#[test]
fn a_window_must_stay_within_reach() {
    let at = |x: f64, y: f64| place(&frame(Some((x, y)), 800.0, 500.0, 1.0), &[LEFT]).position;
    // 留在显示器内的刚好 128 像素，还能拖回来。
    assert_eq!(at(-1920.0 - 672.0, 0.0), Some((-2592.0, 0.0)));
    assert_eq!(at(-128.0, 952.0), Some((-128.0, 952.0)));
    // 少一个像素、顶边跑到上面或者太靠下就够不着了。
    assert_eq!(at(-127.0, 0.0), None);
    assert_eq!(at(-1920.0 - 673.0, 0.0), None);
    assert_eq!(at(-1000.0, -1.0), None);
    assert_eq!(at(-1000.0, 953.0), None);
}

#[test]
fn clamps_small_saved_frame_to_minimum_window_size() {
    let placed = place(&frame(None, 320.0, 240.0, 2.0), &[LEFT]);
    assert_eq!(placed.width, MIN_WIDTH);
    assert_eq!(placed.height, MIN_HEIGHT);
}

#[test]
fn restores_a_narrow_workspace_window_at_its_saved_width() {
    let placed = place(&frame(Some((-600.0, 80.0)), 380.0, 640.0, 1.0), &[LEFT]);
    assert_eq!(placed.width, 380.0);
    assert_eq!(placed.position, Some((-600.0, 80.0)));
}

#[test]
fn windows_work_area_keeps_normal_bounds_after_a_dpi_change() {
    let screen = Screen {
        x: 0.0,
        work: Some((1920.0, 1040.0)),
        ..LEFT
    };
    let saved = frame(Some((130.0, 80.0)), 1100.0, 720.0, 2.0);
    let placed = place(&saved, &[screen]);
    assert_eq!(placed.position, saved.position);
    assert_eq!((placed.width, placed.height), (1100.0, 720.0));
}

#[test]
fn windows_work_area_keeps_a_full_size_window_and_limits_oversized_bounds() {
    let screen = Screen {
        x: 0.0,
        scale: 1.25,
        work: Some((1920.0, 1040.0)),
        ..LEFT
    };
    for (width, height) in [(1536.0, 832.0), (1600.0, 900.0)] {
        let saved = frame(Some((0.0, 0.0)), width, height, 1.25);
        let placed = place(&saved, &[screen]);
        assert_eq!(placed.position, saved.position);
        assert_eq!((placed.width, placed.height), (1536.0, 832.0));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_validates_saved_logical_positions_at_the_current_screen_scale() {
    let monitor = Screen { x: 0.0, ..LEFT };
    let old = frame(Some((2600.0, 600.0)), 600.0, 520.0, 2.0);
    assert_eq!(place(&old, &[monitor]).position, old.position);
    let retina = Screen {
        scale: 2.0,
        ..monitor
    };
    let offscreen = frame(Some((1300.0, 300.0)), 600.0, 520.0, 1.0);
    assert_eq!(place(&offscreen, &[retina]).position, None);
}
