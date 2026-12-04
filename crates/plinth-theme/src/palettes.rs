//! 内置主题目录：浅色与深色各保留三套精选 Plinth 配色。

use super::*;

/// 一个可以选的主题：配置文件中的 id 与对应的配色。
///
/// `id` 是配置文件中的稳定标识，改名时保持不变；配色由本项目定义，并按需要的对比度调整过。
pub struct ThemeEntry {
    /// 配置文件中的主题 id（如 `plinth-night`）。
    pub id: &'static str,
    /// 带官方命名空间的配置标识。
    pub canonical_id: &'static str,
    /// 主题的展示名称。
    pub name: &'static str,
    /// 主题的配色。
    pub palette: &'static Palette,
}

const fn entry(
    id: &'static str,
    canonical_id: &'static str,
    name: &'static str,
    palette: &'static Palette,
) -> ThemeEntry {
    ThemeEntry {
        id,
        canonical_id,
        name,
        palette,
    }
}

/// 可选的浅色主题，第一个是默认的：晴昼、宣纸、晨雾。
pub static LIGHT_THEMES: [ThemeEntry; 3] = [
    entry("plinth-day", "plinth.day", "Plinth Day", &PLINTH_DAY),
    entry(
        "plinth-paper",
        "plinth.paper",
        "Plinth Paper",
        &PLINTH_PAPER,
    ),
    entry("plinth-mist", "plinth.mist", "Plinth Mist", &PLINTH_MIST),
];

/// 可选的深色主题，第一个是默认的：夜航、远山、墨砚。
pub static DARK_THEMES: [ThemeEntry; 3] = [
    entry(
        "plinth-night",
        "plinth.night",
        "Plinth Night",
        &PLINTH_NIGHT,
    ),
    entry(
        "plinth-slate",
        "plinth.slate",
        "Plinth Slate",
        &PLINTH_SLATE,
    ),
    entry("plinth-ink", "plinth.ink", "Plinth Ink", &PLINTH_INK),
];

/// 深色（`dark`）或浅色主题的列表。
pub fn themes(dark: bool) -> &'static [ThemeEntry] {
    if dark { &DARK_THEMES } else { &LIGHT_THEMES }
}

/// 名为 `id` 的深色（`dark`）或浅色主题在列表里的位置；没写或不认识时是默认的（0）。
pub fn theme_index(dark: bool, id: Option<&str>) -> usize {
    let Some(id) = id else {
        return 0;
    };
    if let Some(index) = themes(dark)
        .iter()
        .position(|t| t.id == id || t.canonical_id == id)
    {
        return index;
    }
    match (dark, id) {
        (false, "plinth.plinth-paper" | "paper") => 1,
        (false, "mist" | "vermilion" | "plinth.vermilion") => 2,
        (true, "dusk" | "plinth.dusk") => 1,
        (true, "ink" | "ember" | "plinth.ember") => 2,
        _ => 0,
    }
}
