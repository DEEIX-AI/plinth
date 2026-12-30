//! 文件安全检查与对比度诊断。

use std::path::{Component, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::{fs, io::Read, path::Path};

use serde::Serialize;

use crate::{Rgba, Theme, ThemeVariant};

/// 一项渲染颜色组合的实测对比度。
#[derive(Debug, Serialize)]
pub struct ContrastRatio {
    /// 明暗变体。
    pub variant: &'static str,
    /// 检查的颜色组合。
    pub pair: String,
    /// 实测比率。
    pub ratio: f32,
    /// 最低可接受比率。
    pub minimum: f32,
}

/// 目录与渲染属性的校验报告。
#[derive(Debug, Default, Serialize)]
pub struct Diagnostics {
    /// 阻止加载或安装的错误。
    pub errors: Vec<String>,
    /// 不影响加载的改进建议。
    pub warnings: Vec<String>,
    /// 各项对比度及其要求。
    pub contrast_ratios: Vec<ContrastRatio>,
}

impl Diagnostics {
    /// 是否无阻止加载的错误。
    pub fn passed(&self) -> bool {
        self.errors.is_empty()
    }
}

pub(crate) fn font_relative(src: &str) -> Result<PathBuf, String> {
    let path = relative(src)?;
    let valid_ext = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["ttf", "otf", "ttc"]
            .iter()
            .any(|ext| e.eq_ignore_ascii_case(ext))
    });
    if !valid_ext {
        return Err(format!("{src}: expected .ttf, .otf or .ttc"));
    }
    Ok(path)
}

pub(crate) fn image_relative(src: &str) -> Result<PathBuf, String> {
    let path = relative(src)?;
    let valid_ext = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["png", "jpg", "jpeg", "webp"]
            .iter()
            .any(|ext| e.eq_ignore_ascii_case(ext))
    });
    if !valid_ext {
        return Err(format!("{src}: expected .png, .jpg, .jpeg or .webp"));
    }
    Ok(path)
}

fn relative(src: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(src);
    if src.is_empty()
        || src.contains(['\\', ':', '\0'])
        || src.split('/').any(|s| matches!(s, "" | "." | ".."))
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(format!("{src}: expected a safe package-relative path"));
    }
    Ok(path)
}

/// 检查两个变体的可读性。背景色依照渲染顺序合成到窗口底色上。
pub fn validate(theme: &Theme) -> Diagnostics {
    let mut result = Diagnostics::default();
    for (name, variant) in [("light", &theme.light), ("dark", &theme.dark)] {
        if let Some(variant) = variant {
            validate_variant(&mut result, name, variant, &theme.layout);
        }
    }
    for c in &theme.options.colorways {
        for (name, variant) in [("light", &c.light), ("dark", &c.dark)] {
            if let Some(variant) = variant {
                let mut report = Diagnostics::default();
                validate_variant(&mut report, name, variant, &theme.layout);
                let prefix = |s: String| format!("colorways.{}.{s}", c.label.id);
                result.errors.extend(report.errors.into_iter().map(prefix));
                result
                    .warnings
                    .extend(report.warnings.into_iter().map(prefix));
                for mut ratio in report.contrast_ratios {
                    ratio.pair = prefix(ratio.pair);
                    result.contrast_ratios.push(ratio);
                }
            }
        }
    }
    if theme
        .meta
        .description
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
    {
        result
            .warnings
            .push("description: add a short description".to_owned());
    }
    result
}

