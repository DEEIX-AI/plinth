//! 仅供源码维护的主题、插件与批量导入工具。
use plinth_config::Json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitCode {
    /// 成功。
    Ok = 0,
    /// I/O 或内部错误。
    Other = 1,
    /// 参数用法错误。
    Usage = 2,
    /// 目标文件或工作区不存在。
    NotFound = 3,
    /// 与现有文件或扩展状态冲突。
    Conflict = 4,
}

/// 命令执行失败的结构化错误信息。
#[derive(Debug)]
pub struct CliError {
    pub code: &'static str,
    pub message: String,
    pub hint: Option<&'static str>,
    pub exit: ExitCode,
}

impl CliError {
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            code: "usage",
            message: message.into(),
            hint: Some("运行对应的 cargo xtask 子命令并加 --help 查看用法"),
            exit: ExitCode::Usage,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            code: "not_found",
            message: message.into(),
            hint: None,
            exit: ExitCode::NotFound,
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self {
            code: "conflict",
            message: message.into(),
            hint: Some("请检查当前扩展状态后重试"),
            exit: ExitCode::Conflict,
        }
    }

    pub fn io(err: std::io::Error) -> Self {
        let exit = if err.kind() == std::io::ErrorKind::NotFound {
            ExitCode::NotFound
        } else {
            ExitCode::Other
        };
        let code = if exit == ExitCode::NotFound {
            "not_found"
        } else {
            "io"
        };
        Self {
            code,
            message: err.to_string(),
            hint: None,
            exit,
        }
    }
}

pub type Result<T> = std::result::Result<T, CliError>;

pub fn run(cmd: &str, args: &[String]) -> std::process::ExitCode {
    let json = args.iter().any(|s| s == "--json");
    let args: Vec<_> = args
        .iter()
        .map(String::as_str)
        .filter(|&s| s != "--json")
        .collect();
    let result = match cmd {
        "theme" => crate::theme::run(&args, json),
        "plugin" => crate::plugin::run(&args, json),
        "import" => crate::import::run(&args, json),
        _ => unreachable!(),
    };
    match result {
        Ok((output, code)) => {
            print!("{output}");
            std::process::ExitCode::from(code as u8)
        }
        Err(err) => {
            if json {
                let mut fields = vec![
                    ("code", Json::String(err.code.into())),
                    ("message", Json::String(err.message)),
                ];
                if let Some(hint) = err.hint {
                    fields.push(("hint", Json::String(hint.into())));
                }
                eprintln!("{}", Json::object(fields).write(0));
            } else {
                eprintln!("xtask: {}", err.message);
            }
            std::process::ExitCode::from(err.exit as u8)
        }
    }
}
