//! 插件开发与本地分发命令。与应用共用清单解析、目录和加载规则。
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
cargo xtask plugin install DIR|FILE.zip|HTTPS_URL
cargo xtask plugin update ID DIR|FILE.zip|HTTPS_URL
cargo xtask plugin list
cargo xtask plugin enable ID [--grant HASH]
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
        "id":id,"name":id,"version":"1.0.0","winc":">=0.3.0",
        "contributes":{"iconThemes":[{"id":"paper","label":"Paper","path":"theme.json"}]}
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| invalid(e.to_string()))?;
    save(&dir.join("plugin.json"), text.as_bytes())?;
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
    use plinth_plugin::tools::{Operation, Query};
    let actions = p.actions().collect::<Vec<_>>();
    let available = |kind| actions.iter().filter(|(op, _)| *op == kind).count();
    let markdown_snippets = p
        .snippets
        .iter()
        .filter(|s| s.scope.is_empty() || s.scope.iter().any(|lang| lang == "markdown"))
        .count();
    use plinth_plugin::interface::{Place, Target};
    let schema = plinth_plugin::fields::Schema::new(m);
    let mut items = p.interface(0, &schema);
    items.extend(p.snippet_items(0));
    let count = |f: fn(&Place) -> bool| items.iter().filter(|i| f(&i.place)).count();
    let dialogs = items
        .iter()
        .filter(|i| matches!(i.place, Place::Palette) && matches!(i.target, Target::Dialog(_)))
        .count();
    let bindable = !actions.is_empty();
    let mut deferred = Vec::new();
    for (key, n) in [
        ("themes", m.themes.len().saturating_sub(p.themes.len())),
        ("languages", m.languages.len() + m.definitions.len()),
        ("grammarFragments", m.grammar_fragments.len()),
        (
            "settings",
            m.settings.len() - if bindable { schema.settings.len() } else { 0 },
        ),
        (
            "inputs",
            m.inputs.len() - if bindable { schema.inputs.len() } else { 0 },
        ),
        (
            "languageServers",
            m.language_servers.len() - available(Operation::Lsp(Query::Hover)),
        ),
        (
            "formatters",
            m.formatters.len() - available(Operation::Formatter),
        ),
        (
            "formatOnSave",
            m.formatters
                .iter()
                .filter(|t| t.format_on_save == Some(true))
                .count(),
        ),
        ("fixers", m.fixers.len() - available(Operation::Fixer)),
        (
            "keybindings",
            m.keybindings.len() - count(|p| matches!(p, Place::Shortcut(..))),
        ),
        ("commands", m.commands.len() - available(Operation::Direct)),
        (
            "menus",
            m.menus.len() - count(|p| matches!(p, Place::Menu(..))),
        ),
        (
            "buttons",
            m.buttons.len() - count(|p| matches!(p, Place::Button(..))),
        ),
        ("dialogs", m.dialogs.len() - dialogs),
    ] {
        if n > 0 {
            deferred.push(key)
        }
    }
    json!({"id":m.id,"name":m.name,"version":m.version,"tier":format!("{:?}",p.tier()),
        "compatible":p.supported(),"canActivate":p.can_activate(),
        "resourceIssue":p.check_resources().err(),
        "themes":p.themes.iter().map(|t|json!({"id":t.meta.id,"name":t.meta.name})).collect::<Vec<_>>(),
        "localizations":p.localizations.iter().map(|(l,c)|json!({"locale":l.locale,"name":l.name,"translated":c.translated,"total":c.total,"unknown":c.unknown})).collect::<Vec<_>>(),
        "iconThemes":p.icons.iter().map(|t|&t.key).collect::<Vec<_>>(),"snippets":p.snippets.len(),"markdownSnippets":markdown_snippets,
        "localCommands":actions.iter().map(|(op,c)|json!({"operation":format!("{op:?}"),"id":c.id,"title":c.run.name,
            "program":c.run.command,"args":c.run.args,"cwd":c.run.cwd,"terminal":c.terminal,
            "stdin":format!("{:?}",c.stdin),"output":format!("{:?}",c.output)})).collect::<Vec<_>>(),
        "entryPoints":items.iter().map(|i|json!({"title":i.title,"target":i.key,"where":match &i.place{
            Place::Palette=>"palette".to_owned(),Place::Shortcut(key,_)=>key.clone(),Place::Button(place,_)=>format!("{place:?}"),Place::Menu(locations,_)=>format!("{locations:?}")
        }})).collect::<Vec<_>>(),
        "grantHash":p.grant,"permissions":m.permissions.iter().map(|p|p.label()).collect::<Vec<_>>(),"deferred":deferred,"warnings":p.warnings})
}