fn validate_variant(
    d: &mut Diagnostics,
    name: &'static str,
    variant: &ThemeVariant,
    layout: &crate::ThemeLayout,
) {
    let p = &variant.palette;
    let canvas = if p.dark { crate::BLACK } else { crate::WHITE };
    let frame = p.frame_bg.over(canvas);
    let editor = p.editor_bg.over(frame);
    let sidebar = p.sidebar_bg.over(frame);
    let group = p.group_bg.over(editor);
    let status_bar = p.status_bar_bg.over(frame);
    let ratio = |fg: Rgba, bg: Rgba| fg.over(bg).contrast(bg);
    let mut audit = |pair: &str, fg: Rgba, bg: Rgba, minimum: f32, blocking: bool| {
        let ratio = ratio(fg, bg);
        if ratio < minimum {
            let issues = if blocking {
                &mut d.errors
            } else {
                &mut d.warnings
            };
            issues.push(format!(
                "{name}.{pair}: contrast {ratio:.3}:1 < {minimum}:1"
            ));
        }
        d.contrast_ratios.push(ContrastRatio {
            variant: name,
            pair: pair.to_owned(),
            ratio,
            minimum,
        });
    };
    let mut check = |pair: &str, fg, bg, min| audit(pair, fg, bg, min, true);
    check("text/editor_bg", p.text, editor, 4.5);
    check("text_muted/editor_bg", p.text_muted, editor, 4.5);
    check("text/group_bg", p.text, group, 4.5);
    check("text_muted/group_bg", p.text_muted, group, 3.5);
    check("text/status_bar_bg", p.text, status_bar, 4.5);
    check(
        "link/editor_bg",
        variant.colors.link.unwrap_or(p.accent),
        editor,
        4.5,
    );
    check(
        "text_on_accent/accent_fill",
        p.text_on_accent,
        p.accent_fill.over(editor),
        4.5,
    );
    check("text/selection", p.text, p.selection.over(editor), 3.0);
    check("text/sidebar_bg", p.text, sidebar, 4.5);
    for (i, &fg) in p.ansi.iter().enumerate() {
        if i != if p.dark { 0 } else { 15 } {
            check(&format!("ansi[{i}]/editor_bg"), fg, editor, 3.0);
        }
    }
    let ui = p.control_colors(editor);
    let nav = variant.workspace_colors(layout, p);
    let side = if variant.use_sidebar_bg {
        sidebar
    } else {
        p.writing_shell_bg().over(frame)
    };
    let mut state = |role: &str, key: &str, colors: crate::ColorPair, surface: Rgba| {
        check(
            &format!("{role}.{key}"),
            colors.foreground,
            colors.background.over(surface),
            crate::CONTROL_CONTRAST,
        );
    };
    for (role, colors, surface) in [
        ("button.primary", ui.primary, editor),
        ("button.secondary", ui.secondary, editor),
        ("button.ghost", ui.ghost, editor),
        ("button.danger", ui.danger, editor),
        ("button.toggle", ui.toggle, editor),
        ("sidebar.search", nav.search, side),
    ] {
        state(role, "normal", colors.normal, surface);
        state(role, "hover", colors.hover, surface);
        state(role, "pressed", colors.pressed, surface);
    }
    state("window.close", "hover", ui.window_close, editor);
    for (role, colors, surface) in [
        ("tab", ui.tab, editor),
        ("tab.outer", p.tab_colors(side), side),
        ("sidebar.row", nav.row, side),
    ] {
        state(role, "normal", colors.normal, surface);
        state(role, "hover", colors.hover, surface);
        state(role, "selected", colors.selected, surface);
        state(
            role,
            "action.hover",
            colors.hover_action,
            colors.hover.background.over(surface),
        );
        state(
            role,
            "selected_action.hover",
            colors.selected_action,
            colors.selected.background.over(surface),
        );
    }
    // Keep the original nine blocking checks. An explicit override of a derived
    // token or a custom code surface can add advice, never a new load failure.
    for field in crate::SyntaxField::ALL {
        let key = crate::SYNTAX_KEYS[field as usize];
        let explicit = variant
            .syntax_overrides
            .style(field as usize)
            .color
            .is_some();
        if !field.is_base() && !explicit {
            continue;
        }
        let foreground = field.color(p, &variant.syntax_overrides);
        let minimum = if key == "comment" { 3.5 } else { 4.5 };
        audit(
            &format!("syntax.{key}/editor_bg"),
            foreground,
            editor,
            minimum,
            field.is_base(),
        );
        if let Some(bg) = variant.colors.code_bg.map(|bg| bg.over(editor))
            && bg != editor
        {
            audit(
                &format!("syntax.{key}/code_block.bg"),
                foreground,
                bg,
                minimum,
                false,
            );
        }
    }
    let body = ratio(p.text, editor);
    if (4.5..7.0).contains(&body) {
        d.warnings.push(format!(
            "{name}.text/editor_bg: {body:.2}:1; aim for at least 7:1 for long-form reading"
        ));
    }
    let brightness = editor.luminance();
    if p.dark
        && brightness <= 0.005
        && layout.surface_pattern != Some(crate::SurfacePattern::Scanlines)
    {
        d.warnings
            .push(format!("{name}.editor_bg: near pure black or white"));
    }
    let mut check_soft = |pair: &str, fg: Rgba, bg: Rgba| {
        let r = ratio(fg, bg);
        if r < 3.0 {
            d.errors
                .push(format!("{name}.{pair}: contrast {r:.3}:1 < 3.0:1"));
        } else if r < 4.5 {
            d.warnings.push(format!(
                "{name}.{pair}: contrast {r:.2}:1; aim for at least 4.5:1"
            ));
        }
        d.contrast_ratios.push(ContrastRatio {
            variant: name,
            pair: pair.to_owned(),
            ratio: r,
            minimum: 3.0,
        });
    };
    let c = &variant.colors;
    for i in 0..6 {
        if let Some(bg) = c.heading_bgs[i] {
            let fg = c.headings[i].unwrap_or(p.text);
            check_soft(&format!("h{}.color/bg", i + 1), fg, bg.over(editor));
        }
    }
    if c.inline_code_text.is_some() || c.inline_code_bg.is_some() {
        let fg = c.inline_code_text.unwrap_or(p.text);
        let bg = c
            .inline_code_bg
            .unwrap_or_else(|| p.text.alpha(if p.dark { 0.12 } else { 0.06 }))
            .over(editor);
        check_soft("inline_code.color/bg", fg, bg);
    }
    if c.wikilink.is_some() || c.wikilink_bg.is_some() {
        let fg = c.wikilink.unwrap_or(p.text);
        let default_bg = if let Some(tint) = c.wikilink {
            tint.alpha(if p.dark { 0.13 } else { 0.07 })
        } else {
            p.text.alpha(if p.dark { 0.085 } else { 0.048 })
        };
        let bg = c.wikilink_bg.unwrap_or(default_bg).over(editor);
        check_soft("wikilink.color/bg", fg, bg);
    }
    if c.math.color.is_some() || c.math.bg.is_some() {
        let fg = c.math.color.unwrap_or(p.text);
        let bg = c.math.bg.map_or(editor, |b| b.over(editor));
        check_soft("math.color/bg", fg, bg);
    }
    if c.mermaid.node_text.is_some() || c.mermaid.node_fill.is_some() {
        let fg = c.mermaid.node_text.unwrap_or(p.text);
        let bg = c.mermaid.node_fill.map_or(editor, |b| b.over(editor));
        check_soft("mermaid.node_text/node_fill", fg, bg);
    }
}

