//! 「默认应用」分类模型、状态缓存与系统关联切换操作。
//!
//! macOS 上通过 `LaunchServices` 批量查询并设置各文档类型的默认打开方式；其他平台和单元测试
//! 中保持纯数据状态结构，测试模式下使用确定的模拟数据，避免修改本机的系统默认关联。

use plinth_i18n::t;

use super::*;

/// 「默认应用」分组中的文件分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DefaultAppCategory {
    /// Markdown 文档（`.md`、`.markdown`）。
    Markdown,
    /// PDF 文档（`.pdf`）。
    Pdf,
    /// 纯文本文件（`.txt`、`.text`、`.log`）。
    PlainText,
    /// 常见源代码文件。
    SourceCode,
    /// 配置与数据文件。
    DataFiles,
}

impl DefaultAppCategory {
    /// 所有分类的展示顺序。
    pub const ALL: [Self; 5] = [
        Self::Markdown,
        Self::Pdf,
        Self::PlainText,
        Self::SourceCode,
        Self::DataFiles,
    ];

    /// 该分类包含的文件扩展名（不含前导点）。
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Markdown => &["md", "markdown"],
            Self::Pdf => &["pdf"],
            Self::PlainText => &["txt", "text", "log"],
            Self::SourceCode => &[
                "swift", "c", "h", "cpp", "m", "mm", "py", "rb", "pl", "sh", "java", "js", "jsx",
                "ts", "tsx", "php", "astro", "go", "rs", "sql", "kt", "r",
            ],
            Self::DataFiles => &["json", "yaml", "yml", "xml", "css", "toml"],
        }
    }

    /// 分类包含多个扩展名时显示 `(i)` 详情按钮。
    pub const fn has_details(self) -> bool {
        self.extensions().len() > 1
    }

    /// 分类的本地化标题。
    pub fn label(self) -> &'static str {
        match self {
            Self::Markdown => t!("settings-default-app-category-markdown"),
            Self::Pdf => t!("settings-default-app-category-pdf"),
            Self::PlainText => t!("settings-default-app-category-plain-text"),
            Self::SourceCode => t!("settings-default-app-category-source-code"),
            Self::DataFiles => t!("settings-default-app-category-data-files"),
        }
    }

    /// 返回该分类在扁平列表 [`DefaultAppsState::items`] 中的起始与结束下标。
    fn slice_range(self) -> std::ops::Range<usize> {
        let mut start = 0;
        for cat in Self::ALL {
            let len = cat.extensions().len();
            if cat == self {
                return start..start + len;
            }
            start += len;
        }
        0..0
    }
}

/// 单个扩展名的默认打开应用缓存项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionAssociation {
    /// 不含前导点的扩展名。
    pub ext: &'static str,
    /// 当前默认应用是否为 Plinth。
    pub is_plinth: bool,
    /// 当前默认应用的本地化名称；未知或未设置时为 `None`。
    pub app_name: Option<String>,
}

/// 分类行右侧展示的汇总状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CategorySummary {
    /// 该分类下所有扩展名均已默认使用 Plinth。
    AllPlinth,
    /// 已有部分扩展名默认使用 Plinth（显示为 `n/m`）。
    Partial {
        /// 已使用 Plinth 的扩展名数量。
        plinth: usize,
        /// 分类下的扩展名总数。
        total: usize,
    },
    /// 展示单一代表性应用名（全部一致，或不超过 3 项且首项有明确默认应用）。
    App(String),
    /// 无明确默认应用（单项时显示「未设置」，多项时显示 `0/n`）。
    None,
}

/// 某个分类 `(i)` 详情浮层的当前状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DefaultAppPopoverState {
    /// 当前展开详情的分类。
    pub category: DefaultAppCategory,
    /// 详情列表的纵向滚动量（逻辑像素）。
    pub scroll: f32,
}

/// 「默认应用」分组的运行时缓存与浮层状态。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DefaultAppsState {
    /// 是否检测到可用的 `Plinth.app`（开发态未安装 `.app` 时为 `false`）。
    pub available: bool,
    /// 是否已完成至少一次查询或模拟数据初始化。
    pub loaded: bool,
    /// 所有分类的扩展名状态，按 [`DefaultAppCategory::ALL`] 顺序连续排列。
    pub items: Vec<ExtensionAssociation>,
    /// 当前打开的 `(i)` 详情浮层。
    pub popover: Option<DefaultAppPopoverState>,
}

