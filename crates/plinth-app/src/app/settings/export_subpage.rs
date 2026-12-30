//! 「导入与导出 › 导出预设管理」二级页面状态、复制/删除/切换与参数持久化逻辑。

use plinth_config::{ExportImageScale, ExportPreset, FrontMatterExport, PdfPageSize};
use plinth_i18n::t;

use crate::app::App;
use crate::app::settings::ActiveSubpage;
use crate::layout::Setting;

/// 「导出预设管理」二级页面状态。
#[derive(Debug, Clone, PartialEq)]
pub struct ExportSubpageState {
    /// 当前正在二级页中编辑的预设 ID。
    pub preset_id: String,
    /// 返回入口页时恢复的滚动位置。
    pub return_scroll: f32,
}

impl App {
    /// 打开「导入与导出 › 导出预设管理」二级页面。
    pub(crate) fn open_export_subpage(&mut self) {
        self.prepare_settings_subpage(Setting::ExportPresetsManager);
        let return_scroll = self.settings.scroll;
        let preset_id = self.registries.export_presets.active_id.clone();
        let subpage = ActiveSubpage::Export(ExportSubpageState {
            preset_id,
            return_scroll,
        });
        self.enter_settings_subpage(subpage, Setting::ExportSubpagePreset);
    }

    /// 返回当前在二级页中被选中的预设下标。
    pub(crate) fn export_subpage_selected_index(&self) -> usize {
        let Some(sub) = self.settings.export_subpage() else {
            return 0;
        };
        self.registries
            .export_presets
            .presets
            .iter()
            .position(|preset| preset.id == sub.preset_id)
            .unwrap_or(0)
    }

    /// 返回当前在二级页中被选中的导出预设。
    pub(crate) fn export_subpage_preset(&self) -> &ExportPreset {
        let idx = self.export_subpage_selected_index();
        &self.registries.export_presets.presets[idx]
    }

    /// 在二级页内切换当前正在编辑的导出预设。
    pub(crate) fn export_subpage_select_preset(&mut self, index: usize) {
        if self.settings.export_subpage().is_none() {
            return;
        }
        let Some(preset_id) = self
            .registries
            .export_presets
            .presets
            .get(index)
            .map(|preset| preset.id.clone())
        else {
            return;
        };
        self.settings_leave_field();
        if let Some(sub) = self.settings.export_subpage_mut() {
            sub.preset_id = preset_id;
            self.request_redraw();
        }
    }

    /// 将二级页当前编辑的预设设为全应用正在使用的导出预设。
    pub(crate) fn export_subpage_apply_active(&mut self) {
        let idx = self.export_subpage_selected_index();
        self.select_export_preset(idx);
        let name = self.export_preset_label(idx).into_owned();
        self.flash_done(t!("settings-export-subpage-applied", name = name));
    }

    /// 基于二级页当前预设复制出一份可独立修改的新预设。
    pub(crate) fn export_subpage_duplicate(&mut self) {
        let source = self.export_subpage_preset().clone();
        let idx = self.export_subpage_selected_index();
        let base_label = self.export_preset_label(idx).into_owned();

        let mut seq = 1usize;
        let id = loop {
            let candidate = format!("custom-{seq}");
            if !self
                .registries
                .export_presets
                .presets
                .iter()
                .any(|preset| preset.id == candidate)
            {
                break candidate;
            }
            seq += 1;
        };
        let suffix = t!("settings-export-subpage-copy-suffix");
        let name = format!("{base_label} {suffix}");
        let mut copy = source;
        copy.id = id.clone();
        copy.name = name;

        self.registries.export_presets.upsert(copy);
        if let Some(sub) = self.settings.export_subpage_mut() {
            sub.preset_id = id;
        }
        self.persist_export_presets();
        self.flash_done(t!("settings-export-subpage-duplicated"));
        self.request_redraw();
    }

    /// 删除二级页当前选中的自定义预设（内置 `default` 或唯一预设受保护）。
    pub(crate) fn export_subpage_delete(&mut self) {
        let idx = self.export_subpage_selected_index();
        let id = self.registries.export_presets.presets[idx].id.clone();
        if !self.export_subpage_can_delete() {
            return;
        }
        if self.registries.export_presets.remove(&id) {
            self.sync_active_preset_to_config();
            if let Some(sub) = self.settings.export_subpage_mut() {
                sub.preset_id = self.registries.export_presets.active_id.clone();
            }
            // 删除后可能切回不可删除的内置预设。焦点退到相邻的「复制」，Tab 接着进入 PDF 设置。
            if self.settings.selected == Setting::ExportSubpageDelete {
                self.settings.selected = Setting::ExportSubpageDuplicate;
            }
            self.persist_export_presets();
            self.flash_done(t!("settings-export-subpage-deleted"));
            self.request_redraw();
        }
    }

    /// 返回当前选中的预设是否允许删除（至少保留 1 项且禁止删除内置 `default`）。
    pub(crate) fn export_subpage_can_delete(&self) -> bool {
        let idx = self.export_subpage_selected_index();
        let preset = &self.registries.export_presets.presets[idx];
        self.registries.export_presets.presets.len() > 1 && preset.id != "default"
    }

