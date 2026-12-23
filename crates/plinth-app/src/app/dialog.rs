//! 表单模态对话框：目录组改名、文件与文件夹改名以及笔记属性编辑的状态、布局计算与交互分发。

use std::path::PathBuf;

use plinth_editor::EntryKind;
use plinth_i18n::t;

use crate::app::{App, Focus, Hover, TextField};
use crate::layout::{DialogLayout, DialogPart};

#[cfg(not(target_arch = "wasm32"))]
mod extension;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use extension::{ExtensionPreview, PreviewSample};

/// 表单对话框中的一行只读信息。
pub(crate) struct QuestionValue {
    /// 名称。
    pub label: &'static str,
    /// 内容。
    pub text: String,
}

/// 表单对话框中的一个输入框。
pub(crate) struct QuestionInput {
    /// 名称。
    pub label: &'static str,
    /// 占位文字。
    pub placeholder: &'static str,
}

/// 表单对话框显示的内容。
pub(crate) struct QuestionView {
    /// 标题。
    pub title: String,
    /// 只读信息。
    pub values: Vec<QuestionValue>,
    /// 输入框。
    pub inputs: Vec<QuestionInput>,
}

impl QuestionView {
    /// 返回给一组目录起名的对话框内容：一个输入框。
    pub(super) fn rename_group() -> Self {
        Self {
            title: t!("workspace-group-rename-title").to_owned(),
            values: Vec::new(),
            inputs: vec![QuestionInput {
                label: t!("workspace-group-rename-label"),
                placeholder: t!("workspace-group-rename-placeholder"),
            }],
        }
    }

    /// 给文件或文件夹改名的对话框内容：一个输入框。
    pub(super) fn rename_entry(kind: EntryKind) -> Self {
        Self {
            title: match kind {
                EntryKind::Dir => t!("workspace-tree-rename-folder-title"),
                EntryKind::File => t!("workspace-tree-rename-file-title"),
            }
            .to_owned(),
            values: Vec::new(),
            inputs: vec![QuestionInput {
                label: t!("workspace-tree-rename-label"),
                placeholder: t!("workspace-tree-rename-placeholder"),
            }],
        }
    }

    /// 重命名工作区的对话框内容：一个输入框。
    pub(super) fn rename_workspace() -> Self {
        Self {
            title: t!("settings-workspace-rename-title").to_owned(),
            values: Vec::new(),
            inputs: vec![QuestionInput {
                label: t!("settings-workspace-rename-field"),
                placeholder: t!("settings-workspace-rename-placeholder"),
            }],
        }
    }

    /// 新建工作区的对话框内容：一个输入框。
    pub(super) fn new_workspace() -> Self {
        Self {
            title: t!("settings-workspace-new-title").to_owned(),
            values: Vec::new(),
            inputs: vec![QuestionInput {
                label: t!("settings-workspace-rename-field"),
                placeholder: t!("settings-workspace-new-placeholder"),
            }],
        }
    }
}

/// 表单对话框是哪一种。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FormKind {
    #[cfg(not(target_arch = "wasm32"))]
    Extension(Box<ExtensionPreview>),
    #[cfg(not(target_arch = "wasm32"))]
    PluginRepository(Option<String>),
    /// 本机插件的单步输入，编号用于拒绝上一轮的迟到提交。
    #[cfg(not(target_arch = "wasm32"))]
    Plugin {
        number: u64,
        title: String,
        detail: String,
    },
    /// 给窗口中的这组目录起名。
    RenameGroup,
    /// 给工作区中的文件或文件夹改名。
    RenameEntry {
        /// 原路径。
        path: PathBuf,
        /// 文件或文件夹。
        kind: EntryKind,
    },
    /// 新建内置工作区并为其命名。
    NewWorkspace,
    /// 重命名内置工作区。
    RenameWorkspace {
        /// 工作区目录路径。
        path: PathBuf,
    },
    /// 添加或编辑本地笔记的属性。
    Property(crate::app::preview::markdown::properties::PropertyEdit),
}

