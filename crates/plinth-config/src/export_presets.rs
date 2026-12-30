//! 导出预设的读写与管理：持久化于配置目录下的 `export-presets.json`。

use std::path::{Path, PathBuf};

use crate::config::{FrontMatterExport, PdfPageSize};
use crate::files::{config_dir, write_atomic};
use crate::json::Json;

/// 返回导出预设文件路径（`<config_dir>/export-presets.json`）。
pub fn export_presets_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("export-presets.json"))
}

/// 单个导出预设的参数集合。
#[derive(Debug, Clone, PartialEq)]
pub struct ExportPreset {
    /// 预设唯一标识。
    pub id: String,
    /// 显示给用户的预设名称。
    pub name: String,
    /// PDF 默认纸张尺寸。
    pub pdf_page_size: PdfPageSize,
    /// 是否在 PDF 中写入书签目录大纲（`/Outlines`）。
    pub pdf_include_outline: bool,
    /// 是否在 PDF 页脚展示页码。
    pub pdf_header_footer: bool,
    /// 导出 HTML 时是否将样式与本地图片内联。
    pub html_inline_assets: bool,
    /// 导出 HTML 时是否在左侧生成可跳转的标题目录。
    pub html_include_outline: bool,
    /// 导出长图时的像素缩放倍率（1.0–3.0）。
    pub image_scale: f32,
    /// 导出标准 Markdown 时对 YAML Front Matter 的处理方式。
    pub markdown_front_matter: FrontMatterExport,
    /// 导出标准 Markdown 时是否将 `[[WikiLink]]` 转为标准相对链接。
    pub markdown_wikilinks_to_relative: bool,
}

/// 导出预设列表与当前启用项。
#[derive(Debug, Clone, PartialEq)]
pub struct ExportPresets {
    /// 当前启用的预设 ID。
    pub active_id: String,
    /// 全部可用预设（至少保留 1 项）。
    pub presets: Vec<ExportPreset>,
}

impl Default for ExportPresets {
    fn default() -> Self {
        Self::defaults()
    }
}

impl ExportPresets {
    /// 返回内置的三套默认导出预设。
    pub fn defaults() -> Self {
        Self {
            active_id: "default".to_owned(),
            presets: vec![
                ExportPreset {
                    id: "default".to_owned(),
                    name: "Default".to_owned(),
                    pdf_page_size: PdfPageSize::A4,
                    pdf_include_outline: true,
                    pdf_header_footer: true,
                    html_inline_assets: true,
                    html_include_outline: true,
                    image_scale: 2.0,
                    markdown_front_matter: FrontMatterExport::Keep,
                    markdown_wikilinks_to_relative: true,
                },
                ExportPreset {
                    id: "share".to_owned(),
                    name: "Clean Share".to_owned(),
                    pdf_page_size: PdfPageSize::A4,
                    pdf_include_outline: true,
                    pdf_header_footer: false,
                    html_inline_assets: true,
                    html_include_outline: true,
                    image_scale: 2.0,
                    markdown_front_matter: FrontMatterExport::Strip,
                    markdown_wikilinks_to_relative: true,
                },
                ExportPreset {
                    id: "compact".to_owned(),
                    name: "Compact Reading".to_owned(),
                    pdf_page_size: PdfPageSize::A5,
                    pdf_include_outline: true,
                    pdf_header_footer: true,
                    html_inline_assets: true,
                    html_include_outline: true,
                    image_scale: 2.0,
                    markdown_front_matter: FrontMatterExport::Strip,
                    markdown_wikilinks_to_relative: true,
                },
            ],
        }
    }

