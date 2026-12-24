//! 按类型缓存 macOS 系统文件图标。远端路径、未保存文稿和本地文件使用同一个查询，系统只收到扩展名。

use std::borrow::Cow;
#[cfg(target_os = "macos")]
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::rc::Rc;

use plinth_preview::image::Pixels;

#[cfg(target_os = "macos")]
use super::{IconTarget, Provider};

/// 目录使用扩展名中不可能出现的键；空串代表没有扩展名的普通文件。
const FOLDER: &str = "/";
const CAPACITY: usize = 128;

#[cfg_attr(
    not(any(target_os = "macos", test)),
    allow(dead_code, reason = "called only on macOS or in test builds")
)]
fn key(name: Option<&str>) -> Cow<'_, str> {
    let Some(name) = name else {
        return Cow::Borrowed(FOLDER);
    };
    let ext = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .filter(|s| {
            s.len() <= 32
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-+_".contains(&b))
        })
        .unwrap_or_default();
    if ext.bytes().any(|c| c.is_ascii_uppercase()) {
        Cow::Owned(ext.to_ascii_lowercase())
    } else {
        Cow::Borrowed(ext)
    }
}

#[derive(Default)]
struct Entries {
    icons: HashMap<String, Option<Rc<Pixels>>>,
    order: VecDeque<String>,
}

impl Entries {
    fn insert(&mut self, key: String, icon: Option<Rc<Pixels>>) {
        if self.icons.len() == CAPACITY
            && let Some(first) = self.order.pop_front()
        {
            self.icons.remove(&first);
        }
        self.order.push_back(key.clone());
        self.icons.insert(key, icon);
    }
}

/// 窗口关闭时释放位图。找不到图标时同样记住结果，避免每一帧都重新查询。
#[cfg(target_os = "macos")]
pub(in crate::app) struct SystemIcons {
    entries: RefCell<Entries>,
}

#[cfg(target_os = "macos")]
impl SystemIcons {
    pub(in crate::app) fn new() -> Self {
        Self {
            entries: RefCell::default(),
        }
    }
}

#[cfg(target_os = "macos")]
impl Provider for SystemIcons {
    fn lookup(&self, target: IconTarget<'_>, _dark: bool) -> Option<Rc<Pixels>> {
        let key = key(match target {
            IconTarget::File(name) => Some(name),
            IconTarget::Folder { .. } => None,
        });
        if let Some(icon) = self.entries.borrow().icons.get(key.as_ref()) {
            return icon.clone();
        }
        let icon = objc2::MainThreadMarker::new()
            .and_then(|_| crate::macos::file_icon((key != FOLDER).then_some(&key)))
            .map(Rc::new);
        self.entries
            .borrow_mut()
            .insert(key.into_owned(), icon.clone());
        icon
    }
}

/// 系统位图使用预乘 alpha，渲染器使用非预乘的 RGBA8。
#[cfg(any(target_os = "macos", test))]
pub(crate) fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(pixel[3]);
        if a != 0 && a != 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_independent_of_location_and_sanitized() {
        assert_eq!(key(None), FOLDER);
        assert_eq!(key(Some("/notes/README.MD")), "md");
        assert_eq!(key(Some("另一个文件.md")), "md");
        assert_eq!(key(Some(".env")), "");
        assert_eq!(key(Some("无后缀")), "");
        assert_eq!(key(Some("bad.ext\\name")), "");
    }

    #[test]
    fn negative_cache_is_bounded() {
        let mut entries = Entries::default();
        for n in 0..=CAPACITY {
            entries.insert(n.to_string(), None);
        }
        assert_eq!(entries.icons.len(), CAPACITY);
        assert!(!entries.icons.contains_key("0"));
        assert!(matches!(entries.icons.get("1"), Some(None)));
    }

    #[test]
    fn translucent_edges_keep_the_original_color() {
        let mut rgba = [128, 64, 32, 128, 18, 80, 90, 255, 0, 0, 0, 0];
        unpremultiply(&mut rgba);
        assert_eq!(rgba, [255, 128, 64, 128, 18, 80, 90, 255, 0, 0, 0, 0]);
    }
}
