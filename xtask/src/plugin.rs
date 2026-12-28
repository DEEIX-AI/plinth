//! 资源与写作模板扩展开发和本地分发命令。
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use crate::commands::{CliError, ExitCode, Result};
use plinth_config::plugin::{authoring, valid_id};
use plinth_ext::ExtensionsState;
use plinth_plugin::{self as plugin, Package};
use serde_json::{Value, json};

const HELP: &str = "cargo xtask plugin new DIR --id ID
cargo xtask plugin check DIR
cargo xtask plugin schema
cargo xtask plugin pack DIR FILE.zip
cargo xtask plugin install DIR|FILE.zip
cargo xtask plugin update ID DIR|FILE.zip
cargo xtask plugin list
cargo xtask plugin enable ID
cargo xtask plugin disable ID
cargo xtask plugin remove ID
";

fn invalid(message: String) -> CliError {
    CliError {
        code: "plugin",
        message,
        hint: None,
        exit: ExitCode::Other,
    }
}

fn root() -> Result<PathBuf> {
    plinth_config::files::extensions_dir().ok_or_else(|| invalid("missing config directory".into()))
}

fn save(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = fs::File::create_new(path).map_err(CliError::io)?;
    if let Err(e) = file.write_all(data).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(path);
        return Err(CliError::io(e));
    }
    Ok(())
}

fn new(dir: &Path, id: &str) -> Result<()> {
    if !valid_id(id) || id.starts_with('.') || id.len() > 128 {
        return Err(CliError::usage("invalid plugin id"));
    }
    fs::create_dir(dir).map_err(CliError::io)?;
    let manifest = json!({
        "id": id,
        "name": id,
        "version": "1.0.0",
        "contributes": {
            "iconThemes": [{ "id": "paper", "label": "Paper", "path": "theme.json" }]
        }
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| invalid(e.to_string()))?;
    save(&dir.join(authoring::MANIFEST_FILE), text.as_bytes())?;
    save(
        &dir.join("theme.json"),
        br#"{
  "defaults": { "fileExtensions": { "md": "paper.svg", "markdown": "paper.svg" } }
}
"#,
    )?;
    save(
        &dir.join("paper.svg"),
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24">
  <path fill="#537cc0" d="M4 2H14L20 8V22H4Z"/>
  <path fill="#a4c7ff" d="M14 2V8H20Z"/>
  <path fill="#ffffff" d="M7 11H17V13H7ZM7 16H14V18H7Z"/>
</svg>
"##,
    )
}

fn summary(p: &Package) -> Value {
    let m = &p.manifest;
    let issue = p.check_resources().err();
    json!({
        "id": m.id,
        "name": m.name,
        "version": m.version,
        "compatible": p.supported(),
        "canActivate": issue.is_none(),
        "resourceIssue": issue,
        "templates": m.templates.iter().map(|t| json!({"id": t.id, "title": t.title, "path": t.path})).collect::<Vec<_>>(),
        "panels": m.panels.iter().map(|p| json!({"id": p.id, "title": p.title, "description": p.description, "actions": p.actions})).collect::<Vec<_>>(),
        "themes": p.themes.iter().map(|t| json!({"id": t.meta.id, "name": t.meta.name})).collect::<Vec<_>>(),
        "styleOverlays": p.style_overlays.len(),
        "localizations": p.localizations.iter().map(|(l, c)| json!({"locale": l.locale, "name": l.name, "translated": c.translated, "total": c.total, "unknown": c.unknown})).collect::<Vec<_>>(),
        "iconThemes": p.icons.iter().map(|t| &t.key).collect::<Vec<_>>(),
        "warnings": p.warnings
    })
}

fn state() -> Result<(PathBuf, ExtensionsState)> {
    let path = plinth_config::files::extensions_state_path()
        .ok_or_else(|| invalid("missing config directory".into()))?;
    let value = plugin::state::read_state(&path).map_err(CliError::io)?;
    Ok((path, value))
}

