//! macOS 上 `winit` 没有提供、需要直接调用 `AppKit` 的能力。
//!
//! 包括窗口背后的 `NSWindow`、菜单（含「窗口」菜单和程序坞菜单）、文件对话框、目录菜单、拖出
//! 文件和帧同步（`CADisplayLink`）。所有 Objective-C 消息发送都集中在本模块；除特别说明外，函数
//! 只能在主线程调用，各处的线程前提由紧贴 `unsafe` 块的 `// SAFETY:` 注释说明。

// 范围：本模块及其全部子模块；每个 `unsafe` 块都有 `// SAFETY:` 说明。
#![allow(unsafe_code, reason = "calls native macOS FFI")] // Objective-C 消息发送和运行时

mod app_menu;
#[cfg_attr(test, allow(dead_code, reason = "called only in non-test builds"))]
mod default_app;
mod desktop_menu;
mod dialogs;
mod display_link;
// 测试中以 `TreeState::dragged_out` 代替系统的拖放。
#[cfg_attr(test, allow(dead_code, reason = "called only in non-test builds"))]
mod drag;
mod file_icons;
mod files;
mod folder_menu;
mod icloud;
pub mod install;
mod mouse;
mod pasteboard;
mod recent_documents;
pub(crate) mod scroll;
#[cfg(not(test))]
mod spell;
mod text_input;
mod updates;
mod vibrancy;
mod window;
mod window_menu;

pub use app_menu::{
    add_check_updates_menu, add_settings_menu, intercept_quit, on_menu_command, on_open_files,
    on_reopen, suspend_menu_shortcuts,
};
pub use default_app::DefaultMarkdownStatus;
pub(crate) use default_app::preferred_uti_for_extension;
#[cfg_attr(
    test,
    allow(unused_imports, reason = "import used only in non-test builds")
)]
pub use default_app::{default_markdown_status, set_default_markdown_app};
pub(crate) use desktop_menu::{install as install_desktop_menu, refresh as refresh_desktop_menu};
pub use dialogs::{
    AlertButton, MOD_COMMAND, MenuIcon, MenuItem, MenuPlace, Panel, alert, key_equivalent,
    popup_menu, show_panel,
};
pub use display_link::DisplayLink;
#[cfg_attr(
    test,
    allow(unused_imports, reason = "import used only in non-test builds")
)]
pub use drag::drag_files;
pub(crate) use drag::{DragTarget, MacDragEvent, drag_effect_mask};
pub(crate) use file_icons::file_icon;
pub use files::{default_browser, move_to_trash};
pub use folder_menu::{FolderItem, on_folder_menu, popup_folder_menu};
#[cfg_attr(
    test,
    allow(unused_imports, reason = "import used only in non-test builds")
)]
pub(crate) use icloud::ubiquity_documents_dir;
pub(crate) use icloud::{ICloudFile, icloud_file_status, is_icloud_item};
pub use mouse::{capture_left_click_count, take_left_click_count};
// 测试中由 `App` 上的字段代替剪贴板，不使用这两个函数。
#[cfg(not(test))]
pub use pasteboard::{pasteboard_editor_data, set_pasteboard_png};
#[cfg_attr(
    test,
    allow(unused_imports, reason = "import used only in non-test builds")
)]
pub use pasteboard::{pasteboard_has_image, pasteboard_png};
pub use recent_documents::sync_recent_documents;
#[cfg(not(test))]
pub(crate) use spell::{
    guesses_for_word as spell_guesses, is_word_correct as spell_is_word_correct,
};
pub use text_input::{capture_inserted_text, with_inserted_text};
pub use updates::{
    can_check as can_check_for_updates, check as check_for_updates, configure as configure_updates,
    has_both_channels as has_both_update_channels, locked_channel as locked_update_channel,
    restart_for_update, start as start_updates,
};
pub(crate) use vibrancy::SidebarVibrancy;
pub(crate) use window::WindowObserver;
pub use window::hide_titlebar_separator;
pub use window::{
    TrafficLights, has_sheet, invalidate_cursor_rects, keep_title_bar_drags, make_invisible,
    modifier_flags, mouse_location, preferred_language, reduce_motion, reduce_transparency,
    show_without_focus, title_bar_double_click, under_cursor,
};
pub use window_menu::add_window_menus;

