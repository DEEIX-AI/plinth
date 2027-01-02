//! 源码开发工具端到端测试。
use std::path::{Path, PathBuf};
use std::process::Command;

fn isolated_xtask(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
    for key in plinth_config::files::STORAGE_OVERRIDES {
        command.env_remove(key);
    }
    command
        .env_remove("PLINTH_CONFIG_PATH")
        .env("PLINTH_DATA_ROOT", root);
    command
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xtask-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn theme_init_and_check_report_json_and_errors() {
    let root = temp_dir("theme");
    let directory = root.join("reader.test");
    let path = directory.to_str().unwrap();
    let cli = |args: &[&str]| isolated_xtask(&root).args(args).output().unwrap();

    let init = [
        "theme",
        "init",
        path,
        "--id",
        "reader.test",
        "--name",
        "Reading",
        "--scheme",
        "auto",
        "--json",
    ];
    assert!(cli(&init).status.success());
    assert!(
        !cli(&init).status.success(),
        "must preserve the original manifest"
    );
    let source = std::fs::read_to_string(directory.join("theme.toml")).unwrap();
    assert!(source.starts_with("schema_version = 2"));
    let check = ["theme", "check", path, "--json"];
    let output = cli(&check);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success(), "{json}");
    assert!(json["errors"].as_array().unwrap().is_empty());
    let ratios = json["contrast_ratios"].as_array().unwrap();
    // 每种外观保留 33 项基础校验，并增加 34 项控件状态校验。
    assert_eq!(ratios.len(), 2 * (33 + 34));
    for variant in ["light", "dark"] {
        let mut pairs = std::collections::BTreeSet::new();
        for row in ratios.iter().filter(|r| r["variant"] == variant) {
            assert!(pairs.insert(row["pair"].as_str().unwrap()));
            assert!(row["ratio"].as_f64().unwrap() >= row["minimum"].as_f64().unwrap());
        }
        assert_eq!(pairs.len(), 67);
        for pair in [
            "text/editor_bg",
            "button.primary.hover",
            "button.primary.pressed",
            "tab.hover",
            "tab.action.hover",
            "sidebar.row.selected",
            "sidebar.search.hover",
        ] {
            assert!(pairs.contains(pair), "{variant}.{pair}");
        }
    }

    let manifest = directory.join("theme.toml");
    let source = std::fs::read_to_string(&manifest).unwrap();
    for (updated, expected) in [
        (source.replace("#252725", "#faf9f6"), "text/editor_bg"),
        (source.replace("schema_version", "unknown"), "unknown"),
        (
            format!("{source}\n[[fonts]]\nfamily = 'Body'\nsrc = '../escape.ttf'\n"),
            "fonts.src",
        ),
        (
            source.replace("name = \"Reading\"", "name = \"Evil\\u001b\\nTheme\""),
            "name:",
        ),
        (
            source.replace(
                "[typography]",
                "[typography]\nbody_font = \"Inter</style>\"",
            ),
            "typography.body_font",
        ),
    ] {
        std::fs::write(&manifest, updated).unwrap();
        let output = cli(&check);
        assert_eq!(output.status.code(), Some(1));
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(json["errors"].to_string().contains(expected), "{json}");
        let plain = cli(&["theme", "check", path]);
        assert_eq!(plain.status.code(), Some(1));
        assert!(
            !plain.stdout.contains(&0x1b),
            "plain CLI output must strip ESC control bytes: {:?}",
            String::from_utf8_lossy(&plain.stdout)
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn plugin_scaffold_check_install_list_and_remove_in_isolated_home() {
    let dir = temp_dir("plugin-home");
    let run = |args: &[&str], ok: bool| {
        let out = isolated_xtask(&dir)
            .current_dir(&dir)
            .env("HOME", &dir)
            .env("APPDATA", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .args(["plugin", "--json"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), ok, "{args:?} {out:?}");
        if ok {
            serde_json::from_slice(&out.stdout).unwrap()
        } else {
            serde_json::Value::Null
        }
    };
    run(&["new", "paper", "--id", "example.paper"], true);
    run(&["new", "paper", "--id", "example.paper"], false);
    assert_eq!(run(&["check", "paper"], true)["canActivate"], true);
    assert_eq!(run(&["list"], true)["plugins"], serde_json::json!([]));
    run(&["pack", "paper", "paper.zip"], true);
    run(&["pack", "paper", "paper.zip"], false);
    let config = dir.join("config/config.json");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, r#"{"experimental":{"extensions":false}}"#).unwrap();
    let installed = run(&["install", "paper.zip"], true);
    assert_eq!(installed["enabled"], true);
    assert_eq!(installed["active"], false);
    assert_eq!(installed["inactiveReason"], "extensionsDisabled");
    assert_eq!(run(&["list"], true)["extensionsEnabled"], false);
    std::fs::write(config, "{}").unwrap();
    run(&["install", "paper"], false);
    let list = run(&["list"], true);
    assert_eq!(list["plugins"][0]["iconThemes"][0], "example.paper:paper");
    assert_eq!(list["plugins"][0]["enabled"], true);
    assert_eq!(list["plugins"][0]["active"], true);
    let icon = Path::new(list["directory"].as_str().unwrap()).join("example.paper/paper.svg");
    let svg = std::fs::read(&icon).unwrap();
    std::fs::remove_file(&icon).unwrap();
    let broken = run(&["list"], true);
    assert_eq!(broken["plugins"][0]["preferenceEnabled"], true);
    assert_eq!(broken["plugins"][0]["inactiveReason"], "invalidPackage");
    run(&["disable", "unknown.plugin"], false);
    run(&["disable", "example.paper"], true);
    run(&["enable", "example.paper"], false);
    std::fs::write(icon, svg).unwrap();
    assert_eq!(run(&["list"], true)["plugins"][0]["enabled"], false);
    run(&["update", "example.paper", "paper.zip"], true);
    assert_eq!(run(&["list"], true)["plugins"][0]["enabled"], false);
    run(&["remove", "example.paper"], true);
    assert_eq!(run(&["install", "paper.zip"], true)["enabled"], false);
    assert_eq!(run(&["list"], true)["plugins"][0]["enabled"], false);
    run(&["enable", "example.paper"], true);
    let state_file = Path::new(list["directory"].as_str().unwrap())
        .parent()
        .unwrap()
        .join("extensions-state.json");
    let previous = std::fs::read(&state_file).unwrap();
    std::fs::write(&state_file, "invalid").unwrap();
    run(&["disable", "example.paper"], false);
    assert_eq!(std::fs::read_to_string(&state_file).unwrap(), "invalid");
    std::fs::write(&state_file, previous).unwrap();
    let out = run(&["remove", "example.paper"], true);
    assert!(
        Path::new(out["backup"].as_str().unwrap())
            .join("plugin.json")
            .exists()
    );
    assert_eq!(run(&["list"], true)["plugins"], serde_json::json!([]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plugin_install_reports_partial_success_without_overwriting_locked_or_broken_state() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        isolated_xtask(dir.path())
            .current_dir(dir.path())
            .args(["plugin", "--json"])
            .args(args)
            .output()
            .unwrap()
    };
    let config = dir.path().join("config");
    std::fs::create_dir_all(&config).unwrap();
    let state = config.join("extensions-state.json");
    for (id, original, exit) in [
        ("test.locked", r#"{"enabled":{"other.pack":false}}"#, 4),
        ("test.broken", "invalid", 1),
    ] {
        std::fs::write(&state, original).unwrap();
        assert!(run(&["new", id, "--id", id]).status.success());
        let _lock = (exit == 4).then(|| {
            plinth_config::WorkspaceLayout::acquire_lock_at(&state.with_extension("json.lock"))
                .unwrap()
        });
        let out = run(&["install", id]);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains(id) && message.contains("installed") && message.contains("enable"),
            "{message}"
        );
        assert!(
            config
                .join("extensions")
                .join(id)
                .join("plugin.json")
                .is_file()
        );
        assert_eq!(std::fs::read_to_string(&state).unwrap(), original);
    }
}

#[test]
fn import_markdown_uses_the_developer_command_without_workspace_setup() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("note.md"), "# Sample\n").unwrap();
    let output = isolated_xtask(dir.path())
        .current_dir(dir.path())
        .args([
            "import", "note.md", "--to", "out", "--format", "md", "--json",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["documents_imported"], 1);
    assert!(!dir.path().join("out/.plinth").exists());
}

#[cfg(unix)]
#[test]
fn script_commands_find_the_checkout_and_preserve_arguments_and_status() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        isolated_xtask(dir.path())
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    let help = run(&["check-data-compat", "--help"]);
    assert!(help.status.success(), "{help:?}");
    assert!(String::from_utf8_lossy(&help.stdout).contains("--staged"));
    let invalid = run(&["check-data-compat", "--from", "missing tag"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("missing tag"));
    let markdown = run(&["markdown", "--help"]);
    assert!(markdown.status.success(), "{markdown:?}");
    assert!(String::from_utf8_lossy(&markdown.stdout).contains("--check-cases"));
    let standards = run(&["markdown", "--standards", "--help"]);
    assert!(standards.status.success(), "{standards:?}");
    assert!(String::from_utf8_lossy(&standards.stdout).contains("--check-drift"));
    assert!(String::from_utf8_lossy(&standards.stdout).contains("--sources"));
    assert_eq!(run(&["markdown", "--unknown"]).status.code(), Some(2));
}

#[test]
fn maintenance_help_lists_supported_commands_and_options() {
    let root = tempfile::tempdir().unwrap();
    let cli = |arg: &str| isolated_xtask(root.path()).arg(arg).output().unwrap();
    let help = cli("--help");
    assert!(help.status.success());
    assert!(help.stderr.is_empty());
    let text = String::from_utf8(help.stdout).unwrap();
    for (name, option) in [
        ("verify-updates", "--bundle"),
        ("verify-updates", "--platform"),
        ("macos-icon", ".icns"),
        ("theme-preview", "--scale"),
        ("markdown", "--quick"),
        ("bench", "--compare"),
        ("bench", "--standard"),
    ] {
        assert!(
            text.lines()
                .any(|line| line.trim_start().starts_with(name) && line.contains(option)),
            "{name} {option}"
        );
    }
    let unknown = cli("missing-task");
    assert_eq!(unknown.status.code(), Some(2));
    assert!(unknown.stdout.is_empty());
    assert!(String::from_utf8(unknown.stderr).unwrap().contains(&text));
}

#[test]
fn icon_help_does_not_create_output() {
    let root = tempfile::tempdir().unwrap();
    for (command, flag) in [("icons", "--help"), ("macos-icon", "-h")] {
        let output = isolated_xtask(root.path())
            .current_dir(root.path())
            .args([command, flag])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout).unwrap().contains(command));
        assert!(!root.path().join(flag).exists());
    }
}

#[test]
fn migrate_theme_writes_a_valid_new_file_only() {
    let root = temp_dir("migrate-theme");
    let input = root.join("old.toml");
    let output = root.join("new.toml");
    let run = || {
        isolated_xtask(&root)
            .args(["theme", "migrate"])
            .arg(&input)
            .arg(&output)
            .output()
            .unwrap()
    };
    let original = r##"schema_version = 1
id = "reader.test"
name = "Reading"
version = "1.0.0"
color_scheme = "light"
[palette]
frame = "#eeede8"
card = "#faf9f6"
text = "#252725"
text_muted = "#595d57"
accent = "#27624b"
[layout]
surface_radius = 0
card_border_width = 1.5
tree_radius = 4
compact_search = true
[elements.table]
radius = 2.25
"##;
    std::fs::write(&input, original).unwrap();
    let result = run();
    assert!(result.status.success(), "{result:?}");
    let saved = std::fs::read_to_string(&output).unwrap();
    let theme = plinth_theme::parse_manifest(&saved)
        .and_then(plinth_theme::resolve_theme)
        .unwrap();
    assert_eq!(theme.layout.surface_radius, Some(0));
    assert_eq!(theme.layout.card_border_width, Some(1.5));
    assert_eq!(theme.layout.tree_radius, Some(4));
    assert_eq!(theme.variant(false).unwrap().style.table_radius, 2.25);
    assert_eq!(std::fs::read_to_string(&input).unwrap(), original);
    std::fs::write(&output, "keep").unwrap();
    assert!(!run().status.success());
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "keep");
    std::fs::remove_file(&output).unwrap();
    std::fs::write(
        &input,
        format!("{original}\n[components.table]\nradius = 5"),
    )
    .unwrap();
    assert!(!run().status.success());
    assert!(!output.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn plugin_starters_round_trip_without_overwriting_projects() {
    let root = temp_dir("plugin-starters");
    for flag in ["--theme", "--overlay", "--icons", "--templates"] {
        let project = root.join(flag);
        let dir = project.to_str().unwrap();
        let zip = project.with_extension("zip");
        let file = zip.to_str().unwrap();
        let create = ["plugin", "new", dir, "--id", "writer.paper", flag];
        let cli = |args: &[&str]| isolated_xtask(&root).args(args).output().unwrap();
        for args in [
            &create[..],
            &["plugin", "pack", dir, file],
            &["plugin", "check", file],
        ] {
            let result = cli(args);
            assert!(
                result.status.success(),
                "{flag}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        assert!(!cli(&create).status.success());
    }
    std::fs::remove_dir_all(root).unwrap();
}
