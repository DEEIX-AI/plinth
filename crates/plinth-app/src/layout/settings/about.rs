//! 「关于」页的几何与内容：产品信息、版本号与各链接。

use plinth_i18n::t;

use super::Setting;
use crate::layout::SETTINGS_GLYPH_PAD;
use plinth_render::Rect;

/// 链接文字与其后外链箭头之间的距离，加上箭头的宽度（逻辑像素）。
pub const LINK_ICON_W: f32 = 6.0 + 9.0;

/// 产品名称，与 README 的标题和 macOS 应用包的显示名一致：显示在「关于」页顶部、开始页，
/// 以及没有打开目录时的窗口标题中。命令行命令仍是小写的 `plinth`。
pub const PRODUCT_NAME: &str = "Plinth";

/// 返回「关于」页中链接的显示名（如「github.com/DEEIX-AI/plinth」）；不是链接时返回 `None`。
///
/// 官网、仓库和许可证取自 `Cargo.toml` 的 `homepage`、`repository` 和 `license`；更新日志在
/// 应用内打开，显示「查看」。
pub fn about_value(setting: Setting) -> Option<String> {
    let text = match setting {
        Setting::Version => return Some(version_label()),
        Setting::ReleaseNotes => return Some(t!("settings-release-notes-view").to_owned()),
        Setting::AgentInstallGuide => return Some("docs/AGENT_INSTALL.md".to_owned()),
        Setting::Website => env!("CARGO_PKG_HOMEPAGE"),
        Setting::Repository => env!("CARGO_PKG_REPOSITORY"),
        Setting::License => env!("CARGO_PKG_LICENSE"),
        Setting::TypingSoundWeb => return Some("mechvibes.com".to_owned()),
        _ => return None,
    };
    let text = text.trim_start_matches("https://");
    Some(text.strip_prefix("github.com/").unwrap_or(text).to_owned())
}

/// 返回「关于」页中链接的地址；不是链接时返回 `None`。许可证链接到仓库中的许可证全文。
pub fn about_link(setting: Setting) -> Option<String> {
    let repository = env!("CARGO_PKG_REPOSITORY");
    Some(match setting {
        Setting::Website => env!("CARGO_PKG_HOMEPAGE").to_owned(),
        Setting::Repository => repository.to_owned(),
        Setting::License => format!("{repository}/blob/HEAD/LICENSE"),
        Setting::AgentInstallGuide => format!("{repository}/blob/HEAD/docs/AGENT_INSTALL.md"),
        Setting::TypingSoundWeb => crate::audio::marketplace::MECHVIBES_HUB_URL.to_owned(),
        _ => return None,
    })
}

/// 返回链接实际占的区域：右缘与控件 `control` 对齐，宽为内容宽 `content` 加左右内边距，不超过
/// 控件；悬停底色和点击范围都取这一块。
pub fn value_area(control: Rect, content: f32) -> Rect {
    let w = (content + 10.0 + SETTINGS_GLYPH_PAD).min(control.w);
    Rect::new(control.right() - w, control.y, w, control.h)
}

/// 「关于」页的版本号：版本和处理器架构，例如「0.1.368 (arm64)」。
pub fn version_label() -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    format!("{} ({arch})", plinth_version::VERSION)
}
