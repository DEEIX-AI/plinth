//! `plinth-cli` 端到端集成测试：工作区读写、乐观锁冲突、归属追踪与 Agent Hook。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use plinth_config::Json;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_plinth-cli")
}

fn isolated_cli() -> Command {
    // 同一用例的多条命令需要共享配置、设备 ID 和锁。
    thread_local! {
        static STORAGE: tempfile::TempDir = tempfile::tempdir().unwrap();
    }
    let mut command = Command::new(bin());
    for key in plinth_config::files::STORAGE_OVERRIDES {
        command.env_remove(key);
    }
    command.env_remove("PLINTH_CONFIG_PATH");
    STORAGE.with(|root| {
        command.env("PLINTH_DATA_ROOT", root.path());
    });
    command
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-cli-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn opt_in_attribution(ws: &Path) {
    let cfg = ws.join(".plinth/config.json");
    std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    std::fs::write(cfg, r#"{"attribution":{"enabled":true}}"#).unwrap();
}

fn run_cli(
    workspace: &Path,
    lock_dir: &Path,
    args: &[&str],
    stdin_text: Option<&str>,
    envs: &[(&str, &str)],
) -> Output {
    let mut cmd = isolated_cli();
    cmd.arg("--workspace")
        .arg(workspace)
        .args(args)
        .env("PLINTH_LOCK_DIR", lock_dir)
        .env(
            "PLINTH_CONFIG_PATH",
            workspace.join(".plinth-test-global-config.json"),
        )
        .env_remove("CLAUDECODE")
        .env_remove("ANTHROPIC_MODEL")
        .env_remove("CODEX_MODEL")
        .env_remove("CODEX_SANDBOX")
        .env_remove("CODEX_THREAD_ID")
        .env_remove("CURSOR_AGENT")
        .env_remove("CURSOR_TRACE_ID")
        .env_remove("PLINTH_AGENT")
        .env_remove("PLINTH_MODEL")
        .env_remove("PLINTH_VENDOR");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    if stdin_text.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd.spawn().unwrap();
    if let Some(input) = stdin_text {
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    child.wait_with_output().unwrap()
}

#[test]
fn init_ls_outline_read_and_write_with_expect_rev_conflict() {
    let ws = temp_dir("core");
    let locks = ws.join("_locks");
    std::fs::create_dir_all(ws.join("notes")).unwrap();
    std::fs::write(
        ws.join("notes/plan.md"),
        "# Plan\n\n```md\n# Not a heading\n```\n\n## Goals\n\nLine one.\n",
    )
    .unwrap();

    let init = run_cli(&ws, &locks, &["init", "--json"], None, &[]);
    assert!(init.status.success());
    assert!(ws.join(".plinth/.gitignore").is_file());
    opt_in_attribution(&ws);

    let ls = run_cli(&ws, &locks, &["ls", "--json"], None, &[]);
    assert!(ls.status.success());
    let ls_json = Json::parse(std::str::from_utf8(&ls.stdout).unwrap()).unwrap();
    let files = ls_json
        .as_object()
        .unwrap()
        .get("files")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].as_object().unwrap().get("file").unwrap().as_str(),
        Some("notes/plan.md")
    );

    let outline = run_cli(
        &ws,
        &locks,
        &["outline", "--json", "notes/plan.md"],
        None,
        &[],
    );
    assert!(outline.status.success());
    let outline_json = Json::parse(std::str::from_utf8(&outline.stdout).unwrap()).unwrap();
    let obj = outline_json.as_object().unwrap();
    let rev = obj.get("rev").unwrap().as_str().unwrap().to_owned();
    let headings = obj.get("headings").unwrap().as_array().unwrap();
    assert_eq!(headings.len(), 2);
    assert_eq!(
        headings[1]
            .as_object()
            .unwrap()
            .get("text")
            .unwrap()
            .as_str(),
        Some("Goals")
    );

    // dry-run 不改磁盘内容。
    let dry = run_cli(
        &ws,
        &locks,
        &[
            "write",
            "notes/plan.md",
            "--text",
            "# Plan\n\nUpdated.\n",
            "--dry-run",
        ],
        None,
        &[],
    );
    assert!(dry.status.success());
    assert!(
        std::fs::read_to_string(ws.join("notes/plan.md"))
            .unwrap()
            .contains("Line one.")
    );

    // 版本不匹配应返回退出码 4。
    let conflict = run_cli(
        &ws,
        &locks,
        &[
            "write",
            "notes/plan.md",
            "--text",
            "nope",
            "--expect-rev",
            "0000000000000000",
        ],
        None,
        &[],
    );
    assert_eq!(conflict.status.code(), Some(4));

    // 版本匹配 + AI 写入应生成归属 sidecar。
    let write_ai = run_cli(
        &ws,
        &locks,
        &[
            "write",
            "notes/plan.md",
            "--text",
            "# Plan\n\n## Goals\n\nLine one.\n\nAI drafted paragraph.\n",
            "--expect-rev",
            &rev,
            "--source",
            "ai",
            "--agent",
            "claude-code",
            "--model",
            "claude-sonnet-4-5",
            "--json",
        ],
        None,
        &[],
    );
    assert!(write_ai.status.success());

    let status = run_cli(
        &ws,
        &locks,
        &["attr", "status", "--json", "notes/plan.md"],
        None,
        &[],
    );
    assert!(status.status.success());
    let status_json = Json::parse(std::str::from_utf8(&status.stdout).unwrap()).unwrap();
    let spans = status_json
        .as_object()
        .unwrap()
        .get("spans")
        .unwrap()
        .as_array()
        .unwrap();
    assert!(!spans.is_empty());
    let contrib = spans[0]
        .as_object()
        .unwrap()
        .get("contributor")
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(
        contrib.get("agent").and_then(Json::as_str),
        Some("claude-code")
    );
    assert_eq!(
        contrib.get("vendor").and_then(Json::as_str),
        Some("anthropic")
    );

    // clear --all 应清空归属记录。
    let cleared = run_cli(
        &ws,
        &locks,
        &["attr", "clear", "notes/plan.md", "--all"],
        None,
        &[],
    );
    assert!(cleared.status.success());
    let status_after = run_cli(
        &ws,
        &locks,
        &["attr", "status", "--json", "notes/plan.md"],
        None,
        &[],
    );
    let after_json = Json::parse(std::str::from_utf8(&status_after.stdout).unwrap()).unwrap();
    assert!(
        after_json
            .as_object()
            .unwrap()
            .get("spans")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn claude_hook_and_env_sniffing_track_external_edits() {
    let ws = temp_dir("hook");
    let locks = ws.join("_locks");
    let target = ws.join("draft.md");
    opt_in_attribution(&ws);
    std::fs::write(&target, "Human intro.\n").unwrap();

    // 1. PreToolUse 记录基线。
    let pre_payload = format!(
        r#"{{"hook_event_name":"PreToolUse","session_id":"sess-42","model":"claude-sonnet-4-5","tool_input":{{"file_path":"{}"}}}}"#,
        target.display().to_string().replace('\\', "\\\\")
    );
    let pre = run_cli(
        &ws,
        &locks,
        &["attr", "hook", "--harness", "claude"],
        Some(&pre_payload),
        &[("CLAUDECODE", "1")],
    );
    assert!(pre.status.success());

    // 2. 模拟外部 Agent 直接用内置 Edit 工具写磁盘文件。
    std::fs::write(&target, "Human intro.\n\nGenerated by Claude directly.\n").unwrap();

    // 3. PostToolUse 自动计算 diff 并记录 AI 归属。
    let post_payload = format!(
        r#"{{"hook_event_name":"PostToolUse","session_id":"sess-42","model":"claude-sonnet-4-5","tool_input":{{"file_path":"{}"}}}}"#,
        target.display().to_string().replace('\\', "\\\\")
    );
    let post = run_cli(
        &ws,
        &locks,
        &["attr", "hook", "--harness", "claude", "--json"],
        Some(&post_payload),
        &[("CLAUDECODE", "1")],
    );
    assert!(post.status.success());

    let status = run_cli(
        &ws,
        &locks,
        &["attr", "status", "--json", "draft.md"],
        None,
        &[],
    );
    assert!(status.status.success());
    let status_json = Json::parse(std::str::from_utf8(&status.stdout).unwrap()).unwrap();
    let root = status_json.as_object().unwrap();
    let spans = root.get("spans").unwrap().as_array().unwrap();
    assert_eq!(spans.len(), 1);
    let contrib = spans[0]
        .as_object()
        .unwrap()
        .get("contributor")
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(
        contrib.get("agent").and_then(Json::as_str),
        Some("claude-code")
    );
    assert_eq!(
        contrib.get("model").and_then(Json::as_str),
        Some("claude-sonnet-4-5")
    );
    assert_eq!(
        contrib.get("vendor").and_then(Json::as_str),
        Some("anthropic")
    );

    // 4. 在未显式传 --source 时，若检测到 CLAUDECODE=1 也自动记录归属。
    let auto_write = run_cli(
        &ws,
        &locks,
        &["write", "env-note.md", "--text", "Auto detected AI text.\n"],
        None,
        &[("CLAUDECODE", "1"), ("ANTHROPIC_MODEL", "claude-opus-4-5")],
    );
    assert!(auto_write.status.success());
    let env_status = run_cli(
        &ws,
        &locks,
        &["attr", "status", "--json", "env-note.md"],
        None,
        &[],
    );
    let env_json = Json::parse(std::str::from_utf8(&env_status.stdout).unwrap()).unwrap();
    assert_eq!(
        env_json
            .as_object()
            .unwrap()
            .get("spans")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 5. guide 输出 SKILL.md。
    let guide = run_cli(&ws, &locks, &["guide"], None, &[]);
    assert!(guide.status.success());
    assert!(
        std::str::from_utf8(&guide.stdout)
            .unwrap()
            .contains("name: plinth")
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn theme_init_and_check_report_json_and_errors() {
    let root = temp_dir("theme");
    let directory = root.join("reader.test");
    let path = directory.to_str().unwrap();
    let cli = |args: &[&str]| isolated_cli().args(args).output().unwrap();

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
fn write_refuses_read_only_file() {
    let ws = temp_dir("write-readonly");
    let locks = ws.join("_locks");
    let path = ws.join("locked.md");
    std::fs::write(&path, "old\n").unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    #[cfg(not(unix))]
    {
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms).unwrap();
    }

    let output = run_cli(
        &ws,
        &locks,
        &["write", "locked.md", "--text", "new\n"],
        None,
        &[],
    );
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("file is read-only"), "{stderr}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old\n");
    assert!(std::fs::metadata(&path).unwrap().permissions().readonly());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o444);
    }

    // Restore write permission before cleanup.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    {
        let mut writable = std::fs::metadata(&path).unwrap().permissions();
        writable.set_readonly(false);
        std::fs::set_permissions(&path, writable).unwrap();
    }
    let _ = std::fs::remove_dir_all(&ws);
}

#[cfg(unix)]
#[test]
fn relative_symlinks_cannot_escape_workspace() {
    use std::os::unix::fs::symlink;

    let base = temp_dir("symlink-escape");
    let ws = base.join("ws");
    let out = base.join("out");
    let locks = base.join("_locks");
    std::fs::create_dir_all(ws.join("notes")).unwrap();
    std::fs::create_dir_all(&out).unwrap();

    let init = run_cli(&ws, &locks, &["init"], None, &[]);
    assert!(init.status.success());

    let outside_file = out.join("x.md");
    std::fs::write(&outside_file, "SECRET-OUTSIDE\n").unwrap();
    symlink(&outside_file, ws.join("a.md")).unwrap();
    symlink("../out/x.md", ws.join("rel.md")).unwrap();
    symlink(&out, ws.join("link")).unwrap();
    symlink("../out/dangling.md", ws.join("dangling.md")).unwrap();
    symlink(".plinth/.gitignore", ws.join("plinth_link.md")).unwrap();
    symlink("loop_b.md", ws.join("loop_a.md")).unwrap();
    symlink("loop_a.md", ws.join("loop_b.md")).unwrap();

    // Escaping file symlinks (both absolute and relative) must be rejected for read, outline,
    // write, and attr commands.
    for target in ["a.md", "rel.md", "plinth_link.md", "loop_a.md"] {
        for args in [
            vec!["read", target],
            vec!["outline", target],
            vec!["write", target, "--text", "pwned\n"],
            vec!["attr", "status", target],
        ] {
            let output = run_cli(&ws, &locks, &args, None, &[]);
            assert_eq!(
                output.status.code(),
                Some(2),
                "expected usage rejection for {args:?}, stderr={}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
    assert_eq!(
        std::fs::read_to_string(&outside_file).unwrap(),
        "SECRET-OUTSIDE\n"
    );

    // Escaping symlinked directories and dangling symlinks must not list or create outside files.
    let ls_escape = run_cli(&ws, &locks, &["ls", "link"], None, &[]);
    assert_eq!(ls_escape.status.code(), Some(2));

    for target in ["link/new.md", "link/nested/new.md", "dangling.md"] {
        let output = run_cli(
            &ws,
            &locks,
            &["write", target, "--text", "created-outside\n"],
            None,
            &[],
        );
        assert_eq!(
            output.status.code(),
            Some(2),
            "expected usage rejection for write {target}"
        );
    }
    assert!(!out.join("new.md").exists());
    assert!(!out.join("nested").exists());
    assert!(!out.join("dangling.md").exists());

    // Symlinks whose resolved target stays inside the workspace remain usable.
    let inside = ws.join("notes/real.md");
    std::fs::write(&inside, "INSIDE\n").unwrap();
    symlink("notes/real.md", ws.join("alias.md")).unwrap();

    let read_in = run_cli(&ws, &locks, &["read", "alias.md"], None, &[]);
    assert!(read_in.status.success());
    assert!(
        String::from_utf8(read_in.stdout)
            .unwrap()
            .contains("INSIDE")
    );

    let write_in = run_cli(
        &ws,
        &locks,
        &["write", "alias.md", "--text", "UPDATED-INSIDE\n"],
        None,
        &[],
    );
    assert!(write_in.status.success());
    assert_eq!(
        std::fs::read_to_string(&inside).unwrap(),
        "UPDATED-INSIDE\n"
    );
    assert!(
        std::fs::symlink_metadata(ws.join("alias.md"))
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn literal_backslash_filenames_do_not_collide_with_nested_paths() {
    let ws = temp_dir("unix-backslash");
    let locks = ws.join("_locks");
    std::fs::create_dir_all(ws.join("back")).unwrap();

    let literal_file = ws.join(r"back\slash.md");
    let nested_file = ws.join("back").join("slash.md");
    std::fs::write(&literal_file, "LITERAL-BACKSLASH\n").unwrap();
    std::fs::write(&nested_file, "NESTED-FILE\n").unwrap();

    // `ls --json` must distinguish the two files.
    let ls = run_cli(&ws, &locks, &["ls", "--json"], None, &[]);
    assert!(ls.status.success());
    let ls_json = Json::parse(std::str::from_utf8(&ls.stdout).unwrap()).unwrap();
    let files: Vec<&str> = ls_json
        .as_object()
        .unwrap()
        .get("files")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            entry
                .as_object()
                .unwrap()
                .get("file")
                .unwrap()
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(files, vec!["back/slash.md", r"back\slash.md"]);

    // Reading by relative or absolute path hits the exact requested file.
    let read_rel = run_cli(&ws, &locks, &["read", r"back\slash.md"], None, &[]);
    assert!(read_rel.status.success());
    assert!(
        String::from_utf8(read_rel.stdout)
            .unwrap()
            .contains("LITERAL-BACKSLASH")
    );

    let abs_arg = literal_file.to_str().unwrap().to_owned();
    let read_abs = run_cli(&ws, &locks, &["read", &abs_arg], None, &[]);
    assert!(read_abs.status.success());
    assert!(
        String::from_utf8(read_abs.stdout)
            .unwrap()
            .contains("LITERAL-BACKSLASH")
    );

    let read_nested = run_cli(&ws, &locks, &["read", "back/slash.md"], None, &[]);
    assert!(read_nested.status.success());
    assert!(
        String::from_utf8(read_nested.stdout)
            .unwrap()
            .contains("NESTED-FILE")
    );

    // Writing to the literal-backslash file leaves the nested file untouched.
    let wrote = run_cli(
        &ws,
        &locks,
        &["write", r"back\slash.md", "--text", "UPDATED-LITERAL\n"],
        None,
        &[],
    );
    assert!(wrote.status.success());
    assert_eq!(
        std::fs::read_to_string(&literal_file).unwrap(),
        "UPDATED-LITERAL\n"
    );
    assert_eq!(
        std::fs::read_to_string(&nested_file).unwrap(),
        "NESTED-FILE\n"
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[cfg(unix)]
#[test]
fn named_pipes_are_rejected_without_blocking() {
    use std::time::{Duration, Instant};

    let ws = temp_dir("fifo-reject");
    let locks = ws.join("_locks");
    let fifo = ws.join("a.md");
    let status = Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(status.success(), "mkfifo failed");

    for args in [
        &["read", "a.md"][..],
        &["outline", "a.md"][..],
        &["write", "a.md", "--text", "new\n"][..],
    ] {
        let mut child = isolated_cli()
            .arg("--workspace")
            .arg(&ws)
            .args(args)
            .env("PLINTH_LOCK_DIR", &locks)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let exited = loop {
            if child.try_wait().unwrap().is_some() {
                break true;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                break false;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(exited, "plinth-cli blocked on FIFO for args={args:?}");

        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(1), "args={args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("unsupported file type"), "{stderr}");
    }

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn workspace_lock_times_out_instead_of_hanging_forever() {
    use plinth_config::WorkspaceLayout;

    let ws = temp_dir("lock-timeout");
    let locks = ws.join("_locks");
    let layout = WorkspaceLayout::new(&ws);
    let lock_name = layout
        .lock_path()
        .unwrap()
        .file_name()
        .unwrap()
        .to_os_string();
    let held = WorkspaceLayout::try_acquire_lock_at(&locks.join(lock_name))
        .unwrap()
        .expect("should acquire workspace lock");

    let out = run_cli(
        &ws,
        &locks,
        &["write", "a.md", "--text", "hi"],
        None,
        &[("PLINTH_LOCK_TIMEOUT_MS", "50")],
    );
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("timed out"), "{stderr}");

    drop(held);
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn config_schema_query_set_and_unset_work_end_to_end() {
    let ws = temp_dir("config-cmd");
    let locks = ws.join("_locks");
    let cfg = ws.join("config.json");

    let query = run_cli(
        &ws,
        &locks,
        &["--json", "config", "schema", "--query", "缩进"],
        None,
        &[("PLINTH_CONFIG_PATH", cfg.to_str().unwrap())],
    );
    assert!(query.status.success(), "{:?}", query);
    let q_json = String::from_utf8(query.stdout).unwrap();
    assert!(q_json.contains("markdown.firstLineIndent"), "{q_json}");

    let set_ok = run_cli(
        &ws,
        &locks,
        &["--json", "config", "set", "markdown.firstLineIndent", "4"],
        None,
        &[("PLINTH_CONFIG_PATH", cfg.to_str().unwrap())],
    );
    assert!(set_ok.status.success(), "{:?}", set_ok);

    let get_ok = run_cli(
        &ws,
        &locks,
        &["--json", "config", "get", "markdown.firstLineIndent"],
        None,
        &[("PLINTH_CONFIG_PATH", cfg.to_str().unwrap())],
    );
    assert!(get_ok.status.success());
    let g_json = String::from_utf8(get_ok.stdout).unwrap();
    assert!(g_json.contains("\"value\": 4"), "{g_json}");

    let set_bad = run_cli(
        &ws,
        &locks,
        &["config", "set", "markdown.firstLineIndent", "99"],
        None,
        &[("PLINTH_CONFIG_PATH", cfg.to_str().unwrap())],
    );
    assert_eq!(set_bad.status.code(), Some(2));

    let unset_ok = run_cli(
        &ws,
        &locks,
        &["config", "unset", "markdown.firstLineIndent"],
        None,
        &[("PLINTH_CONFIG_PATH", cfg.to_str().unwrap())],
    );
    assert!(unset_ok.status.success());

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn open_resolves_heading_and_logs_plinth_url() {
    let ws = temp_dir("open-cmd");
    let locks = ws.join("_locks");
    let log = ws.join("open.log");
    std::fs::write(
        ws.join("my note.md"),
        "# Title\n\nIntro line.\n\n## Target Section\n\nTarget body.\n",
    )
    .unwrap();

    let out = run_cli(
        &ws,
        &locks,
        &[
            "--json",
            "open",
            "my note.md",
            "--heading",
            "Target Section",
        ],
        None,
        &[("PLINTH_OPEN_LOG", log.to_str().unwrap())],
    );
    assert!(out.status.success(), "{:?}", out);
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.starts_with("plinth://file/"), "{logged}");
    assert!(logged.contains("my%20note.md:5:1"), "{logged}");

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn hook_records_history_blame_and_batch_revert_preserves_human_edits() {
    let ws = temp_dir("history-hook");
    let locks = ws.join("_locks");
    let note = ws.join("draft.md");
    opt_in_attribution(&ws);
    std::fs::write(&note, "# Note\nLine A\nLine B\n").unwrap();

    // Pre-hook snapshot before external agent edit
    let payload = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "session_id": "sess-99",
        "model": "claude-sonnet-4-5",
        "tool_input": { "file_path": note.to_string_lossy() }
    })
    .to_string();
    let pre = run_cli(
        &ws,
        &locks,
        &["attr", "hook", "--harness", "claude", "--event", "pre"],
        Some(&payload),
        &[],
    );
    assert!(pre.status.success());

    // Agent writes directly to disk
    std::fs::write(&note, "# Note\nLine A (AI)\nLine B\n").unwrap();
    let post = run_cli(
        &ws,
        &locks,
        &["attr", "hook", "--harness", "claude", "--event", "post"],
        Some(&payload),
        &[],
    );
    assert!(post.status.success());

    // Human appends a line afterwards via write --source human
    let human = run_cli(
        &ws,
        &locks,
        &[
            "write",
            "draft.md",
            "--text",
            "# Note\nLine A (AI)\nLine B\nHuman closing line\n",
            "--source",
            "human",
        ],
        None,
        &[],
    );
    assert!(human.status.success(), "{:?}", human);

    let blame = run_cli(
        &ws,
        &locks,
        &["--json", "history", "blame", "draft.md"],
        None,
        &[],
    );
    assert!(blame.status.success());
    let blame_json = String::from_utf8(blame.stdout).unwrap();
    assert!(blame_json.contains("claude-code"), "{blame_json}");
    assert!(blame_json.contains("claude-sonnet-4-5"), "{blame_json}");

    let revert = run_cli(
        &ws,
        &locks,
        &["--json", "history", "revert", "--batch", "sess-99"],
        None,
        &[],
    );
    assert!(revert.status.success(), "{:?}", revert);
    let content = std::fs::read_to_string(&note).unwrap();
    assert_eq!(content, "# Note\nLine A\nLine B\nHuman closing line\n");

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn props_and_mv_update_front_matter_and_wikilinks() {
    let ws = temp_dir("props-mv");
    let locks = ws.join("_locks");
    std::fs::create_dir_all(ws.join("notes")).unwrap();
    opt_in_attribution(&ws);
    std::fs::write(ws.join("notes/Old.md"), "# Old\nBody\n").unwrap();
    std::fs::write(
        ws.join("Index.md"),
        "Link [[Old]] and [rel](notes/Old.md).\n",
    )
    .unwrap();

    let props = run_cli(
        &ws,
        &locks,
        &[
            "--json",
            "props",
            "notes/Old.md",
            "--set",
            "status=draft",
            "--add",
            "tags=rust,cli",
        ],
        None,
        &[],
    );
    assert!(props.status.success(), "{:?}", props);
    let old_text = std::fs::read_to_string(ws.join("notes/Old.md")).unwrap();
    assert!(old_text.contains("\"status\": \"draft\""), "{old_text}");
    assert!(old_text.contains("\"rust\""), "{old_text}");

    let mv_out = run_cli(
        &ws,
        &locks,
        &["--json", "mv", "notes/Old.md", "notes/New.md"],
        None,
        &[],
    );
    assert!(mv_out.status.success(), "{:?}", mv_out);
    assert!(!ws.join("notes/Old.md").exists());
    assert!(ws.join("notes/New.md").is_file());
    let index_text = std::fs::read_to_string(ws.join("Index.md")).unwrap();
    assert_eq!(index_text, "Link [[New]] and [rel](notes/New.md).\n");

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn attribution_and_history_default_off_writes_nothing() {
    let ws = temp_dir("default-off");
    let locks = ws.join("_locks");
    let target = ws.join("notes/doc.md");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, "# Hello\nInitial text.\n").unwrap();
    std::fs::write(ws.join("Index.md"), "See [[doc]].\n").unwrap();

    // 1. attr hook pre/post without opt-in must be a no-op with zero .plinth/ creation.
    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "session_id": "sess-off",
        "model": "claude-sonnet-4-5",
        "tool_input": { "file_path": target.to_string_lossy() }
    })
    .to_string();
    let pre = run_cli(
        &ws,
        &locks,
        &["attr", "hook", "--harness", "claude", "--event", "pre"],
        Some(&payload),
        &[],
    );
    assert!(pre.status.success());
    let post = run_cli(
        &ws,
        &locks,
        &["attr", "hook", "--harness", "claude", "--event", "post"],
        Some(&payload),
        &[],
    );
    assert!(post.status.success());
    assert!(!ws.join(".plinth").exists());

    // 2. write / props / mv still succeed on .md files while writing ZERO .plinth/ files.
    let wr = run_cli(
        &ws,
        &locks,
        &["write", "notes/doc.md", "--text", "# Hello\nUpdated.\n"],
        None,
        &[],
    );
    assert!(wr.status.success(), "{:?}", wr);
    let pr = run_cli(
        &ws,
        &locks,
        &["props", "notes/doc.md", "--set", "status=draft"],
        None,
        &[],
    );
    assert!(pr.status.success(), "{:?}", pr);
    let mv = run_cli(
        &ws,
        &locks,
        &["mv", "notes/doc.md", "notes/renamed.md"],
        None,
        &[],
    );
    assert!(mv.status.success(), "{:?}", mv);
    assert!(ws.join("notes/renamed.md").is_file());
    assert_eq!(
        std::fs::read_to_string(ws.join("Index.md")).unwrap(),
        "See [[renamed]].\n"
    );
    assert!(!ws.join(".plinth").exists());

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn plugin_scaffold_check_install_list_and_remove_in_isolated_home() {
    let dir = temp_dir("plugin-home");
    let run = |args: &[&str], ok: bool| {
        let out = isolated_cli()
            .current_dir(&dir)
            .env("HOME", &dir)
            .env("APPDATA", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .args(["--json", "plugin"])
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
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/plugins/git-status");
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
fn cli_uses_the_selected_storage_root_and_honors_explicit_lock_dir() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let ws = root.join("notes");
    std::fs::create_dir(&ws).unwrap();
    std::fs::write(ws.join("note.md"), "initial").unwrap();
    let runtime = root.join("runtime-override");
    let locks = root.join("explicit-locks");
    let out = isolated_cli()
        .env("PLINTH_DATA_ROOT", root)
        .env("PLINTH_RUNTIME_DIR", &runtime)
        .env("PLINTH_LOCK_DIR", &locks)
        .arg("--workspace")
        .arg(&ws)
        .args(["write", "note.md", "--text", "updated"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let id = plinth_config::WorkspaceLayout::new(&ws).workspace_id();
    assert!(locks.join(format!("{id}.lock")).is_file());
    assert!(!runtime.exists() && !root.join("runtime").exists());
    assert!(!root.join("state/locks").exists());
}
