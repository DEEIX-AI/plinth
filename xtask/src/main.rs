//! Plinth 开发与发布工具。运行 `cargo xtask --help` 查看当前平台的命令。

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod bench;
mod commands;
mod debt;
#[cfg(unix)]
mod dev;
mod dmg;
#[cfg(test)]
mod file_types;
mod icons;
mod import;
mod plugin;
mod samples;
mod server;
mod snapshot_diff;
mod sparkle;
mod theme;
mod theme_preview;
mod verify_updates;

enum Handler {
    Authoring,
    Markdown,
    ScriptWithHelp(&'static str),
    Script(&'static str),
    Output(fn(&Path) -> Result<(), String>),
    Builtin(fn(&[String]) -> Result<bool, String>),
}

use Handler::{Authoring, Builtin, Markdown, Output, Script, ScriptWithHelp};

// 命令名同时用于分派和帮助。带详细帮助的子命令仍由各自的解析器处理。
const TASKS: &[(&str, &str, Handler)] = &[
    (
        "dev",
        "[--once]  # 启动隔离的 macOS 开发应用",
        ScriptWithHelp("dev.py"),
    ),
    (
        "markdown",
        "[--quick | --check-groups | --topic ID ... | --case FILE.md | --replay ... | --latency | --standards ... | --help]",
        Markdown,
    ),
    (
        "check-save-failures",
        "# 验证保存失败时的恢复行为",
        Script("check-save-failures.py"),
    ),
    (
        "check-data-compat",
        "[--staged] [--from 标签…]",
        ScriptWithHelp("check-data-compat.py"),
    ),
    #[cfg(unix)]
    (
        "test",
        "[--all] [--base 提交] [-- 测试参数…]",
        Builtin(dev::test),
    ),
    #[cfg(unix)]
    (
        "tidy",
        "# 清理过时的编译产物",
        Builtin(|_| dev::tidy().map(|()| true)),
    ),
    ("debt", "[--check | --update]", Builtin(debt::run)),
    (
        "snapshot-diff",
        "[--base 提交] [--filter 模式] [--include-ignored] [--report-dir 目录]",
        Builtin(snapshot_diff::run),
    ),
    (
        "samples",
        "# 生成性能测试样本",
        Builtin(|_| samples::samples().map(|_| true).map_err(|e| e.to_string())),
    ),
    (
        "bench",
        "[次数] [--record 路径] [--compare 路径] [--binary 文件] [--terminal] [--standard]  # --terminal 仅 macOS，--standard 用于发布前对照，需 Apple 芯片 Mac、内屏、接电、关闭低电量模式和新的 --record 路径",
        Builtin(|args| bench_options(args).and_then(bench::bench)),
    ),
    ("theme", "--help  # 查看主题命令", Authoring),
    ("plugin", "--help  # 查看插件命令", Authoring),
    ("import", "--help  # 查看导入选项", Authoring),
    (
        "theme-preview",
        theme_preview::ARGS,
        Builtin(|args| theme_preview::run(args).map(|()| true)),
    ),
    (
        "server",
        "[目标…]  # 构建远端服务程序",
        Builtin(|args| server::build(args).map(|_| true)),
    ),
    ("icons", "目录", Output(icons::write)),
    ("macos-icon", "输出文件.icns", Output(macos_icon)),
    (
        "app",
        "[--target 目标] [--no-build]",
        Builtin(|args| {
            let (target, prebuilt) = app_options(args)?;
            let (app, version) = dmg::app(target, prebuilt)?;
            println!("{}（{version}）", app.display());
            Ok(true)
        }),
    ),
    (
        "sparkle",
        "# 获取 Sparkle 工具目录",
        Builtin(|_| {
            println!("{}", sparkle::unpacked()?.join("bin").display());
            Ok(true)
        }),
    ),
    (
        "dmg",
        "[--app 路径] [--output 路径]",
        Builtin(|args| {
            let (app, output) = dmg_options(args)?;
            dmg::dmg(app, output).map(|_| true)
        }),
    ),
    (
        "verify-updates",
        verify_updates::ARGS,
        Builtin(|args| verify_updates::run(args).map(|()| true)),
    ),
];

fn usage() -> String {
    let mut text = String::from("用法：cargo xtask <命令> [参数]\n");
    for (name, args, _) in TASKS {
        text.push_str(&format!("  {name} {args}\n"));
    }
    text
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_default();
    if matches!(cmd.as_str(), "-h" | "--help") {
        print!("{}", usage());
        return ExitCode::SUCCESS;
    }
    let Some((name, syntax, handler)) = TASKS.iter().find(|(name, _, _)| *name == cmd) else {
        eprint!("{}", usage());
        return ExitCode::from(2);
    };
    let args: Vec<_> = args.collect();
    let help = matches!(args.as_slice(), [arg] if arg == "--help" || arg == "-h");
    let result = match handler {
        Authoring => return commands::run(name, &args),
        Markdown => {
            // 语法对照可直接用 Python，其他选项和详细帮助仍由回放脚本解析。
            return match args.split_first() {
                Some((flag, rest)) if flag == "--standards" => script("markdown_gate.py", rest),
                _ => script("check-markdown-editor.sh", &args),
            };
        }
        ScriptWithHelp(file) => return script(file, &args),
        _ if help => {
            println!("用法：cargo xtask {name} {syntax}");
            return ExitCode::SUCCESS;
        }
        Script("check-save-failures.py") if !args.is_empty() => {
            eprintln!("用法：cargo xtask {name} {syntax}");
            return ExitCode::from(2);
        }
        Script(file) => return script(file, &args),
        Output(write) => {
            let [path] = args.as_slice() else {
                eprintln!("用法：cargo xtask {name} {syntax}");
                return ExitCode::from(2);
            };
            write(Path::new(path)).map(|()| true)
        }
        Builtin(run) => run(&args),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("xtask：{e}");
            ExitCode::FAILURE
        }
    }
}

fn macos_icon(output: &Path) -> Result<(), String> {
    let work = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    dmg::app_icon(work, output)
}

// 工具路径相对当前工作树，--dist 等用户参数仍相对调用目录。
fn script(name: &str, args: &[String]) -> ExitCode {
    let mut command = if name.ends_with(".sh") {
        Command::new("bash")
    } else {
        let mut python = Command::new(if cfg!(windows) { "python" } else { "python3" });
        python.arg("-B");
        python
    };
    match command
        .arg(root().join("xtask/scripts").join(name))
        .args(args)
        .status()
    {
        Ok(status) => status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .map_or(ExitCode::FAILURE, ExitCode::from),
        Err(error) => {
            eprintln!("xtask：无法运行 {name}：{error}");
            ExitCode::FAILURE
        }
    }
}

/// 解析基准运行选项。
fn bench_options(args: &[String]) -> Result<bench::BenchOptions, String> {
    let mut opts = bench::BenchOptions::with_runs(bench::STANDARD_RUNS);
    let mut explicit_record = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--terminal" => opts.terminal = true,
            "--standard" => opts.standard = true,
            "--binary" => {
                opts.binary = Some(PathBuf::from(
                    args.next().ok_or("--binary 后面要跟待测程序路径")?,
                ));
            }
            "--record" => {
                explicit_record = true;
                opts.record_path =
                    PathBuf::from(args.next().ok_or("--record 后面要跟历史文件路径")?);
            }
            "--compare" => {
                opts.compare_path = Some(PathBuf::from(
                    args.next().ok_or("--compare 后面要跟基线文件路径")?,
                ));
            }
            other => {
                let runs = other
                    .parse::<usize>()
                    .map_err(|_| format!("bench 不认识参数 {other}"))?;
                opts.runs = runs.max(1);
            }
        }
    }
    if opts.standard {
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return Err("--standard 仅支持 Apple 芯片 Mac".into());
        }
        if opts.runs != bench::STANDARD_RUNS || !explicit_record {
            return Err(format!(
                "--standard 固定测量 {} 次启动，需用 --record 指定新文件",
                bench::STANDARD_RUNS
            ));
        }
        opts.terminal = true;
    }
    Ok(opts)
}

