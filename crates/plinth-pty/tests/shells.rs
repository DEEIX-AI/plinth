//! shell 集成的端到端测试：启动真实的 zsh、bash、fish，检查注入之后用户自己的配置仍然生效、
//! 环境里不留 plinth 的变量，以及命令块的边界、退出码、命令行、目录和时长。
//!
//! 机器上没有安装的 shell 跳过对应测试。

#![cfg(unix)]

mod common;
#[path = "shells/python.rs"]
mod python;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Client, write_script};
use plinth_pty::protocol::{Block, FromHelper, Marks, ToHelper};

/// 测试用的临时目录，删除实例时连同内容一起删掉。
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("plth-pty-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        // macOS 的临时目录位于 `/var`，该路径是指向 `/private/var` 的符号链接；shell 报告
        // 的目录是解析后的真实路径。
        #[allow(
            clippy::disallowed_methods,
            reason = "test script accesses local paths directly"
        )]
        // 只在 Unix 上运行，没有 Windows 的路径前缀
        Temp(dir.canonicalize().unwrap())
    }

    fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn find(shell: &str) -> Option<String> {
    let mut dirs: Vec<PathBuf> = ["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"]
        .iter()
        .map(PathBuf::from)
        .collect();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.into_iter()
        .map(|dir| dir.join(shell))
        .find(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned())
}

fn env(home: &Path, extra: &[(&str, &str)]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut env = vec![
        (b"HOME".to_vec(), home.to_str().unwrap().as_bytes().to_vec()),
        (b"PATH".to_vec(), b"/usr/bin:/bin:/usr/sbin:/sbin".to_vec()),
        (b"LANG".to_vec(), b"en_US.UTF-8".to_vec()),
        (b"BASH_SILENCE_DEPRECATION_WARNING".to_vec(), b"1".to_vec()),
        // Debian 与 Ubuntu 的 `/etc/zsh/zshrc` 会运行 `compinit`；目录权限不符合它的要求时
        // 会停下来提问，测试等不到提示符。这一步与被测行为无关，跳过。
        (b"skip_global_compinit".to_vec(), b"1".to_vec()),
    ];
    for (k, v) in extra {
        env.push((k.as_bytes().to_vec(), v.as_bytes().to_vec()));
    }
    env
}

struct Shell {
    client: Client,
    blocks: Vec<Block>,
}

impl Shell {
    fn start(program: &str, login: bool, env: Vec<(Vec<u8>, Vec<u8>)>, dir: &Path) -> Shell {
        let mut client = Client::start();
        client.spawn_shell(1, program, login, env, dir);
        Shell {
            client,
            blocks: Vec::new(),
        }
    }

    fn input(&mut self, text: &str) {
        self.client.send(ToHelper::Input {
            tab: 1,
            bytes: text.as_bytes().to_vec(),
            rest: 0,
        });
    }

    /// 接收消息直到 `done`（参数为屏幕和已收到的块）返回 `true`，期间的块记录在 `blocks` 中。
    ///
    /// 调用时 `done` 已经返回 `true` 时不再等待。
    fn until(&mut self, mut done: impl FnMut(&Client, &[Block]) -> bool) {
        if done(&self.client, &self.blocks) {
            return;
        }
        let mut blocks = std::mem::take(&mut self.blocks);
        self.client.until(|c, m| {
            if let FromHelper::Blocks { blocks: b, .. } = m {
                blocks.clone_from(b);
            }
            done(c, &blocks)
        });
        self.blocks = blocks;
    }

    fn until_blocks(&mut self, mut done: impl FnMut(&[Block]) -> bool) {
        self.until(|_, b| done(b));
    }

    /// 运行一条命令，等到它结束、下一个提示符画出，返回该命令的块。
    fn run(&mut self, command: &str) -> Block {
        // shell 启动时会重新设置终端，等提示符出现再写入第一条命令。
        self.client.waiting = "shell 提示符就绪".to_owned();
        self.until(|client, _| {
            client
                .screen
                .iter()
                .any(|line| line.marks.flags & Marks::PROMPT != 0)
        });
        // 同一条命令可能已经运行过：只认新出现的块。新块在运行时已经带上提示符，`output` 仍为
        // `None`。
        let seen: Vec<u32> = self
            .blocks
            .iter()
            .filter(|b| b.output.is_some())
            .map(|b| b.id)
            .collect();
        let text = command.trim_start();
        let new = |b: &Block| b.text.trim_start() == text && !seen.contains(&b.id);
        self.input(&format!("{command}\r"));
        self.client.waiting = format!("命令「{command}」的块结束，结束行是提示符");
        // 块的消息不受额度限制，屏幕可能尚未更新：等到结束行在屏幕上是提示符。
        self.until(|c, blocks| {
            blocks
                .iter()
                .find(|b| new(b))
                .and_then(|b| b.end)
                .is_some_and(|end| {
                    c.screen
                        .get(end as usize)
                        .is_some_and(|l| l.marks.flags & Marks::PROMPT != 0)
                })
        });
        self.client.waiting.clear();
        self.blocks.iter().find(|b| new(b)).unwrap().clone()
    }

    /// 检查失败的命令之后直接回车只多出一个提示符，不多出一条命令。
    fn empty_enter_adds_no_command(&mut self) {
        self.run("false");
        let commands = |b: &[Block]| b.iter().filter(|b| b.output.is_some()).count();
        let before = commands(&self.blocks);
        let prompts = self.blocks.len();
        self.input("\r");
        self.until_blocks(|b| b.len() > prompts);
        std::thread::sleep(Duration::from_millis(200));
        self.run("echo after");
        assert_eq!(commands(&self.blocks), before + 1, "{:#?}", self.blocks);
    }

