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
            initial: fields(draft)?,
        })
    }

    pub(super) fn export(&self, draft: &ThemeDraft) -> Result<String, ManifestError> {
        let mut out = self.declarations.clone();
        let edited = fields(draft)?;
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

// 只转换表单生成的字段，用户源码仍由清单解析器严格校验。
fn fields(draft: &ThemeDraft) -> Result<Table, ManifestError> {
    let mut fields = parse(&draft.write_fields())?;
    fields.remove("schema_version");
    for &(old, path) in crate::manifest::LAYOUT_PATHS {
        if let Some(value) = fields
            .get_mut("layout")
            .and_then(Value::as_table_mut)
            .and_then(|t| t.remove(old))
        {
            insert(&mut fields, path, value)?;
        }
    }
    // V1 的文本输出会把圆角保留一位小数，V2 在编辑前后都比较原数值。
    for (name, radius) in [
        ("inline_code", draft.inline_code.radius),
        ("code_block", draft.code_block.radius),
        ("table", draft.table.radius),
        ("checkbox", Some(draft.extra_style.checkbox.radius)),
        ("mark", Some(draft.extra_style.mark_radius)),
    ] {
        if let Some(section) = fields
            .get_mut("elements")
            .and_then(|t| t.get_mut(name))
            .and_then(Value::as_table_mut)
        {
            section.remove("radius");
        }
        if let Some(radius) = radius {
            insert(
                &mut fields,
                &format!("components.{name}.radius"),
                Value::Float(radius.into()),
            )?;
        }
    }
    Ok(fields)
}

fn insert(table: &mut Table, path: &str, value: Value) -> Result<(), ManifestError> {
    if let Some((name, rest)) = path.split_once('.') {
        let child = table
            .entry(name)
            .or_insert_with(|| Value::Table(Table::new()))
            .as_table_mut()
            .ok_or_else(|| ManifestError::from_msg(format!("invalid field: {path}")))?;
        insert(child, rest, value)
    } else {
        table.insert(path.into(), value);
        Ok(())
    }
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
