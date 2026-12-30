//! 清单与有效样式之间的边界。工作区和文档共用一份组件样式。

use std::collections::BTreeMap;

use super::{Manifest, Result, invalid};
use crate::{
    Rgba, ThemeLayout, TypesetStyle,
    cascade::{Layers, ResolvedRadii, ResolvedStyles, SettingsSidebar, StyleLayer, TextRoles},
};

impl Manifest {
    // 只在读取清单时区分格式。布局、排版与绘制使用相同的有效值。
    pub(super) fn resolve_components(&mut self) -> Result<(ThemeLayout, Option<ResolvedStyles>)> {
        let mut raw = std::mem::take(&mut self.layout);
        match self.schema_version {
            1 => {
                if self.shape.is_some() {
                    return Err(invalid("shape", "requires schema_version = 2"));
                }
                if self.border.is_some() {
                    return Err(invalid("border", "requires schema_version = 2"));
                }
                if self.components.is_some() {
                    return Err(invalid("components", "requires schema_version = 2"));
                }
                // 旧工作室保存过该开关。仅容忍当时导出的布尔值。
                if raw.get("compact_search").is_some_and(toml::Value::is_bool) {
                    raw.remove("compact_search");
                }
                Ok((layout(raw)?, None))
            }
            2 => {
                let layout = layout(raw)?;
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
                Ok((layout, Some(Layers::new(&declarations).resolve()?)))
            }
            _ => Err(invalid("schema_version", "expected 1 or 2")),
        }
    }
}

fn layout(raw: toml::Table) -> Result<ThemeLayout> {
    toml::Value::Table(raw)
        .try_into::<ThemeLayout>()
        .map_err(|e| invalid("layout", &e.to_string()))
}

// V2 中已迁移属性只允许一种写法。其他布局和文档属性仍走共用的校验器。
fn reject_flat_fields(
    layout: &ThemeLayout,
    elements: &BTreeMap<String, toml::Table>,
) -> Result<()> {
    for (explicit, old, new) in [
        (
            layout.card_border_width.is_some(),
            "layout.card_border_width",
            "components.editor.border_width",
        ),
        (
            layout.sidebar_border_width.is_some(),
            "layout.sidebar_border_width",
            "components.sidebar.border_width",
        ),
        (
            layout.surface_border_style.is_some(),
            "layout.surface_border_style",
            "border.style",
        ),
    ] {
        if explicit {
            return Err(invalid(old, &format!("use {new}")));
        }
    }
    for (path, value, component) in [
        ("layout.surface_radius", layout.surface_radius, "editor"),
        ("layout.sidebar_radius", layout.sidebar_radius, "sidebar"),
        ("layout.control_radius", layout.control_radius, "control"),
        ("layout.popup_radius", layout.popup_radius, "popup"),
        ("layout.tab_radius", layout.tab_radius, "tab"),
        (
            "layout.selection_radius",
            layout.selection_radius,
            "selection",
        ),
        (
            "layout.tree_radius",
            layout.tree_radius,
            "file_tree.selected",
        ),
        (
            "layout.scrollbar_radius",
            layout.scrollbar_radius,
            "scrollbar",
        ),
    ] {
        if value.is_some() {
            return Err(invalid(path, &format!("use components.{component}.radius")));
        }
    }
    for section in ["inline_code", "code_block", "table", "checkbox", "mark"] {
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
