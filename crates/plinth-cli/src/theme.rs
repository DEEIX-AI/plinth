//! 处理无窗口主题命令。

use std::{fs, io::Write, path::Path};

use plinth_theme::{Diagnostics, Scheme, Theme, load_dir};
use serde_json::{Value, json};

use crate::commands::{CliError, ExitCode, Result};

pub(crate) fn arguments(args: &[String]) -> Option<Vec<&str>> {
    let mut args = args
        .iter()
        .map(String::as_str)
        .filter(|arg| *arg != "--json");
    (args.next() == Some("theme")).then(|| args.collect())
}

pub(crate) fn run(args: &[&str], json_output: bool) -> Result<(String, ExitCode)> {
    match args {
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
            "plinth-cli theme check DIR [--json]\nplinth-cli theme init DIR --id ID --name NAME [--scheme light|dark|auto] [--json]\nplinth-cli theme list [--json]\n".to_owned(), ExitCode::Ok,
        )),
        _ => Err(CliError::usage("expected theme check DIR, theme init DIR or theme list")),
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
    for entry in plinth_theme::LIGHT_THEMES
        .iter()
        .chain(&plinth_theme::DARK_THEMES)
    {
        let theme = Theme::builtin(entry);
        let mut diagnostics = plinth_theme::validate(&theme);
        diagnostics
            .warnings
            .retain(|warning| !warning.starts_with("description:"));
        add(&theme.meta.id, Some(&theme), true, diagnostics);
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
        "schema_version = 1\nid = \"{id}\"\nname = {}\nversion = \"1.0.0\"\ndescription = \"A Plinth theme\"\ncolor_scheme = \"{mode}\"\n",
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
