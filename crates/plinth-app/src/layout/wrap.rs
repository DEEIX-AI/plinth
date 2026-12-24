//! 按宽度折行与截短：对话框、提示、提交信息和设置说明共用。

#[allow(
    unused_imports,
    reason = "re-exports shared types to layout submodules"
)]
pub(crate) use plinth_cpui::fit_text;
pub use plinth_cpui::wrap_text;
