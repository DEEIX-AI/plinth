//! 主题列表与桌面主题目录监听。

#![allow(
    clippy::disallowed_methods,
    reason = "themes live in the local application configuration directory"
)]

use plinth_theme::Theme;
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

#[derive(Default)]
pub(crate) struct ThemeRegistry {
    // 菜单命令使用稳定索引。失效主题保留索引，已经打开的菜单不会误选另一主题。
    custom: Vec<(String, Option<Arc<Theme>>)>,
    /// 来自已启用 L0 扩展的主题包（放在用户主题之后）。
    extension_themes: Vec<Arc<Theme>>,
    /// 来自已启用 L0 扩展的样式覆盖层（按加载顺序叠加在活动主题上）。
    style_overlays: Vec<plinth_theme::StyleOverlay>,
    #[cfg(not(target_arch = "wasm32"))]
    _watcher: Option<notify::RecommendedWatcher>,
    #[cfg(not(target_arch = "wasm32"))]
    user_dir: Option<std::path::PathBuf>,
}

impl ThemeRegistry {
    pub(crate) fn new(proxy: Option<&crate::plinth::WindowProxy>) -> Self {
        #[allow(unused_mut, reason = "native startup scans the user theme directory")]
        let mut registry = Self::default();
        #[cfg(not(target_arch = "wasm32"))]
        registry.init_desktop(proxy);
        #[cfg(target_arch = "wasm32")]
        let _ = proxy;
        registry
    }

    pub(crate) fn builtins() -> &'static [Arc<Theme>] {
        plinth_theme::builtin_themes()
    }

    pub(crate) fn set_extension_themes(&mut self, themes: Vec<Arc<Theme>>) {
        self.extension_themes = themes;
    }

    pub(crate) fn set_style_overlays(&mut self, overlays: Vec<plinth_theme::StyleOverlay>) {
        self.style_overlays = overlays;
    }

    pub(crate) fn with_overlays(&self, base: Arc<Theme>) -> Arc<Theme> {
        if self.style_overlays.is_empty() {
            base
        } else {
            Arc::new(plinth_theme::apply_style_overlays(
                &base,
                &self.style_overlays,
            ))
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn is_user_theme_index(&self, index: usize) -> bool {
        self.custom
            .get(index)
            .is_some_and(|(_, theme)| theme.is_some())
    }

    pub(crate) fn custom_entries(&self, dark: bool) -> impl Iterator<Item = (usize, &Arc<Theme>)> {
        let base = self.custom.len();
        self.custom
            .iter()
            .enumerate()
            .filter_map(move |(i, (_, theme))| {
                theme
                    .as_ref()
                    .filter(|theme| theme.variant(dark).is_some())
                    .map(|theme| (i, theme))
            })
            .chain(
                self.extension_themes
                    .iter()
                    .enumerate()
                    .filter(move |(_, theme)| theme.variant(dark).is_some())
                    .map(move |(i, theme)| (base + i, theme)),
            )
    }

    pub(crate) fn custom_by_index(&self, index: usize) -> Option<&Arc<Theme>> {
        if let Some((_, theme)) = self.custom.get(index) {
            return theme.as_ref();
        }
        self.extension_themes
            .get(index.saturating_sub(self.custom.len()))
    }

    pub(crate) fn find_custom(&self, id: &str) -> Option<&Arc<Theme>> {
        self.custom
            .iter()
            .find(|(key, _)| key == id)
            .and_then(|(_, theme)| theme.as_ref())
            .or_else(|| self.extension_themes.iter().find(|t| t.meta.id == id))
    }

    /// 读取本机保存、能由工作室无损往返的草稿。含高级选项的外部主题仍创建副本。
    pub(crate) fn saved_draft(&self, id: &str, dark: bool) -> Option<plinth_theme::ThemeDraft> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (id, dark);
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.saved_draft_desktop(id, dark)
        }
    }

    pub(crate) fn select(&self, id: Option<&str>, dark: bool) -> Arc<Theme> {
        if let Some(id) = id
            && let Some(theme) = self.find_custom(id)
            && theme.variant(dark).is_some()
        {
            return Arc::clone(theme);
        }
        if id.is_none() || id == Some(plinth_theme::DEFAULT_THEME_ID) {
            return Arc::clone(plinth_theme::default_theme());
        }
        let builtins = Self::builtins();
        let selected = builtins
            .iter()
            .find(|t| Some(t.meta.id.as_str()) == id)
            .unwrap_or(&builtins[0]);
        Arc::clone(selected)
    }
}

#[test]
fn retired_themes_fall_back_to_default_in_both_modes() {
    let registry = ThemeRegistry::default();
    for dark in [false, true] {
        for id in [
            None,
            Some("plinth-paper"),
            Some("plinth.ink"),
            Some("plinth.night"),
            Some("plinth-day"),
            Some("plinth.gothic"),
            Some("plinth.pixyll"),
        ] {
            assert_eq!(
                registry.select(id, dark).meta.id,
                plinth_theme::DEFAULT_THEME_ID
            );
        }
    }
}
