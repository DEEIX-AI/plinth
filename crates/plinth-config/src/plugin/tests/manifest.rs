//! 清单问题的说明文字、位置与几类取值的校验。

use super::super::authoring::check_with;
use super::super::*;

/// 用 `contributes` 的内容拼出清单。
fn manifest(contributes: &str) -> String {
    format!(
        r#"{{"id":"acme.lua","name":"Lua","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],"contributes":{contributes}}}"#
    )
}

#[test]
fn bare_targets_name_commands_of_the_same_plugin() {
    let text = manifest(
        r#"{
  "commands": [
    {"id":"build","title":"B","command":"make","in":"terminal",
      "requires":[{"program":"make","install":"build"}]},
    {"id":"copy","title":"C","command":"make","in":"terminal",
      "requires":[{"program":"cc","install":"setup"}]}
  ],
  "keybindings": [{"key":"ctrl+alt+b","command":"build"}],
  "menus": [{"command":"copy","where":["editor"]}],
  "buttons": [{"command":"paste","where":"toolbar","title":"Paste"}],
  "dialogs": [{"id":"setup","title":"Setup","footer":{
    "left":{"title":"Copy","command":"copy"},"right":[{"title":"Build","command":"build"}]
  }}]
}"#,
    );
    let builtin = |id: &str| ["copy", "paste"].contains(&id);
    // 与内置命令同名的本插件命令遮住内置命令，不带点号的这类目标报告为警告。`install` 须是
    // 本插件的命令，对话框的标识不算。
    let problems: Vec<_> = check_with(&text, "0.2.500", &builtin)
        .iter()
        .map(|problem| (problem.start.line + 1, problem.error))
        .collect();
    assert_eq!(problems, [(7, true), (10, false), (13, false)]);
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert_eq!(
        plugin.commands[0].requires[0].install.as_deref(),
        Some("build")
    );
    assert_eq!(plugin.keybindings[0].target.id(), "acme.lua.build");
    assert_eq!(plugin.menus[0].target.id(), "acme.lua.copy");
    assert_eq!(plugin.buttons[0].target.id(), "paste");
    let footer = &plugin.dialogs[0].footer;
    let command = |button: &DialogFooterButton| match button {
        DialogFooterButton::Command { command, .. } => command.clone(),
        DialogFooterButton::Apply { .. } => String::new(),
    };
    assert_eq!(command(footer.left.as_ref().unwrap()), "acme.lua.copy");
    assert_eq!(command(&footer.right[0]), "acme.lua.build");
}

#[test]
fn a_language_extends_a_built_in_language() {
    let parse = |entry: &str| {
        let text = manifest(&format!(r#"{{"languages":[{entry}]}}"#));
        let plugin = Plugin::parse(&text, "0.2.500").unwrap();
        let problems = check_with(&text, "0.2.500", &|_| false);
        (plugin, problems)
    };
    let (plugin, problems) = parse(
        r#"{"id":"processing","name":"Processing","extends":"java","extensions":["pde"],
        "lineComments":[],"indentAfter":["{"]}"#,
    );
    assert!(problems.is_empty(), "{problems:?}");
    let java = plinth_syntax::find("java").unwrap();
    let definition = &plugin.definitions[0].definition;
    assert_eq!(definition.extends.as_deref(), Some("java"));
    assert_eq!(
        definition.block_comments,
        [("/*".to_owned(), "*/".to_owned())]
    );
    assert!(definition.triple_quotes);
    assert!(definition.line_comments.is_empty());
    assert_eq!(definition.indent_after, ['{']);
    assert_ne!(java.indent_after, ['{']);

    let messages = |entry: &str| {
        let (plugin, problems) = parse(entry);
        assert!(plugin.definitions.is_empty());
        assert!(problems.iter().all(|problem| problem.error));
        problems
            .into_iter()
            .map(|problem| problem.message)
            .collect::<Vec<_>>()
    };
    let both = messages(r#"{"id":"p","name":"P","extends":"java","grammar":"p.syntax"}"#);
    assert!(both.len() == 1 && both[0].contains("extends") && both[0].contains("grammar"));
    let unknown = messages(r#"{"id":"p","name":"P","extends":"nonesuch"}"#);
    assert!(unknown.len() == 1 && unknown[0].contains("nonesuch"));
}

/// Winc d39271e33 的 plugin new 生成的清单。保持它的格式，覆盖未修改的上游插件。
#[test]
fn accepts_winc_git_status_scaffold() {
    let text = r#"{
  "$schema": "https://winc.si/schema/plugin.schema.json",
  "id": "example.status",
  "name": "%plugin.name%",
  "description": "%plugin.description%",
  "version": "0.1.0",
  "winc": ">=0.3.601",
  "permissions": [{ "kind": "process", "command": "git" }],
  "contributes": {
    "commands": [
      {
        "id": "git-status",
        "title": "%command.git-status%",
        "command": "git",
        "args": ["status", "--short", "--branch"],
        "in": "terminal",
        "when": { "projectFiles": [".git"] }
      }
    ],
    "buttons": [
      {
        "command": "git-status",
        "where": "toolbar",
        "title": "%command.git-status%",
        "icon": "icons/git-status.svg"
      }
    ]
  }
}
"#;
    let manifest = Plugin::parse(text, super::COMPAT_VERSION).unwrap();
    assert!(manifest.problems.is_empty(), "{:?}", manifest.problems);
    assert!(manifest.compatible);
    assert_eq!(manifest.commands[0].run.command, "git");
    assert!(manifest.commands[0].terminal);
    assert_eq!(
        manifest.commands[0].when.project_files.as_deref(),
        Some([".git".to_owned()].as_slice())
    );
    assert_eq!(manifest.buttons.len(), 1);
}

#[test]
fn icon_theme_diagnostics_locate_duplicate_ids_and_escaped_paths() {
    let text = manifest(
        r#"{"iconThemes":[
        {"id":"plain","label":"Plain","path":"plain.json"},
        {"id":"plain","label":"Again","path":"again.json"},
        {"id":"bad","label":"Bad","path":"../outside.json"}
    ]}"#,
    );
    let parsed = Plugin::parse(&text, super::COMPAT_VERSION).unwrap();
    assert_eq!(parsed.icon_themes.len(), 1);
    let errors = check_with(&text, super::COMPAT_VERSION, &|_| false);
    assert_eq!(errors.iter().filter(|p| p.error).count(), 2);
    assert!(errors[0].start.line < errors[1].start.line);
}
