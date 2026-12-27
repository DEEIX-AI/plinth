//! 面向官网 Theme Builder 的 `wasm32` 主题草稿读写、实时预览、对比度审计与随机生成桥接。

use std::path::Path;
use std::sync::Arc;

use plinth_editor::{PreviewKind, PreviewMode};
use plinth_i18n::LocaleChoice;
use plinth_theme::{
    ALERT_KEYS, BorderStyle, BoxShadow, CHROME_KEYS, CardShadow, ChromeDensity, CodeStyle,
    FontCandidate, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, OutlineMinimap,
    QuoteStyle, Rgba, SYNTAX_KEYS, SurfacePattern, TableStyle, Theme, ThemeDimension, ThemeDraft,
    ThemeLocks, ThemeRecipe, ThemeTabStyle, WikilinkStyle, WindowControlsStyle, WindowFrame,
    builtin_themes, format_color, generator, parse_color_literal,
};
use serde_json::{Map, Value, json};
use winit::window::Theme as WinitTheme;

use super::{WebApp, parse_locale};

/// Web Theme Builder 参与随机搭配的官方精选字族列表（轻量西文/等宽自动下载，中文已缓存时即时启用）。
const WEB_SHUFFLE_FONTS: &[&str] = &[
    "Inter",
    "IBM Plex Sans",
    "Plus Jakarta Sans",
    "Lora",
    "PT Serif",
    "Merriweather",
    "Source Serif 4",
    "Noto Sans SC",
    "Noto Serif SC",
    "LXGW WenKai GB",
    "JetBrains Mono",
    "Fira Code",
    "IBM Plex Mono",
];

fn web_shuffle_candidates() -> Vec<FontCandidate<'static>> {
    WEB_SHUFFLE_FONTS
        .iter()
        .map(|&name| {
            let lower = name.to_ascii_lowercase();
            let code_rank =
                plinth_theme::font_catalog::find(&[plinth_theme::font_catalog::key(name)])
                    .filter(|(_, tags)| tags.contains(&plinth_theme::font_catalog::FontTag::Code))
                    .map(|(rank, _)| rank);
            let monospace = code_rank.is_some() || lower.contains("mono") || lower.contains("code");
            let cjk = lower.contains("noto sans sc")
                || lower.contains("noto serif sc")
                || lower.contains("wenkai");
            FontCandidate {
                name,
                localized_name: None,
                cjk,
                monospace,
                code_rank,
                latin: true,
            }
        })
        .collect()
}

fn parse_shuffle_options(locks_json: &str) -> Result<(ThemeLocks, Option<ThemeDimension>), String> {
    if locks_json.trim().is_empty() {
        return Ok((ThemeLocks::default(), None));
    }
    let val: Value =
        serde_json::from_str(locks_json).map_err(|e| format!("invalid locks JSON: {e}"))?;
    let flag = |key: &str| val.get(key).and_then(Value::as_bool).unwrap_or(false);
    let locks = ThemeLocks {
        surface: flag("surface"),
        accent: flag("accent"),
        syntax: flag("syntax"),
        fonts: flag("fonts"),
        headings: flag("headings"),
        blocks: flag("blocks"),
        rhythm: flag("rhythm"),
        chrome: flag("chrome"),
    };
    let reroll = match val.get("reroll").and_then(Value::as_str) {
        Some("surface") => Some(ThemeDimension::Surface),
        Some("accent") => Some(ThemeDimension::Accent),
        Some("syntax") => Some(ThemeDimension::Syntax),
        Some("fonts") => Some(ThemeDimension::Fonts),
        Some("headings") => Some(ThemeDimension::Headings),
        Some("blocks") => Some(ThemeDimension::Blocks),
        Some("rhythm") => Some(ThemeDimension::Rhythm),
        Some("chrome") => Some(ThemeDimension::Chrome),
        _ => None,
    };
    Ok((locks, reroll))
}

impl WebApp {
    /// 返回全部内置主题的元信息 JSON 数组。
    pub fn builtin_themes_json() -> String {
        let list: Vec<Value> = builtin_themes()
            .iter()
            .map(|t| {
                json!({
                    "id": t.meta.id,
                    "name": t.meta.name,
                    "description": t.meta.description,
                    "has_light": t.light.is_some(),
                    "has_dark": t.dark.is_some(),
                })
            })
            .collect();
        Value::Array(list).to_string()
    }

    /// 载入指定内置主题及明暗变体并立即应用预览。
    ///
    /// # Errors
    ///
    /// 当内置主题生成的草稿无法解析或验证失败时返回错误文本。
    pub fn load_builtin_theme(&mut self, id: &str, dark: bool) -> Result<String, String> {
        let themes = builtin_themes();
        let theme = themes
            .iter()
            .find(|t| t.meta.id == id)
            .unwrap_or(&themes[0]);
        let effective_dark = if theme.variant(dark).is_some() {
            dark
        } else {
            !dark
        };
        let draft = ThemeDraft::from_variants(theme, effective_dark);
        self.apply_draft_and_serialize(&draft, None)
    }

    /// 解析完整 `theme.toml` 文本并立即应用预览。
    ///
    /// # Errors
    ///
    /// 当 `toml` 不符合 `theme-v1` 规范时返回错误文本。
    pub fn apply_theme_toml(&mut self, toml: &str, dark: bool) -> Result<String, String> {
        let draft = ThemeDraft::from_toml(toml, dark).map_err(|e| e.to_string())?;
        self.apply_draft_and_serialize(&draft, None)
    }

    /// 在 `base_toml` 上应用增量 JSON 补丁并立即预览返回最新状态 JSON。
    ///
    /// # Errors
    ///
    /// 当 `base_toml` 或 `patch_json` 非法，或补丁后的主题无法通过校验时返回错误文本。
    pub fn apply_theme_patch(
        &mut self,
        base_toml: &str,
        dark: bool,
        patch_json: &str,
    ) -> Result<String, String> {
        let mut draft = ThemeDraft::from_toml(base_toml, dark).map_err(|e| e.to_string())?;
        let patch: Value =
            serde_json::from_str(patch_json).map_err(|e| format!("invalid patch JSON: {e}"))?;
        let Some(obj) = patch.as_object() else {
            return Err("patch JSON must be an object".to_owned());
        };

        apply_patch_object(&mut draft, obj)?;
        self.apply_draft_and_serialize(&draft, None)
    }

    /// 使用 OKLCH 多维生成器随机生成（或按锁部分重摇 / 单层重摇）一套主题并立即应用预览。
    ///
    /// # Errors
    ///
    /// 当 `locks_json` 非法或生成的主题无法通过校验时返回错误文本。
    pub fn shuffle_theme(
        &mut self,
        base_toml: &str,
        dark: bool,
        seed: u64,
        locks_json: &str,
    ) -> Result<String, String> {
        let (mut locks, reroll) = parse_shuffle_options(locks_json)?;
        if let Some(target_dim) = reroll {
            locks = ThemeLocks::default();
            for other in ThemeDimension::ALL {
                if other != target_dim {
                    locks.toggle(other);
                }
            }
        }
        let previous = if locks.any_locked() || reroll.is_some() {
            ThemeDraft::from_toml(base_toml, dark)
                .ok()
                .map(|draft| ThemeRecipe::from_draft(draft, seed.wrapping_sub(1)))
        } else {
            None
        };
        let candidates = web_shuffle_candidates();
        let recipe = generator::randomize_with_candidates(
            seed,
            dark,
            &locks,
            previous.as_ref(),
            &candidates,
        );
        self.apply_draft_and_serialize(&recipe.draft, Some(&recipe))
    }

    /// 切换预览区展示的文档场景（`"markdown"` / `"article"` / `"split"` / `"source"` / `"json"`）。
    ///
    /// # Errors
    ///
    /// 未知场景时返回错误文本。
    pub fn open_preview_scene(&mut self, scene: &str, locale: &str) -> Result<(), String> {
        let zh = locale.starts_with("zh");
        let (path, mode) = preview_scene_target(scene, zh)?;
        self.app.open_path(Path::new(path));
        if let Some(target_mode) = mode
            && let Some(doc) = self.app.editor.active()
            && doc.preview_kind() == Some(PreviewKind::Markdown)
        {
            self.app.set_preview_mode(target_mode);
        }
        self.last_active_doc = self.app.editor.active().map(|d| d.id);
        self.app.relayout();
        self.app.request_redraw();
        Ok(())
    }

