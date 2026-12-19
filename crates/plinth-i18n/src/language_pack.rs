//! 安装前按内置英语目录核对 Fluent 消息和参数，不改变当前语言。
use super::{Bundle, Locale, catalog};
use fluent_bundle::FluentResource;
use fluent_syntax::ast;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use unic_langid::LanguageIdentifier;

/// 收集 `pattern` 中引用的参数名。
pub(super) fn pattern_vars(pattern: &ast::Pattern<&str>, vars: &mut BTreeSet<String>) {
    for element in &pattern.elements {
        if let ast::PatternElement::Placeable { expression } = element {
            expression_vars(expression, vars);
        }
    }
}

/// 收集 `expression` 中引用的参数名，包括选择表达式各分支中的引用。
fn expression_vars(expression: &ast::Expression<&str>, vars: &mut BTreeSet<String>) {
    match expression {
        ast::Expression::Select { selector, variants } => {
            inline_vars(selector, vars);
            for variant in variants {
                pattern_vars(&variant.value, vars);
            }
        }
        ast::Expression::Inline(inline) => inline_vars(inline, vars),
    }
}

/// 收集行内表达式 `inline` 中引用的参数名。
fn inline_vars(inline: &ast::InlineExpression<&str>, vars: &mut BTreeSet<String>) {
    match inline {
        ast::InlineExpression::VariableReference { id } => {
            vars.insert(id.name.to_owned());
        }
        ast::InlineExpression::FunctionReference { arguments, .. } => {
            for argument in &arguments.positional {
                inline_vars(argument, vars);
            }
            for argument in &arguments.named {
                inline_vars(&argument.value, vars);
            }
        }
        ast::InlineExpression::Placeable { expression } => expression_vars(expression, vars),
        _ => {}
    }
}

type Messages = BTreeMap<String, BTreeSet<String>>;

fn english() -> &'static Messages {
    static CATALOG: OnceLock<Messages> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut messages = Messages::new();
        for (_, content) in catalog::sources(Locale::FALLBACK) {
            let resource = fluent_syntax::parser::parse(content).expect("built-in English catalog");
            for entry in resource.body {
                if let ast::Entry::Message(msg) = entry
                    && let Some(pattern) = &msg.value
                {
                    let mut vars = BTreeSet::new();
                    pattern_vars(pattern, &mut vars);
                    messages.insert(msg.id.name.to_owned(), vars);
                }
            }
        }
        messages
    })
}

/// 外部语言包相对于此版本内置英文界面的覆盖情况。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageCoverage {
    /// 当前版本可用的消息数。
    pub translated: usize,
    /// 当前版本的消息总数。
    pub total: usize,
    /// 其他版本的消息或拼写错误的键。
    pub unknown: Vec<String>,
}

/// 检查语言标签、语法、重复键、消息参数与覆盖范围，不激活语言包。
///
/// # Errors
/// 翻译参数与宿主约定不同、没有可识别的消息，或语言包无法加载时返回错误。
pub fn check_language_pack(
    tag: &str,
    sources: &[(&str, &str)],
) -> Result<LanguageCoverage, String> {
    checked_bundle(tag, sources).map(|(_, coverage)| coverage)
}

/// Both activation and inspection must validate the same messages and variables.
pub(super) fn checked_bundle(
    tag: &str,
    sources: &[(&str, &str)],
) -> Result<(super::Bundle, LanguageCoverage), String> {
    let langid: LanguageIdentifier = tag
        .parse()
        .map_err(|err| format!("invalid locale tag `{tag}`: {err}"))?;
    let mut bundle = Bundle::new_concurrent(vec![langid]);
    bundle.set_use_isolating(false);
    let catalog = english();
    let mut coverage = LanguageCoverage {
        translated: 0,
        total: catalog.len(),
        unknown: Vec::new(),
    };
    for &(file, source) in sources {
        let resource = FluentResource::try_new(source.to_owned())
            .map_err(|(_, errors)| format!("{tag}/{file}: {errors:?}"))?;
        for entry in resource.entries() {
            let ast::Entry::Message(msg) = entry else {
                continue;
            };
            let id = msg.id.name;
            let Some(expected) = catalog.get(id) else {
                coverage.unknown.push(id.to_owned());
                continue;
            };
            let Some(pattern) = &msg.value else {
                return Err(format!("{tag}/{file}: missing value for {id}"));
            };
            let mut vars = BTreeSet::new();
            pattern_vars(pattern, &mut vars);
            if &vars != expected {
                return Err(format!(
                    "{tag}/{file}: {id} expected {expected:?}, got {vars:?}"
                ));
            }
            coverage.translated += 1;
        }
        bundle
            .add_resource(resource)
            .map_err(|errors| format!("{tag}/{file}: {errors:?}"))?;
    }
    if coverage.translated == 0 {
        return Err(format!("{tag}: no matching Plinth messages"));
    }
    Ok((bundle, coverage))
}