fn state() -> Result<(PathBuf, ExtensionsState)> {
    let path = plinth_config::files::extensions_state_path()
        .ok_or_else(|| invalid("missing config directory".into()))?;
    let value = plugin::commands::read_state(&path).map_err(CliError::io)?;
    Ok((path, value))
}

fn set_enabled(id: &str, on: bool, grant: Option<&str>) -> Result<Value> {
    if !valid_id(id) || id.starts_with('.') {
        return Err(CliError::usage("invalid plugin id"));
    }
    let p = plugin::inspect(&root()?.join(id)).map_err(invalid)?;
    if p.manifest.id != id || (on && !p.can_activate()) {
        return Err(invalid(format!("plugin {id} unavailable")));
    }
    let (path, prior) = state()?;
    let mut state = prior.clone();
    p.set_enabled(&mut state, on, grant).map_err(invalid)?;
    let saved = plugin::commands::save_state(&path, &prior, &state).map_err(CliError::io)?;
    if !saved {
        return Err(CliError::conflict("extensions-state.json changed"));
    }
    Ok(json!({"id":id,"enabled":on}))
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
                || !path.join("plugin.json").exists()
            {
                continue;
            }
            let row = match plugin::inspect(&path) {
                Ok(pkg) if entry.file_name().to_str() == Some(&pkg.manifest.id) => {
                    let mut info = summary(&pkg);
                    info["enabled"] = json!(pkg.enabled(&state));
                    info
                }
                Ok(_) => json!({"path":path,"error":"directory name does not match plugin id"}),
                Err(e) => json!({"path":path,"error":e}),
            };
            rows.push(row);
        }
    }
    rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(json!({"directory":dir,"plugins":rows}))
}

fn deploy(source: &str, id: Option<&str>) -> Result<Value> {
    let root = root()?;
    let local = |path: &Path| -> std::result::Result<Value, String> {
        if let Some(id) = id {
            let (package, backup) = plugin::update(id, path, &root)?;
            let mut info = summary(&package);
            info["backup"] = json!(backup);
            Ok(info)
        } else {
            Ok(summary(&plugin::install(path, &root)?))
        }
    };
    if !source.contains("://") {
        return local(Path::new(source)).map_err(invalid);
    }
    let (mut result, commit) = plugin::from_git(
        &root,
        source,
        |parent, url, folder| {
            use plinth_editor::{
                git::Git,
                shell::{Cancel, Shell},
            };
            let git = Git::find(&Shell::with_vars(std::env::vars_os().collect()))
                .map_err(|e| e.to_string())?;
            git.clone_plugin(parent, url, folder, &Cancel::default(), |_| {})
        },
        local,
    )
    .map_err(invalid)?;
    result["commit"] = json!(commit);
    Ok(result)
}

pub(crate) fn run(args: &[&str], machine: bool) -> Result<(String, ExitCode)> {
    let data = match args {
        [] | ["--help" | "-h"] => return Ok((HELP.into(), ExitCode::Ok)),
        ["schema"] => return Ok((authoring::SCHEMA.to_owned(), ExitCode::Ok)),
        ["new", dir, "--id", id] => {
            new(Path::new(dir), id)?;
            json!({"created":dir,"id":id})
        }
        ["check", dir] => summary(&plugin::inspect(Path::new(dir)).map_err(invalid)?),
        ["pack", dir, path] => {
            let bytes = plugin::pack(Path::new(dir)).map_err(invalid)?;
            save(Path::new(path), &bytes)?;
            json!({"path":path,"bytes":bytes.len()})
        }
        ["install", source] => deploy(source, None)?,
        ["update", id, source] => deploy(source, Some(id))?,
        ["list"] => list()?,
        ["enable", id] => set_enabled(id, true, None)?,
        ["enable", id, "--grant", hash] => set_enabled(id, true, Some(hash))?,
        ["disable", id] => set_enabled(id, false, None)?,
        ["remove", id] => {
            json!({"removed":id,"backup":plugin::remove(id,&root()?).map_err(invalid)?})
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
