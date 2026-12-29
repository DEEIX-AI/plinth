//! Presets expand to the existing settings. No second source of truth after a manual edit.
use crate::app::App;
use plinth_config::{
    SurfaceStyle::{self, Card, Flat},
    TabStyle::{self, Joined, Pill},
};
use plinth_i18n::t;

struct Style {
    surfaces: [Option<SurfaceStyle>; 3],
    tabs: Option<TabStyle>,
    label: fn() -> &'static str,
}

const fn preset(
    [left, editor, right]: [SurfaceStyle; 3],
    tabs: TabStyle,
    label: fn() -> &'static str,
) -> Style {
    Style {
        surfaces: [Some(left), Some(editor), Some(right)],
        tabs: Some(tabs),
        label,
    }
}

const STYLES: &[Style] = &[
    Style {
        surfaces: [None; 3],
        tabs: None,
        label: || t!("settings-surface-theme"),
    },
    preset([Flat, Card, Flat], Pill, || t!("settings-workspace-paper")),
    preset([Flat, Flat, Flat], Joined, || t!("settings-workspace-flat")),
    preset([Card, Flat, Card], Pill, || t!("settings-workspace-panels")),
    preset([Card, Card, Card], Pill, || t!("settings-workspace-cards")),
    preset([Flat, Card, Flat], Joined, || t!("settings-workspace-book")),
];

pub(crate) fn indices() -> std::ops::Range<usize> {
    0..STYLES.len()
}

pub(crate) fn label(i: usize) -> &'static str {
    STYLES.get(i).map_or("", |s| (s.label)())
}

impl App {
    pub(in crate::app) fn workspace_style_index(&self) -> Option<usize> {
        let cfg = &self.config;
        let surfaces = [
            cfg.ui_sidebar_surface,
            cfg.ui_editor_surface,
            cfg.ui_right_sidebar_surface,
        ]
        .map(|s| s.filter(|s| *s != SurfaceStyle::Theme));
        STYLES
            .iter()
            .position(|s| s.surfaces == surfaces && s.tabs == cfg.ui_tab_style)
    }

    pub(in crate::app) fn set_workspace_style(&mut self, i: usize) {
        let Some(style) = STYLES.get(i) else { return };
        let cfg = &mut self.config;
        [
            cfg.ui_sidebar_surface,
            cfg.ui_editor_surface,
            cfg.ui_right_sidebar_surface,
        ] = style.surfaces;
        cfg.ui_tab_style = style.tabs;
        self.save_config();
        self.relayout();
        self.request_redraw();
    }
}
