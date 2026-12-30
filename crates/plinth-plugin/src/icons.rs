//! 图标包的映射和像素只在加载时读取，视图查询不访问文件系统。
use plinth_config::plugin::Plugin;
use plinth_ext::{MANIFEST_MAX_BYTES, validate::resolve_safe_file};
use plinth_preview::image::{self, Pixels};
use serde::Deserialize;
use std::{cell::RefCell, collections::BTreeMap, fs::File, io::Read, path::Path, rc::Rc};

const ASSET_MAX: u64 = 256 * 1024;
const ICON_MAX: usize = 512;
type Images = BTreeMap<String, Rc<Asset>>;

#[derive(Debug)]
struct Asset {
    pixels: Rc<Pixels>,
    tint: Option<RefCell<Tint>>,
}

#[derive(Debug)]
struct Tint {
    rgb: Option<[u8; 3]>,
    pixels: Rc<Pixels>,
}

/// 当前窗口外观的界面图标。图像由扩展加载器持有，切换窗口无需复制像素。
#[derive(Clone, Debug)]
pub struct UiIcons {
    variant: Rc<Images>,
    defaults: Rc<Images>,
}

impl UiIcons {
    /// 按语义名称查找像素。单色图标用宿主前景色，保留透明度和抗锯齿。
    pub fn get(&self, slug: &str, rgb: [u8; 3]) -> Option<Rc<Pixels>> {
        let asset = self.variant.get(slug).or_else(|| self.defaults.get(slug))?;
        let Some(tint) = &asset.tint else {
            return Some(asset.pixels.clone());
        };
        // 每个资源只保留最近一种前景色。悬停和主题切换不累积缓存，文件映射仍用原图。
        let mut tint = tint.borrow_mut();
        if tint.rgb != Some(rgb) {
            for px in Rc::make_mut(&mut tint.pixels).rgba.as_chunks_mut::<4>().0 {
                px[..3].copy_from_slice(&rgb);
            }
            tint.rgb = Some(rgb);
        }
        Some(tint.pixels.clone())
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Map {
    ui_icons: BTreeMap<String, String>,
    file_names: BTreeMap<String, String>,
    file_extensions: BTreeMap<String, String>,
    folder_names: BTreeMap<String, String>,
    folder_names_expanded: BTreeMap<String, String>,
    file: Option<String>,
    folder: Option<String>,
    folder_expanded: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Theme {
    #[serde(rename = "$schema", default)]
    _schema: Option<String>,
    #[serde(default)]
    light: Map,
    #[serde(default)]
    dark: Map,
    #[serde(default)]
    defaults: Map,
}

#[derive(Debug, Default)]
struct Palette {
    ui: Rc<Images>,
    names: Images,
    extensions: Images,
    folders: Images,
    opened: Images,
    file: Option<Rc<Asset>>,
    folder: Option<Rc<Asset>>,
    expanded: Option<Rc<Asset>>,
}

/// 已校验的单个图标主题。
#[derive(Debug)]
pub struct IconPack {
    /// 用于持久化选择的“包 ID:主题 ID”。
    pub key: String,
    /// 本地化后的名称。
    pub label: String,
    light: Palette,
    dark: Palette,
    defaults: Palette,
}

impl IconPack {
    /// 无界面映射的文件图标包沿用内置界面图标。
    pub fn ui_icons(&self, dark: bool) -> Option<UiIcons> {
        let variant = if dark { &self.dark.ui } else { &self.light.ui };
        let defaults = &self.defaults.ui;
        (!variant.is_empty() || !defaults.is_empty()).then(|| UiIcons {
            variant: variant.clone(),
            defaults: defaults.clone(),
        })
    }

    /// 精确文件名优先，再按不区分 ASCII 大小写的后缀和默认图标回退。
    pub fn file(&self, name: &str, dark: bool) -> Option<Rc<Pixels>> {
        let p = if dark { &self.dark } else { &self.light };
        let base = &self.defaults;
        p.names
            .get(name)
            .or_else(|| base.names.get(name))
            .or_else(|| {
                let (_, suffix) = name.rsplit_once('.')?;
                let ext = suffix.to_ascii_lowercase();
                p.extensions.get(&ext).or_else(|| base.extensions.get(&ext))
            })
            .or(p.file.as_ref())
            .or(base.file.as_ref())
            .map(|icon| icon.pixels.clone())
    }

    /// 展开的目录优先使用专属图标，缺失时回到普通目录图标。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn folder(&self, name: &str, expanded: bool, dark: bool) -> Option<Rc<Pixels>> {
        let p = if dark { &self.dark } else { &self.light };
        let base = &self.defaults;
        if expanded && let Some(icon) = p.opened.get(name).or_else(|| base.opened.get(name)) {
            return Some(icon.pixels.clone());
        }
        if let Some(icon) = p.folders.get(name).or_else(|| base.folders.get(name)) {
            return Some(icon.pixels.clone());
        }
        if expanded && let Some(icon) = p.expanded.as_ref().or(base.expanded.as_ref()) {
            return Some(icon.pixels.clone());
        }
        p.folder
            .as_ref()
            .or(base.folder.as_ref())
            .map(|icon| icon.pixels.clone())
    }
}

/// 从包内加载经过路径、格式与像素上限检查的图标。
///
/// # Errors
/// 文件越界、内容损坏或超出图标限制时拒绝加载。
pub fn read_icon(root: &Path, path: &str) -> Result<Pixels, String> {
    decode(root, path).map(|(pixels, _)| pixels)
}

fn decode(root: &Path, path: &str) -> Result<(Pixels, bool), String> {
    let full = resolve_safe_file(root, path)?;
    let mut bytes = Vec::new();
    File::open(&full)
        .and_then(|f| f.take(ASSET_MAX + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > ASSET_MAX {
        return Err(format!("{path}: icon exceeds 256 KiB"));
    }
    if image::is_svg(&full) {
        let svg = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
        // 不提供文件路径，也禁用 SVG 中嵌套的图片、外部引用和字体。
        let doc = roxmltree::Document::parse(svg).map_err(|e| e.to_string())?;
        if doc.root_element().tag_name().name() != "svg"
            || doc.descendants().any(|node| {
                matches!(
                    node.tag_name().name(),
                    "image" | "script" | "foreignObject" | "use"
                )
            })
        {
            return Err(format!("{path}: expected a standalone SVG icon"));
        }
        let monochrome = doc.descendants().any(|node| {
            node.attributes().any(|a| {
                matches!(a.name(), "stroke" | "fill")
                    && a.value().trim().eq_ignore_ascii_case("currentColor")
            })
        });
        return image::load_svg(svg, None, None).map(|pic| (pic.render(48, 48), monochrome));
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(format!("{path}: expected PNG or SVG"));
    }
    let size = image::probe_bytes(&bytes)?;
    if size.width > 1024 || size.height > 1024 {
        return Err(format!("{path}: icon exceeds 1024 px"));
    }
    image::decode_thumbnail(&full, &bytes, 48).map(|pixels| (pixels, false))
}

pub(super) fn load(root: &Path, plugin: &Plugin) -> Result<Vec<IconPack>, String> {
    let mut cache = Images::new();
    let mut packs = Vec::new();
    let mut mapped = 0usize;
    if plugin.icon_themes.len() > 32 {
        return Err("too many icon themes".into());
    }
    for theme in &plugin.icon_themes {
        let path = theme.path.to_str().ok_or("invalid theme path")?;
        let source = super::text(root, path, MANIFEST_MAX_BYTES)?;
        let theme_map: Theme = serde_json::from_str(&source).map_err(|e| format!("{path}: {e}"))?;
        let parent = path.rsplit_once('/').map(|(dir, _)| dir);
        let before = mapped;
        let mut icon = |rel: String| -> Result<Rc<Asset>, String> {
            plinth_config::plugin::relative_path(&rel)
                .ok_or_else(|| format!("invalid icon path {rel}"))?;
            mapped += 1;
            if mapped > 8192 {
                return Err("too many icon mappings".into());
            }
            let asset = if let Some(dir) = parent {
                format!("{dir}/{rel}")
            } else {
                rel
            };
            if let Some(p) = cache.get(&asset) {
                return Ok(p.clone());
            }
            if cache.len() >= ICON_MAX {
                return Err("too many icons".into());
            }
            let (pixels, monochrome) = decode(root, &asset)?;
            let pixels = Rc::new(pixels);
            let p = Rc::new(Asset {
                tint: monochrome.then(|| {
                    RefCell::new(Tint {
                        rgb: None,
                        pixels: pixels.clone(),
                    })
                }),
                pixels,
            });
            cache.insert(asset, p.clone());
            Ok(p)
        };
        let mut palette = |map: Map| -> Result<Palette, String> {
            let mut group =
                |items: BTreeMap<String, String>, lower: bool| -> Result<Images, String> {
                    let mut images = Images::new();
                    for (mut key, asset) in items {
                        if lower {
                            key.make_ascii_lowercase()
                        }
                        if key.is_empty()
                            || key.contains(['/', '\\'])
                            || images.insert(key, icon(asset)?).is_some()
                        {
                            return Err("invalid or duplicate icon mapping".into());
                        }
                    }
                    Ok(images)
                };
            if map.ui_icons.keys().any(|key| {
                key.len() > 64
                    || key.split('-').any(|part| {
                        part.is_empty()
                            || !part
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                    })
            }) {
                return Err("invalid UI icon name".into());
            }
            Ok(Palette {
                ui: Rc::new(group(map.ui_icons, false)?),
                names: group(map.file_names, false)?,
                extensions: group(map.file_extensions, true)?,
                folders: group(map.folder_names, false)?,
                opened: group(map.folder_names_expanded, false)?,
                file: map.file.map(&mut icon).transpose()?,
                folder: map.folder.map(&mut icon).transpose()?,
                expanded: map.folder_expanded.map(&mut icon).transpose()?,
            })
        };
        packs.push(IconPack {
            key: format!("{}:{}", plugin.id, theme.id),
            label: theme.label.clone(),
            defaults: palette(theme_map.defaults)?,
            light: palette(theme_map.light)?,
            dark: palette(theme_map.dark)?,
        });
        if mapped == before {
            return Err(format!("{path}: empty icon theme"));
        }
    }
    Ok(packs)
}