    /// 返回「导出预设管理」二级页名称文本框的当前展示值与占位符。
    pub(crate) fn export_subpage_field_display(&self) -> (Option<String>, &'static str) {
        (
            self.settings
                .export_subpage()
                .map(|_| self.export_subpage_preset().name.clone()),
            t!("settings-export-subpage-name-placeholder"),
        )
    }

    /// 开始编辑「导出预设管理」二级页预设名称文本框时读取初始文本。
    pub(super) fn export_subpage_field_raw(&self) -> Option<String> {
        self.settings
            .export_subpage()
            .map(|_| self.export_subpage_preset().name.clone())
    }

    /// 提交「导出预设管理」二级页预设名称文本框的新值并退出编辑态。
    pub(super) fn commit_export_subpage_name(&mut self, value: Option<String>) -> bool {
        self.set_export_subpage_name(value);
        self.finish_setting_edit();
        true
    }

    /// 更新当前编辑预设的显示名称。
    pub(crate) fn set_export_subpage_name(&mut self, name: Option<String>) {
        let Some(trimmed) = name.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) else {
            return;
        };
        self.mutate_selected_export_preset(|preset| preset.name = trimmed);
    }

    /// 更新当前编辑预设的 PDF 纸张规格。
    pub(crate) fn set_export_subpage_pdf_page_size(&mut self, size: PdfPageSize) {
        self.mutate_selected_export_preset(|preset| preset.pdf_page_size = size);
    }

    /// 更新当前编辑预设的 PDF 书签大纲开关。
    pub(crate) fn set_export_subpage_pdf_outline(&mut self, on: bool) {
        self.mutate_selected_export_preset(|preset| preset.pdf_include_outline = on);
    }

    /// 更新当前编辑预设的 PDF 页眉页脚开关。
    pub(crate) fn set_export_subpage_pdf_header_footer(&mut self, on: bool) {
        self.mutate_selected_export_preset(|preset| preset.pdf_header_footer = on);
    }

    /// 更新当前编辑预设的 PNG 长图分辨率倍率。
    pub(crate) fn set_export_subpage_image_scale(&mut self, scale: ExportImageScale) {
        self.mutate_selected_export_preset(|preset| preset.image_scale = scale.as_f32());
    }

    /// 更新当前编辑预设的 HTML 内联资源开关。
    pub(crate) fn set_export_subpage_html_inline_assets(&mut self, on: bool) {
        self.mutate_selected_export_preset(|preset| preset.html_inline_assets = on);
    }

    /// 更新当前编辑预设的 HTML 侧边目录开关。
    pub(crate) fn set_export_subpage_html_outline(&mut self, on: bool) {
        self.mutate_selected_export_preset(|preset| preset.html_include_outline = on);
    }

    /// 更新当前编辑预设的 Markdown Front Matter 处理策略。
    pub(crate) fn set_export_subpage_markdown_front_matter(&mut self, mode: FrontMatterExport) {
        self.mutate_selected_export_preset(|preset| preset.markdown_front_matter = mode);
    }

    /// 更新当前编辑预设的 Markdown `[[双链]]` 转换开关。
    pub(crate) fn set_export_subpage_markdown_wikilinks(&mut self, on: bool) {
        self.mutate_selected_export_preset(|preset| preset.markdown_wikilinks_to_relative = on);
    }

    fn mutate_selected_export_preset(&mut self, edit: impl FnOnce(&mut ExportPreset)) {
        let idx = self.export_subpage_selected_index();
        let Some(preset) = self.registries.export_presets.presets.get_mut(idx) else {
            return;
        };
        edit(preset);
        let edited_active = preset.id == self.registries.export_presets.active_id;
        if edited_active {
            self.sync_active_preset_to_config();
        }
        self.persist_export_presets();
        self.request_redraw();
    }

    fn sync_active_preset_to_config(&mut self) {
        let preset = self.registries.export_presets.active().clone();
        self.config.export_pdf_page_size = Some(preset.pdf_page_size);
        self.config.export_pdf_include_outline = Some(preset.pdf_include_outline);
        self.config.export_pdf_header_footer = Some(preset.pdf_header_footer);
        self.config.export_image_scale = Some(ExportImageScale::from_f32(preset.image_scale));
        self.config.export_html_inline_assets = Some(preset.html_inline_assets);
        self.config.export_html_include_outline = Some(preset.html_include_outline);
        self.config.export_markdown_front_matter = Some(preset.markdown_front_matter);
        self.config.export_markdown_wikilinks_to_relative =
            Some(preset.markdown_wikilinks_to_relative);
        self.save_config();
    }

    fn persist_export_presets(&mut self) {
        #[cfg(all(not(target_arch = "wasm32"), not(test)))]
        if let Some(path) = plinth_config::export_presets_path()
            && let Err(error) = self.registries.export_presets.save_to(&path)
        {
            self.notify(
                crate::app::NoticeKind::Error,
                t!("export-failed", error = error.to_string()),
            );
        }
    }
}
