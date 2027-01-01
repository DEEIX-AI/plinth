//! 安装前按内置英语目录核对 Fluent 消息和参数，不改变当前语言。
use super::{Bundle, Locale, catalog, variables::pattern_vars};
use fluent_bundle::FluentResource;
use fluent_syntax::ast;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use unic_langid::LanguageIdentifier;

type Messages = BTreeMap<String, BTreeSet<String>>;

// 先按内置目录校验消息和参数。旧语言包中仅在下表出现的消息不计入覆盖率，也不报为未知消息。
pub(super) const RETIRED_MESSAGES: &[&str] = &[
    "cmd-clean-unused-images",
    "plugin-install-language",
    "plugin-preview-language",
    "settings-section-fonts",
    "catalog-options",
    "catalog-tools",
    "catalog-writing",
    "plugin-applied",
    "plugin-asset-snippets",
    "plugin-awaits-grant",
    "plugin-changed",
    "plugin-configure",
    "plugin-cursor",
    "plugin-document",
    "plugin-enable",
    "plugin-enable-detail",
    "plugin-enable-title",
    "plugin-field-apply",
    "plugin-field-confirm",
    "plugin-field-flags",
    "plugin-field-hint",
    "plugin-field-invalid",
    "plugin-field-next",
    "plugin-field-off",
    "plugin-field-on",
    "plugin-field-value",
    "plugin-fix",
    "plugin-format",
    "plugin-git-hint",
    "plugin-git-url",
    "plugin-input-too-large",
    "plugin-inspect",
    "plugin-io",
    "plugin-local-manual",
    "plugin-lsp-clean",
    "plugin-lsp-completions",
    "plugin-lsp-diagnostics",
    "plugin-lsp-empty",
    "plugin-lsp-format",
    "plugin-lsp-hover",
    "plugin-lsp-invalid",
    "plugin-lsp-timeout",
    "plugin-lsp-unsupported",
    "plugin-none",
    "plugin-notification",
    "plugin-palette-label",
    "plugin-permissions",
    "plugin-permissions-info",
    "plugin-process",
    "plugin-process-hint",
    "plugin-program-missing",
    "plugin-review-long",
    "plugin-run-detail",
    "plugin-run-once",
    "plugin-run-title",
    "plugin-running",
    "plugin-selection",
    "plugin-shortcut-conflict",
    "plugin-snippet-choices",
    "plugin-source-git",
    "plugin-stale",
    "plugin-terminal",
    "plugin-terminal-disabled",
    "plugin-tool-empty",
    "plugin-tool-unchanged",
    "settings-extensions-beta-notice",
    "settings-extensions-l1-pending",
    "config-plugin-absolute-inside",
    "config-plugin-apply-twice",
    "config-plugin-bad-cwd",
    "config-plugin-bad-env-name",
    "config-plugin-bad-extension",
    "config-plugin-bad-file-name",
    "config-plugin-bad-host",
    "config-plugin-bad-local-bin",
    "config-plugin-bad-nearest",
    "config-plugin-bad-permission",
    "config-plugin-bad-platform-key",
    "config-plugin-bad-program",
    "config-plugin-bad-project-file",
    "config-plugin-bad-range",
    "config-plugin-bad-regex",
    "config-plugin-bad-target",
    "config-plugin-bad-url",
    "config-plugin-broken-pattern",
    "config-plugin-built-in-language",
    "config-plugin-candidate-count",
    "config-plugin-candidate-path",
    "config-plugin-confirm-run-on-save",
    "config-plugin-default-setting",
    "config-plugin-dialog-taken",
    "config-plugin-dialog-target",
    "config-plugin-direct-arguments",
    "config-plugin-discover-auto",
    "config-plugin-discover-name",
    "config-plugin-discover-pattern",
    "config-plugin-discover-variable",
    "config-plugin-empty-dialog",
    "config-plugin-exclusive",
    "config-plugin-expect-bool",
    "config-plugin-expect-bool-or-object",
    "config-plugin-expect-char",
    "config-plugin-expect-number",
    "config-plugin-expect-pair",
    "config-plugin-expect-scalars",
    "config-plugin-expect-string-or-object",
    "config-plugin-expect-string-or-strings",
    "config-plugin-extension-mismatch",
    "config-plugin-fallback-needs-setting",
    "config-plugin-files-reference",
    "config-plugin-flag-variable",
    "config-plugin-flags-condition",
    "config-plugin-group",
    "config-plugin-host-setting",
    "config-plugin-indent",
    "config-plugin-input-reference",
    "config-plugin-invalid-command",
    "config-plugin-invalid-dialog",
    "config-plugin-invalid-input",
    "config-plugin-invalid-row",
    "config-plugin-invalid-setting",
    "config-plugin-invocation-args",
    "config-plugin-invocation-shell",
    "config-plugin-limit",
    "config-plugin-line-break",
    "config-plugin-locale-missing-at",
    "config-plugin-locale-too-long",
    "config-plugin-lookup-env",
    "config-plugin-menu-icon",
    "config-plugin-min-above-max",
    "config-plugin-missing-choice",
    "config-plugin-needs-one",
    "config-plugin-nested-pattern",
    "config-plugin-no-platform-value",
    "config-plugin-not-an-option",
    "config-plugin-not-built-in-language",
    "config-plugin-not-for-secret",
    "config-plugin-not-for-type",
    "config-plugin-not-global-path",
    "config-plugin-not-increasing",
    "config-plugin-not-integer",
    "config-plugin-not-svg",
    "config-plugin-only-background",
    "config-plugin-option-labels",
    "config-plugin-out-of-range",
    "config-plugin-pattern-mismatch",
    "config-plugin-permission-variable",
    "config-plugin-plugin-dir-field",
    "config-plugin-program-arguments",
    "config-plugin-program-reference",
    "config-plugin-program-setting",
    "config-plugin-range",
    "config-plugin-repeated-program",
    "config-plugin-requires",
    "config-plugin-reserved-env",
    "config-plugin-row-only",
    "config-plugin-save-conflict",
    "config-plugin-save-interactive",
    "config-plugin-secret-condition",
    "config-plugin-secret-reference",
    "config-plugin-server-variable",
    "config-plugin-shadows-builtin",
    "config-plugin-shell-text",
    "config-plugin-snippet-location",
    "config-plugin-too-long",
    "config-plugin-too-many",
    "config-plugin-too-many-chars",
    "config-plugin-tool-variable",
    "config-plugin-uncovered",
    "config-plugin-uncovered-line",
    "config-plugin-uncovered-path",
    "config-plugin-uncovered-setting",
    "config-plugin-undeclared-platform",
    "config-plugin-unknown-command",
    "config-plugin-unknown-dialog",
    "config-plugin-unknown-icon",
    "config-plugin-unknown-input",
    "config-plugin-unknown-install",
    "config-plugin-unknown-pattern",
    "config-plugin-unknown-row",
    "config-plugin-unknown-setting",
    "config-plugin-unknown-variable",
    "config-plugin-unshown-value",
    "config-plugin-unused-platform-value",
    "config-plugin-upper-extension",
    "config-plugin-whole-argument",
    "git-remote-head-missing",
    "plugin-incompatible",
    "settings-plugin-permission-any-program",
    "settings-plugin-permission-folder",
    "settings-plugin-permission-invocation",
    "settings-plugin-permission-process",
    "settings-plugin-permission-program",
    "workspace-drop-file-ask",
    "workspace-drop-file-ask-detail",
    // 0.1.2 语言包中已移除的字体、笔记本和搜索提示。
    "settings-font-installed-other",
    "workspace-library-notes",
    "workspace-notebook-recent-folders",
    "workspace-notebook-search-keys",
    "workspace-notebook-search-limited",
    "workspace-notebook-search-placeholder",
    "workspace-notebook-search-results",
    "workspace-notebook-titles-only",
    "workspace-search-dialog-all",
    "workspace-search-dialog-all-types",
    "workspace-search-dialog-body",
    "workspace-search-dialog-filename",
    "workspace-search-dialog-hide-preview",
    "workspace-search-dialog-preview",
    "workspace-search-dialog-preview-select",
    "settings-language-menu-desc",
    "settings-tree-sort-order-desc",
    "settings-export-subpage-preset-desc",
    "catalog-reveal",
];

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
    /// 与宿主参数不一致的消息及其诊断。运行时跳过这些翻译，打包时报告错误。
    pub incompatible: BTreeMap<String, String>,
}

