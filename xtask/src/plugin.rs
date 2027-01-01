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

const HELP: &str = "cargo xtask plugin new DIR --id ID [--templates]
cargo xtask plugin check DIR|FILE.zip
cargo xtask plugin schema
cargo xtask plugin pack DIR FILE.zip
cargo xtask plugin install DIR|FILE.zip
cargo xtask plugin update ID DIR|FILE.zip
cargo xtask plugin list
cargo xtask plugin enable ID
cargo xtask plugin disable ID
cargo xtask plugin remove ID

developmentOnly marks IDs reserved for local examples. They cannot enter the catalog.
Removal keeps the saved preference for this ID. Disable first to prevent automatic reactivation.
enabled retains its previous meaning. preferenceEnabled is the saved choice, active also accounts
for the global extensions switch and package validity. inactiveReason explains an inactive package.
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

fn new(dir: &Path, id: &str, templates: bool) -> Result<()> {
    if !valid_id(id) || id.starts_with('.') || id.len() > 128 {
        return Err(CliError::usage("invalid plugin id"));
    }
    fs::create_dir(dir).map_err(CliError::io)?;
    // Only the developer tool writes a starter, and only into a newly created directory.
    if templates {
        let manifest = json!({
            "id": id,
            "name": id,
            "version": "1.0.0",
            "contributes": {
                "templates": [{"id":"note", "title":"Insert note", "path":"templates/note.md"}],
                "panels": [{"id":"notes", "title":"Notes", "actions":["note"]}]
            }
        });
        let folder = dir.join("templates");
        fs::create_dir(&folder).map_err(CliError::io)?;
        save(&folder.join("note.md"), b"## {{date}}\n\n{{cursor}}\n")?;
        let text = serde_json::to_string_pretty(&manifest).map_err(|e| invalid(e.to_string()))?;
        return save(&dir.join(authoring::MANIFEST_FILE), text.as_bytes());
    }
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
        "developmentOnly": plugin::catalog::development_id(&m.id),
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

fn extension_setting() -> Option<bool> {
    plinth_config::Config::load().0.experimental_extensions
}

fn activation(row: &mut Value, preference: bool, global: Option<bool>) {
    let reason = if row.get("error").is_some() {
        Some("invalidPackage")
    } else if row["compatible"] == false {
        Some("unsupportedPlatform")
    } else if row["canActivate"] == false {
        Some("invalidPackage")
    } else if global == Some(false) {
        Some("extensionsDisabled")
    } else if !preference {
        Some("pluginDisabled")
    } else {
        None
    };
    row["preferenceEnabled"] = json!(preference);
    row["active"] = json!(reason.is_none());
    row["inactiveReason"] = json!(reason);
}

fn set_enabled(id: &str, on: bool) -> Result<Value> {
    if !valid_id(id) || id.starts_with('.') {
        return Err(CliError::usage("invalid plugin id"));
    }
    let (path, prior) = state()?;
    // Withdrawing a known preference must work even if the files are broken or gone.
    if on || !prior.enabled.contains_key(id) {
        let p = plugin::inspect(&root()?.join(id)).map_err(invalid)?;
        if p.manifest.id != id || (on && !p.can_activate()) {
            return Err(invalid(format!("plugin {id} unavailable")));
        }
    }
    let mut next = prior.clone();
    next.set_enabled(id, on);
    let saved = plugin::state::save_state(&path, &prior, &next).map_err(CliError::io)?;
    if !saved {
        return Err(CliError::conflict("extensions-state.json changed"));
    }
    let mut row = json!({"id": id, "enabled": on});
    activation(&mut row, on, extension_setting());
    Ok(row)
}

fn list() -> Result<Value> {
    let (_, state) = state()?;
    let dir = root()?;
    let global = extension_setting();
    let mut rows = Vec::new();
    if dir.exists() {
        for entry in fs::read_dir(&dir).map_err(CliError::io)? {
            let entry = entry.map_err(CliError::io)?;
            let path = entry.path();
            if !entry.file_type().map_err(CliError::io)?.is_dir()
                || entry.file_name().to_string_lossy().starts_with('.')
                || (!path.join(authoring::MANIFEST_FILE).exists()
                    && !entry
                        .file_name()
                        .to_str()
                        .is_some_and(|id| state.is_enabled(id)))
            {
                continue;
            }
            let mut row = match plugin::inspect(&path) {
                Ok(pkg) if entry.file_name().to_str() == Some(&pkg.manifest.id) => {
                    let mut info = summary(&pkg);
                    info["enabled"] = json!(pkg.enabled(&state));
                    info
                }
                Ok(_) => json!({"path": path, "error": "directory name does not match plugin id"}),
                Err(e) => json!({"path": path, "error": e}),
            };
            let name = entry.file_name();
            if let Some(id) = name.to_str().filter(|id| valid_id(id)) {
                row["id"] = json!(id);
                activation(&mut row, state.is_enabled(id), global);
            }
            rows.push(row);
        }
    }
    rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(json!({"directory": dir, "extensionsEnabled": global != Some(false), "plugins": rows}))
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
        activation(&mut info, state()?.1.is_enabled(id), extension_setting());
        Ok(info)
    } else {
        let change = plugin::Change::stage(&root, path, None).map_err(invalid)?;
        let copy = change
            .installation()
            .ok_or_else(|| invalid("missing incoming package".into()))?;
        change.apply().map_err(invalid)?;
        let _guard = copy.lock_current(&root).map_err(invalid)?;
        let package = plugin::inspect(&root.join(copy.id())).map_err(invalid)?;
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
        activation(&mut info, enabled, extension_setting());
        Ok(info)
    }
}