    /// 切换界面与内存工作区语言，同时保留当前实时预览主题。
    ///
    /// # Errors
    ///
    /// 未知场景时返回错误文本。
    pub fn set_workspace_locale(
        &mut self,
        locale: &str,
        root: &str,
        scene: &str,
    ) -> Result<(), String> {
        let parsed = parse_locale(locale);
        plinth_i18n::set_locale(parsed);
        self.app.config.language = Some(LocaleChoice::Fixed(parsed));
        let saved_preview = self.app.theme.preview.clone();
        if !root.is_empty() {
            self.app.open_path(Path::new(root));
        }
        self.open_preview_scene(scene, locale)?;
        if saved_preview.is_some() {
            self.app.adopt_theme_preview(saved_preview);
        }
        self.app.relayout();
        self.app.request_redraw();
        Ok(())
    }

    /// 打开内存工作区中的指定文件，并按需设置 Markdown 视图模式（`""` / `"auto"` / `"preview"` / `"split"` / `"source"`）。
    ///
    /// # Errors
    ///
    /// 未知视图模式时返回错误文本。
    pub fn open_workspace_file(&mut self, path: &str, mode: &str) -> Result<(), String> {
        let target_mode = parse_preview_mode(mode)?;
        self.app.open_path(Path::new(path));
        if let Some(mode) = target_mode
            && let Some(doc) = self.app.editor.active()
            && doc.preview_kind() == Some(PreviewKind::Markdown)
        {
            self.app.set_preview_mode(mode);
        }
        self.last_active_doc = self.app.editor.active().map(|d| d.id);
        self.app.relayout();
        self.app.request_redraw();
        Ok(())
    }

    /// 用前端传入的 JSON 文件列表重置内存工作区并打开指定初始文件，同时保留当前实时预览主题。
    ///
    /// # Errors
    ///
    /// 当 `files_json` 结构非法或 `initial_mode` 未知时返回错误文本。
    pub fn load_custom_workspace(
        &mut self,
        locale: &str,
        root: &str,
        files_json: &str,
        initial_path: &str,
        initial_mode: &str,
    ) -> Result<(), String> {
        let files = parse_workspace_files(files_json)?;
        let _ = parse_preview_mode(initial_mode)?;
        let normalized_root = normalize_workspace_root(root);

        let parsed = parse_locale(locale);
        plinth_i18n::set_locale(parsed);
        self.app.config.language = Some(LocaleChoice::Fixed(parsed));
        let saved_preview = self.app.theme.preview.clone();

        plinth_backend::vfs::reset();
        for (rel, content) in files {
            let trimmed = rel.trim_start_matches('/');
            if trimmed.is_empty() {
                continue;
            }
            let full = if normalized_root == "/" {
                format!("/{trimmed}")
            } else {
                format!("{normalized_root}/{trimmed}")
            };
            plinth_backend::vfs::seed_file(full, content.as_bytes());
        }

        self.app.open_path(Path::new(&normalized_root));
        if !initial_path.is_empty() {
            self.open_workspace_file(initial_path, initial_mode)?;
        } else {
            self.last_active_doc = self.app.editor.active().map(|d| d.id);
        }
        if saved_preview.is_some() {
            self.app.adopt_theme_preview(saved_preview);
        }
        self.app.relayout();
        self.app.request_redraw();
        Ok(())
    }

    /// 强制重新向渲染器应用当前主题字体链并触发重排重绘。
    pub fn reload_fonts(&mut self) {
        let _ = self.app.apply_fonts();
        self.app.relayout();
        self.app.request_redraw();
    }

    /// 返回给定逻辑坐标处的界面元素区域矩形与关联主题 Token 列表 JSON。
    pub fn inspect_tokens_at(&self, x: f32, y: f32) -> String {
        let l = &self.app.layout;
        if let Some(hit) = self.inspect_chrome_tokens_at(x, y) {
            return hit;
        }
        if let Some(hit) = self.inspect_markdown_tokens_at(x, y) {
            return hit;
        }
        if l.gutter.w > 0.0 && l.gutter.h > 0.0 && l.gutter.contains(x, y) {
            return inspect_result(
                l.gutter,
                "Line Numbers",
                "行号栏",
                "interface",
                &[
                    "palette.gutter.0",
                    "palette.gutter.1",
                    "chrome.editor_bg",
                    "palette.git.0",
                    "palette.git.1",
                    "palette.git.2",
                ],
            );
        }
        if (l.text.w > 0.0 && l.text.h > 0.0 && l.text.contains(x, y))
            || (l.editor.w > 0.0 && l.editor.h > 0.0 && l.editor.contains(x, y))
        {
            let rect = if l.text.w > 0.0 && l.text.contains(x, y) {
                l.text
            } else {
                l.editor
            };
            return inspect_result(
                rect,
                "Code Editor",
                "代码编辑区",
                "syntax",
                &[
                    "chrome.editor_bg",
                    "palette.text",
                    "chrome.current_line",
                    "palette.selection",
                    "chrome.caret",
                    "syntax.keyword",
                    "syntax.string",
                    "syntax.function",
                    "syntax.comment",
                ],
            );
        }
        inspect_result(
            l.window,
            "Window Frame",
            "窗口外框",
            "interface",
            &["palette.frame", "palette.card", "chrome.border"],
        )
    }

    fn inspect_chrome_tokens_at(&self, x: f32, y: f32) -> Option<String> {
        let l = &self.app.layout;
        if l.top_bar.w > 0.0 && l.top_bar.h > 0.0 && l.top_bar.contains(x, y) {
            return Some(inspect_result(
                l.top_bar,
                "Top Bar & Tabs",
                "顶栏与标签",
                "interface",
                &[
                    "chrome.top_bar_bg",
                    "chrome.tab_fill",
                    "chrome.tab_divider",
                    "palette.text",
                    "palette.text_muted",
                    "palette.accent",
                ],
            ));
        }
        if l.view_header.w > 0.0 && l.view_header.h > 0.0 && l.view_header.contains(x, y) {
            return Some(inspect_result(
                l.view_header,
                "Navigation Header",
                "导航路径栏",
                "interface",
                &[
                    "chrome.top_bar_bg",
                    "chrome.editor_bg",
                    "palette.text",
                    "palette.text_muted",
                    "chrome.border",
                ],
            ));
        }
        if l.sidebar.right() > 0.0
            && l.sidebar_header.w > 0.0
            && l.sidebar_header.h > 0.0
            && l.sidebar_header.contains(x, y)
        {
            return Some(inspect_result(
                l.sidebar_header,
                "Sidebar Header",
                "侧栏标题栏",
                "interface",
                &[
                    "chrome.sidebar_bg",
                    "palette.frame",
                    "palette.text",
                    "palette.text_muted",
                    "chrome.border",
                ],
            ));
        }
        if l.sidebar.right() > 0.0 && l.tree.w > 0.0 && l.tree.h > 0.0 && l.tree.contains(x, y) {
            return Some(inspect_result(
                l.tree,
                "File Tree",
                "文件树",
                "interface",
                &[
                    "chrome.sidebar_bg",
                    "chrome.folder",
                    "chrome.selected",
                    "chrome.hover",
                    "palette.text",
                    "palette.text_muted",
                    "chrome.scrollbar",
                ],
            ));
        }
        if l.status.w > 0.0 && l.status.h > 0.0 && l.status.contains(x, y) {
            return Some(inspect_result(
                l.status,
                "Status Bar",
                "状态栏",
                "interface",
                &[
                    "chrome.status_bar_bg",
                    "palette.text_muted",
                    "chrome.group_border",
                ],
            ));
        }
        if l.split_divider.w > 0.0 && l.split_divider.h > 0.0 && l.split_divider.contains(x, y) {
            return Some(inspect_result(
                l.split_divider,
                "Split Divider",
                "分栏分隔线",
                "interface",
                &["chrome.border", "chrome.separator"],
            ));
        }
        None
    }

