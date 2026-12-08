use std::fs;
use std::path::PathBuf;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-ext-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn valid_l0_academic_kit_manifest_parses_and_validates() {
    let toml_str = r#"
schema_version = 1
id = "plinth.academic-kit"
name = "Academic Writing Kit"
version = "1.0.0"
author = "Plinth"
description = "Academic LaTeX macros and reading templates."
tags = ["Math", "Template"]

[contributes]
templates = "templates"

[contributes.tex_macros]
RR = "\\mathbb{R}"
NN = "\\mathbb{N}"
argmin = "\\operatorname*{arg\\,min}"
"#;
    let manifest = parse_manifest(toml_str).unwrap();
    assert_eq!(manifest.tier(), Tier::L0);
    assert!(validate_manifest(&manifest).passed());
    assert_eq!(risk_level(&manifest, false), RiskLevel::Low);
}

#[test]
fn valid_l1_d2_manifest_parses_and_has_critical_risk() {
    let toml_str = r#"
schema_version = 1
id = "plinth.d2"
name = "D2 Diagrams"
version = "1.0.0"
author = "Plinth"
description = "Render d2 code blocks with local d2 or Kroki."
tags = ["Diagram"]

[permissions]
process = ["d2"]
network = ["https://kroki.io", "{config.server}"]

[[contributes.fence_renderers]]
id = "d2"
title = "D2"
langs = ["d2"]
timeout_ms = 10000

[contributes.fence_renderers.runner]
kind = "command"
program = "scripts/render_d2.py"

[contributes.configuration]
title = "D2"

[contributes.configuration.properties.backend]
type = "string"
enum = ["command", "kroki"]
enum_labels = ["Local d2", "Kroki"]
default = "command"
title = "Backend"

[contributes.configuration.properties.server]
type = "string"
default = ""
title = "Custom Kroki URL"
when = { backend = "kroki" }
"#;
    let manifest = parse_manifest(toml_str).unwrap();
    assert_eq!(manifest.tier(), Tier::L1);
    let diag = validate_manifest(&manifest);
    assert!(diag.passed(), "{:?}", diag.errors);
    assert_eq!(risk_level(&manifest, true), RiskLevel::Critical);
}

#[test]
fn unknown_fields_and_invalid_ids_are_rejected() {
    let unknown = r#"
schema_version = 1
id = "user.demo"
name = "Demo"
version = "1.0.0"
author = "User"
description = "Demo"
unexpected = true
"#;
    assert!(parse_manifest(unknown).is_err());

    assert!(valid_id("author.name"));
    assert!(valid_id("plinth.academic-kit"));
    assert!(valid_id("a1.b2-c3.d4"));
    assert!(!valid_id("single"));
    assert!(!valid_id("Upper.Case"));
    assert!(!valid_id("-bad.id"));
    assert!(!valid_id("bad..id"));
    assert!(!valid_id(&format!("a.{}", "x".repeat(64))));
}

#[test]
fn permissions_reject_wildcards_paths_and_l0_grants() {
    let l0_with_perms = r#"
schema_version = 1
id = "user.l0"
name = "Bad L0"
version = "1.0.0"
author = "User"
description = "L0 cannot declare permissions."

[permissions]
network = ["https://example.com"]
"#;
    let manifest = parse_manifest(l0_with_perms).unwrap();
    assert!(!validate_manifest(&manifest).passed());

    let bad_net_and_proc = r#"
schema_version = 1
id = "user.l1"
name = "Bad L1"
version = "1.0.0"
author = "User"
description = "Bad permissions"

[permissions]
network = ["https://*.example.com", "http://insecure.local", "https://host/path"]
process = ["/usr/bin/d2", "*"]

[[contributes.commands]]
id = "run"
title = "Run"
[contributes.commands.runner]
kind = "command"
program = "d2"
"#;
    let manifest = parse_manifest(bad_net_and_proc).unwrap();
    let diag = validate_manifest(&manifest);
    assert!(!diag.passed());
    assert!(diag.errors.len() >= 5, "{:?}", diag.errors);
}

