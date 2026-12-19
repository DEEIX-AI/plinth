//! 影响范围计算的测试：改动的文件如何带出依赖这些包的包，以及全局文件的影响。

use super::*;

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
    assert!(affected(&["docs/GIT.md"]).is_empty());
    let real = super::members(&root()).unwrap();
    for (file, consumer) in [
        ("CHANGELOG.zh-CN.md", "plinth-app"),
        ("testdata/theme-reading.md", "plinth-app"),
        ("docs/public/example-zh/声学与波谱/示例.md", "plinth-web"),
        ("examples/themes/plinth.ash/theme.toml", "plinth-app"),
        ("docs/schemas/theme-v1.schema.json", "plinth-theme"),
        ("docs/schemas/config-v1.schema.json", "plinth-config"),
        ("docs/schemas/plugin.schema.json", "plinth-config"),
        (
            "docs/examples/plugins/transform/plugin.json",
            "plinth-plugin",
        ),
        ("docs/examples/plugins/transform/plugin.json", "plinth-app"),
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

/// 跨平台更新器安全不变量静态守卫（SI-4 / SI-7）：
/// 1. Windows 更新脚本必须在提权/启动安装程序之前按 `PLINTH_UPDATE_SHA256` 复核 SHA-256；
/// 2. Windows 更新器不得把安装包暂存到共享 `temp_dir().join("plinth-update")`；
/// 3. Linux AppImage 更新器必须使用 `create_new(true)` 且不得用 `| 0o755` 放宽权限。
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
        .find("PLINTH_UPDATE_SHA256")
        .expect("update.ps1 must read PLINTH_UPDATE_SHA256");
    let lock_pos = ps1.find("[System.IO.FileShare]::Read").expect(
        "update.ps1 must hold a read-only FileShare::Read handle across verification and launch",
    );
    let hash_pos = ps1
        .find("ComputeHash(")
        .expect("update.ps1 must verify installer hash over the locked FileStream");
    let launch_pos = ps1
        .find("Start-Process")
        .expect("update.ps1 must launch installer with Start-Process");
    assert!(
        env_pos < lock_pos && lock_pos < hash_pos && hash_pos < launch_pos,
        "update.ps1 must capture PLINTH_UPDATE_SHA256, lock $Setup read-only, and verify SHA-256 before Start-Process"
    );

    let installer = std::fs::read_to_string(updates.join("installer.rs")).unwrap();
    assert!(
        !installer.contains("temp_dir().join(\"plinth-update\")"),
        "Windows updater must stage in per-user private dir, not shared temp_dir"
    );
    assert!(
        installer.contains("PLINTH_UPDATE_SHA256"),
        "Windows updater must pass verified SHA-256 via PLINTH_UPDATE_SHA256"
    );

    let appimage = std::fs::read_to_string(updates.join("appimage.rs")).unwrap();
    assert!(
        appimage.contains("create_new(true)"),
        "AppImage updater must create temp file with create_new(true)"
    );
    assert!(
        !appimage.contains("| 0o755"),
        "AppImage updater must not widen permissions with | 0o755"
    );
}
