//! 资源扩展清单问题的原因与位置。

use plinth_i18n::t;

use crate::Json;

/// 清单路径中的一步。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// 对象的键。
    Key(String),
    /// 数组的序号，从 0 开始。
    Index(usize),
}

/// 问题在清单中的位置。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Spot {
    /// 从清单顶层起的路径。
    pub steps: Vec<Step>,
    /// 是否指向路径最后一个键本身，而不是它的值。
    pub key: bool,
    /// 直接给出的字节偏移，用于无法按路径定位的问题。
    pub offset: Option<usize>,
}

/// 清单中的一个问题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// 说明文字。
    pub message: String,
    /// 所在位置。
    pub spot: Spot,
    /// 是否为错误：条目或清单因此无效。否则是被忽略的内容。
    pub error: bool,
}

impl Found {
    /// 清单顶层的问题，路径从清单顶层起。
    pub fn top(issue: Issue) -> Self {
        Self {
            message: issue.text(),
            spot: issue.spot(Vec::new()),
            error: true,
        }
    }

    /// 位于清单文字中字节偏移 `offset` 处的问题。
    pub fn at_offset(reason: Reason, offset: usize) -> Self {
        Self {
            message: Issue::from(reason).text(),
            spot: Spot {
                offset: Some(offset),
                ..Spot::default()
            },
            error: true,
        }
    }
}

/// 解析清单时收集的问题。
#[derive(Debug, Default)]
pub(crate) struct Report {
    /// 按发现顺序排列的问题。
    pub found: Vec<Found>,
}

impl Report {
    /// 记下路径从清单顶层起的问题。
    pub fn top(&mut self, issue: Issue, error: bool) {
        self.found.push(Found {
            error,
            ..Found::top(issue)
        });
    }

    /// 记下 `contributes.<field>` 第 `index` 项（从 0 开始）的问题。
    pub fn entry(&mut self, field: &str, index: usize, item: &Json, issue: Issue, error: bool) {
        let reason = issue.text();
        let position = index + 1;
        let message = match entry_name(field, item) {
            Some(name) => t!(
                "config-plugin-entry-named",
                field = field,
                index = position,
                name = name,
                reason = reason
            ),
            None => t!(
                "config-plugin-entry",
                field = field,
                index = position,
                reason = reason
            ),
        };
        let mut steps = vec![
            Step::Key("contributes".to_owned()),
            Step::Key(field.to_owned()),
            Step::Index(index),
        ];
        let spot = issue.spot(std::mem::take(&mut steps));
        self.found.push(Found {
            message,
            spot,
            error,
        });
    }

    /// 记下重复键问题。
    pub fn duplicate_key(&mut self, root: &Json, steps: Vec<Step>, offset: usize) {
        self.record_path(root, steps, Reason::DuplicateKey);
        if let Some(found) = self.found.last_mut() {
            found.spot.offset = Some(offset);
        }
    }

    /// 记下缺失文件问题。
    pub fn missing_file(&mut self, root: &Json, steps: Vec<Step>, path: String) {
        self.record_path(root, steps, Reason::MissingFile(path));
    }

    /// 记下位于 `steps`（从清单顶层起）的问题。
    fn record_path(&mut self, root: &Json, steps: Vec<Step>, reason: Reason) {
        let key = matches!(reason, Reason::DuplicateKey);
        let error = !key;
        if let [
            Step::Key(top),
            Step::Key(field),
            Step::Index(index),
            rest @ ..,
        ] = steps.as_slice()
            && top == "contributes"
            && let Some(item) = root
                .get("contributes")
                .and_then(|value| value.get(field))
                .and_then(Json::as_array)
                .and_then(|items| items.get(*index))
        {
            let issue = Issue {
                reason,
                at: rest.to_vec(),
                key,
            };
            self.entry(field, *index, item, issue, error);
            return;
        }
        let issue = Issue {
            reason,
            at: steps,
            key,
        };
        self.top(issue, error);
    }
}

/// 返回条目用于说明文字的名称。没有时返回 `None`。
fn entry_name(field: &str, item: &Json) -> Option<String> {
    let object = item.as_object()?;
    let key = match field {
        "iconThemes" | "templates" | "panels" => "id",
        "localizations" => "locale",
        _ => return None,
    };
    let name = object.get(key)?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// 字段应有的值类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Expected {
    /// 对象。
    Object,
    /// 数组。
    Array,
    /// 字符串，可以为空。
    String,
    /// 字符串数组。
    Strings,
    /// 非空字符串。
    Text,
}

/// 一个清单问题，路径相对于所在条目或清单顶层。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Issue {
    pub reason: Reason,
    pub at: Vec<Step>,
    pub key: bool,
}

