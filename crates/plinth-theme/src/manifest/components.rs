//! 清单与有效样式之间的边界。工作区和文档共用一份组件样式。

use std::collections::BTreeMap;

use super::{Manifest, Result, invalid};
use crate::{
    Rgba, ThemeLayout, TypesetStyle,
    cascade::{Layers, ResolvedRadii, ResolvedStyles, SettingsSidebar, StyleLayer, TextRoles},
};

impl Manifest {
    pub(super) fn resolve_components(&mut self) -> Result<(ThemeLayout, ResolvedStyles)> {
        let layout = self.layout;
        reject_flat_fields(&layout, &self.elements)?;
        for group in &self.option_groups {
            reject_flat_fields(&group.layout.unwrap_or_default(), &group.elements)
                .map_err(|e| invalid(&format!("option_groups.{}", group.id), &e.0))?;
            for choice in &group.choices {
                reject_flat_fields(&choice.layout, &choice.elements).map_err(|e| {
                    invalid(
                        &format!("option_groups.{}.choices.{}", group.id, choice.id),
                        &e.0,
                    )
                })?;
            }
        }
        let declarations = StyleLayer {
            shape: self.shape.take().unwrap_or_default(),
            border: self.border.take().unwrap_or_default(),
            typography: TextRoles {
                ui: self.typography.ui.take().unwrap_or_default(),
            },
            components: self.components.take().unwrap_or_default(),
        };
        Ok((layout, Layers::new(&declarations).resolve()?))
    }
}

// 旧路径的报错指出对应的组件字段。
macro_rules! layout_paths {
    ($($field:ident => $path:literal),* $(,)?) => {
        #[cfg(test)]
        pub(crate) const LAYOUT_PATHS: &[(&str, &str)] = &[
            $((stringify!($field), $path)),*
        ];

        fn reject_flat_layout(layout: &ThemeLayout) -> Result<()> {
            $(if layout.$field.is_some() {
                return Err(invalid(concat!("layout.", stringify!($field)), concat!("use ", $path)));
            })*
            Ok(())
        }
    };
}

layout_paths! {
    card_border_width => "components.editor.border_width",
    sidebar_border_width => "components.sidebar.border_width",
    surface_border_style => "border.style",
    surface_radius => "components.editor.radius",
    sidebar_radius => "components.sidebar.radius",
    control_radius => "components.control.radius",
    popup_radius => "components.popup.radius",
    tab_radius => "components.tab.radius",
    selection_radius => "components.selection.radius",
    tree_radius => "components.file_tree.selected.radius",
    scrollbar_radius => "components.scrollbar.radius",
}

pub(crate) const ELEMENT_RADII: &[&str] =
    &["inline_code", "code_block", "table", "checkbox", "mark"];

fn reject_flat_fields(
    layout: &ThemeLayout,
    elements: &BTreeMap<String, toml::Table>,
) -> Result<()> {
    reject_flat_layout(layout)?;
    for &section in ELEMENT_RADII {
        if elements
            .get(section)
            .is_some_and(|t| t.contains_key("radius"))
        {
            return Err(invalid(
                &format!("elements.{section}.radius"),
                &format!("use components.{section}.radius"),
            ));
        }
    }
    Ok(())
}

impl ResolvedStyles {
    pub(super) fn resolve_settings_sidebar(
        &self,
        resolve: impl Fn(&str, &str) -> Result<Rgba>,
    ) -> Result<SettingsSidebar<Option<Rgba>>> {
        let s = &self.settings_sidebar;
        let color = |raw: &Option<crate::cascade::Resolved<String>>, name: &str| {
            raw.as_ref()
                .map(|entry| resolve(&entry.value, &format!("components.settings.sidebar.{name}")))
                .transpose()
        };
        Ok(SettingsSidebar {
            bg: color(&s.bg, "bg")?,
            text: color(&s.text, "text")?,
            icon: color(&s.icon, "icon")?,
            hover_bg: color(&s.hover_bg, "hover_bg")?,
            hover_text: color(&s.hover_text, "hover_text")?,
            selected_bg: color(&s.selected_bg, "selected_bg")?,
            selected_text: color(&s.selected_text, "selected_text")?,
            radius: s.radius.map(|r| r.value),
        })
    }

    pub(super) fn apply(&self, layout: &mut ThemeLayout, style: &mut TypesetStyle) {
        layout.card_border_width = self.editor_border_width.map(|r| r.value);
        layout.sidebar_border_width = self.sidebar_border_width.map(|r| r.value);
        layout.surface_border_style = self.border_style.map(|r| r.value);
        self.radii.apply(layout, style);
    }
}

impl ResolvedRadii {
    fn apply(&self, layout: &mut ThemeLayout, style: &mut TypesetStyle) {
        layout.surface_radius = self.editor.map(|r| r.value);
        layout.sidebar_radius = self.sidebar.map(|r| r.value);
        layout.control_radius = self.control.map(|r| r.value);
        layout.popup_radius = self.popup.map(|r| r.value);
        layout.tab_radius = self.tab.map(|r| r.value);
        layout.selection_radius = self.selection.map(|r| r.value);
        layout.scrollbar_radius = self.scrollbar.map(|r| r.value);
        layout.tree_radius = self.file_tree_selected.map(|r| r.value);
        if let Some(r) = self.inline_code {
            style.inline_code_radius = r.value;
        }
        if let Some(r) = self.code_block {
            style.code_radius = r.value;
        }
        if let Some(r) = self.table {
            style.table_radius = r.value;
        }
        if let Some(r) = self.checkbox {
            style.checkbox.radius = r.value;
        }
        if let Some(r) = self.mark {
            style.mark_radius = r.value;
        }
    }
}
