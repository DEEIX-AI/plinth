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
    run(&["install", "paper.zip"], true);
    run(&["install", "paper"], false);
    let list = run(&["list"], true);
    assert_eq!(list["plugins"][0]["iconThemes"][0], "example.paper:paper");
    assert_eq!(list["plugins"][0]["enabled"], true);
    run(&["disable", "example.paper"], true);
    assert_eq!(run(&["list"], true)["plugins"][0]["enabled"], false);
    run(&["update", "example.paper", "paper.zip"], true);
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

    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/plinth-plugin/testdata/git-status");
    let source = fixture.to_str().unwrap();
    let pkg = run(&["install", source], true);
    let hash = pkg["grantHash"].as_str().unwrap();
    assert_eq!(pkg["localCommands"][0]["id"], "git-status");
    assert_eq!(pkg["deferred"], serde_json::json!([]));
    let id = "example.git-status";
    assert_eq!(run(&["list"], true)["plugins"][0]["enabled"], false);
    run(&["enable", id], false);
    run(&["enable", id, "--grant", "wrong"], false);
    run(&["enable", id, "--grant", hash], true);
    assert_eq!(run(&["list"], true)["plugins"][0]["enabled"], true);
    run(&["disable", id], true);
    assert_eq!(run(&["list"], true)["plugins"][0]["enabled"], false);
    run(&["enable", id, "--grant", hash], true);
    run(&["update", id, source], true);
    assert_eq!(run(&["list"], true)["plugins"][0]["enabled"], false);
    run(&["enable", id, "--grant", hash], false);
    run(&["remove", id], true);
    let _ = std::fs::remove_dir_all(&dir);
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
    let checked = run(&["language-packs", "check"]);
    assert!(checked.status.success(), "{checked:?}");
    let missing = run(&["language-packs", "check", "--dist", "missing catalog"]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("missing catalog"));
    assert_eq!(run(&["markdown", "--unknown"]).status.code(), Some(2));
}
