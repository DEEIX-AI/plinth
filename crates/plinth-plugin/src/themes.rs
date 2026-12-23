//! 将插件 JSONC 配色映射到 Plinth 的基础色，由宿主统一推导交互和文档颜色。
use plinth_config::{Json, plugin::Plugin};
use plinth_theme::{Palette, Rgba, Scheme, Theme};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
fn parse_color(text: &str) -> Option<Rgba> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let hex = u32::from_str_radix(digits, 16).ok()?;
    let rgba = match digits.len() {
        3 | 4 => {
            let v = if digits.len() == 3 {
                (hex << 4) | 0xf
            } else {
                hex
            };
            let c = |shift: u32| ((v >> shift) & 0xf) * 17;
            (c(12) << 24) | (c(8) << 16) | (c(4) << 8) | c(0)
        }
        6 => (hex << 8) | 0xff,
        8 => hex,
        _ => return None,
    };
    Some(Rgba::hex(rgba >> 8).alpha((rgba & 0xff) as f32 / 255.0))
}

pub(super) fn load(
    root: &Path,
    manifest: &Plugin,
    warnings: &mut Vec<String>,
) -> Result<(Vec<Theme>, BTreeMap<String, PathBuf>), String> {
    let mut themes = Vec::new();
    let mut theme_sources = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for relative in &manifest.themes {
        let path = relative.to_str().ok_or("invalid theme path")?;
        if !seen.insert(relative) {
            continue;
        }
        let mut toml_source = None;
        let mut theme = if relative.extension().is_some_and(|ext| ext == "toml") {
            let file_path = plinth_ext::validate::resolve_safe_file(root, path)?;
            let (loaded, diagnostics) = plinth_theme::load_file_in_dir(&file_path, root);
            warnings.extend(
                diagnostics
                    .warnings
                    .into_iter()
                    .map(|warning| format!("{path}: {warning}")),
            );
            toml_source = Some(file_path);
            loaded.ok_or_else(|| format!("{path}: {}", diagnostics.errors.join("; ")))?
        } else {
            let source = super::text(root, path, super::MANIFEST_MAX_BYTES)?;
            let (json, _) = Json::parse_jsonc(&source)
                .filter(|(j, _)| j.as_object().is_some())
                .ok_or_else(|| format!("{path}: expected theme object"))?;
            let base = json.get("base").and_then(Json::as_str).unwrap_or_default();
            let dark = json.get("dark").and_then(Json::as_bool).unwrap_or_else(|| {
                matches!(base, "winc-night" | "dark") || base.ends_with("-dark")
            });
            if !matches!(base, "" | "winc-day" | "winc-night") {
                warnings.push(format!(
                    "{path}: {base} → Plinth {}",
                    if dark { "Night" } else { "Day" }
                ));
            }
            let mut colors = BTreeMap::new();
            let mut insert = |key: String, v: &Json| {
                if let Some(c) = v.as_str().and_then(parse_color) {
                    colors.insert(key, c);
                } else {
                    warnings.push(format!("{path}: invalid color {key}"));
                }
            };
            if let Some(value) = json.get("colors") {
                for (k, v) in value
                    .as_object()
                    .ok_or_else(|| format!("{path}: expected colors object"))?
                {
                    if let Some(group) = v.as_object() {
                        for (sub, value) in group {
                            insert(format!("{k}.{sub}"), value);
                        }
                    } else {
                        insert(k.clone(), v);
                    }
                }
            }
            let (palette, unknown) = Palette::from_token_colors(
                dark,
                json.get("tintedTab").and_then(Json::as_bool),
                colors.iter().map(|(k, v)| (k.as_str(), *v)),
            );
            warnings.extend(
                unknown
                    .into_iter()
                    .map(|key| format!("{path}: unsupported color {key}")),
            );
            let mut theme = Theme::default();
            theme.meta.name = json
                .get("name")
                .and_then(Json::as_str)
                .filter(|s| {
                    !s.trim().is_empty() && s.chars().count() <= 80 && !s.contains(char::is_control)
                })
                .unwrap_or(&manifest.name)
                .to_owned();
            theme.meta.version = manifest.version.clone();
            theme.meta.author = None;
            if dark {
                theme.meta.scheme = Scheme::Dark;
                theme.light = None;
                theme.dark.as_mut().unwrap().palette = palette;
            } else {
                theme.meta.scheme = Scheme::Light;
                theme.dark = None;
                theme.light.as_mut().unwrap().palette = palette;
            }
            theme
        };
        // 主题标识仅随插件 ID 与清单相对路径变化，改名、换色和移动安装目录不影响选择。
        let hash = Sha256::digest(format!("{}\0{}", manifest.id, path.replace('\\', "/")));
        theme.meta.id = format!("plugin.{}", &format!("{hash:x}")[..32]);
        if let Some(file_path) = toml_source {
            theme_sources.insert(theme.meta.id.clone(), file_path);
        }
        themes.push(theme);
    }
    Ok((themes, theme_sources))
}

pub(super) fn load_overlays(
    root: &Path,
    manifest: &Plugin,
) -> Result<Vec<plinth_theme::StyleOverlay>, String> {
    let mut overlays = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for relative in &manifest.style_overlays {
        let path = relative.to_str().ok_or("invalid style overlay path")?;
        if !seen.insert(relative) {
            continue;
        }
        let source = super::text(root, path, super::MANIFEST_MAX_BYTES)?;
        let overlay =
            plinth_theme::parse_style_overlay(&source).map_err(|e| format!("{path}: {e}"))?;
        overlays.push(overlay);
    }
    Ok(overlays)
}
