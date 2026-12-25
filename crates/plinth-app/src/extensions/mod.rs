//! 扩展注册表与资源包加载（主题、样式覆盖层、文件图标主题、界面语言包）。

pub(crate) mod registry;

pub(crate) use registry::ExtensionRegistry;

/// 桌面端启用 `resource-extensions` 特性后支持资源扩展。
pub(crate) const AVAILABLE: bool = cfg!(all(
    feature = "resource-extensions",
    not(target_arch = "wasm32")
));
