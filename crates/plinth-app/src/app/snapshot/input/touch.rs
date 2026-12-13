//! 触摸输入的集成测试：在实际布局上验证命中测试、滚动、连击和长按菜单。
//!
//! 离屏渲染的缩放比例为 `SCALE`（两倍），触摸坐标按物理像素传入。

use super::*;
use winit::event::{DeviceId, Touch, TouchPhase};

fn touch(app: &mut App, id: u64, phase: TouchPhase, x: f32, y: f32) {
    app.on_touch(Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: PhysicalPosition::new(f64::from(x * SCALE), f64::from(y * SCALE)),
        force: None,
        id,
    });
}

fn document() -> App {
    let mut app = blank_app(false);
    // 这些测试按纯文本的行高、网格列和滚动条位置定位落点。
    app.editor.new_untitled();
    app.run(Command::Insert("hello world\n".repeat(400)));
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.editor.active_mut().unwrap().scroll_line = 0.0;
    paint(&mut app);
    app
}

#[test]
fn cancelled_or_interrupted_touch_never_places_the_caret() {
    let mut app = document();
    let x = app.layout.text.x + 100.0;
    let y = app.layout.text.y + 100.0;
    for cancel in [true, false] {
        touch(&mut app, 1, TouchPhase::Started, x, y);
        if cancel {
            touch(&mut app, 1, TouchPhase::Cancelled, x, y);
        } else {
            app.cancel_touch();
        }
        touch(&mut app, 1, TouchPhase::Ended, x, y);
        assert_eq!(app.editor.active().unwrap().selection.head, 0);
        assert_eq!(app.pointer.drag, Drag::None);
        assert!(!app.touch.active());
    }
}