    fn inspect_markdown_tokens_at(&self, x: f32, y: f32) -> Option<String> {
        let area = self.app.markdown_shown_area()?;
        if !area.contains(x, y) {
            return None;
        }
        if let Some(laid) = self.app.preview.markdown.session.layout.as_ref() {
            let scroll = self.app.preview.markdown.scroll();
            let origin_y = area.y + laid.pad() - scroll;
            let content_y = y - origin_y;
            if let Some(idx) = laid.block_at_y(content_y)
                && let Some((top, bottom)) = laid.block_span_y(idx)
            {
                let rx = laid.left().max(area.x + 8.0);
                let rw = laid.width().min(area.right() - rx - 8.0).max(40.0);
                let ry0 = (origin_y + top).max(area.y);
                let ry1 = (origin_y + bottom).min(area.bottom());
                let rh = (ry1 - ry0).max(16.0);
                let block_rect = plinth_render::Rect::new(rx, ry0, rw, rh);

                if let Some(block) = self
                    .app
                    .preview
                    .markdown
                    .session
                    .parsed
                    .as_deref()
                    .and_then(|md| md.blocks.get(idx))
                {
                    use plinth_preview::markdown::Block;
                    return Some(match block {
                        Block::Heading(lvl, _) => inspect_result(
                            block_rect,
                            &format!("Heading H{lvl}"),
                            &format!("标题 H{lvl}"),
                            "markdown",
                            &[
                                "elements.headings.color",
                                "palette.text",
                                "palette.accent",
                                "palette.card",
                            ],
                        ),
                        Block::Quote(Some(_), _) => inspect_result(
                            block_rect,
                            "Callout Alert",
                            "提示块",
                            "syntax",
                            &[
                                "alerts.note",
                                "alerts.tip",
                                "alerts.important",
                                "alerts.warning",
                                "alerts.caution",
                                "elements.blockquote.bg",
                                "palette.text",
                            ],
                        ),
                        Block::Quote(None, _) => inspect_result(
                            block_rect,
                            "Blockquote",
                            "引用块",
                            "markdown",
                            &[
                                "elements.blockquote.color",
                                "elements.blockquote.bar_color",
                                "elements.blockquote.bg",
                                "palette.text_muted",
                            ],
                        ),
                        Block::Code { .. } => inspect_result(
                            block_rect,
                            "Code Block",
                            "代码块",
                            "syntax",
                            &[
                                "elements.code_block.bg",
                                "elements.code_block.border",
                                "syntax.keyword",
                                "syntax.function",
                                "syntax.string",
                                "syntax.comment",
                                "syntax.number",
                                "syntax.builtin",
                            ],
                        ),
                        Block::Table(..) => inspect_result(
                            block_rect,
                            "Table",
                            "表格",
                            "markdown",
                            &[
                                "elements.table.header_bg",
                                "elements.table.header_color",
                                "elements.table.stripe_bg",
                                "elements.table.border",
                                "elements.table.line",
                            ],
                        ),
                        Block::List(..) => inspect_result(
                            block_rect,
                            "List",
                            "列表",
                            "markdown",
                            &[
                                "elements.list.color",
                                "palette.text",
                                "elements.inline_code.bg",
                                "elements.link.color",
                            ],
                        ),
                        Block::Rule(..) => inspect_result(
                            block_rect,
                            "Horizontal Rule",
                            "分割线",
                            "markdown",
                            &["elements.hr.color", "chrome.border"],
                        ),
                        Block::Math(..) => inspect_result(
                            block_rect,
                            "Math Formula",
                            "数学公式",
                            "interface",
                            &["palette.text", "chrome.group_bg", "chrome.border"],
                        ),
                        _ => inspect_result(
                            block_rect,
                            "Paragraph & Inline",
                            "正文与行内",
                            "markdown",
                            &[
                                "palette.text",
                                "palette.card",
                                "elements.link.color",
                                "elements.strong.color",
                                "elements.inline_code.bg",
                                "elements.inline_code.color",
                            ],
                        ),
                    });
                }
            }
        }
        Some(inspect_result(
            area,
            "Document Canvas",
            "文档预览区",
            "markdown",
            &[
                "palette.card",
                "palette.text",
                "elements.headings.color",
                "elements.link.color",
            ],
        ))
    }

    fn apply_draft_and_serialize(
        &mut self,
        draft: &ThemeDraft,
        recipe: Option<&ThemeRecipe>,
    ) -> Result<String, String> {
        let toml = draft.to_toml();
        let (theme, diagnostics) = draft.resolve().map_err(|e| e.to_string())?;
        let effective_dark = if theme.variant(draft.dark).is_some() {
            draft.dark
        } else {
            !draft.dark
        };

        self.app.adopt_theme_preview(Some(Arc::new(theme.clone())));
        self.app.set_theme(if effective_dark {
            WinitTheme::Dark
        } else {
            WinitTheme::Light
        });
        let _ = self.app.apply_fonts();
        self.app.relayout();
        self.app.request_redraw();

        Ok(serialize_builder_state(
            draft,
            &theme,
            effective_dark,
            &toml,
            &diagnostics,
            recipe,
        ))
    }
}

fn preview_scene_target(
    scene: &str,
    zh: bool,
) -> Result<(&'static str, Option<PreviewMode>), String> {
    let target = match (scene, zh) {
        ("markdown", false) => (
            "/Sound & Acoustics Lab/Synthesis DSP/Zero-Allocation Biquad Filter in Rust.md",
            Some(PreviewMode::Preview),
        ),
        ("markdown", true) => (
            "/声音与声学工作台/合成器与 DSP/用 Rust 实现零分配双二阶滤波器.md",
            Some(PreviewMode::Preview),
        ),
        ("article", false) => (
            "/Sound & Acoustics Lab/Harmonic Series & Temperament.md",
            Some(PreviewMode::Preview),
        ),
        ("article", true) => (
            "/声音与声学工作台/泛音列、纯律与十二平均律.md",
            Some(PreviewMode::Preview),
        ),
        ("split", false) => (
            "/Sound & Acoustics Lab/Synthesis DSP/Zero-Allocation Biquad Filter in Rust.md",
            Some(PreviewMode::Split),
        ),
        ("split", true) => (
            "/声音与声学工作台/合成器与 DSP/用 Rust 实现零分配双二阶滤波器.md",
            Some(PreviewMode::Split),
        ),
        ("source", false) => (
            "/Sound & Acoustics Lab/Synthesis DSP/Zero-Allocation Biquad Filter in Rust.md",
            Some(PreviewMode::Source),
        ),
        ("source", true) => (
            "/声音与声学工作台/合成器与 DSP/用 Rust 实现零分配双二阶滤波器.md",
            Some(PreviewMode::Source),
        ),
        ("json", false) => (
            "/Sound & Acoustics Lab/Synthesis DSP/synth-patch-bank.json",
            None,
        ),
        ("json", true) => ("/声音与声学工作台/合成器与 DSP/synth-patch-bank.json", None),
        _ => return Err(format!("unknown preview scene: {scene}")),
    };
    Ok(target)
}