/// 判断 ID 是否可作为外部主题加载。官方示例是保留命名空间中的可安装主题。
pub fn installable_id(id: &str) -> bool {
    !id.starts_with("plinth.") || matches!(id, "plinth.han" | "plinth.ash")
}

/// 读取并检查主题目录，返回通过检查的主题及诊断报告。
#[cfg(not(target_arch = "wasm32"))]
pub fn load_dir(path: &Path) -> (Option<Theme>, Diagnostics) {
    match read_package(path) {
        Ok((theme, warnings)) => {
            let mut diagnostics = validate(&theme);
            diagnostics.warnings.extend(warnings);
            (diagnostics.passed().then_some(theme), diagnostics)
        }
        Err(error) => (
            None,
            Diagnostics {
                errors: vec![error],
                ..Diagnostics::default()
            },
        ),
    }
}

/// 读取并检查插件包内的单个 `theme.toml` 文件及其相对字体资源。
///
/// 与 [`load_dir`] 不同，不要求目录名与主题 `id` 一致，也不检查 `installable_id`
/// 或 `cover.webp`（插件宿主会按包 ID 与相对路径重写主题 ID）。对于对比度检查，
/// 仅将正文 `text/editor_bg < 3.0:1` 视为阻止加载的严重错误，其余配色对比度
/// 降级为警告，以兼容已发布的社区与官方主题包。
#[cfg(not(target_arch = "wasm32"))]
pub fn load_file_in_dir(
    manifest_file: &Path,
    boundary_root: &Path,
) -> (Option<Theme>, Diagnostics) {
    match read_file_in_dir(manifest_file, boundary_root) {
        Ok((theme, warnings)) => {
            let mut diagnostics = validate(&theme);
            let severe_text: std::collections::BTreeSet<String> = diagnostics
                .contrast_ratios
                .iter()
                .filter(|c| c.pair == "text/editor_bg" && c.ratio < 3.0)
                .map(|c| format!("{}.text/editor_bg: ", c.variant))
                .collect();
            let mut kept_errors = Vec::new();
            for err in diagnostics.errors.drain(..) {
                let is_severe_text = severe_text.iter().any(|prefix| err.starts_with(prefix));
                let is_contrast = err.contains(": contrast ");
                if is_severe_text || !is_contrast {
                    kept_errors.push(err);
                } else {
                    diagnostics.warnings.push(err);
                }
            }
            diagnostics.errors = kept_errors;
            diagnostics.warnings.extend(warnings);
            (diagnostics.passed().then_some(theme), diagnostics)
        }
        Err(error) => (
            None,
            Diagnostics {
                errors: vec![error],
                ..Diagnostics::default()
            },
        ),
    }
}