pub(crate) fn run(args: &[&str], machine: bool) -> Result<(String, ExitCode)> {
    let data = match args {
        [] | ["--help" | "-h"] => return Ok((HELP.into(), ExitCode::Ok)),
        ["schema"] => return Ok((authoring::SCHEMA.to_owned(), ExitCode::Ok)),
        ["new", dir, "--id", id] | ["new", dir, "--id", id, "--templates"] => {
            new(Path::new(dir), id, args.len() == 5)?;
            json!({"created": dir, "id": id})
        }
        ["check", dir] => {
            let path = Path::new(dir);
            let package = if path.is_file() {
                let scratch = tempfile::tempdir().map_err(CliError::io)?;
                plugin::inspect_archive(path, scratch.path())
            } else {
                plugin::inspect(path)
            }
            .map_err(invalid)?;
            package.check_for_publication().map_err(invalid)?;
            summary(&package)
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_switch_does_not_overwrite_the_saved_choice() {
        let mut info = json!({"enabled": true, "canActivate":true});
        activation(&mut info, true, Some(false));
        assert_eq!(info["enabled"], true);
        assert_eq!(info["preferenceEnabled"], true);
        assert_eq!(info["active"], false);
        assert_eq!(info["inactiveReason"], "extensionsDisabled");
        activation(&mut info, true, None);
        assert_eq!(info["active"], true);
        assert!(info["inactiveReason"].is_null());
    }

    #[test]
    fn template_starter_is_opt_in_and_never_overwrites_an_existing_folder() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("notes");
        let dir = source.to_str().unwrap();
        let create = ["new", dir, "--id", "example.notes", "--templates"];
        run(&create, true).unwrap();
        let (result, _) = run(&["check", dir], true).unwrap();
        let package: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(package["panels"][0]["actions"][0], "note");
        assert_eq!(package["templates"][0]["path"], "templates/note.md");
        let body = source.join("templates/note.md");
        fs::write(&body, "my edits").unwrap();
        assert!(run(&create, true).is_err());
        assert_eq!(fs::read_to_string(body).unwrap(), "my edits");
        let dest = root.path().join("plugins");
        let path = root.path().join("notes.zip");
        run(&["pack", dir, path.to_str().unwrap()], true).unwrap();
        let (checked, _) = run(&["check", path.to_str().unwrap()], true).unwrap();
        assert_eq!(package["developmentOnly"], true);
        assert_eq!(serde_json::from_str::<Value>(&checked).unwrap(), package);
        let installed = plugin::install(&path, &dest).unwrap();
        assert_eq!(installed.manifest.panels.len(), 1);
        let legacy = root.path().join("icons");
        new(&legacy, "example.icons", false).unwrap();
        assert!(plugin::inspect(&legacy).unwrap().manifest.panels.is_empty());
        assert!(legacy.join("paper.svg").is_file());
    }
}
