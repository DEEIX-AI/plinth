//! 扩展注册表、资源包与写作模板。

pub(crate) mod registry;

pub(crate) use registry::{ExtensionRegistry, PluginPanel, PluginTemplate};

/// 桌面端启用 `resource-extensions` 特性后支持资源扩展。
pub(crate) const AVAILABLE: bool = cfg!(all(
    feature = "resource-extensions",
    not(target_arch = "wasm32")
));