impl DefaultAppsState {
    /// 按 [`DefaultAppCategory::ALL`] 顺序返回全部受管理扩展名。
    pub fn all_extensions() -> Vec<&'static str> {
        let mut exts = Vec::new();
        for cat in DefaultAppCategory::ALL {
            exts.extend_from_slice(cat.extensions());
        }
        exts
    }

    /// 返回分类 `cat` 对应的扩展名状态切片。
    pub fn category_items(&self, cat: DefaultAppCategory) -> &[ExtensionAssociation] {
        let range = cat.slice_range();
        self.items.get(range).unwrap_or(&[])
    }

    /// 计算分类 `cat` 在汇总行右侧应显示的状态。
    pub fn category_summary(&self, cat: DefaultAppCategory) -> CategorySummary {
        let items = self.category_items(cat);
        let total = if items.is_empty() {
            cat.extensions().len()
        } else {
            items.len()
        };
        if items.is_empty() {
            return CategorySummary::None;
        }
        let plinth_count = items.iter().filter(|item| item.is_plinth).count();
        if plinth_count == total {
            return CategorySummary::AllPlinth;
        }
        if plinth_count > 0 {
            return CategorySummary::Partial {
                plinth: plinth_count,
                total,
            };
        }
        if let Some(first) = items.first().and_then(|item| item.app_name.as_deref()) {
            let all_same = items
                .iter()
                .all(|item| item.app_name.as_deref() == Some(first));
            if all_same || total <= 3 {
                return CategorySummary::App(first.to_owned());
            }
        }
        if total > 1 {
            CategorySummary::Partial { plinth: 0, total }
        } else {
            CategorySummary::None
        }
    }

    /// 分类 `cat` 下所有扩展名是否均已默认使用 Plinth。
    pub fn category_all_plinth(&self, cat: DefaultAppCategory) -> bool {
        let items = self.category_items(cat);
        !items.is_empty() && items.iter().all(|item| item.is_plinth)
    }

    /// 是否仍有至少一个扩展名未设为 Plinth。
    pub fn any_not_plinth(&self) -> bool {
        if self.items.is_empty() {
            return true;
        }
        self.items.iter().any(|item| !item.is_plinth)
    }

    /// 全部受管理扩展名是否均已设为 Plinth。
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn all_plinth(&self) -> bool {
        !self.items.is_empty() && self.items.iter().all(|item| item.is_plinth)
    }

    /// 将状态转换为展示文本。
    pub fn summary_text(&self, cat: DefaultAppCategory) -> String {
        match self.category_summary(cat) {
            CategorySummary::AllPlinth => "Plinth".to_owned(),
            CategorySummary::Partial { plinth, total } => format!("{plinth}/{total}"),
            CategorySummary::App(name) => name,
            CategorySummary::None => t!("settings-default-app-none").to_owned(),
        }
    }

    #[cfg(test)]
    fn seed_mock(&mut self) {
        self.available = true;
        self.loaded = true;
        self.items = Self::all_extensions()
            .into_iter()
            .map(|ext| match ext {
                "md" | "markdown" => ExtensionAssociation {
                    ext,
                    is_plinth: false,
                    app_name: Some("Typora".to_owned()),
                },
                "pdf" => ExtensionAssociation {
                    ext,
                    is_plinth: false,
                    app_name: Some("Preview".to_owned()),
                },
                "txt" | "text" => ExtensionAssociation {
                    ext,
                    is_plinth: false,
                    app_name: Some("TextEdit".to_owned()),
                },
                "log" => ExtensionAssociation {
                    ext,
                    is_plinth: false,
                    app_name: Some("Console".to_owned()),
                },
                "go" | "rs" | "sql" | "kt" | "ts" | "r" | "astro" => ExtensionAssociation {
                    ext,
                    is_plinth: true,
                    app_name: Some("Plinth".to_owned()),
                },
                "swift" | "c" | "h" | "cpp" | "m" | "mm" => ExtensionAssociation {
                    ext,
                    is_plinth: false,
                    app_name: Some("Xcode".to_owned()),
                },
                "json" | "yaml" | "yml" | "toml" => ExtensionAssociation {
                    ext,
                    is_plinth: true,
                    app_name: Some("Plinth".to_owned()),
                },
                _ => ExtensionAssociation {
                    ext,
                    is_plinth: false,
                    app_name: Some("TextEdit".to_owned()),
                },
            })
            .collect();
    }
}