/// 解析 `app` 的目标架构参数（`--target`）和是否跳过构建（`--no-build`）。
fn app_options(args: &[String]) -> Result<(Option<&str>, bool), String> {
    let mut target = None;
    let mut prebuilt = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--target" => target = Some(args.next().ok_or("--target 后面要跟目标")?.as_str()),
            "--no-build" => prebuilt = true,
            other => return Err(format!("app 不认识参数 {other}")),
        }
    }
    Ok((target, prebuilt))
}

/// 解析 `dmg` 的已有应用路径（`--app`）和输出路径（`--output`）。
fn dmg_options(args: &[String]) -> Result<(Option<&Path>, Option<&Path>), String> {
    let mut app = None;
    let mut output = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--app" => app = Some(Path::new(args.next().ok_or("--app 后面要跟路径")?)),
            "--output" => output = Some(Path::new(args.next().ok_or("--output 后面要跟路径")?)),
            other => return Err(format!("dmg 不认识参数 {other}")),
        }
    }
    Ok((app, output))
}

/// 共享 target 时，编译 xtask 的工作树可能与本次 cargo run 的工作树不同。
fn root() -> PathBuf {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    workspace_root(manifest.as_deref())
}

fn workspace_root(runtime: Option<&Path>) -> PathBuf {
    runtime
        .filter(|dir| dir.is_absolute() && dir.ends_with("xtask"))
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")))
        .parent()
        .expect("xtask 在 workspace 根目录下")
        .to_path_buf()
}

