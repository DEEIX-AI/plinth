//! 扩展注册表与 L0 声明式扩展能力加载（仅在启用实验性扩展开关时生效）。

pub(crate) mod registry;

pub(crate) use registry::ExtensionRegistry;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use registry::Tier;

/// The default build keeps extensions hidden. Only the full experimental host can execute commands.
pub(crate) const AVAILABLE: bool = cfg!(all(
    feature = "resource-extensions",
    not(target_arch = "wasm32")
));
pub(crate) const RESOURCES_ONLY: bool = !cfg!(feature = "experimental-modules");
