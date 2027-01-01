//! 影响范围计算的测试：改动的文件如何带出依赖这些包的包，以及全局文件的影响。

use super::*;

mod inputs;
mod metadata;

fn member(name: &str, dir: &str, deps: &[&str]) -> Member {
    Member {
        name: name.to_owned(),
        dir: PathBuf::from(dir),
        deps: deps.iter().map(|d| (*d).to_owned()).collect(),
    }
}

#[test]
fn changes_pull_in_the_crates_that_depend_on_them() {
    // 依赖链为 `plinth-core` ← `plinth-editor` ← {`plinth-app`, `xtask`}；`plinth-render` 不依赖任何包。
    let members = [
        member(
            "plinth-app",
            "crates/plinth-app",
            &["plinth-editor", "plinth-core"],
        ),
        member("plinth-core", "crates/plinth-core", &[]),
        member("plinth-editor", "crates/plinth-editor", &["plinth-core"]),
        member("plinth-render", "crates/plinth-render", &[]),
        member("xtask", "xtask", &["plinth-editor"]),
    ];
    let affected = |files: &[&str]| {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        affected(&members, &files)
    };
    assert_eq!(
        affected(&["crates/plinth-render/src/lib.rs"]),
        ["plinth-render"]
    );
    assert_eq!(affected(&["crates/plinth-app/src/app.rs"]), ["plinth-app"]);
    assert_eq!(
        affected(&["crates/plinth-core/src/text.rs"]),
        ["plinth-app", "plinth-core", "plinth-editor", "xtask"]
    );
    assert!(affected(&["docs/zh-CN/README.md"]).is_empty());
    let real = super::members(&root()).unwrap();
    for (file, consumer) in [
        ("docs/changelog/zh-CN.md", "plinth-app"),
        ("crates/plinth-app/testdata/theme-reading.md", "plinth-app"),
        (
            "crates/plinth-web/assets/zh-CN/声学与波谱/STFT 与语谱图窗函数.md",
            "plinth-web",
        ),
        (
            "crates/plinth-theme/testdata/plinth.ash/theme.toml",
            "plinth-app",
        ),
        ("docs/schemas/theme-v1.schema.json", "plinth-theme"),
        ("docs/schemas/theme-v2.schema.json", "plinth-theme"),
        ("docs/schemas/style-overlay-v1.schema.json", "plinth-theme"),
        ("docs/schemas/config-v1.schema.json", "plinth-config"),
        ("docs/zh-CN/markdown-interactions.md", "plinth-typeset"),
        ("docs/zh-CN/markdown-editing-regressions.md", "plinth-app"),
        ("docs/schemas/plugin.schema.json", "plinth-config"),
        ("docs/schemas/icon-theme-v1.schema.json", "plinth-plugin"),
        (
            "crates/plinth-plugin/testdata/notebook/plugin.json",
            "plinth-plugin",
        ),
        (
            "crates/plinth-plugin/testdata/notebook/plugin.json",
            "plinth-app",
        ),
    ] {
        assert!(
            super::affected(&real, &[PathBuf::from(file)])
                .iter()
                .any(|p| p == consumer),
            "{file}"
        );
    }
    // 根目录的 `Cargo.lock`、`VERSION` 变了时全部 5 个包都要测。
    assert_eq!(affected(&["Cargo.lock"]).len(), 5);
    assert_eq!(affected(&["VERSION"]).len(), 5);
}

#[test]
fn workspace_dependencies_follow_the_layers() {
    let members = members(&root()).unwrap();
    assert_eq!(layer_violations(&members), Vec::<String>::new());
    // 控件可使用底层语义色，但不得引用应用，主题解析也不能反过来依赖控件。
    let upward = [
        member(
            "plinth-cpui",
            "crates/plinth-cpui",
            &["plinth-theme", "plinth-app"],
        ),
        member("plinth-theme", "crates/plinth-theme", &["plinth-cpui"]),
    ];
    assert_eq!(
        layer_violations(&upward),
        ["plinth-cpui → plinth-app", "plinth-theme → plinth-cpui"]
    );
    // 未登记的依赖会被报告。
    let extra = ["plinth-core", "plinth-theme", "plinth"]
        .map(|name| member(name, &format!("crates/{name}"), &["plinth-render"]));
    assert_eq!(
        layer_violations(&extra),
        [
            "plinth-core → plinth-render",
            "plinth-theme → plinth-render",
            "plinth → plinth-render"
        ]
    );
}

#[test]
fn crate_clippy_configs_repeat_the_root_settings() {
    let root = root();
    let (violations, copies) = clippy_violations(&root, &members(&root).unwrap()).unwrap();
    assert_eq!(violations, Vec::<String>::new());
    // 至少有一个 crate 有自己的配置，否则上面什么都没有检查。
    assert!(copies > 0);

    // 缺少的设置行被报告；注释和空行不参与比较。
    let base = clippy_settings("# 说明\na = 1\n\nb = [\n    \"x\",\n]\n");
    assert_eq!(base, ["a = 1", "b = [", "\"x\",", "]"]);
    let copy = clippy_settings("b = [\n    \"x\",\n    \"y\",\n]\n");
    assert_eq!(missing_settings(&base, &copy), ["a = 1"]);
}

mod source_rules;

/// Windows 的验证、持锁和启动顺序。Rust 调用点由 `source_rules` 检查。
#[test]
fn updater_security_invariants_hold() {
    let updates = root().join("crates/plinth-app/src/updates");
    let ps1 = std::fs::read_to_string(updates.join("installer/update.ps1")).unwrap();
    let ps1 = ps1
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let env_pos = ps1
        .find("$env:PLINTH_UPDATE_SHA256")
        .expect("update.ps1 must read PLINTH_UPDATE_SHA256");
    let lock_pos = ps1.find("[System.IO.FileShare]::Read").expect(
        "update.ps1 must hold a read-only FileShare::Read handle across verification and launch",
    );
    let hash_pos = ps1
        .find("ComputeHash($setupLock)")
        .expect("update.ps1 must verify installer hash over the locked FileStream");
    let compare_pos = ps1
        .find("$actualHash -ne $ExpectedSha256")
        .expect("update.ps1 must compare the actual and expected digests");
    let launch_pos = ps1
        .find("Start-Process")
        .expect("update.ps1 must launch installer with Start-Process");
    assert!(
        env_pos < lock_pos
            && lock_pos < hash_pos
            && hash_pos < compare_pos
            && compare_pos < launch_pos,
        "update.ps1 must capture PLINTH_UPDATE_SHA256, lock $Setup read-only, and verify SHA-256 before Start-Process"
    );
}
