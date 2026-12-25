//! 跨平台拖放传输协议：屏蔽各窗口后端对坐标、批次边界、载荷类型与操作反馈的差异。

use std::path::PathBuf;

/// 拖放期间向系统回报的预期操作效果（映射至 `NSDragOperation` / `DROPEFFECT`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragEffect {
    /// 禁止放置。
    None,
    /// 复制（如拖入目录、终端或插入文本/图片字节）。
    Copy,
    /// 移动（如工作区内文件树拖移）。
    Move,
    /// 插入链接或嵌入图片。
    Link,
    /// 打开 / 新标签页 / 分屏等通用操作。
    Generic,
}

impl DragEffect {
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn kind(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Copy => 1,
            Self::Move => 2,
            Self::Link => 3,
            Self::Generic => 4,
        }
    }
}

/// 跨平台拖放载荷：支持本地文件批次、网页/链接 URL、图片 PNG 字节与纯文本片段。
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(dead_code, reason = "constructed by native macOS/Windows drag bridges")
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DragPayload {
    /// 本地文件或目录路径批次。
    Files(Vec<PathBuf>),
    /// 网页或外部应用拖入的 URL（附带可选标题）。
    Url { url: String, title: Option<String> },
    /// 浏览器/截图工具拖入的 PNG 图片字节（悬停阶段允许 `bytes` 为空以实现零拷贝）。
    ImagePng {
        bytes: Vec<u8>,
        name: Option<String>,
    },
    /// 纯文本片段。
    Text(String),
}

impl DragPayload {
    /// 载荷是否为空（`ImagePng` 在悬停阶段可能尚未读取字节，仍视为非空有效载荷）。
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(dead_code, reason = "used by native drag bridges and tests")
    )]
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Files(paths) => paths.is_empty(),
            Self::Url { url, .. } => url.is_empty(),
            Self::ImagePng { .. } => false,
            Self::Text(text) => text.is_empty(),
        }
    }

    /// 载荷条目数量（用于覆盖层徽章文案）。
    pub(crate) fn item_count(&self) -> usize {
        match self {
            Self::Files(paths) => paths.len(),
            Self::Url { .. } | Self::ImagePng { .. } | Self::Text(_) => 1,
        }
    }

    /// 仅当载荷为本地文件批次时返回路径切片，其余类型返回空切片。
    pub(crate) fn files(&self) -> &[PathBuf] {
        match self {
            Self::Files(paths) => paths.as_slice(),
            Self::Url { .. } | Self::ImagePng { .. } | Self::Text(_) => &[],
        }
    }

    /// 将剪贴板或拖放文本分类为 `Url` 或 `Text`；仅含空白时返回 `None`。
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(dead_code, reason = "used by native drag bridges and tests")
    )]
    pub(crate) fn from_url_or_text(raw: String) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if is_http_url(trimmed) {
            Some(Self::Url {
                url: trimmed.to_owned(),
                title: None,
            })
        } else {
            Some(Self::Text(raw))
        }
    }

    /// 将 URL 与可选标题格式化为 Markdown 链接或裸 URL。
    pub(crate) fn format_markdown_url(url: &str, title: Option<&str>) -> String {
        if let Some(title) = title.map(str::trim).filter(|t| !t.is_empty() && *t != url) {
            let escaped = title.replace('[', "\\[").replace(']', "\\]");
            format!("[{escaped}]({url})")
        } else {
            url.to_owned()
        }
    }
}

#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(dead_code, reason = "used by native drag bridges and tests")
)]
pub(crate) fn is_http_url(text: &str) -> bool {
    !text.contains(char::is_whitespace)
        && (text.starts_with("http://") || text.starts_with("https://"))
}

/// 由平台拖放桥或同帧批聚合适配器送入应用层的统一拖入事件。
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(dead_code, reason = "constructed by native macOS/Windows drag bridges")
)]
#[derive(Debug, Clone)]
pub(crate) enum OsDragEvent {
    /// 拖放载荷进入窗口，坐标为窗口物理或 `AppKit`/`Win32` 逻辑点（由调用方按 `zoom` 换算）。
    Entered {
        pos: (f32, f32),
        payload: DragPayload,
        from_own_window: bool,
    },
    /// 拖放指针在窗口内移动，触发落点与系统光标反馈更新。
    Updated {
        pos: (f32, f32),
        from_own_window: bool,
    },
    /// 拖放离开窗口或被取消。
    Exited,
    /// 在窗口内松手完成拖放，携带完整载荷。
    Dropped {
        pos: (f32, f32),
        payload: DragPayload,
        from_own_window: bool,
    },
}

/// 跨平台原生拖放目标守卫，统一封装 macOS `NSDraggingDestination` 与 Windows `IDropTarget`。
#[cfg(any(target_os = "macos", windows))]
pub(crate) struct OsDragTarget {
    #[cfg(target_os = "macos")]
    inner: crate::macos::DragTarget,
    #[cfg(windows)]
    inner: crate::windows::DragTarget,
}

#[cfg(any(target_os = "macos", windows))]
impl OsDragTarget {
    #[cfg(target_os = "macos")]
    pub(crate) fn macos(inner: crate::macos::DragTarget) -> Self {
        Self { inner }
    }

    #[cfg(windows)]
    pub(crate) fn windows(inner: crate::windows::DragTarget) -> Self {
        Self { inner }
    }

    pub(crate) fn set_effects(&self, default: DragEffect, alt: DragEffect) {
        #[cfg(target_os = "macos")]
        self.inner.set_effects(
            crate::macos::drag_effect_mask(default.kind()),
            crate::macos::drag_effect_mask(alt.kind()),
        );
        #[cfg(windows)]
        self.inner.set_effects(
            crate::windows::drag_effect_mask(default.kind()),
            crate::windows::drag_effect_mask(alt.kind()),
        );
    }

    pub(crate) fn set_blocked(&self, blocked: bool) {
        self.inner.set_blocked(blocked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_url_or_text_classifies_http_urls_and_plain_text() {
        assert_eq!(DragPayload::from_url_or_text("   \n\t".into()), None);
        assert_eq!(
            DragPayload::from_url_or_text(" https://plinth.app/docs \n".into()),
            Some(DragPayload::Url {
                url: "https://plinth.app/docs".into(),
                title: None,
            })
        );
        assert_eq!(
            DragPayload::from_url_or_text("http://example.com two".into()),
            Some(DragPayload::Text("http://example.com two".into()))
        );
        assert_eq!(
            DragPayload::from_url_or_text("hello\nworld".into()),
            Some(DragPayload::Text("hello\nworld".into()))
        );
    }

    #[test]
    fn format_markdown_url_escapes_brackets_and_skips_redundant_title() {
        assert_eq!(
            DragPayload::format_markdown_url("https://a.test", Some("Docs [v2]")),
            "[Docs \\[v2\\]](https://a.test)"
        );
        assert_eq!(
            DragPayload::format_markdown_url("https://a.test", Some("https://a.test")),
            "https://a.test"
        );
        assert_eq!(
            DragPayload::format_markdown_url("https://a.test", Some("  ")),
            "https://a.test"
        );
        assert_eq!(
            DragPayload::format_markdown_url("https://a.test", None),
            "https://a.test"
        );
    }

    #[test]
    fn image_payload_is_non_empty_even_before_reading_bytes() {
        let hover = DragPayload::ImagePng {
            bytes: Vec::new(),
            name: None,
        };
        assert!(!hover.is_empty());
        assert_eq!(hover.item_count(), 1);
        assert!(hover.files().is_empty());
    }
}