fn apply_patch_object(draft: &mut ThemeDraft, obj: &Map<String, Value>) -> Result<(), String> {
    if let Some(dark) = obj.get("select_variant").and_then(Value::as_bool) {
        draft.select_variant(dark);
    }
    if let Some(meta) = obj.get("meta").and_then(Value::as_object) {
        apply_meta_patch(draft, meta);
    }
    if let Some(palette) = obj.get("palette").and_then(Value::as_object) {
        apply_palette_patch(draft, palette);
    }
    if let Some(chrome) = obj.get("chrome").and_then(Value::as_object) {
        for (key, value) in chrome {
            if !CHROME_KEYS.contains(&key.as_str()) {
                continue;
            }
            match value {
                Value::Null => {
                    draft.chrome.remove(key);
                }
                Value::String(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        draft.chrome.remove(key);
                    } else {
                        draft.chrome.insert(key.clone(), trimmed.to_owned());
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(syntax) = obj.get("syntax").and_then(Value::as_object) {
        for (key, value) in syntax {
            if !SYNTAX_KEYS.contains(&key.as_str()) {
                continue;
            }
            match value {
                Value::Null => {
                    draft.syntax.remove(key);
                }
                Value::String(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        draft.syntax.remove(key);
                    } else {
                        draft.syntax.insert(key.clone(), trimmed.to_owned());
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(alerts) = obj.get("alerts").and_then(Value::as_object) {
        for (key, value) in alerts {
            if let Some(idx) = ALERT_KEYS.iter().position(|k| *k == key.as_str()) {
                draft.alerts[idx] = opt_string(value);
            }
        }
    }
    if let Some(ansi_val) = obj.get("ansi") {
        apply_ansi_patch(draft, ansi_val)?;
    }
    if let Some(typography) = obj.get("typography").and_then(Value::as_object) {
        apply_typography_patch(draft, typography);
    }
    if let Some(layout) = obj.get("layout").and_then(Value::as_object) {
        apply_layout_patch(draft, layout);
    }
    if let Some(elements) = obj.get("elements").and_then(Value::as_object) {
        apply_elements_patch(draft, elements);
    }
    Ok(())
}

fn opt_string(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        _ => None,
    }
}

fn opt_f32(value: &Value) -> Option<Option<f32>> {
    match value {
        Value::Null => Some(None),
        Value::Number(n) => n.as_f64().map(|v| Some(v as f32)),
        _ => None,
    }
}

fn opt_u8(value: &Value) -> Option<Option<u8>> {
    match value {
        Value::Null => Some(None),
        Value::Number(n) => n.as_u64().and_then(|v| u8::try_from(v).ok()).map(Some),
        _ => None,
    }
}

fn opt_u16(value: &Value) -> Option<Option<u16>> {
    match value {
        Value::Null => Some(None),
        Value::Number(n) => n.as_u64().and_then(|v| u16::try_from(v).ok()).map(Some),
        _ => None,
    }
}

fn apply_meta_patch(draft: &mut ThemeDraft, meta: &Map<String, Value>) {
    if let Some(id) = meta.get("id").and_then(Value::as_str) {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            draft.id = trimmed.to_owned();
        }
    }
    if let Some(name) = meta.get("name").and_then(Value::as_str) {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            draft.name = trimmed.to_owned();
        }
    }
    if let Some(version) = meta.get("version").and_then(Value::as_str) {
        let trimmed = version.trim();
        if !trimmed.is_empty() {
            draft.version = trimmed.to_owned();
        }
    }
    if let Some(author) = meta.get("author") {
        draft.author = opt_string(author);
    }
    if let Some(desc) = meta.get("description") {
        draft.description = opt_string(desc);
    }
}

fn apply_palette_patch(draft: &mut ThemeDraft, pal: &Map<String, Value>) {
    if let Some(v) = pal.get("frame").and_then(Value::as_str) {
        draft.frame = v.trim().to_owned();
    }
    if let Some(v) = pal.get("card").and_then(Value::as_str) {
        draft.card = v.trim().to_owned();
    }
    if let Some(v) = pal.get("text").and_then(Value::as_str) {
        draft.text = v.trim().to_owned();
    }
    if let Some(v) = pal.get("text_muted").and_then(Value::as_str) {
        draft.text_muted = v.trim().to_owned();
    }
    if let Some(v) = pal.get("accent").and_then(Value::as_str) {
        draft.accent = v.trim().to_owned();
    }
    if let Some(v) = pal.get("popup") {
        draft.popup = opt_string(v);
    }
    if let Some(v) = pal.get("text_dim") {
        draft.text_dim = opt_string(v);
    }
    if let Some(v) = pal.get("accent_fill") {
        draft.accent_fill = opt_string(v);
    }
    if let Some(v) = pal.get("selection") {
        draft.selection = opt_string(v);
    }
    if let Some(v) = pal.get("error") {
        draft.error = opt_string(v);
    }
    if let Some(v) = pal.get("warning") {
        draft.warning = opt_string(v);
    }
    if let Some(v) = pal.get("tinted_tab") {
        draft.tinted_tab = match v {
            Value::Null => None,
            Value::Bool(b) => Some(*b),
            _ => draft.tinted_tab,
        };
    }
    if let Some(v) = pal.get("gutter") {
        draft.gutter = match v {
            Value::Null => None,
            Value::Array(arr) if arr.len() == 2 => {
                if let (Some(a), Some(b)) = (arr[0].as_str(), arr[1].as_str()) {
                    Some([a.trim().to_owned(), b.trim().to_owned()])
                } else {
                    draft.gutter.clone()
                }
            }
            _ => draft.gutter.clone(),
        };
    }
    if let Some(v) = pal.get("git") {
        draft.git = match v {
            Value::Null => None,
            Value::Array(arr) if arr.len() == 4 => {
                if let (Some(a), Some(b), Some(c), Some(d)) = (
                    arr[0].as_str(),
                    arr[1].as_str(),
                    arr[2].as_str(),
                    arr[3].as_str(),
                ) {
                    Some([
                        a.trim().to_owned(),
                        b.trim().to_owned(),
                        c.trim().to_owned(),
                        d.trim().to_owned(),
                    ])
                } else {
                    draft.git.clone()
                }
            }
            _ => draft.git.clone(),
        };
    }
}

fn apply_ansi_patch(draft: &mut ThemeDraft, ansi_val: &Value) -> Result<(), String> {
    if ansi_val.is_null() {
        draft.ansi = None;
        return Ok(());
    }
    let Some(obj) = ansi_val.as_object() else {
        return Err("ansi patch must be null or { index, value }".to_owned());
    };
    let idx = obj
        .get("index")
        .and_then(Value::as_u64)
        .ok_or_else(|| "ansi patch missing index".to_owned())? as usize;
    if idx >= 16 {
        return Err(format!("ansi index out of range: {idx}"));
    }
    let val = obj
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| "ansi patch missing value".to_owned())?;
    if draft.ansi.is_none() {
        let (theme, _) = draft.resolve().map_err(|e| e.to_string())?;
        let eff_dark = if theme.variant(draft.dark).is_some() {
            draft.dark
        } else {
            !draft.dark
        };
        if let Some(variant) = theme.variant(eff_dark) {
            draft.ansi = Some(variant.palette.ansi.map(format_color));
        }
    }
    if let Some(slots) = draft.ansi.as_mut() {
        slots[idx] = val.trim().to_owned();
    }
    Ok(())
}

fn opt_string_list(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::Null => Some(Vec::new()),
        Value::Array(arr) => Some(
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect(),
        ),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Some(Vec::new())
            } else {
                Some(vec![trimmed.to_owned()])
            }
        }
        _ => None,
    }
}

fn apply_typography_patch(draft: &mut ThemeDraft, typo: &Map<String, Value>) {
    if let Some(v) = typo.get("ui_font").and_then(opt_string_list) {
        draft.ui_font = v;
    }
    if let Some(v) = typo.get("ui_cjk_font").and_then(opt_string_list) {
        draft.ui_cjk_font = v;
    }
    if let Some(v) = typo.get("body_font").and_then(opt_string_list) {
        draft.body_font = v;
    }
    if let Some(v) = typo.get("body_cjk_font").and_then(opt_string_list) {
        draft.body_cjk_font = v;
    }
    if let Some(v) = typo.get("heading_font").and_then(opt_string_list) {
        draft.heading_font = v;
    }
    if let Some(v) = typo.get("heading_cjk_font").and_then(opt_string_list) {
        draft.heading_cjk_font = v;
    }
    if let Some(v) = typo.get("mono_font").and_then(opt_string_list) {
        draft.mono_font = v;
    }
    if let Some(v) = typo.get("mono_cjk_font").and_then(opt_string_list) {
        draft.mono_cjk_font = v;
    }
    if let Some(v) = typo.get("font_size").and_then(opt_f32) {
        draft.font_size = v;
    }
    if let Some(v) = typo.get("line_height").and_then(opt_f32) {
        draft.line_height = v;
    }
    if let Some(v) = typo.get("letter_spacing").and_then(opt_f32) {
        draft.letter_spacing = v;
    }
    if let Some(v) = typo.get("paragraph_gap").and_then(opt_f32) {
        draft.paragraph_gap = v;
    }
    if let Some(v) = typo.get("content_width").and_then(opt_u16) {
        draft.content_width = v;
    }
}

fn apply_layout_patch(draft: &mut ThemeDraft, layout: &Map<String, Value>) {
    let l = &mut draft.layout;
    if let Some(v) = layout.get("surface_inset").and_then(opt_u8) {
        l.surface_inset = v;
    }
    if let Some(v) = layout.get("surface_radius").and_then(opt_u8) {
        l.surface_radius = v;
    }
    if let Some(v) = layout.get("surface_gap").and_then(opt_u8) {
        l.surface_gap = v;
    }
    if let Some(v) = layout.get("sidebar_inset").and_then(opt_u8) {
        l.sidebar_inset = v;
    }
    if let Some(v) = layout.get("sidebar_radius").and_then(opt_u8) {
        l.sidebar_radius = v;
    }
    if let Some(v) = layout.get("tree_radius").and_then(opt_u8) {
        l.tree_radius = v;
    }
    if let Some(v) = layout.get("page_padding").and_then(opt_u8) {
        l.page_padding = v;
    }
    if let Some(v) = layout.get("control_radius").and_then(opt_u8) {
        l.control_radius = v;
    }
    if let Some(v) = layout.get("tab_radius").and_then(opt_u8) {
        l.tab_radius = v;
    }
    if let Some(v) = layout.get("popup_radius").and_then(opt_u8) {
        l.popup_radius = v;
    }
    if let Some(v) = layout.get("tabs_inside") {
        l.tabs_inside = match v {
            Value::Null => None,
            Value::Bool(b) => Some(*b),
            _ => l.tabs_inside,
        };
    }
    if let Some(v) = layout.get("density") {
        l.density = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "compact" => Some(ChromeDensity::Compact),
                "comfortable" => Some(ChromeDensity::Comfortable),
                "spacious" => Some(ChromeDensity::Spacious),
                _ => l.density,
            },
            _ => l.density,
        };
    }
    if let Some(v) = layout.get("card_shadow") {
        l.card_shadow = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "none" => Some(CardShadow::None),
                "subtle" => Some(CardShadow::Subtle),
                "elevated" => Some(CardShadow::Elevated),
                "hard" => Some(CardShadow::Custom(BoxShadow {
                    x: 4.0,
                    y: 4.0,
                    blur: 0.0,
                    color: None,
                })),
                _ => l.card_shadow,
            },
            Value::Object(map) => {
                let x = map.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let y = map.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let blur = map.get("blur").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let color = map
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(parse_color_literal);
                Some(CardShadow::Custom(BoxShadow { x, y, blur, color }))
            }
            _ => l.card_shadow,
        };
    }
    if let Some(v) = layout.get("card_border_width").and_then(opt_f32) {
        l.card_border_width = v;
    }
    if let Some(v) = layout.get("window_frame") {
        l.window_frame = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "islands" => Some(WindowFrame::Islands),
                "docked" => Some(WindowFrame::Docked),
                "classic" => Some(WindowFrame::Classic),
                _ => l.window_frame,
            },
            _ => l.window_frame,
        };
    }
    if let Some(v) = layout.get("surface_border_style") {
        l.surface_border_style = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "solid" => Some(BorderStyle::Solid),
                "double" => Some(BorderStyle::Double),
                "dashed" => Some(BorderStyle::Dashed),
                "bevel_raised" => Some(BorderStyle::BevelRaised),
                "bevel_sunken" => Some(BorderStyle::BevelSunken),
                _ => l.surface_border_style,
            },
            _ => l.surface_border_style,
        };
    }
    if let Some(v) = layout.get("window_controls") {
        l.window_controls = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "macos" => Some(WindowControlsStyle::Macos),
                "monochrome" => Some(WindowControlsStyle::Monochrome),
                "classic" => Some(WindowControlsStyle::Classic),
                "hidden" => Some(WindowControlsStyle::Hidden),
                _ => l.window_controls,
            },
            _ => l.window_controls,
        };
    }
    if let Some(v) = layout.get("surface_pattern") {
        l.surface_pattern = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "none" => Some(SurfacePattern::None),
                "dots" => Some(SurfacePattern::Dots),
                "grid" => Some(SurfacePattern::Grid),
                "ruled" => Some(SurfacePattern::Ruled),
                "grain" => Some(SurfacePattern::Grain),
                "scanlines" => Some(SurfacePattern::Scanlines),
                _ => l.surface_pattern,
            },
            _ => l.surface_pattern,
        };
    }
    if let Some(v) = layout.get("surface_pattern_opacity").and_then(opt_f32) {
        l.surface_pattern_opacity = v;
    }
    if let Some(v) = layout.get("surface_pattern_scale").and_then(opt_f32) {
        l.surface_pattern_scale = v;
    }
    if let Some(v) = layout.get("scrollbar_radius").and_then(opt_u8) {
        l.scrollbar_radius = v;
    }
    if let Some(v) = layout.get("scrollbar_width").and_then(opt_u8) {
        l.scrollbar_width = v;
    }
    if let Some(v) = layout.get("outline_minimap") {
        l.outline_minimap = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "auto" => Some(OutlineMinimap::Auto),
                "hidden" => Some(OutlineMinimap::Hidden),
                _ => l.outline_minimap,
            },
            _ => l.outline_minimap,
        };
    }
    if let Some(v) = layout.get("tab_style") {
        l.tab_style = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "joined" => Some(ThemeTabStyle::Joined),
                "pill" => Some(ThemeTabStyle::Pill),
                _ => l.tab_style,
            },
            _ => l.tab_style,
        };
    }
}