#[test]
fn sha256_matches_fips_vector_and_permissions_hash_is_stable() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let p1 = Permissions {
        network: vec!["https://b.io".into(), "https://a.io".into()],
        process: vec!["d2".into()],
        ..Default::default()
    };
    let p2 = Permissions {
        network: vec!["https://a.io".into(), "https://b.io".into()],
        process: vec!["d2".into()],
        clipboard: Some(false),
        ..Default::default()
    };
    assert_eq!(permissions_hash(Some(&p1)), permissions_hash(Some(&p2)));

    let p3 = Permissions {
        document: Some(DocumentPermission::Write),
        ..p1.clone()
    };
    assert!(permissions_expanded(Some(&p1), Some(&p3)));
    assert!(!permissions_expanded(Some(&p3), Some(&p1)));
}

#[test]
fn load_dir_reads_all_l0_assets_and_rejects_traversal_and_symlinks() {
    let root = scratch("load-l0");
    let ext = root.join("user.pack");
    fs::create_dir_all(ext.join("locales/fr")).unwrap();
    fs::create_dir_all(ext.join("templates")).unwrap();
    fs::create_dir_all(ext.join("snippets")).unwrap();
    fs::create_dir_all(ext.join("keymaps")).unwrap();

    fs::write(
        ext.join("plinth-extension.toml"),
        r#"
schema_version = 1
id = "user.pack"
name = "User Pack"
version = "1.0.0"
author = "User"
description = "Full L0 bundle"
snippets = "snippets/slash.toml"

[contributes]
templates = "templates"
snippets = "snippets/slash.toml"

[[contributes.localizations]]
locale = "fr"
name = "Français"
dir = "locales/fr"

[[contributes.keymaps]]
id = "vimish"
title = "Vimish"
path = "keymaps/vimish.toml"

[contributes.tex_macros]
RR = "\\mathbb{R}"
"#,
    )
    .ok();

    // Fix manifest placement (`snippets` belongs under `[contributes]`).
    fs::write(
        ext.join("plinth-extension.toml"),
        r#"
schema_version = 1
id = "user.pack"
name = "User Pack"
version = "1.0.0"
author = "User"
description = "Full L0 bundle"

[contributes]
templates = "templates"
snippets = "snippets/slash.toml"

[[contributes.localizations]]
locale = "fr"
name = "Français"
dir = "locales/fr"

[[contributes.keymaps]]
id = "vimish"
title = "Vimish"
path = "keymaps/vimish.toml"

[contributes.tex_macros]
RR = "\\mathbb{R}"
"#,
    )
    .unwrap();
    fs::write(ext.join("locales/fr/ui.ftl"), "menu-file = Fichier\n").unwrap();
    fs::write(ext.join("templates/Meeting.md"), "# Meeting\n").unwrap();
    fs::write(
        ext.join("snippets/slash.toml"),
        "[[snippets]]\nid = \"note\"\ntitle = \"Daily Note\"\nkeywords = [\"daily\", \"riji\"]\nbody = \"## Daily\\n\\n$0\"\n",
    )
    .unwrap();
    fs::write(
        ext.join("keymaps/vimish.toml"),
        r#"
base = "vscode"
[shortcuts]
"edit.undo" = ["Ctrl+U"]
"#,
    )
    .unwrap();

    let (loaded, diag) = load_dir(&ext);
    assert!(diag.passed(), "{:?}", diag.errors);
    let loaded = loaded.unwrap();
    assert_eq!(loaded.localizations.len(), 1);
    assert_eq!(loaded.templates.len(), 1);
    assert_eq!(loaded.snippets.len(), 1);
    assert_eq!(loaded.keymaps.len(), 1);

    // Directory name mismatch fails.
    let wrong_name = root.join("wrong.id");
    fs::create_dir_all(&wrong_name).unwrap();
    fs::write(
        wrong_name.join("plinth-extension.toml"),
        fs::read_to_string(ext.join("plinth-extension.toml")).unwrap(),
    )
    .unwrap();
    let (bad, diag) = load_dir(&wrong_name);
    assert!(bad.is_none());
    assert!(!diag.passed());

    // Traversal `..` fails.
    let traversal = root.join("user.trav");
    fs::create_dir_all(&traversal).unwrap();
    fs::write(
        traversal.join("plinth-extension.toml"),
        r#"
schema_version = 1
id = "user.trav"
name = "Trav"
version = "1.0.0"
author = "User"
description = "Traversal"
[contributes]
templates = "../escape"
"#,
    )
    .unwrap();
    let (bad, diag) = load_dir(&traversal);
    assert!(bad.is_none());
    assert!(!diag.passed());

    #[cfg(unix)]
    {
        let link_ext = root.join("user.sym");
        fs::create_dir_all(&link_ext).unwrap();
        fs::write(
            link_ext.join("plinth-extension.toml"),
            r#"
schema_version = 1
id = "user.sym"
name = "Sym"
version = "1.0.0"
author = "User"
description = "Symlink"
[contributes]
templates = "templates"
"#,
        )
        .unwrap();
        std::os::unix::fs::symlink(ext.join("templates"), link_ext.join("templates")).unwrap();
        let (bad, diag) = load_dir(&link_ext);
        assert!(bad.is_none());
        assert!(!diag.passed());
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn https_origin_validation_rejects_control_chars_bad_ports_and_malformed_hosts() {
    for good in [
        "https://api.example.com",
        "https://api.example.com:443",
        "https://[::1]",
        "https://[::1]:8443",
    ] {
        assert!(is_valid_https_origin(good), "expected valid: {good}");
    }
    for bad in [
        "http://api.example.com",
        "https://api.example.com\r\nX-Injected:1",
        "https://api.example.com\t",
        "https://example.com:443:80",
        "https://example.com:0",
        "https://example.com:080",
        "https://example.com:999999999",
        "https://[::1]evil.com",
        "https://[not-ipv6]",
        "https://bad..example.com",
        "https://-bad.example.com",
    ] {
        assert!(!is_valid_https_origin(bad), "expected invalid: {bad:?}");
    }
}

#[test]
fn state_round_trip_and_50_manifest_scan() {
    let mut state = ExtensionsState::default();
    assert!(state.is_l0_enabled("user.pack"));
    assert!(!state.is_l1_enabled("plinth.d2", "abc"));

    state.set_enabled("user.pack", false);
    state.set_enabled("plinth.d2", true);
    state.grants.insert(
        "plinth.d2".into(),
        PermissionGrant {
            permissions_hash: "abc".into(),
        },
    );
    let json = state.to_json_pretty().unwrap();
    let parsed = ExtensionsState::parse(&json);
    assert_eq!(parsed, state);
    assert!(!parsed.is_l0_enabled("user.pack"));
    assert!(parsed.is_l1_enabled("plinth.d2", "abc"));
    assert!(!parsed.is_l1_enabled("plinth.d2", "changed"));

    let root = scratch("scan-50");
    for i in 0..55 {
        let id = format!("bench.ext-{i}");
        let dir = root.join(&id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("plinth-extension.toml"),
            format!(
                "schema_version = 1\nid = \"{id}\"\nname = \"Ext {i}\"\nversion = \"1.0.0\"\nauthor = \"Bench\"\ndescription = \"Batch\"\n"
            ),
        )
        .unwrap();
    }
    let mut count = 0usize;
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        let (summary, diag) = scan_manifest_only(&path);
        assert!(diag.passed(), "{:?}", diag.errors);
        assert!(summary.is_some());
        count += 1;
    }
    assert_eq!(count, 55);
    let _ = fs::remove_dir_all(&root);
}
