//! 用户配置的 JSONC 读取和 JSON 写回。

use super::schema::Field;
use super::*;

impl Config {
    /// 解析配置文件内容，返回设置和所有无法理解的地方；任何输入都不会 panic。
    ///
    /// 内容按 JSONC 解析：允许行注释、块注释、开头的 BOM，以及最后一项后面的逗号。
    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut config = Config::default();
        let mut problems = Vec::new();

        let Some((root, _)) = Json::parse_jsonc(text) else {
            problems.push(t!("config-invalid-json").to_owned());
            return (config, problems);
        };

        let Some(object) = root.as_object() else {
            problems.push(t!("config-root-not-object").to_owned());
            return (config, problems);
        };

        for &(name, fields) in Self::SECTIONS {
            if let Some(section) = object.get(name) {
                Self::read_section(&mut config, name, fields, section, &mut problems);
            }
        }
        for field in Self::TOP_LEVEL {
            if let Some(value) = object.get(field.key) {
                (field.read)(&mut config, value, field.key, &mut problems);
            }
        }
        for key in object.keys().filter(|key| {
            !Self::is_known(key) && !matches!(key.as_str(), "$schema" | "attribution")
        }) {
            problems.push(t!("config-unknown-key", key = key.as_str()));
        }

        (config, problems)
    }

    /// 序列化为缩进 2 个空格的 JSON，只写出有值的项。
    ///
    /// 各节和各项按固定顺序写出，按严格 JSON 编码，不写注释。
    pub fn to_json(&self) -> String {
        self.render(None)
    }

    /// 序列化为缩进 2 个空格的 JSON：各节和各项按 [`Config::SECTIONS`]、[`Config::TOP_LEVEL`] 的顺序写出，
    /// 只写出有值的项。
    ///
    /// `original` 是磁盘上原有配置的顶层对象和上次读入或写出该文件时的 `base`。给出时：
    ///
    /// - 相对 `base` 修改过的项写 `self` 中的值，`self` 中没有值的项不写出。
    /// - 没有修改的项和节按原文件写出，包括读入时报告并忽略的值（例如超出范围的值）。
    /// - 不认识的键原样保留：节内的键写在该节已知的项之后，顶层的键写在最后。
    pub(super) fn render(&self, original: Option<(&BTreeMap<String, Json>, &Config)>) -> String {
        /// 顶层的一项：按固定顺序写出的一节，或单个值。
        enum Entry<'a> {
            Section(Vec<(&'a str, Json)>),
            Value(Json),
        }

        let changed = |field: &Field<Self>| {
            original.is_none_or(|(_, base)| (field.write)(self) != (field.write)(base))
        };
        // 一项要写出的值：修改过的项取 `self` 中的值，没有修改的项取原文件同一对象（`old`）中的值。
        let value = |field: &Field<Self>, old: Option<&BTreeMap<String, Json>>| {
            if changed(field) {
                (field.write)(self)
            } else {
                old?.get(field.key).cloned()
            }
        };
        let root = original.map(|(root, _)| root);
        let mut entries = Vec::new();
        for &(name, fields) in Self::SECTIONS {
            let old = root.and_then(|root| root.get(name));
            if let Some(old) = old.filter(|old| old.as_object().is_none())
                && !fields.iter().any(changed)
            {
                // 原文件中这一节不是对象（读入时已报告并忽略），节内的项也没有修改：原样保留。
                entries.push((name, Entry::Value(old.clone())));
                continue;
            }
            let old = old.and_then(Json::as_object);
            let mut items: Vec<(&str, Json)> = fields
                .iter()
                .filter_map(|field| Some((field.key, value(field, old)?)))
                .collect();
            if let Some(old) = old {
                let unknown = old
                    .iter()
                    .filter(|(key, _)| Self::find(fields, key).is_none());
                items.extend(unknown.map(|(key, value)| (key.as_str(), value.clone())));
            }
            if !items.is_empty() {
                entries.push((name, Entry::Section(items)));
            }
        }
        for field in Self::TOP_LEVEL {
            if let Some(value) = value(field, root) {
                entries.push((field.key, Entry::Value(value)));
            }
        }
        if let Some(original) = root {
            let unknown = original.iter().filter(|(key, _)| !Self::is_known(key));
            entries.extend(unknown.map(|(key, value)| (key.as_str(), Entry::Value(value.clone()))));
        }

        let mut out = String::new();
        json::write_object(&mut out, 0, entries, |out, entry, indent| match entry {
            Entry::Section(items) => {
                let pairs = items.iter().map(|(key, value)| (*key, value));
                json::write_object(out, indent, pairs, |out, v, indent| {
                    v.write_into(out, indent)
                });
            }
            Entry::Value(value) => value.write_into(out, indent),
        });
        out.push('\n');
        out
    }
}
