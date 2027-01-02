//! 工作室的表单展示有效值。V2 导出只把表单里改过的属性写回原声明树。
use super::ThemeDraft;
use crate::ManifestError;
use toml::{Table, Value};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ComponentSource {
    declarations: Table,
    initial: Table,
}

impl ComponentSource {
    pub(super) fn new(source: &str, draft: &ThemeDraft) -> Result<Self, ManifestError> {
        Ok(Self {
            declarations: parse(source)?,
            initial: parse(&draft.write_fields(true))?,
        })
    }

    pub(super) fn export(&self, draft: &ThemeDraft) -> Result<String, ManifestError> {
        let edited = parse(&draft.write_fields(true))?;
        let mut out = self.declarations.clone();
        // 表单把拉丁字体与通用字体合并为一个列表。只有编辑过的列表才改用通用键。
        if let Some(typography) = out.get_mut("typography").and_then(Value::as_table_mut) {
            for (font, latin) in [
                ("ui_font", "ui_latin_font"),
                ("body_font", "body_latin_font"),
                ("heading_font", "heading_latin_font"),
                ("mono_font", "mono_latin_font"),
                ("math_font", "math_latin_font"),
            ] {
                let before = self.initial.get("typography").and_then(|t| t.get(font));
                let after = edited.get("typography").and_then(|t| t.get(font));
                if before != after {
                    typography.remove(latin);
                }
            }
        }
        apply_changes(&mut out, &self.initial, &edited);
        toml::to_string(&out).map_err(|e| ManifestError::from_msg(e.to_string()))
    }
}

fn parse(source: &str) -> Result<Table, ManifestError> {
    source
        .parse::<Table>()
        .map_err(|e| ManifestError::from_msg(e.to_string()))
}

// 表单中的表可能只包含一个可编辑属性。清除它时不能一并删除同表中的其他声明。
fn apply_changes(target: &mut Table, old: &Table, new: &Table) {
    for (key, value) in old {
        if !new.contains_key(key) {
            if let (Value::Table(before), Some(Value::Table(table))) = (value, target.get_mut(key))
            {
                apply_changes(table, before, &Table::new());
                if !table.is_empty() {
                    continue;
                }
            }
            target.remove(key);
        }
    }
    for (key, value) in new {
        if old.get(key) == Some(value) {
            continue;
        }
        if let Value::Table(after) = value {
            let mut table = match target.remove(key) {
                Some(Value::Table(t)) => t,
                _ => Table::new(),
            };
            let empty = Table::new();
            let before = old.get(key).and_then(Value::as_table).unwrap_or(&empty);
            apply_changes(&mut table, before, after);
            if !table.is_empty() {
                target.insert(key.clone(), Value::Table(table));
            }
        } else {
            target.insert(key.clone(), value.clone());
        }
    }
}
