//! macOS 毛玻璃。保留原生窗口的背景、圆角和阴影，仅在画布下方放置系统材质。

use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect};
use winit::window::Window;

use super::ns_view;

// NSVisualEffectMaterialPopover 的底色比 Sidebar 薄，叠加主题色后仍能看到窗后色彩。
const MATERIAL_POPOVER: isize = 6;
const BLEND_BEHIND_WINDOW: isize = 0;
const STATE_ACTIVE: isize = 1;
const WIDTH_HEIGHT_SIZABLE: usize = 2 | 16;
const ORDER_BELOW: isize = -1;

/// 每个窗口只挂载一份底衬。视图创建失败时保留不透明绘制，下一帧重试。
#[derive(Default)]
pub(crate) enum SidebarVibrancy {
    #[default]
    Off,
    Attached(Retained<AnyObject>),
    /// 离屏像素测试没有 `AppKit` 视图。
    #[cfg(test)]
    Simulated,
}

impl SidebarVibrancy {
    pub(crate) fn is_active(&self) -> bool {
        !matches!(self, Self::Off)
    }

    pub(crate) fn set_visible(&mut self, window: &Window, visible: bool) {
        if visible == self.is_active() {
            return;
        }
        if !visible {
            *self = Self::Off;
        } else if let Some(view) = ns_view(window).and_then(attach) {
            *self = Self::Attached(view);
        }
    }
}

impl Drop for SidebarVibrancy {
    fn drop(&mut self) {
        if let Self::Attached(view) = self {
            // SAFETY: 在主线程释放。只移除自己持有的底衬，父视图已销毁时此调用无操作。
            unsafe {
                let () = msg_send![&**view, removeFromSuperview];
            }
        }
    }
}

fn attach(parent: &AnyObject) -> Option<Retained<AnyObject>> {
    let class = backdrop_class()?;
    // SAFETY: 主线程上的 parent 为存活的 winit NSView。alloc + init 返回的对象由 Retained
    // 接管。NSView 的 bounds 是 CGRect，材质、混合模式、状态和排序为 NSInteger，自动缩放为 NSUInteger。
    unsafe {
        let bounds: CGRect = msg_send![parent, bounds];
        let view: *mut AnyObject = msg_send![class, alloc];
        if view.is_null() {
            return None;
        }
        let view: *mut AnyObject = msg_send![view, initWithFrame: bounds];
        let view = Retained::from_raw(view)?;
        let () = msg_send![&*view, setWantsLayer: true];
        let () = msg_send![&*view, setMaterial: MATERIAL_POPOVER];
        let () = msg_send![&*view, setBlendingMode: BLEND_BEHIND_WINDOW];
        // 默认跟随焦点时，打开设置就会使后面的工作区退成实色。完全遮挡时由窗口生命周期移除。
        let () = msg_send![&*view, setState: STATE_ACTIVE];
        let () = msg_send![&*view, setAutoresizingMask: WIDTH_HEIGHT_SIZABLE];
        // 画布 CALayer 的 zPosition 为 1。材质保持在最底层，跟随窗口的浅色或深色外观。
        let none: *mut AnyObject = std::ptr::null_mut();
        let () = msg_send![parent, addSubview: &*view, positioned: ORDER_BELOW, relativeTo: none];
        Some(view)
    }
}

/// 底衬只提供材质。点击、滚动、拖动和文件拖放仍由 winit 的内容视图处理。
fn backdrop_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"PlinthSidebarBackdrop", class!(NSVisualEffectView))?;
        type HitTest = extern "C-unwind" fn(*mut AnyObject, Sel, CGPoint) -> *mut AnyObject;
        // SAFETY: 签名与 -[NSView hitTest:] 一致，返回 nil 表示不接收命中。
        unsafe { builder.add_method(sel!(hitTest:), hit_test as HitTest) };
        Some(builder.register())
    })
}

extern "C-unwind" fn hit_test(_: *mut AnyObject, _: Sel, _: CGPoint) -> *mut AnyObject {
    std::ptr::null_mut()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::tests::method_encoding;

    #[test]
    fn vibrancy_backdrop_matches_appkit_method_signatures() {
        let class = backdrop_class().unwrap();
        assert_eq!(
            method_encoding(class.name(), sel!(hitTest:), true),
            method_encoding(c"NSView", sel!(hitTest:), true),
        );
        for selector in [sel!(setMaterial:), sel!(setBlendingMode:), sel!(setState:)] {
            assert_eq!(method_encoding(class.name(), selector, true), "v@:q");
        }
        assert_eq!(
            method_encoding(class.name(), sel!(setAutoresizingMask:), true),
            "v@:Q"
        );
    }
}