impl App {
    /// 刷新「默认应用」分组的关联缓存。
    pub(crate) fn refresh_default_apps(&mut self) {
        #[cfg(all(target_os = "macos", not(test)))]
        {
            let exts = DefaultAppsState::all_extensions();
            let (available, handlers) = crate::macos::query_default_apps(&exts);
            self.settings.default_apps.available = available;
            self.settings.default_apps.loaded = true;
            self.settings.default_apps.items = handlers
                .into_iter()
                .map(|h| ExtensionAssociation {
                    ext: h.ext,
                    is_plinth: h.is_plinth,
                    app_name: h.app_name,
                })
                .collect();
            self.settings.default_markdown_status = if !available {
                DefaultMarkdownStatus::Unavailable
            } else if self
                .settings
                .default_apps
                .category_all_plinth(DefaultAppCategory::Markdown)
            {
                DefaultMarkdownStatus::Default
            } else {
                DefaultMarkdownStatus::Available
            };
        }
        #[cfg(test)]
        if !self.settings.default_apps.loaded {
            self.settings.default_apps.seed_mock();
        }
    }

    /// 切换分类 `cat` 的 `(i)` 详情浮层。
    pub(in crate::app) fn toggle_default_app_popover(&mut self, cat: DefaultAppCategory) {
        if !cat.has_details() {
            return;
        }
        self.clear_writing_preview();
        self.settings.selected = Setting::DefaultMarkdownApp;
        let same = self
            .settings
            .default_apps
            .popover
            .is_some_and(|p| p.category == cat);
        self.settings.default_apps.popover = (!same).then_some(DefaultAppPopoverState {
            category: cat,
            scroll: 0.0,
        });
        self.request_redraw();
    }

    /// 关闭「默认应用」详情浮层；若此前为打开状态则返回 `true`。
    pub(in crate::app) fn close_default_app_popover(&mut self) -> bool {
        if self.settings.default_apps.popover.take().is_some() {
            self.request_redraw();
            true
        } else {
            false
        }
    }

    /// 将分类 `cat` 下的全部扩展名设为默认使用 Plinth。
    pub(in crate::app) fn apply_default_app_category(&mut self, cat: DefaultAppCategory) {
        self.settings.selected = Setting::DefaultMarkdownApp;
        if !self.settings.default_apps.available {
            return;
        }
        #[cfg(all(target_os = "macos", not(test)))]
        match crate::macos::set_default_app_for_extensions(cat.extensions()) {
            Ok(()) => {
                self.refresh_default_apps();
                self.flash_done(t!("settings-default-app-set-toast", category = cat.label()));
            }
            Err(error) => self.notify(
                NoticeKind::Error,
                t!("settings-default-markdown-app-failed", error = error),
            ),
        }
        #[cfg(test)]
        {
            let range = cat.slice_range();
            if let Some(items) = self.settings.default_apps.items.get_mut(range) {
                for item in items {
                    item.is_plinth = true;
                    item.app_name = Some("Plinth".to_owned());
                }
            }
            if cat == DefaultAppCategory::Markdown {
                self.settings.default_markdown_status = DefaultMarkdownStatus::Default;
            }
            self.flash_done(t!("settings-default-app-set-toast", category = cat.label()));
        }
        self.request_redraw();
    }

    /// 将分类 `cat` 下下标为 `ext_index` 的单个扩展名设为默认使用 Plinth。
    pub(in crate::app) fn apply_default_app_extension(
        &mut self,
        cat: DefaultAppCategory,
        ext_index: usize,
    ) {
        self.settings.selected = Setting::DefaultMarkdownApp;
        if !self.settings.default_apps.available {
            return;
        }
        let Some(&ext) = cat.extensions().get(ext_index) else {
            return;
        };
        #[cfg(all(target_os = "macos", not(test)))]
        match crate::macos::set_default_app_for_extensions(&[ext]) {
            Ok(()) => {
                self.refresh_default_apps();
                self.flash_done(t!(
                    "settings-default-app-set-toast",
                    category = format!(".{ext}")
                ));
            }
            Err(error) => self.notify(
                NoticeKind::Error,
                t!("settings-default-markdown-app-failed", error = error),
            ),
        }
        #[cfg(test)]
        {
            let global_index = cat.slice_range().start + ext_index;
            if let Some(item) = self.settings.default_apps.items.get_mut(global_index) {
                item.is_plinth = true;
                item.app_name = Some("Plinth".to_owned());
            }
            self.flash_done(t!(
                "settings-default-app-set-toast",
                category = format!(".{ext}")
            ));
        }
        self.request_redraw();
    }