impl FormKind {
    /// 返回对话框的标题、只读项与输入框描述。
    pub(crate) fn view(&self) -> QuestionView {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::Extension(preview) => QuestionView {
                title: preview.release.name.clone(),
                values: vec![],
                inputs: vec![],
            },
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::PluginRepository(_) => QuestionView {
                title: t!("plugin-source-git").to_owned(),
                values: vec![QuestionValue {
                    label: t!("plugin-field-hint"),
                    text: t!("plugin-git-hint").to_owned(),
                }],
                inputs: vec![QuestionInput {
                    label: t!("plugin-git-url"),
                    placeholder: "https://example.org/author/plugin.git",
                }],
            },
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::Plugin { title, detail, .. } => QuestionView {
                title: title.clone(),
                values: if detail.is_empty() {
                    vec![]
                } else {
                    vec![QuestionValue {
                        label: t!("plugin-field-hint"),
                        text: detail.clone(),
                    }]
                },
                inputs: vec![QuestionInput {
                    label: t!("plugin-field-value"),
                    placeholder: "",
                }],
            },
            FormKind::RenameGroup => QuestionView::rename_group(),
            FormKind::RenameEntry { kind, .. } => QuestionView::rename_entry(*kind),
            FormKind::NewWorkspace => QuestionView::new_workspace(),
            FormKind::RenameWorkspace { .. } => QuestionView::rename_workspace(),
            FormKind::Property(edit) => edit.view(),
        }
    }
}

/// 表单对话框的状态。
pub(crate) struct FormDialog {
    /// 哪一种。
    pub kind: FormKind,
    /// 第一个输入框；打开对话框时就在这里输入。
    pub name: TextField,
    /// 第二个输入框。
    pub second: TextField,
    /// 第三个输入框。
    pub third: TextField,
    /// 键盘焦点所在的部件。
    pub focus: DialogPart,
    /// 上一次提交失败的原因，显示在按钮左侧。
    pub error: Option<String>,
    /// 打开对话框前的焦点，关闭以后还回去。
    back: Focus,
}

/// 表单当前主按钮的文字与可用状态。
pub(crate) struct FormPlan {
    /// 主按钮的字。
    pub confirm: &'static str,
    /// 主按钮能不能按。
    pub enabled: bool,
}

impl App {
    /// 关闭其他浮层，显示表单对话框：`name` 是它的第一个输入框，`focus` 是一开始的键盘焦点。
    pub(in crate::app) fn show_form_dialog(
        &mut self,
        kind: FormKind,
        name: TextField,
        focus: DialogPart,
    ) {
        if self.overlays.picker.open {
            self.close_picker();
        }
        if self.bars.goto_input.is_some() {
            self.close_prompt();
        }
        self.finish_name_input();
        #[cfg(not(target_arch = "wasm32"))]
        let in_settings = matches!(
            kind,
            FormKind::Extension(_) | FormKind::PluginRepository(_) | FormKind::Plugin { .. }
        ) && self.settings.open;
        #[cfg(target_arch = "wasm32")]
        let in_settings = false;
        if !in_settings {
            self.close_settings();
        }
        self.ime.field_preedit.clear();

        let back = match self.focus {
            focus if in_settings => focus,
            focus @ (Focus::Editor | Focus::Tree | Focus::Terminal) => focus,
            _ => Focus::Editor,
        };
        self.overlays.form_dialog = Some(FormDialog {
            kind,
            name,
            second: TextField::default(),
            third: TextField::default(),
            focus,
            error: None,
            back,
        });
        self.focus = Focus::Dialog;
        self.set_hover(Hover::None);
        self.request_redraw();
    }

    /// 关闭表单对话框，焦点还给打开之前的地方。
    pub(in crate::app) fn close_form_dialog(&mut self) {
        let Some(dialog) = self.overlays.form_dialog.take() else {
            return;
        };
        self.ime.field_preedit.clear();
        #[cfg(not(target_arch = "wasm32"))]
        if let FormKind::Plugin { number, .. } = dialog.kind {
            self.plugin_form_closed(number);
        }
        if self.focus == Focus::Dialog {
            self.focus = dialog.back;
        }
        self.update_cursor_icon();
        self.request_redraw();
    }

    /// 对话框的几何；窗口太小时卡片缩到窗口以内。
    pub(crate) fn dialog_layout(&self) -> DialogLayout {
        self.dialog_layout_with(|text| {
            self.frame.renderer.as_ref().map_or(0., |r| {
                r.measure(plinth_render::FontKind::Ui, self.fonts.ui, text)
            })
        })
    }

