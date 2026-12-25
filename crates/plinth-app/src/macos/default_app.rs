//! macOS 默认 Markdown 文档打开方式的查询与设置（LaunchServices）。

use std::ffi::c_void;

use super::files::{application_path, ns_string, rust_string};
use super::*;

const TAG_CLASS_EXTENSION: &str = "public.filename-extension";
const MARKDOWN_UTI: &str = "net.daringfireball.markdown";
const PLINTH_BUNDLE_ID: &str = "io.github.loosand.plinth";
const LS_ROLES_EDITOR: u32 = 0x0000_0004;
const LS_ROLES_ALL: u32 = 0xFFFF_FFFF;

/// macOS 默认 `.md` 打开方式的当前状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultMarkdownStatus {
    /// Plinth 已是系统默认的 `.md` 打开方式。
    Default,
    /// 已找到 `.app` 包（当前包或已安装的 `Plinth.app`），可设为默认打开方式。
    #[default]
    Available,
    /// 未检测到 `.app` 包（例如开发二进制运行且「应用程序」中未安装 `Plinth.app`）。
    Unavailable,
}

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn UTTypeCreatePreferredIdentifierForTag(
        in_tag_class: *const c_void,
        in_tag: *const c_void,
        in_conforming_to_uti: *const c_void,
    ) -> *mut AnyObject;
    fn LSCopyDefaultRoleHandlerForContentType(
        in_content_type: *const c_void,
        in_role: u32,
    ) -> *mut AnyObject;
    #[cfg_attr(test, allow(dead_code, reason = "called only in non-test builds"))]
    fn LSSetDefaultRoleHandlerForContentType(
        in_content_type: *const c_void,
        in_role: u32,
        in_handler_bundle_id: *const c_void,
    ) -> i32;
}

/// 返回可用于注册默认打开方式的应用 Bundle ID；找不到 `.app` 包时返回 `None`。
fn plinth_bundle_id() -> Option<String> {
    // SAFETY: `NSBundle.mainBundle`、`bundlePath` 与 `bundleIdentifier` 均为 AppKit/Foundation
    // 公开 API，返回值由主程序包持有，此处通过 `rust_string` 立即拷贝为 Rust 字符串。
    let main_id = unsafe {
        let main: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        main.as_ref().and_then(|main| {
            let path: *mut AnyObject = msg_send![main, bundlePath];
            let path = path.as_ref().and_then(|s| rust_string(s))?;
            let is_app = Path::new(&path).extension().is_some_and(|ext| ext == "app");
            if !is_app {
                return None;
            }
            let id: *mut AnyObject = msg_send![main, bundleIdentifier];
            id.as_ref().and_then(|s| rust_string(s))
        })
    };
    if main_id.is_some() {
        return main_id;
    }
    application_path(PLINTH_BUNDLE_ID).map(|_| PLINTH_BUNDLE_ID.to_owned())
}

/// 按扩展名查询系统首选 UTI（例如 `"md"` -> `"net.daringfireball.markdown"`）。
pub(crate) fn preferred_uti_for_extension(ext: &str) -> Option<String> {
    let tag_class = ns_string(TAG_CLASS_EXTENSION)?;
    let tag = ns_string(ext)?;
    // SAFETY: `UTTypeCreatePreferredIdentifierForTag` 接收有效的 `CFStringRef`（与 `NSString`
    // 免费桥接），第三个参数允许为空；返回的 +1 `CFStringRef` 立即交由 `Retained::from_raw` 管理，
    // 并在有效期内通过 `rust_string` 拷贝。
    unsafe {
        let raw = UTTypeCreatePreferredIdentifierForTag(
            Retained::as_ptr(&tag_class).cast(),
            Retained::as_ptr(&tag).cast(),
            std::ptr::null(),
        );
        let retained = Retained::from_raw(raw)?;
        rust_string(&retained)
    }
}

/// 查询指定 UTI 和角色的默认处理应用 Bundle ID。
fn default_role_handler(uti: &str, role: u32) -> Option<String> {
    let uti = ns_string(uti)?;
    // SAFETY: `LSCopyDefaultRoleHandlerForContentType` 接收有效的 `CFStringRef`，返回的 +1
    // `CFStringRef`（或空指针）交由 `Retained::from_raw` 管理并立即拷贝。
    unsafe {
        let raw = LSCopyDefaultRoleHandlerForContentType(Retained::as_ptr(&uti).cast(), role);
        let retained = Retained::from_raw(raw)?;
        rust_string(&retained)
    }
}

/// 查询当前系统中 Plinth 作为默认 `.md` 文档打开方式的状态。
pub fn default_markdown_status() -> DefaultMarkdownStatus {
    let Some(bundle_id) = plinth_bundle_id() else {
        return DefaultMarkdownStatus::Unavailable;
    };
    let uti = preferred_uti_for_extension("md").unwrap_or_else(|| MARKDOWN_UTI.to_owned());
    let current = default_role_handler(&uti, LS_ROLES_EDITOR)
        .or_else(|| default_role_handler(&uti, LS_ROLES_ALL));
    if current.is_some_and(|id| id.eq_ignore_ascii_case(&bundle_id)) {
        DefaultMarkdownStatus::Default
    } else {
        DefaultMarkdownStatus::Available
    }
}

/// 将 Plinth 设为 `.md` 与 `.markdown` 文档的默认打开方式。
///
/// # Errors
///
/// 找不到已安装的 `Plinth.app`，或 `LaunchServices` 返回非零 `OSStatus` 时返回错误原因。
#[cfg_attr(test, allow(dead_code, reason = "called only in non-test builds"))]
pub fn set_default_markdown_app() -> Result<(), String> {
    let bundle_id = plinth_bundle_id().ok_or_else(|| "Plinth.app not found".to_owned())?;
    let ns_bundle_id =
        ns_string(&bundle_id).ok_or_else(|| "invalid bundle identifier".to_owned())?;

    let mut utis = vec![MARKDOWN_UTI.to_owned()];
    for ext in ["md", "markdown"] {
        if let Some(uti) = preferred_uti_for_extension(ext)
            && !uti.is_empty()
            && !utis.contains(&uti)
        {
            utis.push(uti);
        }
    }

    for uti in utis {
        let Some(ns_uti) = ns_string(&uti) else {
            continue;
        };
        // SAFETY: `LSSetDefaultRoleHandlerForContentType` 接收两个有效的 `CFStringRef`（通过
        // `NSString` 免费桥接传入）及角色掩码，同步返回 `OSStatus`。
        let status = unsafe {
            LSSetDefaultRoleHandlerForContentType(
                Retained::as_ptr(&ns_uti).cast(),
                LS_ROLES_ALL,
                Retained::as_ptr(&ns_bundle_id).cast(),
            )
        };
        if status != 0 {
            return Err(format!("OSStatus {status}"));
        }
    }
    Ok(())
}