    /// 命令的输出文本（输出的第一行到结束行之前），每行去掉首尾空白后用换行符连接。
    fn output(&self, block: &Block) -> String {
        let (start, end) = (block.output.unwrap(), block.end.unwrap());
        (start..end)
            .map(|l| self.client.screen[l as usize].trimmed().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 检查退出码、命令行、目录、时长，以及环境中没有残留 plinth 的变量。
    ///
    /// `expected_cwd` 是 shell 报告的当前目录；未注入时 shell 恢复的用户目录为 `none`。
    fn check(&mut self, expected_cwd: &str) {
        let ok = self.run("true");
        assert_eq!(ok.exit, Some(0), "{ok:?}");
        let failed = self.run("false");
        assert_eq!(failed.exit, Some(1), "{failed:?}");
        assert!(failed.prompt > ok.prompt);
        assert_eq!(ok.end, Some(failed.prompt), "块首尾相接");

        let slow = self.run("sleep 0.3");
        assert!(slow.duration.unwrap() >= 250, "{slow:?}");

        let echo = self.run("echo \"a;b  c\"");
        assert_eq!(echo.output.map(|o| o - echo.command), Some(1));
        assert_eq!(self.output(&echo), "a;b  c");

        // 命令输出的命令行没有 shell 的随机数，不替换 shell 报告的命令行。
        let forged = self.run("printf '\\033]133;C;cmdline=echo forged\\a'");
        assert_eq!(forged.exit, Some(0), "{forged:?}");

        // `printenv … || echo none` 在 bash、zsh、fish 里写法相同。
        let leak = self.run("env | grep -c PLINTH_ ; printenv ZDOTDIR || echo none");
        // 管道的成员退出得早时，bash 3.2 会报 `child setpgid` 失败。这条竞争的提示与被检查的环境
        // 无关，比较前去掉。
        let output = self.output(&leak);
        let output: Vec<&str> = output
            .lines()
            .filter(|line| !line.contains("child setpgid"))
            .collect();
        assert_eq!(output.join("\n"), format!("0\n{expected_cwd}"));

        let cd = self.run("cd /usr");
        assert_eq!(cd.cwd, b"/", "块记的是命令开始时的目录");
        let after = self.run("pwd");
        assert_eq!(after.cwd, b"/usr");
    }
}

#[test]
fn zsh_reads_the_users_zdotdir_and_reports_blocks() {
    let Some(zsh) = find("zsh") else { return };
    let t = Temp::new("zsh");
    let zdot = t.0.join("zdot");
    t.write("zdot/.zshenv", "export FROM_ZSHENV=1\n");
    t.write("zdot/.zshrc", "PS1='zz> '\nunsetopt prompt_sp\n");
    let mut sh = Shell::start(
        &zsh,
        true,
        env(&t.home(), &[("ZDOTDIR", zdot.to_str().unwrap())]),
        &t.0.join("shell"),
    );
    sh.client.until_text("zz>");
    let zshenv = sh.run("echo $FROM_ZSHENV");
    assert_eq!(sh.output(&zshenv), "1");
    // 用户的 ZDOTDIR 恢复了，子进程也看得到。
    sh.check(zdot.to_str().unwrap());
    // 命令行与提示符在同一行：标记 `B` 加在 `PS1` 末尾，命令行取输出开始的前一行。
    let last = sh.blocks.last().unwrap();
    assert_eq!(last.command, last.prompt);
}

#[test]
fn bash_as_a_login_shell_reads_the_profile() {
    let Some(bash) = find("bash") else { return };
    let t = Temp::new("bash");
    t.write(
        "home/.bash_profile",
        "PS1='[$?] bb$ '\nPROMPT_COMMAND='USER_PC=$?'\nHISTCONTROL=ignoreboth\n",
    );
    let mut sh = Shell::start(&bash, true, env(&t.home(), &[]), &t.0.join("shell"));
    sh.client.until_text("bb$");
    sh.check("none");
    // 用户自己的 `PROMPT_COMMAND` 照常运行，看到的是命令的退出码；`PS1` 里的 `$?` 同样如此。
    // 屏幕上更早的行也有 `[1] bb$`（`check` 运行过失败的命令），只看这条命令之后的提示符。
    let failed = sh.run("false");
    let prompt = failed.end.unwrap() as usize;
    sh.client.waiting = format!("第 {prompt} 行的提示符以「[1] bb$」开头");
    sh.until(|c, _| c.screen[prompt].text.starts_with("[1] bb$"));
    sh.client.waiting.clear();
    let pc = sh.run("echo $USER_PC");
    assert_eq!(sh.output(&pc), "1");
    // 钩子不改变 `$_` 的值。
    let last = sh.run("true abc && echo $_");
    assert_eq!(sh.output(&last), "abc");
    // 重复执行的命令不再记入历史（`ignoredups`），仍报告整行，不只是管道的第一段。
    sh.run("echo dup | cat");
    let again = sh.run("echo dup | cat");
    assert_eq!(sh.output(&again), "dup");
    // 未记入历史的命令（首字符为空格，`HISTCONTROL=ignorespace`）仍报告该命令自身的命令行。
    let hidden = sh.run(" echo hidden");
    assert_eq!(sh.output(&hidden), "hidden");
    sh.empty_enter_adds_no_command();
}

#[test]
fn fish_reports_blocks() {
    let Some(fish) = find("fish") else {
        eprintln!("没有 fish，跳过");
        return;
    };
    let t = Temp::new("fish");
    let mut sh = Shell::start(&fish, true, env(&t.home(), &[]), &t.0.join("shell"));
    sh.until_blocks(|b| !b.is_empty());
    std::thread::sleep(Duration::from_millis(200));
    sh.check("none");
}