fn apply_heading_draft_patch(h: &mut plinth_theme::HeadingDraft, obj: &Map<String, Value>) {
    if let Some(v) = obj.get("scale").and_then(opt_f32) {
        h.scale = v;
    }
    if let Some(v) = obj.get("weight").and_then(opt_u16) {
        h.weight = v;
    }
    if let Some(v) = obj.get("rule") {
        h.rule = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "none" => Some(HeadingRule::None),
                "below" => Some(HeadingRule::Below),
                "double" => Some(HeadingRule::Double),
                "left_bar" => Some(HeadingRule::LeftBar),
                _ => h.rule,
            },
            _ => h.rule,
        };
    }
    if let Some(v) = obj.get("color") {
        h.color = opt_string(v);
    }
    if let Some(v) = obj.get("rule_color") {
        h.rule_color = opt_string(v);
    }
}

fn apply_elements_patch(draft: &mut ThemeDraft, elements: &Map<String, Value>) {
    if let Some(v) = elements.get("headings_color") {
        draft.headings_color = opt_string(v);
    }
    if let Some(v) = elements.get("headings_weight").and_then(opt_u16) {
        draft.headings_weight = v;
    }
    if let Some(v) = elements.get("headings_align") {
        draft.headings_align = match v {
            Value::Null => None,
            Value::String(s) => match s.as_str() {
                "left" => Some(HeadingAlign::Left),
                "center" => Some(HeadingAlign::Center),
                _ => draft.headings_align,
            },
            _ => draft.headings_align,
        };
    }
    if let Some(h1) = elements.get("h1").and_then(Value::as_object) {
        apply_heading_draft_patch(&mut draft.headings[0], h1);
    }
    if let Some(h2) = elements.get("h2").and_then(Value::as_object) {
        apply_heading_draft_patch(&mut draft.headings[1], h2);
    }
    if let Some(bq) = elements.get("blockquote").and_then(Value::as_object) {
        if let Some(v) = bq.get("style") {
            draft.blockquote.style = match v {
                Value::Null => None,
                Value::String(s) => match s.as_str() {
                    "bar" => Some(QuoteStyle::Bar),
                    "plain" => Some(QuoteStyle::Plain),
                    "tinted" => Some(QuoteStyle::Tinted),
                    _ => draft.blockquote.style,
                },
                _ => draft.blockquote.style,
            };
        }
        if let Some(v) = bq.get("color") {
            draft.blockquote.color = opt_string(v);
        }
        if let Some(v) = bq.get("bar_color") {
            draft.blockquote.bar_color = opt_string(v);
        }
        if let Some(v) = bq.get("bg") {
            draft.blockquote.bg = opt_string(v);
        }
    }
    if let Some(ic) = elements.get("inline_code").and_then(Value::as_object) {
        if let Some(v) = ic.get("color") {
            draft.inline_code.color = opt_string(v);
        }
        if let Some(v) = ic.get("bg") {
            draft.inline_code.bg = opt_string(v);
        }
        if let Some(v) = ic.get("border") {
            draft.inline_code.border = opt_string(v);
        }
    }
    if let Some(cb) = elements.get("code_block").and_then(Value::as_object) {
        if let Some(v) = cb.get("style") {
            draft.code_block.style = match v {
                Value::Null => None,
                Value::String(s) => match s.as_str() {
                    "flat" => Some(CodeStyle::Flat),
                    "outline" => Some(CodeStyle::Outline),
                    _ => draft.code_block.style,
                },
                _ => draft.code_block.style,
            };
        }
        if let Some(v) = cb.get("bg") {
            draft.code_block.bg = opt_string(v);
        }
        if let Some(v) = cb.get("border") {
            draft.code_block.border = opt_string(v);
        }
    }
    if let Some(tb) = elements.get("table").and_then(Value::as_object) {
        if let Some(v) = tb.get("style") {
            draft.table.style = match v {
                Value::Null => None,
                Value::String(s) => match s.as_str() {
                    "grid" => Some(TableStyle::Grid),
                    "horizontal" => Some(TableStyle::Horizontal),
                    "striped" => Some(TableStyle::Striped),
                    "grid_striped" => Some(TableStyle::GridStriped),
                    _ => draft.table.style,
                },
                _ => draft.table.style,
            };
        }
        if let Some(v) = tb.get("header_bg") {
            draft.table.header_bg = opt_string(v);
        }
        if let Some(v) = tb.get("header_color") {
            draft.table.header_color = opt_string(v);
        }
        if let Some(v) = tb.get("stripe_bg") {
            draft.table.stripe_bg = opt_string(v);
        }
        if let Some(v) = tb.get("border") {
            draft.table.border = opt_string(v);
        }
        if let Some(v) = tb.get("line") {
            draft.table.line = opt_string(v);
        }
    }
    if let Some(li) = elements.get("list").and_then(Value::as_object) {
        if let Some(v) = li.get("bullet") {
            draft.list.bullet = match v {
                Value::Null => None,
                Value::String(s) => match s.as_str() {
                    "disc" => Some(ListBullet::Disc),
                    "dash" => Some(ListBullet::Dash),
                    "square" => Some(ListBullet::Square),
                    "twin" => Some(ListBullet::Twin),
                    "ring" => Some(ListBullet::Ring),
                    "diamond" => Some(ListBullet::Diamond),
                    "none" => Some(ListBullet::None),
                    _ => draft.list.bullet,
                },
                _ => draft.list.bullet,
            };
        }
        if let Some(v) = li.get("color") {
            draft.list.color = opt_string(v);
        }
    }
    if let Some(hr) = elements.get("hr").and_then(Value::as_object)
        && let Some(v) = hr.get("color")
    {
        draft.hr.color = opt_string(v);
    }
    if let Some(lk) = elements.get("link").and_then(Value::as_object) {
        if let Some(v) = lk.get("underline") {
            draft.link.underline = match v {
                Value::Null => None,
                Value::String(s) => match s.as_str() {
                    "default" => Some(LinkUnderline::Default),
                    "always" => Some(LinkUnderline::Always),
                    "hover" => Some(LinkUnderline::Hover),
                    "none" => Some(LinkUnderline::None),
                    _ => draft.link.underline,
                },
                _ => draft.link.underline,
            };
        }
        if let Some(v) = lk.get("color") {
            draft.link.color = opt_string(v);
        }
    }
    if let Some(wl) = elements.get("wikilink").and_then(Value::as_object) {
        if let Some(v) = wl.get("style") {
            draft.wikilink.style = match v {
                Value::Null => None,
                Value::String(s) => match s.as_str() {
                    "button" => Some(WikilinkStyle::Button),
                    "pill" => Some(WikilinkStyle::Pill),
                    "text" => Some(WikilinkStyle::Text),
                    _ => draft.wikilink.style,
                },
                _ => draft.wikilink.style,
            };
        }
        if let Some(v) = wl.get("radius").and_then(opt_f32) {
            draft.wikilink.radius = v;
        }
        if let Some(v) = wl.get("border_width").and_then(opt_f32) {
            draft.wikilink.border_width = v;
        }
        if let Some(v) = wl.get("color") {
            draft.wikilink.color = opt_string(v);
        }
        if let Some(v) = wl.get("bg") {
            draft.wikilink.bg = opt_string(v);
        }
        if let Some(v) = wl.get("border") {
            draft.wikilink.border = opt_string(v);
        }
        if let Some(v) = wl.get("hover_bg") {
            draft.wikilink.hover_bg = opt_string(v);
        }
    }
    if let Some(st) = elements.get("strong").and_then(Value::as_object)
        && let Some(v) = st.get("color")
    {
        draft.strong.color = opt_string(v);
    }
    if let Some(em) = elements.get("em").and_then(Value::as_object)
        && let Some(v) = em.get("color")
    {
        draft.em.color = opt_string(v);
    }
    if let Some(mk) = elements.get("mark").and_then(Value::as_object) {
        if let Some(v) = mk.get("bg") {
            draft.mark.bg = opt_string(v);
        }
        if let Some(v) = mk.get("color") {
            draft.mark.color = opt_string(v);
        }
    }
}

