//! macOS 默认文档打开方式的查询与设置（LaunchServices）。

use std::collections::HashMap;
use std::ffi::c_void;

use super::files::{application_display_name, application_path, ns_string, rust_string};
use super::*;

const TAG_CLASS_EXTENSION: &str = "public.filename-extension";
const MARKDOWN_UTI: &str = "net.daringfireball.markdown";
const PDF_UTI: &str = "com.adobe.pdf";
const PLINTH_BUNDLE_ID: &str = "io.github.loosand.plinth";
const LS_ROLES_VIEWER: u32 = 0x0000_0002;
const LS_ROLES_EDITOR: u32 = 0x0000_0004;
const LS_ROLES_ALL: u32 = 0xFFFF_FFFF;

/// 单个文件扩展名在 macOS 上的默认打开应用信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionHandler {
    /// 不含前导点的扩展名（例如 `"md"`、`"pdf"`）。
    pub ext: &'static str,
    /// 当前默认应用是否为 Plinth。
    pub is_plinth: bool,
    /// 当前默认应用的本地化显示名称；未设置或无法解析时为 `None`。
    pub app_name: Option<String>,
}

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
    #[cfg_attr(test, allow(dead_code))]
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

/// 按扩展名获取用于查询/注册的 UTI，常见类型提供回退值。
fn uti_for_extension(ext: &str) -> Option<String> {
    preferred_uti_for_extension(ext)
        .filter(|s| !s.is_empty())
        .or_else(|| match ext {
            "md" | "markdown" => Some(MARKDOWN_UTI.to_owned()),
            "pdf" => Some(PDF_UTI.to_owned()),
            _ => None,
        })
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

/// 查询指定扩展名当前默认的 Bundle ID（PDF 优先查 Viewer 角色，其余优先查 Editor 角色）。
fn handler_bundle_id_for_extension(ext: &str, uti: &str) -> Option<String> {
    if ext == "pdf" {
        default_role_handler(uti, LS_ROLES_VIEWER)
            .or_else(|| default_role_handler(uti, LS_ROLES_ALL))
            .or_else(|| default_role_handler(uti, LS_ROLES_EDITOR))
    } else {
        default_role_handler(uti, LS_ROLES_EDITOR)
            .or_else(|| default_role_handler(uti, LS_ROLES_ALL))
    }
}

/// 当 `NSWorkspace` 无法解析显示名时，从 Bundle ID 末段推导一个可读名称。
fn fallback_app_name(bundle_id: &str) -> Option<String> {
    let last = bundle_id.rsplit('.').next()?.trim();
    (!last.is_empty()).then(|| last.to_owned())
}

/// 批量查询多个扩展名的默认打开应用，返回 `(是否检测到 Plinth.app, 各扩展名状态)`。
pub fn query_default_apps(exts: &[&'static str]) -> (bool, Vec<ExtensionHandler>) {
    let plinth_id = plinth_bundle_id();
    let available = plinth_id.is_some();
    let mut name_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut results = Vec::with_capacity(exts.len());

    for &ext in exts {
        let handler =
            uti_for_extension(ext).and_then(|uti| handler_bundle_id_for_extension(ext, &uti));
        let is_plinth = plinth_id
            .as_deref()
            .zip(handler.as_deref())
            .is_some_and(|(ours, cur)| cur.eq_ignore_ascii_case(ours));
        let app_name = if is_plinth {
            Some("Plinth".to_owned())
        } else if let Some(bundle_id) = handler {
            let key = bundle_id.to_ascii_lowercase();
            name_cache
                .entry(key)
                .or_insert_with(|| {
                    application_display_name(&bundle_id).or_else(|| fallback_app_name(&bundle_id))
                })
                .clone()
        } else {
            None
        };
        results.push(ExtensionHandler {
            ext,
            is_plinth,
            app_name,
        });
    }

    (available, results)
}

/// 将 Plinth 设为指定扩展名列表的默认打开方式。
///
/// # Errors
///
/// 找不到已安装的 `Plinth.app`，或 `LaunchServices` 返回非零 `OSStatus` 时返回错误原因。
#[cfg_attr(test, allow(dead_code))]
pub fn set_default_app_for_extensions(exts: &[&str]) -> Result<(), String> {
    let bundle_id = plinth_bundle_id().ok_or_else(|| "Plinth.app not found".to_owned())?;
    let ns_bundle_id =
        ns_string(&bundle_id).ok_or_else(|| "invalid bundle identifier".to_owned())?;

    let mut utis = Vec::new();
    let mut push_unique = |uti: String| {
        if !uti.is_empty() && !utis.contains(&uti) {
            utis.push(uti);
        }
    };
    for &ext in exts {
        if matches!(ext, "md" | "markdown") {
            push_unique(MARKDOWN_UTI.to_owned());
        } else if ext == "pdf" {
            push_unique(PDF_UTI.to_owned());
        }
        if let Some(uti) = preferred_uti_for_extension(ext) {
            push_unique(uti);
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

/// 查询当前系统中 Plinth 作为默认 `.md` 文档打开方式的状态。
#[cfg_attr(test, allow(dead_code))]
pub fn default_markdown_status() -> DefaultMarkdownStatus {
    let (available, items) = query_default_apps(&["md"]);
    if !available {
        DefaultMarkdownStatus::Unavailable
    } else if items.first().is_some_and(|item| item.is_plinth) {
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
#[cfg_attr(test, allow(dead_code))]
pub fn set_default_markdown_app() -> Result<(), String> {
    set_default_app_for_extensions(&["md", "markdown"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_pdf_uti_and_queries_txt_without_mutating_launch_services() {
        let uti = uti_for_extension("pdf");
        assert_eq!(uti.as_deref(), Some(PDF_UTI));

        let (_, results) = query_default_apps(&["txt"]);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].ext, "txt");
        assert!(
            results[0].app_name.is_some(),
            "expected a default handler name for .txt on macOS"
        );
    }
}
