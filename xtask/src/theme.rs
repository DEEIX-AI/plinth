//! 处理无窗口主题命令。

use std::{fs, io::Write, path::Path};

use plinth_theme::{Diagnostics, Scheme, Theme, load_dir};
use serde_json::{Value, json};

use crate::commands::{CliError, ExitCode, Result};

pub(crate) fn run(args: &[&str], json_output: bool) -> Result<(String, ExitCode)> {
    match args {
        ["migrate", input, output] => {
            migrate(Path::new(input), Path::new(output))?;
            let message = if json_output {
                json_line(&json!({ "manifest": output }))?
            } else {
                format!("{output}\n")
            };
            Ok((message, ExitCode::Ok))
        }
        ["check", dir] => {
            let (_, diagnostics) = load_dir(Path::new(dir));
            let exit = if diagnostics.passed() { ExitCode::Ok } else { ExitCode::Other };
            let output = if json_output {
                json_line(&serde_json::to_value(&diagnostics).map_err(std::io::Error::other).map_err(CliError::io)?)?
            } else {
                report(&diagnostics)
            };
            Ok((output, exit))
        }
        ["list"] => list(json_output).map(|output| (output, ExitCode::Ok)),
        ["init", dir, options @ ..] => {
            let details = init(Path::new(dir), options)?;
            let output = if json_output { json_line(&details)? } else { format!("{}\n", Path::new(dir).join("theme.toml").display()) };
            Ok((output, ExitCode::Ok))
        }
        [] | ["--help" | "-h"] => Ok((
            "cargo xtask theme check DIR [--json]\ncargo xtask theme migrate INPUT.toml OUTPUT.toml [--json]\ncargo xtask theme init DIR --id ID --name NAME [--scheme light|dark|auto] [--json]\ncargo xtask theme list [--json]\n".to_owned(), ExitCode::Ok,
        )),
        _ => Err(CliError::usage("expected theme check, migrate, init or list")),
    }
}

fn json_line(data: &Value) -> Result<String> {
    serde_json::to_string(data)
        .map(|value| value + "\n")
        .map_err(std::io::Error::other)
        .map_err(CliError::io)
}

fn sanitize_terminal_text(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\t' | '\n' | '\r' => Some(' '),
            c if c.is_control()
                || matches!(
                    c,
                    '\u{061C}'
                        | '\u{200E}'
                        | '\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                ) =>
            {
                None
            }
            c => Some(c),
        })
        .collect()
}

fn report(diagnostics: &Diagnostics) -> String {
    use std::fmt::Write as _;

    let mut output = if diagnostics.passed() {
        "Theme check passed.\n".to_owned()
    } else {
        "Theme check failed.\n".to_owned()
    };
    for error in &diagnostics.errors {
        let _ = writeln!(output, "error: {}", sanitize_terminal_text(error));
    }
    for warning in &diagnostics.warnings {
        let _ = writeln!(output, "warning: {}", sanitize_terminal_text(warning));
    }
    for ratio in &diagnostics.contrast_ratios {
        let _ = writeln!(
            output,
            "{}.{}: {:.3}:1 (minimum {}:1)",
            ratio.variant, ratio.pair, ratio.ratio, ratio.minimum
        );
    }
    output
}