fn inspect_result(
    r: plinth_render::Rect,
    name_en: &str,
    name_zh: &str,
    tab: &str,
    tokens: &[&str],
) -> String {
    json!({
        "rect": [r.x, r.y, r.w, r.h],
        "name_en": name_en,
        "name_zh": name_zh,
        "tab": tab,
        "tokens": tokens,
    })
    .to_string()
}

fn serialize_resolved_palette(variant: &plinth_theme::ThemeVariant) -> Map<String, Value> {
    let p = &variant.palette;
    let mut resolved_palette = Map::new();
    for (k, v) in [
        ("frame_bg", p.frame_bg),
        ("top_bar_bg", p.top_bar_bg),
        ("sidebar_bg", p.sidebar_bg),
        ("editor_bg", p.editor_bg),
        ("status_bar_bg", p.status_bar_bg),
        ("popup_bg", p.popup_bg),
        ("tab_fill", p.tab_fill),
        ("tab_divider", p.tab_divider),
        ("group_bg", p.group_bg),
        ("group_border", p.group_border),
        ("separator", p.separator),
        ("control_bg", p.control_bg),
        ("control_border", p.control_border),
        ("border", p.border),
        ("card_border", variant.card_border.unwrap_or(p.border)),
        (
            "bevel_light",
            variant
                .bevel_light
                .unwrap_or_else(|| Rgba::hex(0xffffff).alpha(if p.dark { 0.22 } else { 0.85 })),
        ),
        (
            "bevel_dark",
            variant
                .bevel_dark
                .unwrap_or_else(|| Rgba::hex(0x000000).alpha(if p.dark { 0.55 } else { 0.35 })),
        ),
        (
            "surface_pattern_color",
            variant.surface_pattern_color.unwrap_or(p.text),
        ),
        ("popup_border", p.popup_border),
        ("shadow", p.shadow),
        ("scrim", p.scrim),
        ("text", p.text),
        ("text_muted", p.text_muted),
        ("text_dim", p.text_dim),
        ("text_on_accent", p.text_on_accent),
        ("accent", p.accent),
        ("accent_fill", p.accent_fill),
        ("error", p.error),
        ("warning", p.warning),
        ("hover", p.hover),
        ("selected", p.selected),
        ("selected_inactive", p.selected_inactive),
        ("selected_unfocused", p.selected_unfocused),
        ("switch_off", p.switch_off),
        ("switch_knob", p.switch_knob),
        ("folder", p.folder),
        ("gutter_text", p.gutter_text),
        ("gutter_text_current", p.gutter_text_current),
        ("current_line", p.current_line),
        ("selection", p.selection),
        ("caret", p.caret),
        ("indent_guide", p.indent_guide),
        ("indent_guide_active", p.indent_guide_active),
        ("search_match", p.search_match),
        ("search_current", p.search_current),
        ("match_brace", p.match_brace),
        ("scrollbar", p.scrollbar),
        ("scrollbar_active", p.scrollbar_active),
        ("git_modified", p.diff_modified.mark),
        ("git_added", p.git_added),
        ("git_deleted", p.git_deleted),
        ("git_conflict", p.git_conflict),
        (
            "primary_hover",
            p.interaction.primary_hover.unwrap_or(p.accent_fill),
        ),
        (
            "primary_pressed",
            p.interaction.primary_pressed.unwrap_or(p.accent_fill),
        ),
        ("hover_text", p.interaction.hover_text.unwrap_or(p.text)),
        ("tab_hover", p.interaction.tab_hover.unwrap_or(p.hover)),
        (
            "sidebar_hover",
            p.interaction.sidebar_hover.unwrap_or(p.hover),
        ),
    ] {
        resolved_palette.insert(k.to_owned(), Value::String(format_color(v)));
    }
    resolved_palette
}