impl From<Reason> for Issue {
    fn from(reason: Reason) -> Self {
        Self {
            reason,
            at: Vec::new(),
            key: false,
        }
    }
}

impl Issue {
    pub fn at(mut self, key: &str) -> Self {
        self.at.insert(0, Step::Key(key.to_owned()));
        self
    }

    pub fn index(mut self, index: usize) -> Self {
        self.at.insert(0, Step::Index(index));
        self
    }

    pub fn on_key(mut self) -> Self {
        self.key = true;
        self
    }

    pub fn spot(self, mut base: Vec<Step>) -> Spot {
        base.extend(self.at);
        Spot {
            steps: base,
            key: self.key,
            offset: None,
        }
    }

    pub fn text(&self) -> String {
        self.reason.text(&format_path(&self.at))
    }
}

/// 清单问题的具体原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reason {
    RootNotObject,
    Syntax(String, usize, usize),
    Missing(&'static str),
    Type(Expected),
    Empty,
    NotOneOf(String, &'static [&'static str]),
    Duplicate(String),
    DuplicateKey,
    UnknownKey(Option<&'static str>, &'static [&'static str]),
    BadPluginId(String),
    BadId(String),
    DottedId(String),
    BadVersion(String),
    BadPath(String),
    BadLanguage(String),
    BadKey(String),
    KeyTaken(String),
    MissingFile(String),
    PermissionsUnsupported,
    TemplateCount,
    TemplateTitle,
    TemplatePath,
    PanelCount,
    PanelTitle,
    PanelDescription,
    PanelActions,
    PanelGroupCount,
    PanelGroupTitle,
    PanelTemplate(String),
}

fn format_path(steps: &[Step]) -> String {
    let mut out = String::new();
    for step in steps {
        match step {
            Step::Key(key) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(key);
            }
            Step::Index(index) => out.push_str(&format!("[{}]", index + 1)),
        }
    }
    out
}

/// 把文字写成带引号的 JSON 字符串。
pub(crate) fn quoted(text: &str) -> String {
    Json::String(text.to_owned()).compact()
}

/// 把一组取值写成带引号的列表，最后两项以「或」连接。
fn list<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    let values: Vec<String> = values.into_iter().map(quoted).collect();
    match values.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => {
            let head = head.join(t!("config-plugin-list-separator"));
            t!("config-plugin-list-or", head = head, last = last.as_str())
        }
    }
}

fn expected(kind: Expected) -> &'static str {
    match kind {
        Expected::Object => t!("config-plugin-expect-object"),
        Expected::Array => t!("config-plugin-expect-array"),
        Expected::String => t!("config-plugin-expect-string"),
        Expected::Strings => t!("config-plugin-expect-strings"),
        Expected::Text => t!("config-plugin-expect-text"),
    }
}

