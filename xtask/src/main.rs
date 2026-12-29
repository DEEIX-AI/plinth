//! 开发自动化：生成测试样本、测量启动与内存、打包 macOS 应用。
//!
//! ```text
//! cargo xtask dev [--once]    构建并启动隔离的 macOS 开发应用
//! cargo xtask markdown [--help | --quick | --topics | --check-topics BASE | --check-cases BASE | --check-regressions [--staged] | --topic ID [ID ...] | --case FILE.md | --replay [view|unicode|ime|blocks|notes|edges] SEED INDEX KEYS [COUNT] | --latency | --standards ...] 运行 Markdown 回归
//! cargo xtask check-save-failures  在临时目录验证 Unix 保存失败处理
//! cargo xtask check-data-compat [--staged] [--from 标签…] 验证旧版数据往返
//! cargo xtask server [目标]    将服务程序构建到 target/remote-server，可按系统或架构筛选
//! cargo xtask samples          生成测试样本到 target/samples/
//! cargo xtask bench [次数] [--record 路径] [--compare 路径] [--terminal] [--binary 文件]
//!                              构建 release，测启动、内存、滚动，对照预算并落盘趋势（默认启动测 20 次）
//! cargo xtask app [--target 目标] [--no-build]
//!                              构建 release，组成临时签名的 macOS 应用 plinth.app；目标是
//!                              aarch64-apple-darwin 或 x86_64-apple-darwin，默认本机的架构
//! cargo xtask sparkle          取得固定版本的 Sparkle，输出 Sparkle 的工具目录（发布更新用）
//! cargo xtask dmg              构建 release，打成 macOS 的 plinth.app 和安装用的 dmg
//! cargo xtask dmg --app 路径    把签好名的 plinth.app 原样做成 dmg，不重新构建、不重新签名
//!     [--output 路径]           指定最终 dmg 的路径
//! cargo xtask icons 目录        从应用的 SVG 生成打包用的 PNG 和 ICO
//! cargo xtask test             只测和 HEAD 相比改动涉及的 crate，定期清理过时的目标文件
//!     [--all] [--base 提交] [-- 测试名过滤等 cargo test 参数]
//! cargo xtask tidy             删除 target/debug/deps 中没有程序引用的 .rcgu.o
//! cargo xtask debt [--check | --update] 统计并校验 plinth-app 的结构性债务基线
//! cargo xtask snapshot-diff [--base 提交] [--filter 模式] [--include-ignored] [--report-dir 目录]
//!                              逐字节比对基线与当前工作树的离屏快照 PNG，可选导出可视化对比报告
//! ```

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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    let result = match args.first().map(String::as_str) {
        Some(cmd @ ("plugin" | "theme" | "import")) => return commands::run(cmd, &args[1..]),
        Some("dev") => return script("dev.py", &args[1..]),
        Some("markdown") if args.get(1).is_some_and(|flag| flag == "--standards") => {
            return script("markdown_gate.py", &args[2..]);
        }
        Some("markdown") => return script("check-markdown-editor.sh", &args[1..]),
        Some("check-save-failures") if args.len() == 1 => {
            return script("check-save-failures.py", &[]);
        }
        Some("check-data-compat") => return script("check-data-compat.py", &args[1..]),
        Some("samples") => samples::samples().map(|_| true).map_err(|e| e.to_string()),
        Some("server") => server::build(&args[1..]).map(|_| true),
        Some("app") => app_options(&args[1..])
            .and_then(|(target, prebuilt)| dmg::app(target, prebuilt))
            .map(|(app, version)| {
                println!("{}（{version}）", app.display());
                true
            }),
        Some("sparkle") => sparkle::unpacked().map(|dir| {
            println!("{}", dir.join("bin").display());
            true
        }),
        Some("theme-preview") => theme_preview::run(&args[1..]).map(|()| true),
        Some("verify-updates") => verify_updates::run(&args[1..]).map(|()| true),
        Some("dmg") => dmg_options(&args[1..])
            .and_then(|(app, output)| dmg::dmg(app, output))
            .map(|_| true),
        Some("icons") if args.len() == 2 => icons::write(Path::new(&args[1])).map(|_| true),
        Some("macos-icon") if args.len() == 2 => {
            let output = Path::new(&args[1]);
            let work = output
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            std::fs::create_dir_all(work)
                .map_err(|e| e.to_string())
                .and_then(|()| dmg::app_icon(work, output))
                .map(|()| true)
        }
        #[cfg(unix)]
        Some("test") => dev::test(&args[1..]),
        #[cfg(unix)]
        Some("tidy") => dev::tidy().map(|()| true),
        Some("debt") => debt::run(&args[1..]),
        Some("snapshot-diff") => snapshot_diff::run(&args[1..]),
        Some("bench") => bench_options(&args[1..]).and_then(bench::bench),
        _ => {
            eprintln!(
                "用法：cargo xtask dev [--once] | markdown [--help | --quick | --topics | --check-topics BASE | --check-cases BASE | --check-regressions [--staged] | --topic ID [ID ...] | --case FILE.md | --replay [view|unicode|ime|blocks|notes|edges] SEED INDEX KEYS [COUNT] | --latency | --standards ...] | check-save-failures | check-data-compat [--staged] [--from 标签…] | server [目标] | samples | bench [次数] [--record 路径] [--compare 路径] [--terminal] [--binary 文件] | app [--target 目标] [--no-build] | icons 目录 | sparkle | dmg [--app 路径] [--output 路径] | theme | plugin | import | theme-preview DIR|builtin:ID --out PNG [--sample MD] [--colorway ID] [--rhythm ID] | test [--all] [--base 提交] [-- 参数] | tidy | debt [--check | --update] | snapshot-diff [--base 提交] [--filter 模式] [--include-ignored] [--report-dir 目录]"
            );
            return ExitCode::from(2);
        }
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

/// 解析 `bench` 的启动次数、`--record` 历史写入路径与 `--compare` 基线对比路径。
fn bench_options(args: &[String]) -> Result<bench::BenchOptions, String> {
    let mut opts = bench::BenchOptions::with_runs(20);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--terminal" => opts.terminal = true,
            "--binary" => {
                opts.binary = Some(PathBuf::from(
                    args.next().ok_or("--binary 后面要跟待测程序路径")?,
                ));
            }
            "--record" => {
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