fn serialize_elements(draft: &ThemeDraft) -> Value {
    let quote_style_str = draft.blockquote.style.map(|s| match s {
        QuoteStyle::Bar => "bar",
        QuoteStyle::Plain => "plain",
        QuoteStyle::Tinted => "tinted",
    });
    let code_style_str = draft.code_block.style.map(|s| match s {
        CodeStyle::Flat => "flat",
        CodeStyle::Outline => "outline",
    });
    let table_style_str = draft.table.style.map(|s| match s {
        TableStyle::Grid => "grid",
        TableStyle::Horizontal => "horizontal",
        TableStyle::Striped => "striped",
        TableStyle::GridStriped => "grid_striped",
    });
    let bullet_str = draft.list.bullet.map(|b| match b {
        ListBullet::Disc => "disc",
        ListBullet::Dash => "dash",
        ListBullet::Square => "square",
        ListBullet::Twin => "twin",
        ListBullet::Ring => "ring",
        ListBullet::Diamond => "diamond",
        ListBullet::None => "none",
    });
    let link_underline_str = draft.link.underline.map(|u| match u {
        LinkUnderline::Default => "default",
        LinkUnderline::Always => "always",
        LinkUnderline::Hover => "hover",
        LinkUnderline::None => "none",
    });
    let wikilink_style_str = draft.wikilink.style.map(|s| match s {
        WikilinkStyle::Button => "button",
        WikilinkStyle::Pill => "pill",
        WikilinkStyle::Text => "text",
    });
    let heading_align_str = draft.headings_align.map(|a| match a {
        HeadingAlign::Left => "left",
        HeadingAlign::Center => "center",
    });
    let heading_json = |h: &plinth_theme::HeadingDraft| {
        let rule = h.rule.map(|r| match r {
            HeadingRule::None => "none",
            HeadingRule::Below => "below",
            HeadingRule::Double => "double",
            HeadingRule::LeftBar => "left_bar",
        });
        json!({
            "scale": h.scale,
            "weight": h.weight,
            "rule": rule,
            "color": h.color,
            "rule_color": h.rule_color,
        })
    };
    json!({
        "headings_color": draft.headings_color,
        "headings_weight": draft.headings_weight,
        "headings_align": heading_align_str,
        "h1": heading_json(&draft.headings[0]),
        "h2": heading_json(&draft.headings[1]),
        "blockquote": {
            "style": quote_style_str,
            "color": draft.blockquote.color,
            "bar_color": draft.blockquote.bar_color,
            "bg": draft.blockquote.bg,
        },
        "inline_code": {
            "color": draft.inline_code.color,
            "bg": draft.inline_code.bg,
            "border": draft.inline_code.border,
        },
        "code_block": {
            "style": code_style_str,
            "bg": draft.code_block.bg,
            "border": draft.code_block.border,
        },
        "table": {
            "style": table_style_str,
            "header_bg": draft.table.header_bg,
            "header_color": draft.table.header_color,
            "stripe_bg": draft.table.stripe_bg,
            "border": draft.table.border,
            "line": draft.table.line,
        },
        "list": {
            "bullet": bullet_str,
            "color": draft.list.color,
        },
        "hr": {
            "color": draft.hr.color,
        },
        "link": {
            "underline": link_underline_str,
            "color": draft.link.color,
        },
        "wikilink": {
            "style": wikilink_style_str,
            "radius": draft.wikilink.radius,
            "border_width": draft.wikilink.border_width,
            "color": draft.wikilink.color,
            "bg": draft.wikilink.bg,
            "border": draft.wikilink.border,
            "hover_bg": draft.wikilink.hover_bg,
        },
        "strong": {
            "color": draft.strong.color,
        },
        "em": {
            "color": draft.em.color,
        },
        "mark": {
            "bg": draft.mark.bg,
            "color": draft.mark.color,
        },
    })
}

fn serialize_layout(draft: &ThemeDraft) -> Value {
    let density_str = draft.layout.density.map(|d| match d {
        ChromeDensity::Compact => "compact",
        ChromeDensity::Comfortable => "comfortable",
        ChromeDensity::Spacious => "spacious",
    });
    let shadow_str = draft.layout.card_shadow.map(|s| match s {
        CardShadow::None => "none",
        CardShadow::Subtle => "subtle",
        CardShadow::Elevated => "elevated",
        CardShadow::Custom(_) => "custom",
    });
    let window_frame_str = draft.layout.window_frame.map(|f| match f {
        WindowFrame::Islands => "islands",
        WindowFrame::Docked => "docked",
        WindowFrame::Classic => "classic",
    });
    let border_style_str = draft.layout.surface_border_style.map(|b| match b {
        BorderStyle::Solid => "solid",
        BorderStyle::Double => "double",
        BorderStyle::Dashed => "dashed",
        BorderStyle::BevelRaised => "bevel_raised",
        BorderStyle::BevelSunken => "bevel_sunken",
    });
    let window_controls_str = draft.layout.window_controls.map(|w| match w {
        WindowControlsStyle::Macos => "macos",
        WindowControlsStyle::Monochrome => "monochrome",
        WindowControlsStyle::Classic => "classic",
        WindowControlsStyle::Hidden => "hidden",
    });
    let surface_pattern_str = draft.layout.surface_pattern.map(|p| match p {
        SurfacePattern::None => "none",
        SurfacePattern::Dots => "dots",
        SurfacePattern::Grid => "grid",
        SurfacePattern::Ruled => "ruled",
        SurfacePattern::Grain => "grain",
        SurfacePattern::Scanlines => "scanlines",
    });
    let outline_minimap_str = draft.layout.outline_minimap.map(|o| match o {
        OutlineMinimap::Auto => "auto",
        OutlineMinimap::Hidden => "hidden",
    });
    let tab_style_str = draft.layout.tab_style.map(|t| match t {
        ThemeTabStyle::Joined => "joined",
        ThemeTabStyle::Pill => "pill",
    });
    json!({
        "surface_inset": draft.layout.surface_inset,
        "surface_radius": draft.layout.surface_radius,
        "surface_gap": draft.layout.surface_gap,
        "sidebar_inset": draft.layout.sidebar_inset,
        "sidebar_radius": draft.layout.sidebar_radius,
        "tree_radius": draft.layout.tree_radius,
        "page_padding": draft.layout.page_padding,
        "control_radius": draft.layout.control_radius,
        "tab_radius": draft.layout.tab_radius,
        "popup_radius": draft.layout.popup_radius,
        "tabs_inside": draft.layout.tabs_inside,
        "density": density_str,
        "card_shadow": shadow_str,
        "card_border_width": draft.layout.card_border_width,
        "window_frame": window_frame_str,
        "surface_border_style": border_style_str,
        "window_controls": window_controls_str,
        "surface_pattern": surface_pattern_str,
        "surface_pattern_opacity": draft.layout.surface_pattern_opacity,
        "surface_pattern_scale": draft.layout.surface_pattern_scale,
        "scrollbar_radius": draft.layout.scrollbar_radius,
        "scrollbar_width": draft.layout.scrollbar_width,
        "outline_minimap": outline_minimap_str,
        "tab_style": tab_style_str,
    })
}