    /// 解析 `export-presets.json` 文本；无法解析或列表为空时退回默认预设。
    pub fn parse(text: &str) -> Self {
        let Some((root, _)) = Json::parse_jsonc(text) else {
            return Self::defaults();
        };
        let Some(object) = root.as_object() else {
            return Self::defaults();
        };
        let mut presets = Vec::new();
        if let Some(items) = object.get("presets").and_then(Json::as_array) {
            for item in items {
                if let Some(preset) = parse_preset(item)
                    && !presets.iter().any(|p: &ExportPreset| p.id == preset.id)
                {
                    presets.push(preset);
                }
            }
        }
        if presets.is_empty() {
            return Self::defaults();
        }
        let requested_active = object
            .get("activeId")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let active_id = requested_active
            .filter(|id| presets.iter().any(|p| p.id == *id))
            .unwrap_or_else(|| presets[0].id.as_str())
            .to_owned();
        Self { active_id, presets }
    }

    /// 从默认配置目录读取 `export-presets.json`，缺失或异常时返回默认预设。
    pub fn load() -> Self {
        match export_presets_path() {
            Some(path) => Self::load_from(&path),
            None => Self::defaults(),
        }
    }

    /// 从指定路径读取导出预设；缺失或损坏时返回默认预设。
    pub fn load_from(path: &Path) -> Self {
        match plinth_backend::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::defaults(),
        }
    }

    /// 序列化为格式化的 JSON 文本（末尾含换行符）。
    pub fn to_json(&self) -> String {
        let items: Vec<Json> = self.presets.iter().map(preset_to_json).collect();
        let doc = Json::object([
            ("activeId", Json::String(self.active_id.clone())),
            ("presets", Json::Array(items)),
        ]);
        let mut out = doc.write(0);
        out.push('\n');
        out
    }

    /// 将当前预设集合原子写入 `path`。
    ///
    /// # Errors
    ///
    /// 目录创建失败或文件写入失败时返回 `std::io::Error`。
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, &self.to_json())
    }

    /// 返回当前激活的预设。
    ///
    /// # Panics
    ///
    /// 当调用方手动清空 `presets` 且未通过结构方法维护时可能 panic；常规构造保证至少含 1 项。
    pub fn active(&self) -> &ExportPreset {
        self.presets
            .iter()
            .find(|preset| preset.id == self.active_id)
            .unwrap_or_else(|| &self.presets[0])
    }

    /// 切换当前激活预设；ID 不存在时返回 `false`。
    pub fn set_active(&mut self, id: &str) -> bool {
        if self.presets.iter().any(|preset| preset.id == id) {
            self.active_id = id.to_owned();
            true
        } else {
            false
        }
    }

    /// 新增或更新同 ID 预设。
    pub fn upsert(&mut self, mut preset: ExportPreset) {
        preset.image_scale = clamp_scale(preset.image_scale);
        if let Some(existing) = self.presets.iter_mut().find(|p| p.id == preset.id) {
            *existing = preset;
        } else {
            self.presets.push(preset);
        }
    }

    /// 按 ID 移除预设；至少保留最后 1 个预设，若移除了激活项则回退为列表首项。
    pub fn remove(&mut self, id: &str) -> bool {
        if self.presets.len() <= 1 {
            return false;
        }
        let before = self.presets.len();
        self.presets.retain(|preset| preset.id != id);
        if self.presets.len() == before {
            return false;
        }
        if !self
            .presets
            .iter()
            .any(|preset| preset.id == self.active_id)
        {
            self.active_id = self.presets[0].id.clone();
        }
        true
    }
}

fn clamp_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(1.0, 3.0)
    } else {
        2.0
    }
}