#[test]
fn prefer_the_invoking_checkout_when_cargo_reuses_a_cached_xtask() {
    let checkout = tempfile::tempdir().unwrap();
    let manifest = checkout.path().join("xtask");
    assert_eq!(workspace_root(Some(&manifest)), checkout.path());
    assert_eq!(workspace_root(Some(checkout.path())), workspace_root(None));
    assert_eq!(
        workspace_root(Some(Path::new("xtask"))),
        workspace_root(None)
    );
}

/// 构建 release 版的主程序 `plinth` 和终端辅助进程 `plinth-pty`。
///
/// `targets` 为空时构建本机架构，否则构建列出的各个目标（如 `aarch64-apple-darwin`）。构建带
/// `--locked`，依赖版本与 `Cargo.lock` 一致。
///
/// # Errors
///
/// `cargo build` 启动失败或退出状态非零时返回错误描述。
fn build_release(targets: &[&str], extra_packages: &[&str]) -> Result<(), String> {
    // 本机打包与 CI 共用路径映射。其他平台的本地基准仍可在没有 Bash 时运行。
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("/bin/bash");
        command.arg("release/build.sh");
        command
    } else {
        let mut command = Command::new(env!("CARGO"));
        command.args(["build", "--release", "--locked"]);
        command
    };
    let status = command
        .args(["-p", "plinth", "-p", "plinth-pty"])
        .args(extra_packages.iter().flat_map(|p| ["-p", p]))
        .arg("--target-dir")
        .arg(root().join("target"))
        .args(targets.iter().flat_map(|t| ["--target", t]))
        .current_dir(root())
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("release 构建失败".into());
    }
    Ok(())
}

/// 执行命令并等待进程结束。
///
/// # Errors
///
/// 命令无法启动或退出状态非零时返回错误描述。
fn run(command: &mut Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .map_err(|e| format!("无法运行 {name}：{e}"))?;
    if !status.success() {
        return Err(format!("{name} 失败（{status}）"));
    }
    Ok(())
}
