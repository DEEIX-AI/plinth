//! 桌面、主题工作室、命令行与预览工具共用一份自适应主题目录。

use super::*;
use std::sync::{Arc, LazyLock};

/// 未配置、旧版内置主题和未知 ID 的回退项。
pub const DEFAULT_THEME_ID: &str = "plinth.default";

/// 取默认主题时，无需解析其他内置主题的清单。
pub fn default_theme() -> &'static Arc<Theme> {
    static DEFAULT: LazyLock<Arc<Theme>> = LazyLock::new(|| Arc::new(Theme::default()));
    &DEFAULT
}

/// 第一项始终保留 Plinth 原有的晴昼和夜航配色。
pub fn builtin_themes() -> &'static [Arc<Theme>] {
    static THEMES: LazyLock<Vec<Arc<Theme>>> = LazyLock::new(|| {
        let packages = [
            include_str!("../themes/github.toml"),
            include_str!("../themes/newsprint.toml"),
            include_str!("../themes/pastel.toml"),
            include_str!("../themes/ignorance.toml"),
        ];
        // 每次只构造一个主题。数组 map 会把所有明暗变体同时放在 WebAssembly 栈上。
        let mut themes = Vec::with_capacity(packages.len() + 1);
        themes.push(Arc::clone(default_theme()));
        for source in packages {
            let theme = parse_manifest(source)
                .and_then(resolve_theme)
                .expect("valid embedded theme");
            themes.push(Arc::new(theme));
        }
        themes
    });
    &THEMES
}