    pub(crate) fn dialog_layout_with(&self, _measure: impl FnMut(&str) -> f32) -> DialogLayout {
        let window = self.layout.window;
        match self.overlays.form_dialog.as_ref() {
            Some(dialog) => {
                #[cfg(not(target_arch = "wasm32"))]
                if let FormKind::Extension(preview) = &dialog.kind {
                    return DialogLayout::reading(
                        window,
                        &preview.description,
                        preview.extra_height(),
                        _measure,
                    );
                }
                let view = dialog.kind.view();
                DialogLayout::question(window, view.values.len(), view.inputs.len())
            }
            None => DialogLayout::default(),
        }
    }

    /// 按对话框当前填写的内容，计算主按钮的文字与可用状态。
    pub(crate) fn form_plan(&self, dialog: &FormDialog) -> FormPlan {
        match &dialog.kind {
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::Extension(preview) => FormPlan {
                confirm: if preview.installed.is_some() {
                    t!("plugin-update")
                } else {
                    t!("plugin-install")
                },
                enabled: preview.download_index(self).is_some(),
            },
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::PluginRepository(_) => FormPlan {
                confirm: t!("plugin-inspect"),
                enabled: plinth_config::plugin::valid_git_url(dialog.name.text().trim()),
            },
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::Plugin { .. } => FormPlan {
                confirm: t!("plugin-field-next"),
                enabled: true,
            },
            FormKind::Property(edit) => self.property_plan(edit, dialog),
            FormKind::RenameGroup => FormPlan {
                confirm: t!("workspace-group-rename-button"),
                enabled: true,
            },
            FormKind::RenameEntry { .. } => FormPlan {
                confirm: t!("workspace-tree-rename-button"),
                enabled: !dialog.name.text().trim().is_empty(),
            },
            FormKind::NewWorkspace => FormPlan {
                confirm: t!("settings-workspace-create-label"),
                enabled: !dialog.name.text().trim().is_empty(),
            },
            FormKind::RenameWorkspace { .. } => FormPlan {
                confirm: t!("settings-workspace-rename-label"),
                enabled: !dialog.name.text().trim().is_empty(),
            },
        }
    }