    /// 将所有受管理扩展名全部设为默认使用 Plinth。
    pub(in crate::app) fn apply_default_app_all(&mut self) {
        self.settings.selected = Setting::DefaultMarkdownApp;
        if !self.settings.default_apps.available || !self.settings.default_apps.any_not_plinth() {
            return;
        }
        #[cfg(all(target_os = "macos", not(test)))]
        {
            let exts: Vec<&str> = self
                .settings
                .default_apps
                .items
                .iter()
                .filter(|item| !item.is_plinth)
                .map(|item| item.ext)
                .collect();
            let target = if exts.is_empty() {
                DefaultAppsState::all_extensions()
            } else {
                exts
            };
            match crate::macos::set_default_app_for_extensions(&target) {
                Ok(()) => {
                    self.refresh_default_apps();
                    self.flash_done(t!("settings-default-app-set-all-toast"));
                }
                Err(error) => self.notify(
                    NoticeKind::Error,
                    t!("settings-default-markdown-app-failed", error = error),
                ),
            }
        }
        #[cfg(test)]
        {
            for item in &mut self.settings.default_apps.items {
                item.is_plinth = true;
                item.app_name = Some("Plinth".to_owned());
            }
            self.settings.default_markdown_status = DefaultMarkdownStatus::Default;
            self.flash_done(t!("settings-default-app-set-all-toast"));
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn categories_have_unique_extensions_and_expected_details_flags() {
        let mut seen = HashSet::new();
        for cat in DefaultAppCategory::ALL {
            assert!(!cat.extensions().is_empty());
            assert_eq!(cat.has_details(), cat != DefaultAppCategory::Pdf);
            for &ext in cat.extensions() {
                assert!(seen.insert(ext), "duplicate extension: {ext}");
            }
        }
    }

    #[test]
    fn category_summary_formats_all_states() {
        let mut state = DefaultAppsState {
            available: true,
            loaded: true,
            items: DefaultAppsState::all_extensions()
                .into_iter()
                .map(|ext| ExtensionAssociation {
                    ext,
                    is_plinth: false,
                    app_name: None,
                })
                .collect(),
            popover: None,
        };

        assert_eq!(
            state.category_summary(DefaultAppCategory::Pdf),
            CategorySummary::None
        );

        assert_eq!(
            state.category_summary(DefaultAppCategory::SourceCode),
            CategorySummary::Partial {
                plinth: 0,
                total: DefaultAppCategory::SourceCode.extensions().len()
            }
        );

        let txt_start = DefaultAppCategory::PlainText.slice_range().start;
        state.items[txt_start].app_name = Some("TextEdit".to_owned());
        state.items[txt_start + 1].app_name = Some("TextEdit".to_owned());
        state.items[txt_start + 2].app_name = Some("Console".to_owned());
        assert_eq!(
            state.category_summary(DefaultAppCategory::PlainText),
            CategorySummary::App("TextEdit".to_owned())
        );

        let md_start = DefaultAppCategory::Markdown.slice_range().start;
        state.items[md_start].is_plinth = true;
        state.items[md_start].app_name = Some("Plinth".to_owned());
        assert_eq!(
            state.category_summary(DefaultAppCategory::Markdown),
            CategorySummary::Partial {
                plinth: 1,
                total: 2
            }
        );

        state.items[md_start + 1].is_plinth = true;
        state.items[md_start + 1].app_name = Some("Plinth".to_owned());
        assert_eq!(
            state.category_summary(DefaultAppCategory::Markdown),
            CategorySummary::AllPlinth
        );
        assert!(state.category_all_plinth(DefaultAppCategory::Markdown));
        assert!(!state.all_plinth());
        assert!(state.any_not_plinth());
    }
}