fn list(json_output: bool) -> Result<String> {
    let mut rows = Vec::new();
    let mut text = String::new();
    let mut add = |id: &str, theme: Option<&Theme>, builtin: bool, diagnostics: Diagnostics| {
        use std::fmt::Write as _;
        let status = match (
            builtin,
            diagnostics.passed(),
            diagnostics.warnings.is_empty(),
        ) {
            (true, ..) | (_, true, true) => "ok",
            (_, true, false) => "warning",
            _ => "error",
        };
        let display_name =
            sanitize_terminal_text(theme.map_or("", |theme| theme.meta.name.as_str()));
        let _ = writeln!(
            text,
            "{}\t{display_name}\t{status}",
            sanitize_terminal_text(id),
        );
        rows.push(json!({
            "id": id, "name": theme.map(|theme| &theme.meta.name),
            "scheme": theme.map(|theme| theme.meta.scheme),
            "builtin": builtin, "status": status, "errors": diagnostics.errors, "warnings": diagnostics.warnings,
        }));
    };
    for theme in plinth_theme::builtin_themes() {
        let mut diagnostics = plinth_theme::validate(theme);
        diagnostics
            .warnings
            .retain(|warning| !warning.starts_with("description:"));
        add(&theme.meta.id, Some(theme), true, diagnostics);
    }
    if let Some(root) = plinth_config::files::themes_dir() {
        let paths = match fs::read_dir(&root) {
            Ok(entries) => entries
                .filter_map(|entry| {
                    match entry.and_then(|entry| Ok((entry.file_type()?, entry.path()))) {
                        Ok((kind, path)) if kind.is_dir() || kind.is_symlink() => Some(Ok(path)),
                        Ok(_) => None,
                        Err(error) => Some(Err(error)),
                    }
                })
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(CliError::io)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(CliError::io(e)),
        };
        let mut paths = paths;
        paths.sort();
        for path in paths {
            if let Some(id) = path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|id| plinth_theme::valid_id(id))
            {
                let (theme, diagnostics) = load_dir(&path);
                add(id, theme.as_ref(), false, diagnostics);
            }
        }
    }
    if json_output {
        json_line(&json!(rows))
    } else {
        Ok(text)
    }
}

fn init(dir: &Path, options: &[&str]) -> Result<Value> {
    let mut id = None;
    let mut name = None;
    let mut scheme = None;
    let mut options = options.iter();
    while let Some(&flag) = options.next() {
        let value = options
            .next()
            .ok_or_else(|| CliError::usage(format!("{flag} requires a value")))?;
        let target = match flag {
            "--id" => &mut id,
            "--name" => &mut name,
            "--scheme" => &mut scheme,
            _ => return Err(CliError::usage(format!("unknown option {flag}"))),
        };
        if target.replace(*value).is_some() {
            return Err(CliError::usage(format!("duplicate option {flag}")));
        }
    }
    let id = id
        .filter(|id| plinth_theme::valid_id(id) && !id.starts_with("plinth."))
        .ok_or_else(|| CliError::usage("--id requires a namespaced user ID such as author.name"))?;
    let name = name
        .filter(|name| !name.trim().is_empty() && !name.chars().any(char::is_control))
        .ok_or_else(|| CliError::usage("--name requires a display name"))?;
    if dir.file_name().and_then(|n| n.to_str()) != Some(id) {
        return Err(CliError::usage("the directory name must match --id"));
    }
    let scheme = match scheme.unwrap_or("light") {
        "light" => Scheme::Light,
        "dark" => Scheme::Dark,
        "auto" => Scheme::Auto,
        _ => return Err(CliError::usage("--scheme must be light, dark or auto")),
    };
    let mode = match scheme {
        Scheme::Light => "light",
        Scheme::Dark => "dark",
        Scheme::Auto => "auto",
    };
    let mut source = format!(
        "schema_version = 2\nid = \"{id}\"\nname = {}\nversion = \"1.0.0\"\ndescription = \"A Plinth theme\"\ncolor_scheme = \"{mode}\"\n",
        json!(name)
    );
    let light = "frame = \"#eeede8\"\ncard = \"#faf9f6\"\ntext = \"#252725\"\ntext_muted = \"#595d57\"\naccent = \"#27624b\"\n";
    let dark = "frame = \"#151719\"\ncard = \"#202325\"\ntext = \"#ebedea\"\ntext_muted = \"#b6bdb6\"\naccent = \"#8ac6ac\"\n";
    let typography = "\n[typography]\nletter_spacing = 0.0\n";
    match scheme {
        Scheme::Light => source.push_str(&format!("\n[palette]\n{light}{typography}")),
        Scheme::Dark => source.push_str(&format!("\n[palette]\n{dark}{typography}")),
        Scheme::Auto => source.push_str(&format!(
            "\n[light.palette]\n{light}\n[dark.palette]\n{dark}{typography}"
        )),
    }
    fs::create_dir_all(dir).map_err(CliError::io)?;
    let metadata = fs::symlink_metadata(dir).map_err(CliError::io)?;
    if !metadata.is_dir() {
        return Err(CliError::usage(
            "expected a package directory without symlinks",
        ));
    }
    let manifest = dir.join("theme.toml");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&manifest)
        .and_then(|mut file| file.write_all(source.as_bytes()))
        .map_err(CliError::io)?;
    Ok(json!({ "id": id, "scheme": scheme, "manifest": manifest }))
}