fn set_enabled(id: &str, on: bool) -> Result<Value> {
    if !valid_id(id) || id.starts_with('.') {
        return Err(CliError::usage("invalid plugin id"));
    }
    let p = plugin::inspect(&root()?.join(id)).map_err(invalid)?;
    if p.manifest.id != id || (on && !p.can_activate()) {
        return Err(invalid(format!("plugin {id} unavailable")));
    }
    let (path, prior) = state()?;
    let mut next = prior.clone();
    p.set_enabled(&mut next, on).map_err(invalid)?;
    let saved = plugin::state::save_state(&path, &prior, &next).map_err(CliError::io)?;
    if !saved {
        return Err(CliError::conflict("extensions-state.json changed"));
    }
    Ok(json!({"id": id, "enabled": on}))
}

fn list() -> Result<Value> {
    let (_, state) = state()?;
    let dir = root()?;
    let mut rows = Vec::new();
    if dir.exists() {
        for entry in fs::read_dir(&dir).map_err(CliError::io)? {
            let entry = entry.map_err(CliError::io)?;
            let path = entry.path();
            if !entry.file_type().map_err(CliError::io)?.is_dir()
                || entry.file_name().to_string_lossy().starts_with('.')
                || !path.join(authoring::MANIFEST_FILE).exists()
            {
                continue;
            }
            let row = match plugin::inspect(&path) {
                Ok(pkg) if entry.file_name().to_str() == Some(&pkg.manifest.id) => {
                    let mut info = summary(&pkg);
                    info["enabled"] = json!(pkg.enabled(&state));
                    info
                }
                Ok(_) => json!({"path": path, "error": "directory name does not match plugin id"}),
                Err(e) => json!({"path": path, "error": e}),
            };
            rows.push(row);
        }
    }
    rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(json!({"directory": dir, "plugins": rows}))
}

fn enable_after_install(id: &str) -> Result<bool> {
    let (path, prior) = state()?;
    let mut next = prior.clone();
    if next.enable_on_install(id)
        && !plugin::state::save_state(&path, &prior, &next).map_err(CliError::io)?
    {
        return Err(CliError::conflict(
            "extensions-state.json changed or is locked",
        ));
    }
    Ok(next.is_enabled(id))
}

fn deploy(source: &str, id: Option<&str>) -> Result<Value> {
    let root = root()?;
    let path = Path::new(source);
    if let Some(id) = id {
        let (package, backup) = plugin::update(id, path, &root).map_err(invalid)?;
        let mut info = summary(&package);
        info["backup"] = json!(backup);
        Ok(info)
    } else {
        let package = plugin::install(path, &root).map_err(invalid)?;
        let enabled = enable_after_install(&package.manifest.id).map_err(|mut error| {
            error.message = format!(
                "{} installed, but could not enable it: {}",
                package.manifest.id, error.message
            );
            error.hint =
                Some("请检查扩展设置后使用 cargo xtask plugin enable ID 启用，无需重新安装");
            error
        })?;
        let mut info = summary(&package);
        info["enabled"] = json!(enabled);
        Ok(info)
    }
}

pub(crate) fn run(args: &[&str], machine: bool) -> Result<(String, ExitCode)> {
    let data = match args {
        [] | ["--help" | "-h"] => return Ok((HELP.into(), ExitCode::Ok)),
        ["schema"] => return Ok((authoring::SCHEMA.to_owned(), ExitCode::Ok)),
        ["new", dir, "--id", id] => {
            new(Path::new(dir), id)?;
            json!({"created": dir, "id": id})
        }
        ["check", dir] => summary(&plugin::inspect(Path::new(dir)).map_err(invalid)?),
        ["pack", dir, path] => {
            let bytes = plugin::pack(Path::new(dir)).map_err(invalid)?;
            save(Path::new(path), &bytes)?;
            json!({"path": path, "bytes": bytes.len()})
        }
        ["install", source] => deploy(source, None)?,
        ["update", id, source] => deploy(source, Some(id))?,
        ["list"] => list()?,
        ["enable", id] => set_enabled(id, true)?,
        ["disable", id] => set_enabled(id, false)?,
        ["remove", id] => {
            json!({"removed": id, "backup": plugin::remove(id, &root()?).map_err(invalid)?})
        }
        _ => return Err(CliError::usage(HELP)),
    };
    let out = if machine {
        data.to_string()
    } else {
        format!("{data:#}")
    };
    Ok((out + "\n", ExitCode::Ok))
}