thread_local! {
    /// 上一次同步原生菜单栏标题时的语言修订号。
    static MENU_LOCALE_REV: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// 记录当前语言修订号，供菜单安装完成时初始化。
pub(super) fn record_menu_locale_rev() {
    MENU_LOCALE_REV.set(plinth_i18n::locale_rev());
}

/// 若界面语言修订号已变化，刷新 macOS 应用菜单、窗口菜单、程序坞菜单和桌面菜单标题。
///
/// 菜单尚未安装时（如测试环境或启动早期）安全返回。只能在主线程调用。
pub(crate) fn refresh_menu_titles() {
    if !desktop_menu::is_installed() {
        return;
    }
    let rev = plinth_i18n::locale_rev();
    if MENU_LOCALE_REV.get() == rev {
        return;
    }
    MENU_LOCALE_REV.set(rev);
    app_menu::refresh_titles();
    window_menu::refresh_titles();
    desktop_menu::refresh_titles();
}

use std::ffi::{CStr, CString, OsStr, c_char};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use block2::RcBlock;
use objc2::ffi;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use plinth_render::Image;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// 返回 `winit` 窗口的内容视图（`NSView`），不是 `AppKit` 窗口时返回 `None`。
fn ns_view(window: &Window) -> Option<&AnyObject> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };

    // SAFETY: 句柄来自仍然存活的 winit 窗口，`ns_view` 指向有效的 NSView；调用方在主线程上调用，
    // 满足 AppKit 的线程要求。返回引用的生命周期与 `window` 相同，winit 窗口存活期间其 NSView
    // 保持有效。
    Some(unsafe { handle.ns_view.cast().as_ref() })
}

/// 返回 `winit` 窗口背后的 `NSWindow`，不是 `AppKit` 窗口时返回 `None`。
fn ns_window(window: &Window) -> Option<&AnyObject> {
    let view = ns_view(window)?;
    // SAFETY: `view` 是主线程上有效的 NSView，`window` 是其公开属性，可能为空，先判空再使用。
    // winit 窗口存活期间其 NSWindow 保持有效，返回引用的生命周期与 `window` 相同。
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        ns_window.as_ref()
    }
}

/// 为 `class` 添加实例方法 `sel`，实现为 `imp`、类型编码为 `types`，返回是否添加成功。
///
/// `class` 自身已有该方法时不修改类并返回 `false`，不替换已有的实现。
///
/// # Safety
///
/// `imp` 必须是由 `extern "C-unwind" fn` 转换来的函数指针，其签名与 `types` 描述的返回值和参数
/// 类型一致；`Imp` 是不带参数类型的函数指针，运行时按该编码传参。
unsafe fn add_raw_method(class: &AnyClass, sel: Sel, imp: Imp, types: &CStr) -> bool {
    let class = (class as *const AnyClass).cast_mut();
    // SAFETY: `class` 是有效的类对象，`types` 是以 NUL 结尾的 C 字符串，借用保证它在调用期间有效；
    // `imp` 的签名由调用方保证与编码一致。
    unsafe { ffi::class_addMethod(class, sel, imp, types.as_ptr()).as_bool() }
}

/// 首个原生窗口创建图层时，`AppKit` 会在主线程枚举 Metal 设备并加载驱动。
/// 在事件循环建好后与启动通知并行进行。只枚举，不选卡，不持有设备或访问窗口。
/// 无法创建线程时仍按原路径由系统初始化，主线程无需等待。
pub(crate) fn prepare_window_graphics() -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("plinth-window-graphics".into())
        .spawn(|| {
            objc2::rc::autoreleasepool(|_| drop(objc2_metal::MTLCopyAllDevices()));
        })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use pasteboard::tests::private_round_trip;
