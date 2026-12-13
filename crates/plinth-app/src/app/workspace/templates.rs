//! 新建笔记模板选择器：汇总内置常用模板、工作区自定义模板目录与已启用扩展模板。

use std::path::Path;

use plinth_i18n::t;

use super::*;
use crate::app::input::palette::{matched, needle, rate};
use crate::extensions::registry::LoadedTemplateEntry;

/// 模板选择器中的单条模板记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TemplateEntry {
    pub(crate) title: String,
    pub(crate) source: String,
    pub(crate) content: String,
}

fn local_date_stamp() -> String {
    let (y, m, d, _, _, _) = crate::system::local_time();
    format!("{y:04}-{m:02}-{d:02}")
}

fn expand_placeholders(raw: &str, title: &str, date: &str) -> String {
    raw.replace("{{date}}", date).replace("{{title}}", title)
}

fn is_markdown_template_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

fn collect_workspace_templates(root: &Path, date: &str, out: &mut Vec<TemplateEntry>) {
    let source = t!("tpl-source-workspace").to_owned();
    for dir_name in ["templates", ".templates"] {
        let dir = root.join(dir_name);
        if !plinth_backend::fs::is_dir(&dir) {
            continue;
        }
        let Ok(entries) = plinth_backend::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| !plinth_backend::fs::is_dir(p) && is_markdown_template_file(p))
            .collect();
        files.sort();
        for path in files {
            let Ok(raw) = plinth_backend::fs::read_to_string(&path) else {
                continue;
            };
            let title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Template")
                .to_owned();
            let content = expand_placeholders(&raw, &title, date);
            out.push(TemplateEntry {
                title,
                source: source.clone(),
                content,
            });
        }
    }
}

fn builtin_templates(date: &str) -> Vec<TemplateEntry> {
    let source = t!("tpl-source-builtin").to_owned();
    let specs = [
        (t!("tpl-daily-note"), t!("tpl-daily-note-body")),
        (t!("tpl-meeting-notes"), t!("tpl-meeting-notes-body")),
        (t!("tpl-tech-design"), t!("tpl-tech-design-body")),
        (t!("tpl-article-draft"), t!("tpl-article-draft-body")),
        (t!("tpl-weekly-review"), t!("tpl-weekly-review-body")),
    ];
    specs
        .into_iter()
        .map(|(title, body)| TemplateEntry {
            title: title.to_owned(),
            source: source.clone(),
            content: expand_placeholders(body, title, date),
        })
        .collect()
}

/// 汇总当前可用的模板列表（工作区自定义模板、内置模板、扩展模板）。
pub(crate) fn collect_templates(
    root: Option<&Path>,
    ext_templates: &[LoadedTemplateEntry],
    extensions_enabled: bool,
) -> Vec<TemplateEntry> {
    let date = local_date_stamp();
    let mut out = Vec::new();
    if let Some(dir) = root {
        collect_workspace_templates(dir, &date, &mut out);
    }
    out.extend(builtin_templates(&date));
    if extensions_enabled {
        for tpl in ext_templates {
            out.push(TemplateEntry {
                title: tpl.title.clone(),
                source: tpl.extension_id.clone(),
                content: expand_placeholders(&tpl.content, &tpl.title, &date),
            });
        }
    }
    out
}

fn template_rank(needle: &[char], entry: &TemplateEntry) -> Option<u32> {
    [entry.title.as_str(), entry.source.as_str()]
        .into_iter()
        .filter_map(|text| rate(needle, text))
        .min()
}

impl App {
    /// 打开「从模板新建…」选择器，按名称或来源搜索模板并创建未命名笔记。
    pub(in crate::app) fn open_template_picker(&mut self) {
        let entries = collect_templates(
            self.editor.root(),
            &self.extensions.templates,
            self.extensions_enabled(),
        );
        self.finish_name_input();
        self.overlays.picker.places = None;
        self.overlays.picker.notebook = None;
        self.overlays.picker.property = None;
        self.overlays.picker.folders = false;
        self.overlays.picker.languages = false;
        self.overlays.picker.themes = false;
        self.overlays.picker.theme_rows.clear();
        self.overlays.picker.recent_only = false;
        self.overlays.picker.local_history = false;
        self.overlays.picker.history_entries.clear();
        self.overlays.picker.templates = true;
        self.overlays.picker.template_entries = entries;
        self.overlays.picker.open = true;
        self.overlays.picker.doc = self.editor.active().map(|d| d.id);
        self.overlays.picker.input.set_text("");
        self.focus = Focus::Picker;
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    pub(in crate::app) fn template_picker_refresh(&mut self) {
        let needle = needle(self.overlays.picker.input.text());
        let entries = &self.overlays.picker.template_entries;
        if needle.is_empty() {
            self.overlays.picker.hits = (0..entries.len()).collect();
            return;
        }
        let mut ranked: Vec<(u32, usize)> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| template_rank(&needle, entry).map(|rank| (rank, i)))
            .collect();
        ranked.sort();
        self.overlays.picker.hits = ranked.into_iter().map(|(_, i)| i).collect();
    }

    pub(crate) fn template_picker_matched(&self, row: usize) -> (Vec<usize>, Vec<usize>) {
        let needle = needle(self.overlays.picker.input.text());
        let Some(entry) = self
            .overlays
            .picker
            .hits
            .get(row)
            .and_then(|&i| self.overlays.picker.template_entries.get(i))
            .filter(|_| !needle.is_empty())
        else {
            return (Vec::new(), Vec::new());
        };
        let in_title = matched(&needle, &entry.title);
        if in_title.is_empty() {
            (Vec::new(), matched(&needle, &entry.source))
        } else {
            (in_title, Vec::new())
        }
    }

    pub(in crate::app) fn template_picker_accept(&mut self) {
        let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(entry) = self.overlays.picker.template_entries.get(idx).cloned() else {
            return;
        };
        self.close_picker();
        self.new_file_from_template(&entry.content);
    }

    /// 在系统文件管理器中打开当前工作区自定义模板目录（优先沿用 `.templates`，否则自动创建 `templates`）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn open_templates_dir(&mut self) {
        let Some(root) = self.editor.root() else {
            return;
        };
        let preferred = root.join("templates");
        let hidden = root.join(".templates");
        let dir = if !plinth_backend::fs::is_dir(&preferred) && plinth_backend::fs::is_dir(&hidden)
        {
            hidden
        } else {
            preferred
        };
        if let Err(error) = plinth_backend::fs::create_dir_all(&dir) {
            self.flash(t!("settings-link-open-failed", error = error.to_string()));
            return;
        }
        if cfg!(test) {
            return;
        }
        if let Err(error) = crate::system::open_with_default_app(&dir) {
            self.flash(t!("settings-link-open-failed", error = error.to_string()));
        }
    }
}