fn serialize_builder_state(
    draft: &ThemeDraft,
    theme: &Theme,
    effective_dark: bool,
    toml: &str,
    diagnostics: &plinth_theme::Diagnostics,
    recipe: Option<&ThemeRecipe>,
) -> String {
    let variant = theme
        .variant(effective_dark)
        .expect("resolved theme always has a matching variant");
    let p = &variant.palette;
    let c = &variant.colors;
    let hex_opt = |v: Option<Rgba>, fallback: Rgba| format_color(v.unwrap_or(fallback));

    let resolved_palette = serialize_resolved_palette(variant);

    let resolved_syntax = json!({
        "text": format_color(p.syntax_text),
        "keyword": format_color(p.syntax_keyword),
        "builtin": format_color(p.syntax_builtin),
        "string": format_color(p.syntax_string),
        "number": format_color(p.syntax_number),
        "comment": format_color(p.syntax_comment),
        "function": format_color(p.syntax_function),
        "decorator": format_color(p.syntax_decorator),
        "property": format_color(p.syntax_property),
    });

    let resolved_ansi: Vec<Value> = p
        .ansi
        .iter()
        .map(|col| Value::String(format_color(*col)))
        .collect();

    let resolved_alerts = json!({
        "note": hex_opt(c.alerts[0], p.accent),
        "tip": hex_opt(c.alerts[1], p.git_added),
        "important": hex_opt(c.alerts[2], p.syntax_number),
        "warning": hex_opt(c.alerts[3], p.warning),
        "caution": hex_opt(c.alerts[4], p.error),
    });

    let resolved_elements = json!({
        "headings_color": hex_opt(c.headings[0], p.text),
        "blockquote_color": hex_opt(c.quote_text, p.text_muted),
        "blockquote_bar_color": hex_opt(c.quote_bar, p.accent),
        "blockquote_bg": hex_opt(c.quote_bg, p.group_bg),
        "inline_code_color": hex_opt(c.inline_code_text, p.syntax_string),
        "inline_code_bg": hex_opt(c.inline_code_bg, p.group_bg),
        "inline_code_border": hex_opt(c.inline_code_border, p.border),
        "code_block_bg": hex_opt(c.code_bg, p.group_bg),
        "code_block_border": hex_opt(c.code_border, p.border),
        "table_header_bg": hex_opt(c.table_head, p.group_bg),
        "table_header_color": hex_opt(c.table_head_text, p.text),
        "table_stripe_bg": hex_opt(c.table_stripe, p.current_line),
        "table_border": hex_opt(c.table_border, p.border),
        "table_line": hex_opt(c.table_line, p.separator),
        "list_color": hex_opt(c.list_marker, p.text_muted),
        "hr_color": hex_opt(c.hr, p.border),
        "link_color": hex_opt(c.link, p.accent),
        "wikilink_color": hex_opt(c.wikilink, p.text),
        "wikilink_bg": hex_opt(
            c.wikilink_bg,
            c.wikilink.map_or_else(
                || p.text.alpha(if p.dark { 0.085 } else { 0.048 }),
                |t| t.alpha(if p.dark { 0.13 } else { 0.07 }),
            ),
        ),
        "wikilink_border": hex_opt(
            c.wikilink_border,
            c.wikilink.map_or_else(
                || p.text.alpha(if p.dark { 0.18 } else { 0.13 }),
                |t| t.alpha(if p.dark { 0.30 } else { 0.22 }),
            ),
        ),
        "wikilink_hover_bg": hex_opt(
            c.wikilink_hover_bg,
            c.wikilink.map_or_else(
                || p.text.alpha(if p.dark { 0.14 } else { 0.09 }),
                |t| t.alpha(if p.dark { 0.16 } else { 0.11 }),
            ),
        ),
        "strong_color": hex_opt(c.strong, p.text),
        "em_color": hex_opt(c.em, p.text),
        "mark_bg": hex_opt(c.mark_bg, p.warning.alpha(0.28)),
        "mark_color": hex_opt(c.mark_text, p.text),
    });

    let alerts_draft: Map<String, Value> = ALERT_KEYS
        .iter()
        .enumerate()
        .filter_map(|(i, k)| {
            draft.alerts[i]
                .as_ref()
                .map(|v| ((*k).to_owned(), Value::String(v.clone())))
        })
        .collect();

    let recipe_summary = recipe.map(|r| {
        let zh = r.summary(true);
        let en = r.summary(false);
        json!({
            "seed": r.seed.to_string(),
            "title_en": en.title,
            "title_zh": zh.title,
            "dimensions_en": en.dimensions,
            "dimensions_zh": zh.dimensions,
            "surface": format_color(en.surface),
            "accent": format_color(en.accent),
        })
    });

    json!({
        "toml": toml,
        "dark": effective_dark,
        "is_adaptive": draft.is_adaptive(),
        "meta": {
            "id": draft.id,
            "name": draft.name,
            "version": draft.version,
            "author": draft.author,
            "description": draft.description,
        },
        "palette": {
            "frame": draft.frame,
            "card": draft.card,
            "text": draft.text,
            "text_muted": draft.text_muted,
            "accent": draft.accent,
            "popup": draft.popup,
            "text_dim": draft.text_dim,
            "accent_fill": draft.accent_fill,
            "selection": draft.selection,
            "error": draft.error,
            "warning": draft.warning,
            "tinted_tab": draft.tinted_tab,
            "gutter": draft.gutter,
            "git": draft.git,
        },
        "chrome": draft.chrome,
        "syntax": draft.syntax,
        "alerts": alerts_draft,
        "ansi": draft.ansi,
        "elements": serialize_elements(draft),
        "typography": {
            "ui_font": draft.ui_font,
            "ui_cjk_font": draft.ui_cjk_font,
            "body_font": draft.body_font,
            "body_cjk_font": draft.body_cjk_font,
            "heading_font": draft.heading_font,
            "heading_cjk_font": draft.heading_cjk_font,
            "mono_font": draft.mono_font,
            "mono_cjk_font": draft.mono_cjk_font,
            "font_size": draft.font_size,
            "line_height": draft.line_height,
            "letter_spacing": draft.letter_spacing,
            "paragraph_gap": draft.paragraph_gap,
            "content_width": draft.content_width,
        },
        "layout": serialize_layout(draft),
        "resolved": {
            "palette": resolved_palette,
            "syntax": resolved_syntax,
            "ansi": resolved_ansi,
            "alerts": resolved_alerts,
            "elements": resolved_elements,
        },
        "diagnostics": diagnostics,
        "recipe_summary": recipe_summary,
    })
    .to_string()
}

fn parse_preview_mode(mode: &str) -> Result<Option<PreviewMode>, String> {
    match mode {
        "" | "auto" => Ok(None),
        "preview" => Ok(Some(PreviewMode::Preview)),
        "split" => Ok(Some(PreviewMode::Split)),
        "source" => Ok(Some(PreviewMode::Source)),
        other => Err(format!("unknown preview mode: {other}")),
    }
}

fn normalize_workspace_root(root: &str) -> String {
    let trimmed = root.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" {
        "/".to_owned()
    } else if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!("/{trimmed}")
    }
}

fn parse_workspace_files(files_json: &str) -> Result<Vec<(String, String)>, String> {
    let parsed: Value =
        serde_json::from_str(files_json).map_err(|e| format!("invalid workspace JSON: {e}"))?;
    let Some(items) = parsed.as_array() else {
        return Err("workspace files must be a JSON array".to_owned());
    };
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err(format!("workspace file at index {idx} must be an object"));
        };
        let Some(path) = obj.get("path").and_then(Value::as_str) else {
            return Err(format!(
                "workspace file at index {idx} missing string 'path'"
            ));
        };
        let Some(content) = obj.get("content").and_then(Value::as_str) else {
            return Err(format!(
                "workspace file at index {idx} missing string 'content'"
            ));
        };
        out.push((path.to_owned(), content.to_owned()));
    }
    Ok(out)
}