/// 检查语言标签、语法、重复键、消息参数与覆盖范围，不激活语言包。
///
/// # Errors
/// 语言包格式无效、键重复或没有可用的消息时返回错误。
pub fn check_language_pack(
    tag: &str,
    sources: &[(&str, &str)],
) -> Result<LanguageCoverage, String> {
    checked_bundle(tag, sources).map(|(_, coverage)| coverage)
}

/// Validate the original resources first so that dropping an obsolete
/// translation cannot hide a duplicate in this or another file.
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
        incompatible: BTreeMap::new(),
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
                if !RETIRED_MESSAGES.contains(&id) {
                    coverage.unknown.push(id.to_owned());
                }
                continue;
            };
            let Some(pattern) = &msg.value else {
                return Err(format!("{tag}/{file}: missing value for {id}"));
            };
            let mut vars = BTreeSet::new();
            pattern_vars(pattern, &mut vars);
            if &vars != expected {
                coverage.incompatible.insert(
                    id.to_owned(),
                    format!("{tag}/{file}: {id} expected {expected:?}, got {vars:?}"),
                );
                continue;
            }
            coverage.translated += 1;
        }
        bundle
            .add_resource(resource)
            .map_err(|errors| format!("{tag}/{file}: {errors:?}"))?;
    }
    if coverage.translated == 0 {
        return Err(coverage
            .incompatible
            .into_values()
            .next()
            .unwrap_or_else(|| format!("{tag}: no matching Plinth messages")));
    }
    if !coverage.incompatible.is_empty() {
        // Fluent allows attribute-only messages. Mask obsolete values after
        // duplicate checks so both direct lookups and references fall back.
        // Re-serializing the entire pack can change valid multiline patterns.
        let mut overrides = String::new();
        for id in coverage.incompatible.keys() {
            overrides.push_str(id);
            overrides.push_str(" =\n    .plinth-fallback = true\n");
        }
        let masks = FluentResource::try_new(overrides)
            .map_err(|(_, errors)| format!("{tag}: {errors:?}"))?;
        bundle.add_resource_overriding(masks);
    }
    Ok((bundle, coverage))
}