    /// 按主按钮或回车提交表单；不可提交时什么都不做。
    pub(in crate::app) fn submit_form_dialog(&mut self) {
        let Some(dialog) = &self.overlays.form_dialog else {
            return;
        };
        if !self.form_plan(dialog).enabled {
            return;
        }
        match dialog.kind.clone() {
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::Extension(preview) => {
                if let Some(index) = preview.download_index(self) {
                    self.close_form_dialog();
                    self.manage_plugin(crate::layout::PluginAction::Download(index));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::PluginRepository(target) => {
                let url = dialog.name.text().trim().to_owned();
                self.close_form_dialog();
                self.prepare_git_plugin(target, url);
            }
            #[cfg(not(target_arch = "wasm32"))]
            FormKind::Plugin { number, .. } => {
                self.plugin_submit(number, dialog.name.text().to_owned())
            }
            FormKind::RenameGroup => {
                let name = dialog.name.text().to_owned();
                self.close_form_dialog();
                self.rename_group(&name);
            }
            FormKind::RenameEntry { path, .. } => {
                let input = dialog.name.text().to_owned();
                if let Some(dialog) = &mut self.overlays.form_dialog {
                    dialog.error = None;
                }
                self.submit_rename(&path, &input);
            }
            FormKind::NewWorkspace => {
                let name = dialog.name.text().to_owned();
                self.close_form_dialog();
                self.create_named_managed_workspace(&name);
            }
            FormKind::RenameWorkspace { path } => {
                let name = dialog.name.text().to_owned();
                self.close_form_dialog();
                self.rename_workspace(&path, &name);
            }
            FormKind::Property(edit) => {
                if let Some(dialog) = &mut self.overlays.form_dialog {
                    dialog.error = None;
                }
                self.submit_property(edit);
            }
        }
        self.request_redraw();
    }

    /// 返回键盘焦点可停留的部件，按 `Tab` 的顺序排列。
    fn form_focus_order(&self) -> Vec<DialogPart> {
        let Some(dialog) = &self.overlays.form_dialog else {
            return Vec::new();
        };
        let plan = self.form_plan(dialog);
        let layout = self.dialog_layout();
        let mut order = Vec::new();
        if layout.branch.w > 0.0 {
            order.push(DialogPart::Branch);
        }
        if layout.second.w > 0.0 {
            order.push(DialogPart::Second);
        }
        if layout.third.w > 0.0 {
            order.push(DialogPart::Third);
        }
        order.push(DialogPart::Cancel);
        if plan.enabled {
            order.push(DialogPart::Confirm);
        }
        order
    }

    /// 将键盘焦点移到下一个部件（`back` 时为上一个，对应 `⇧Tab`），到达末尾时从头循环。
    pub(in crate::app) fn form_focus_move(&mut self, back: bool) {
        let order = self.form_focus_order();
        let Some(dialog) = &mut self.overlays.form_dialog else {
            return;
        };
        let current = order.iter().position(|&p| p == dialog.focus);
        if let Some(next) = crate::ui::headless::step_index(
            current,
            if back { -1 } else { 1 },
            order.len(),
            true,
            |_| false,
        ) {
            dialog.focus = order[next];
        }
        self.ime.field_preedit.clear();
        self.request_overlay_redraw();
    }

    /// 以空格、回车激活键盘焦点所在的部件（输入框除外）。
    pub(in crate::app) fn form_activate(&mut self) {
        let Some(part) = self.overlays.form_dialog.as_ref().map(|d| d.focus) else {
            return;
        };
        self.press_form_part(part);
    }

    /// 对话框中窗口坐标 (`x`, `y`) 处的部件；主按钮不可用时不算。
    pub(in crate::app) fn dialog_part_at(&self, x: f32, y: f32) -> Option<DialogPart> {
        let dialog = self.overlays.form_dialog.as_ref()?;
        let part = self
            .hits
            .dialog_footer
            .at(x, y)
            .copied()
            .or_else(|| self.dialog_layout().part_at(x, y))?;
        let plan = self.form_plan(dialog);
        match part {
            DialogPart::Confirm if !plan.enabled => None,
            part => Some(part),
        }
    }

    /// 处理对话框打开时的鼠标按下：点击卡片外部时关闭对话框，点击部件时执行其操作。
    pub(in crate::app) fn click_form_dialog(&mut self, x: f32, y: f32) {
        let layout = self.dialog_layout();
        if !layout.card.contains(x, y) {
            self.close_form_dialog();
            return;
        }
        match self.dialog_part_at(x, y) {
            Some(part @ (DialogPart::Branch | DialogPart::Second | DialogPart::Third)) => {
                self.focus = Focus::Dialog;
                if let Some(dialog) = &mut self.overlays.form_dialog {
                    dialog.focus = part;
                }
                self.click_field(x, y);
            }
            Some(part) => self.press_form_part(part),
            None => {}
        }
        self.request_redraw();
    }

    /// 执行点击（或以键盘激活）对话框中 `part` 的操作。
    fn press_form_part(&mut self, part: DialogPart) {
        match part {
            DialogPart::Close | DialogPart::Cancel => self.close_form_dialog(),
            DialogPart::Confirm | DialogPart::Branch | DialogPart::Second | DialogPart::Third => {
                self.submit_form_dialog();
            }
        }
        self.request_redraw();
    }

    /// 对话框打开时移动鼠标：只认对话框里的部件；在输入框里拖动时选择文字。
    pub(in crate::app) fn hover_form_dialog(
        &mut self,
        prev: Option<(f32, f32)>,
        (x, y): (f32, f32),
        modality_flipped: bool,
    ) {
        let prev_part = prev.and_then(|(px, py)| self.dialog_part_at(px, py));
        let part = self.dialog_part_at(x, y);
        if self.overlays.form_dialog.is_some() && (modality_flipped || prev_part != part) {
            self.request_overlay_redraw();
        }
        self.update_cursor_icon();
        if self.pointer.drag == crate::app::Drag::Field
            && let Some(field) = self.focused_field()
        {
            let pos = field.view.position_at_point(x, y);
            field.set_caret(pos, true);
            self.request_overlay_redraw();
        }
    }
}