impl Reason {
    fn text(&self, path: &str) -> String {
        let named = |path: &str| {
            if path.is_empty() {
                t!("config-plugin-the-entry").to_owned()
            } else {
                t!("config-plugin-key", key = path)
            }
        };
        let joined = |name: &str| {
            if path.is_empty() {
                named(name)
            } else {
                named(&format!("{path}.{name}"))
            }
        };
        let key = named(path);
        let key = key.as_str();
        match self {
            Self::RootNotObject => t!("config-plugin-root-not-object").to_owned(),
            Self::Syntax(reason, line, column) => t!(
                "config-plugin-syntax",
                reason = reason.as_str(),
                line = *line,
                column = *column
            ),
            Self::Missing(name) => t!("config-plugin-missing", key = joined(name)),
            Self::Type(kind) => t!("config-plugin-type", key = key, expected = expected(*kind)),
            Self::Empty => t!("config-plugin-empty", key = key),
            Self::NotOneOf(value, values) => t!(
                "config-plugin-not-one-of",
                key = key,
                value = value.as_str(),
                values = list(values.iter().copied())
            ),
            Self::Duplicate(value) => {
                t!("config-plugin-duplicate", key = key, value = value.as_str())
            }
            Self::DuplicateKey => t!("config-plugin-duplicate-key", key = key),
            Self::UnknownKey(Some(name), _) => {
                t!(
                    "config-plugin-unknown-key-suggest",
                    key = key,
                    suggestion = *name
                )
            }
            Self::UnknownKey(None, values) => t!(
                "config-plugin-unknown-key",
                key = key,
                values = list(values.iter().copied())
            ),
            Self::BadPluginId(value) => t!(
                "config-plugin-bad-plugin-id",
                key = key,
                value = quoted(value)
            ),
            Self::BadId(value) => t!("config-plugin-bad-id", key = key, value = quoted(value)),
            Self::DottedId(value) => {
                t!("config-plugin-dotted-id", key = key, value = quoted(value))
            }
            Self::BadVersion(value) => {
                t!(
                    "config-plugin-bad-version",
                    key = key,
                    value = quoted(value)
                )
            }
            Self::BadPath(value) => t!("config-plugin-bad-path", key = key, value = quoted(value)),
            Self::BadLanguage(value) => {
                t!(
                    "config-plugin-bad-language",
                    key = key,
                    value = quoted(value)
                )
            }
            Self::BadKey(value) => t!("config-plugin-bad-key", key = key, value = quoted(value)),
            Self::KeyTaken(value) => {
                t!("config-plugin-key-taken", key = key, value = quoted(value))
            }
            Self::MissingFile(value) => {
                t!(
                    "config-plugin-missing-file",
                    key = key,
                    value = quoted(value)
                )
            }
            Self::PermissionsUnsupported => {
                t!("plugin-unsupported-resource", field = "permissions")
            }
            Self::TemplateCount => t!("config-plugin-template-count", limit = super::MAX_TEMPLATES),
            Self::TemplateTitle => t!("config-plugin-template-title", limit = super::MAX_TITLE),
            Self::TemplatePath => t!("config-plugin-template-path").to_owned(),
            Self::PanelCount => t!("config-plugin-panel-count").to_owned(),
            Self::PanelTitle => t!("config-plugin-panel-title", limit = super::MAX_TITLE),
            Self::PanelDescription => t!(
                "config-plugin-panel-description",
                limit = super::MAX_PANEL_DESCRIPTION
            ),
            Self::PanelActions => t!("config-plugin-panel-actions", limit = super::MAX_TEMPLATES),
            Self::PanelGroupCount => {
                t!(
                    "config-plugin-panel-group-count",
                    limit = super::MAX_PANEL_GROUPS
                )
            }
            Self::PanelGroupTitle => {
                t!("config-plugin-panel-group-title", limit = super::MAX_TITLE)
            }
            Self::PanelTemplate(id) => t!(
                "config-plugin-panel-template",
                key = key,
                value = quoted(id)
            ),
        }
    }
}

/// 返回 `allowed` 中与 `key` 拼写相近的键。
pub(crate) fn suggestion(
    key: &str,
    allowed: impl IntoIterator<Item = &'static str>,
) -> Option<&'static str> {
    let lower = key.to_ascii_lowercase();
    allowed
        .into_iter()
        .filter(|name| lower.len().abs_diff(name.len()) <= 2 || !key.is_ascii())
        .map(|name| (distance(&lower, &name.to_ascii_lowercase()), name))
        .filter(|(distance, name)| *distance <= 2.min(name.len() / 2))
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, name)| name)
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, left) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            let current = row[j + 1];
            row[j + 1] = (previous + usize::from(left != *right))
                .min(row[j] + 1)
                .min(current + 1);
            previous = current;
        }
    }
    row[b.len()]
}

/// 返回对象中不在 `allowed` 之中的键，每个键一项。
pub(crate) fn unknown_keys(item: &Json, allowed: &'static [&'static str]) -> Vec<Issue> {
    let Some(object) = item.as_object() else {
        return Vec::new();
    };
    object
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .map(|key| {
            Issue::from(Reason::UnknownKey(
                suggestion(key, allowed.iter().copied()),
                allowed,
            ))
            .at(key)
            .on_key()
        })
        .collect()
}

pub(crate) fn required<'a>(item: &'a Json, key: &'static str) -> Result<&'a Json, Issue> {
    item.get(key).ok_or_else(|| Reason::Missing(key).into())
}

pub(crate) fn string(value: &Json) -> Result<String, Issue> {
    crate::run::text(value).ok_or_else(|| Reason::Type(Expected::String).into())
}

pub(crate) fn text(value: &Json) -> Result<String, Issue> {
    crate::run::text(value)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| Reason::Type(Expected::Text).into())
}

pub(crate) fn text_field(item: &Json, key: &'static str) -> Result<String, Issue> {
    text(required(item, key)?).map_err(|issue| issue.at(key))
}

pub(crate) fn optional_string(item: &Json, key: &'static str) -> Result<String, Issue> {
    item.get(key).map_or_else(
        || Ok(String::new()),
        |value| string(value).map_err(|issue| issue.at(key)),
    )
}

pub(crate) fn choice(value: &Json, values: &'static [&'static str]) -> Result<&'static str, Issue> {
    value
        .as_str()
        .and_then(|text| values.iter().copied().find(|value| *value == text))
        .ok_or_else(|| Reason::NotOneOf(value.compact(), values).into())
}
