//! `plinth-cli`：Plinth 工作区无 GUI 命令行入口。

mod commands;
mod disk;
mod identity;
mod import;
mod outline;
mod theme;
mod workspace_fs;

use std::io::Write;
use std::process::ExitCode;

use plinth_config::Json;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wants_json = args.iter().any(|arg| arg == "--json");

    let result = if let Some(rest) = theme::arguments(&args) {
        theme::run(&rest, wants_json)
    } else if let Some(rest) = import::arguments(&args) {
        import::run(&rest, wants_json)
    } else {
        commands::run(&args).map(|output| (output, commands::ExitCode::Ok))
    };

    match result {
        Ok((output, exit)) => {
            if !output.is_empty() {
                let _ = std::io::stdout().write_all(output.as_bytes());
            }
            ExitCode::from(exit as u8)
        }
        Err(err) => {
            if wants_json {
                let mut fields = vec![
                    ("code", Json::String(err.code.to_owned())),
                    ("message", Json::String(err.message)),
                ];
                if let Some(hint) = err.hint {
                    fields.push(("hint", Json::String(hint.to_owned())));
                }
                let _ = writeln!(std::io::stderr(), "{}", Json::object(fields).write(0));
            } else {
                let _ = writeln!(std::io::stderr(), "error[{}]: {}", err.code, err.message);
                if let Some(hint) = err.hint {
                    let _ = writeln!(std::io::stderr(), "hint: {hint}");
                }
            }
            ExitCode::from(err.exit as u8)
        }
    }
}