// 一次性转换独立文件。旧字段只在开发工具中读取，应用只加载转换并校验后的清单。
fn migrate(input: &Path, output: &Path) -> Result<()> {
    use toml::{Table, Value};

    fn field(key: &str, value: Value) -> Value {
        Value::Table(Table::from_iter([(key.to_owned(), value)]))
    }

    let source = fs::read_to_string(input).map_err(CliError::io)?;
    let mut theme = source
        .parse::<Table>()
        .map_err(|e| CliError::usage(e.to_string()))?;
    if theme.get("schema_version").and_then(Value::as_integer) != Some(1)
        || ["components", "shape", "border"]
            .iter()
            .any(|k| theme.contains_key(*k))
    {
        return Err(CliError::usage("expected an unmixed V1 theme"));
    }
    theme.insert("schema_version".into(), Value::Integer(2));
    let mut components = Table::new();
    if let Some(layout) = theme.get_mut("layout").and_then(Value::as_table_mut) {
        if layout.get("compact_search").is_some_and(Value::is_bool) {
            layout.remove("compact_search");
        }
        let border = layout.remove("surface_border_style");
        for (field, component, property) in [
            ("card_border_width", "editor", "border_width"),
            ("sidebar_border_width", "sidebar", "border_width"),
            ("surface_radius", "editor", "radius"),
            ("sidebar_radius", "sidebar", "radius"),
            ("control_radius", "control", "radius"),
            ("popup_radius", "popup", "radius"),
            ("tab_radius", "tab", "radius"),
            ("selection_radius", "selection", "radius"),
            ("scrollbar_radius", "scrollbar", "radius"),
        ] {
            if let Some(value) = layout.remove(field) {
                let group = components
                    .entry(component)
                    .or_insert_with(|| Value::Table(Table::new()));
                if let Value::Table(fields) = group {
                    fields.insert(property.into(), value);
                }
            }
        }
        if let Some(radius) = layout.remove("tree_radius") {
            components.insert(
                "file_tree".into(),
                field("selected", field("radius", radius)),
            );
        }
        if let Some(style) = border {
            theme.insert("border".into(), field("style", style));
        }
    }
    for key in ["inline_code", "code_block", "table", "checkbox", "mark"] {
        if let Some(radius) = theme
            .get_mut("elements")
            .and_then(|v| v.get_mut(key))
            .and_then(Value::as_table_mut)
            .and_then(|t| t.remove("radius"))
        {
            components.insert(key.into(), field("radius", radius));
        }
    }
    if !components.is_empty() {
        theme.insert("components".into(), Value::Table(components));
    }
    let converted = toml::to_string_pretty(&theme).map_err(|e| CliError::usage(e.to_string()))?;
    plinth_theme::parse_manifest(&converted)
        .and_then(plinth_theme::resolve_theme)
        .map_err(|e| CliError::usage(e.to_string()))?;
    fs::File::create_new(output)
        .and_then(|mut file| file.write_all(converted.as_bytes()))
        .map_err(CliError::io)
}