fn parse_preset(value: &Json) -> Option<ExportPreset> {
    let obj = value.as_object()?;
    let id = obj.get("id")?.as_str()?.trim();
    let name = obj.get("name")?.as_str()?.trim();
    if id.is_empty() || name.is_empty() {
        return None;
    }
    let pdf_page_size = match obj.get("pdfPageSize").and_then(Json::as_str) {
        Some("letter") => PdfPageSize::Letter,
        Some("a5") => PdfPageSize::A5,
        _ => PdfPageSize::A4,
    };
    let pdf_include_outline = obj
        .get("pdfIncludeOutline")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let pdf_header_footer = obj
        .get("pdfHeaderFooter")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let html_inline_assets = obj
        .get("htmlInlineAssets")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let html_include_outline = obj
        .get("htmlIncludeOutline")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let image_scale = obj
        .get("imageScale")
        .and_then(Json::as_number)
        .map_or(2.0, |v| clamp_scale(v as f32));
    let markdown_front_matter = match obj.get("markdownFrontMatter").and_then(Json::as_str) {
        Some("strip") => FrontMatterExport::Strip,
        _ => FrontMatterExport::Keep,
    };
    let markdown_wikilinks_to_relative = obj
        .get("markdownWikilinksToRelative")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    Some(ExportPreset {
        id: id.to_owned(),
        name: name.to_owned(),
        pdf_page_size,
        pdf_include_outline,
        pdf_header_footer,
        html_inline_assets,
        html_include_outline,
        image_scale,
        markdown_front_matter,
        markdown_wikilinks_to_relative,
    })
}

fn preset_to_json(preset: &ExportPreset) -> Json {
    Json::object([
        ("id", Json::String(preset.id.clone())),
        ("name", Json::String(preset.name.clone())),
        (
            "pdfPageSize",
            Json::String(preset.pdf_page_size.name().to_owned()),
        ),
        ("pdfIncludeOutline", Json::Bool(preset.pdf_include_outline)),
        ("pdfHeaderFooter", Json::Bool(preset.pdf_header_footer)),
        ("htmlInlineAssets", Json::Bool(preset.html_inline_assets)),
        (
            "htmlIncludeOutline",
            Json::Bool(preset.html_include_outline),
        ),
        ("imageScale", Json::Number(f64::from(preset.image_scale))),
        (
            "markdownFrontMatter",
            Json::String(preset.markdown_front_matter.name().to_owned()),
        ),
        (
            "markdownWikilinksToRelative",
            Json::Bool(preset.markdown_wikilinks_to_relative),
        ),
    ])
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads local config files directly, outside the remote VFS"
)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_json_round_trip_preserve_presets() {
        let mut presets = ExportPresets::defaults();
        assert_eq!(presets.active().id, "default");
        assert!(presets.set_active("share"));
        assert_eq!(presets.active().id, "share");
        assert!(!presets.set_active("missing"));

        presets.upsert(ExportPreset {
            id: "blog".to_owned(),
            name: "Blog Post".to_owned(),
            pdf_page_size: PdfPageSize::Letter,
            pdf_include_outline: false,
            pdf_header_footer: false,
            html_inline_assets: false,
            html_include_outline: false,
            image_scale: 5.0,
            markdown_front_matter: FrontMatterExport::Strip,
            markdown_wikilinks_to_relative: true,
        });
        assert_eq!(presets.presets.last().unwrap().image_scale, 3.0);

        let dir =
            std::env::temp_dir().join(format!("plinth-export-presets-{}", std::process::id()));
        let path = dir.join("export-presets.json");
        let _ = std::fs::remove_dir_all(&dir);
        presets.save_to(&path).unwrap();

        let restored = ExportPresets::load_from(&path);
        assert_eq!(restored.active_id, "share");
        assert_eq!(restored.presets.len(), 4);
        assert_eq!(restored.presets[3].pdf_page_size, PdfPageSize::Letter);
        assert!(!restored.presets[3].html_include_outline);

        let legacy =
            ExportPresets::parse(r#"{"activeId":"old","presets":[{"id":"old","name":"Old"}]}"#);
        assert!(legacy.active().html_include_outline);

        assert!(presets.remove("share"));
        assert_eq!(presets.active_id, "default");
        while presets.presets.len() > 1 {
            let last_id = presets.presets.last().unwrap().id.clone();
            assert!(presets.remove(&last_id));
        }
        assert!(!presets.remove(&presets.presets[0].id.clone()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
