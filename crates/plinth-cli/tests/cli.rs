//! `plinth-cli` 端到端集成测试：工作区读写、乐观锁冲突、归属追踪与 Agent Hook。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use plinth_config::Json;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_plinth-cli")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-cli-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_cli(
    workspace: &Path,
    lock_dir: &Path,
    args: &[&str],
    stdin_text: Option<&str>,
    envs: &[(&str, &str)],
) -> Output {
    let mut cmd = Command::new(bin());
    cmd.arg("--workspace")
        .arg(workspace)
        .args(args)
        .env("PLINTH_LOCK_DIR", lock_dir)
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
fn invalid_write_source_preserves_the_file_in_both_modes() {
    let ws = temp_dir("invalid-source");
    let note = ws.join("note.md");
    let original = b"Before\r\n";
    std::fs::write(&note, original).unwrap();
    for dry_run in [false, true] {
        let mut args = ["write", "note.md", "--text", "After", "--source", "invalid"].to_vec();
        if dry_run {
            args.push("--dry-run");
        }
        let result = run_cli(&ws, &ws.join("locks"), &args, None, &[]);
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(std::fs::read(&note).unwrap(), original);
        assert!(!ws.join("locks").exists());
    }
    let _ = std::fs::remove_dir_all(ws);
}

#[test]
fn attribution_failure_reports_the_already_written_revision() {
    let ws = temp_dir("sidecar-failure");
    let path = ws.join("note.md");
    std::fs::write(&path, "before\n").unwrap();
    std::fs::create_dir(ws.join(".plinth")).unwrap();
    std::fs::write(
        ws.join(".plinth/attribution"),
        "blocks the metadata directory",
    )
    .unwrap();
    let updated = "after\n";
    let output = run_cli(
        &ws,
        &ws.join("locks"),
        &["write", "note.md", "--text", updated, "--source", "ai"],
        None,
        &[],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), updated);
    let stderr = String::from_utf8(output.stderr).unwrap();
    let new_rev = plinth_core::attribution::AttributionMap::fingerprint(updated);
    assert!(
        stderr.contains(&format!("文件 note.md 已写入（rev:{new_rev}）")),
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(ws);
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
    let cli = |args: &[&str]| Command::new(bin()).args(args).output().unwrap();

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
    assert_eq!(json["contrast_ratios"].as_array().unwrap().len(), 66);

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
fn write_preserves_crlf_and_utf8_bom() {
    let ws = temp_dir("write-eol-bom");
    let locks = ws.join("_locks");

    // 1. CRLF file updated with LF input keeps CRLF on untouched and newly added lines.
    let crlf_path = ws.join("crlf.md");
    std::fs::write(&crlf_path, b"line1\r\nline2\r\n").unwrap();

    let dry = run_cli(
        &ws,
        &locks,
        &[
            "write",
            "crlf.md",
            "--text",
            "line1\nline2\nline3",
            "--dry-run",
            "--json",
        ],
        None,
        &[],
    );
    assert!(dry.status.success());
    let dry_json = Json::parse(std::str::from_utf8(&dry.stdout).unwrap()).unwrap();
    let dry_rev = dry_json
        .as_object()
        .unwrap()
        .get("rev")
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();

    let wrote = run_cli(
        &ws,
        &locks,
        &[
            "write",
            "crlf.md",
            "--text",
            "line1\nline2\nline3",
            "--json",
        ],
        None,
        &[],
    );
    assert!(wrote.status.success());
    assert_eq!(
        std::fs::read(&crlf_path).unwrap(),
        b"line1\r\nline2\r\nline3"
    );

    let wrote_json = Json::parse(std::str::from_utf8(&wrote.stdout).unwrap()).unwrap();
    let wrote_rev = wrote_json
        .as_object()
        .unwrap()
        .get("rev")
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(dry_rev, wrote_rev);

    let read_back = run_cli(&ws, &locks, &["read", "crlf.md", "--json"], None, &[]);
    assert!(read_back.status.success());
    let read_json = Json::parse(std::str::from_utf8(&read_back.stdout).unwrap()).unwrap();
    assert_eq!(
        read_json.as_object().unwrap().get("rev").unwrap().as_str(),
        Some(wrote_rev.as_str())
    );

    // 2. UTF-8 BOM + CRLF file preserves both BOM and CRLF without duplicating either.
    let bom_path = ws.join("bom.md");
    let mut initial = vec![0xEF, 0xBB, 0xBF];
    initial.extend_from_slice(b"line1\r\nline2\r\n");
    std::fs::write(&bom_path, &initial).unwrap();

    let bom_write = run_cli(
        &ws,
        &locks,
        &[
            "write",
            "bom.md",
            "--text",
            "line1\nline2\nline3",
            "--source",
            "ai",
            "--json",
        ],
        None,
        &[],
    );
    assert!(bom_write.status.success());
    let mut expected = vec![0xEF, 0xBB, 0xBF];
    expected.extend_from_slice(b"line1\r\nline2\r\nline3");
    assert_eq!(std::fs::read(&bom_path).unwrap(), expected);

    let bom_json = Json::parse(std::str::from_utf8(&bom_write.stdout).unwrap()).unwrap();
    assert_eq!(
        bom_json.as_object().unwrap().get("hunks"),
        Some(&Json::Number(1.0))
    );

    // 3. Rewriting with an input that already starts with a BOM does not double the BOM.
    let bom_twice = run_cli(
        &ws,
        &locks,
        &[
            "write",
            "bom.md",
            "--text",
            "\u{feff}line1\r\nline2\r\nline3\r\nline4",
        ],
        None,
        &[],
    );
    assert!(bom_twice.status.success());
    let mut expected_twice = vec![0xEF, 0xBB, 0xBF];
    expected_twice.extend_from_slice(b"line1\r\nline2\r\nline3\r\nline4");
    assert_eq!(std::fs::read(&bom_path).unwrap(), expected_twice);

    let _ = std::fs::remove_dir_all(&ws);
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

#[test]
fn non_regular_directory_targets_are_rejected() {
    let ws = temp_dir("non-regular-dir");
    let locks = ws.join("_locks");
    std::fs::create_dir_all(ws.join("folder.md")).unwrap();

    for args in [
        &["read", "folder.md"][..],
        &["outline", "folder.md"][..],
        &["write", "folder.md", "--text", "hello\n"][..],
    ] {
        let output = run_cli(&ws, &locks, args, None, &[]);
        assert_eq!(output.status.code(), Some(1), "args={args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("unsupported file type"), "{stderr}");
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
        let mut child = Command::new(bin())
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
fn outline_ignores_inline_triple_backtick_spans_as_fences() {
    let ws = temp_dir("outline-inline-fence");
    let locks = ws.join("_locks");
    std::fs::write(
        ws.join("doc.md"),
        "# First\n\n```inline code``` on one line\n\n## Second\n",
    )
    .unwrap();

    let out = run_cli(&ws, &locks, &["outline", "doc.md", "--json"], None, &[]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("First") && text.contains("Second"), "{text}");

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn global_flags_do_not_hijack_subcommand_option_values() {
    let ws = temp_dir("arg-value-flags");
    let locks = ws.join("_locks");

    for payload in ["-h", "--version", "--json"] {
        let out = run_cli(
            &ws,
            &locks,
            &["write", "note.md", "--text", payload],
            None,
            &[],
        );
        assert!(
            out.status.success(),
            "payload={payload:?}, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(ws.join("note.md")).unwrap(),
            payload
        );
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
fn workspace_flag_before_theme_and_import_works() {
    let ws = temp_dir("subcmd-global-flags");
    let locks = ws.join("_locks");

    let theme_ws = run_cli(&ws, &locks, &["theme", "list"], None, &[]);
    assert!(
        theme_ws.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&theme_ws.stderr)
    );
    let theme_short = Command::new(bin())
        .args(["-C", &ws.display().to_string(), "--json", "theme", "list"])
        .output()
        .unwrap();
    assert!(
        theme_short.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&theme_short.stderr)
    );
    let import_ws = run_cli(&ws, &locks, &["import", "--help"], None, &[]);
    assert!(
        import_ws.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&import_ws.stderr)
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn outline_skips_yaml_frontmatter_date_line() {
    let ws = temp_dir("outline-yaml-fm");
    let locks = ws.join("_locks");
    std::fs::write(
        ws.join("note.md"),
        "---\ntitle: Demo\ndate: 2026-12-12\n---\n\n# Heading One\n\n## Heading Two\n",
    )
    .unwrap();

    let out = run_cli(&ws, &locks, &["outline", "note.md", "--json"], None, &[]);
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains("date: 2026-12-12"), "{text}");
    assert!(
        text.contains("\"line\": 6") && text.contains("Heading One"),
        "{text}"
    );
    assert!(
        text.contains("\"line\": 8") && text.contains("Heading Two"),
        "{text}"
    );

    let _ = std::fs::remove_dir_all(&ws);
}