#[cfg(not(target_arch = "wasm32"))]
const PACKAGE_MAX: u64 = 20 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const FONT_MAX: u64 = 8 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const BACKDROP_IMAGE_MAX: u64 = 4 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
#[allow(
    clippy::disallowed_methods,
    reason = "compare canonical paths without adding a configuration dependency"
)]
fn read_file_in_dir(
    manifest_file: &Path,
    boundary_root: &Path,
) -> Result<(Theme, Vec<String>), String> {
    use crate::{manifest::resolve, parse_manifest};

    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let root_meta = fs::symlink_metadata(boundary_root).map_err(|e| io(boundary_root, e))?;
    if !root_meta.is_dir() || root_meta.file_type().is_symlink() {
        return Err(format!(
            "{}: expected a directory without symbolic links",
            boundary_root.display()
        ));
    }
    let root = fs::canonicalize(boundary_root).map_err(|e| io(boundary_root, e))?;
    let file_meta = fs::symlink_metadata(manifest_file).map_err(|e| io(manifest_file, e))?;
    if !file_meta.is_file() || file_meta.file_type().is_symlink() {
        return Err(format!(
            "{}: expected a regular file without symbolic links",
            manifest_file.display()
        ));
    }
    let canonical = fs::canonicalize(manifest_file).map_err(|e| io(manifest_file, e))?;
    if !canonical.starts_with(&root) {
        return Err(format!(
            "{}: theme manifest escapes the package directory",
            manifest_file.display()
        ));
    }
    let file = fs::File::open(&canonical).map_err(|e| io(&canonical, e))?;
    let mut source = String::new();
    file.take(PACKAGE_MAX + 1)
        .read_to_string(&mut source)
        .map_err(|e| io(&canonical, e))?;
    if source.len() as u64 > PACKAGE_MAX {
        return Err("theme manifest exceeds 20 MiB".to_owned());
    }
    let (mut theme, fonts) =
        resolve(parse_manifest(&source).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let theme_dir = canonical
        .parent()
        .ok_or_else(|| format!("{}: missing parent directory", canonical.display()))?;
    let mut warnings = Vec::new();
    load_font_assets(theme_dir, &root, fonts, &mut theme, &mut warnings)?;
    load_backdrop_images(theme_dir, &root, &mut theme)?;
    Ok((theme, warnings))
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(
    clippy::disallowed_methods,
    reason = "compare canonical paths without adding a configuration dependency"
)]
fn read_package(path: &Path) -> Result<(Theme, Vec<String>), String> {
    use crate::{manifest::resolve, parse_manifest};

    const MAX_PACKAGE_ENTRIES: usize = 256;
    const MAX_PACKAGE_DEPTH: usize = 8;
    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let root = fs::symlink_metadata(path).map_err(|e| io(path, e))?;
    if !root.is_dir() || root.file_type().is_symlink() {
        return Err(format!(
            "{}: expected a directory without symbolic links",
            path.display()
        ));
    }
    let root = fs::canonicalize(path).map_err(|e| io(path, e))?;
    let mut pending = vec![(root.clone(), 0usize)];
    let mut total = 0u64;
    let mut entries = 0usize;
    while let Some((dir, depth)) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| io(&dir, e))? {
            entries += 1;
            if entries > MAX_PACKAGE_ENTRIES {
                return Err("theme package exceeds 256 entries".to_owned());
            }
            let entry = entry.map_err(|e| io(&dir, e))?;
            let target = entry.path();
            let info = fs::symlink_metadata(&target).map_err(|e| io(&target, e))?;
            if info.file_type().is_symlink() {
                return Err(format!(
                    "{}: symbolic links and special files are prohibited",
                    target.display()
                ));
            }
            if info.is_dir() {
                if depth + 1 > MAX_PACKAGE_DEPTH {
                    return Err("theme package exceeds maximum directory depth".to_owned());
                }
                pending.push((target, depth + 1));
            } else if info.is_file() {
                let font = target
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        ["ttf", "otf", "ttc"]
                            .iter()
                            .any(|kind| ext.eq_ignore_ascii_case(kind))
                    });
                if font && info.len() > FONT_MAX {
                    return Err(format!("{}: font exceeds 8 MiB", target.display()));
                }
                total = total.saturating_add(info.len());
                if total > PACKAGE_MAX {
                    return Err("theme package exceeds 20 MiB".to_owned());
                }
            } else {
                return Err(format!(
                    "{}: symbolic links and special files are prohibited",
                    target.display()
                ));
            }
        }
    }

    let manifest = root.join("theme.toml");
    if !fs::symlink_metadata(&manifest)
        .map_err(|e| io(&manifest, e))?
        .is_file()
    {
        return Err("theme.toml: expected a regular file".to_owned());
    }
    let file = fs::File::open(&manifest).map_err(|e| io(&manifest, e))?;
    let mut source = String::new();
    file.take(PACKAGE_MAX + 1)
        .read_to_string(&mut source)
        .map_err(|e| io(&manifest, e))?;
    if source.len() as u64 > PACKAGE_MAX {
        return Err("theme.toml exceeds 20 MiB".to_owned());
    }
    let (mut theme, fonts) =
        resolve(parse_manifest(&source).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if path.file_name().and_then(|s| s.to_str()) != Some(&theme.meta.id)
        && root.file_name().and_then(|s| s.to_str()) != Some(&theme.meta.id)
    {
        return Err("id: must match the package directory name".to_owned());
    }
    if !installable_id(&theme.meta.id) {
        return Err("id: the plinth.* namespace is reserved".to_owned());
    }
    let mut warnings = Vec::new();
    if !root.join("cover.webp").is_file() {
        warnings.push("cover.webp: add a preview image".to_owned());
    }
    load_font_assets(&root, &root, fonts, &mut theme, &mut warnings)?;
    load_backdrop_images(&root, &root, &mut theme)?;
    Ok((theme, warnings))
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(
    clippy::disallowed_methods,
    reason = "compare canonical paths without adding a configuration dependency"
)]
fn load_backdrop_images(
    theme_root: &Path,
    boundary_root: &Path,
    theme: &mut Theme,
) -> Result<(), String> {
    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let resolve_variant = |variant: &mut crate::ThemeVariant| -> Result<(), String> {
        let Some(img) = variant.backdrop_image.as_mut() else {
            return Ok(());
        };
        let rel = image_relative(&img.src)?;
        let file = theme_root.join(rel);
        let metadata = fs::symlink_metadata(&file).map_err(|e| io(&file, e))?;
        let canonical = fs::canonicalize(&file).map_err(|e| io(&file, e))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || canonical != file
            || !canonical.starts_with(theme_root)
            || !canonical.starts_with(boundary_root)
        {
            return Err(format!(
                "{}: expected a regular backdrop image inside the package",
                img.src
            ));
        }
        if metadata.len() > BACKDROP_IMAGE_MAX {
            return Err(format!("{}: backdrop image exceeds 4 MiB", img.src));
        }
        img.path = Some(canonical);
        Ok(())
    };
    if let Some(light) = theme.light.as_mut() {
        resolve_variant(light)?;
    }
    if let Some(dark) = theme.dark.as_mut() {
        resolve_variant(dark)?;
    }
    if !theme.options.colorways.is_empty() {
        let opts = std::sync::Arc::make_mut(&mut theme.options);
        for colorway in &mut opts.colorways {
            if let Some(light) = colorway.light.as_mut() {
                resolve_variant(light)?;
            }
            if let Some(dark) = colorway.dark.as_mut() {
                resolve_variant(dark)?;
            }
        }
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(
    clippy::disallowed_methods,
    reason = "compare canonical paths without adding a configuration dependency"
)]
fn load_font_assets(
    theme_root: &Path,
    boundary_root: &Path,
    fonts: Vec<crate::manifest::Font>,
    theme: &mut Theme,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    use crate::{FontAsset, manifest::FontStyle};

    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    for font in fonts {
        let relative_font = font_relative(&font.src)?;
        let file = theme_root.join(relative_font);
        let metadata = fs::symlink_metadata(&file).map_err(|e| io(&file, e))?;
        let canonical = fs::canonicalize(&file).map_err(|e| io(&file, e))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || canonical != file
            || !canonical.starts_with(theme_root)
            || !canonical.starts_with(boundary_root)
        {
            return Err(format!(
                "{}: expected a regular font inside the package",
                font.src
            ));
        }
        if metadata.len() > FONT_MAX {
            return Err(format!("{}: font exceeds 8 MiB", font.src));
        }
        if let Some(license) = font.license.filter(|s| !s.trim().is_empty()) {
            let extension = Path::new(&license).extension().and_then(|s| s.to_str());
            let looks_like_path = license.contains(['/', '\\', ':'])
                || license.starts_with('.')
                || extension.is_some_and(|s| {
                    ["txt", "md", "rst", "html"]
                        .iter()
                        .any(|ext| ext.eq_ignore_ascii_case(s))
                });
            if looks_like_path {
                let license = theme_root.join(relative(&license)?);
                let license_meta = fs::symlink_metadata(&license).map_err(|e| io(&license, e))?;
                let license_canonical = fs::canonicalize(&license).map_err(|e| io(&license, e))?;
                if !license_meta.is_file()
                    || license_meta.file_type().is_symlink()
                    || license_canonical != license
                    || !license_canonical.starts_with(theme_root)
                    || !license_canonical.starts_with(boundary_root)
                {
                    return Err(format!(
                        "{}: expected a regular license file inside the package",
                        license.display()
                    ));
                }
            }
        } else {
            warnings.push(format!("fonts.license: {} has no license", font.src));
        }
        theme.fonts.assets.push(FontAsset {
            family: font.family,
            path: canonical,
            weight: font.weight.unwrap_or(400),
            italic: matches!(font.style, Some(FontStyle::Italic)),
        });
    }
    Ok(())
}
