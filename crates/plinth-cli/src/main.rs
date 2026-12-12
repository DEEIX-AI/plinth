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

fn subcommand_args<'a>(args: &'a [String], cmd: &str) -> Option<Vec<&'a str>> {
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => i += 1,
            "--workspace" | "-C" => {
                if i + 1 >= args.len() {
                    return None;
                }
                i += 2;
            }
            s if s.starts_with("--workspace=") => i += 1,
            token if token == cmd => {
                let mut rest = Vec::with_capacity(args.len().saturating_sub(i + 1));
                let mut after_sep = false;
                for arg in &args[i + 1..] {
                    if !after_sep && arg == "--" {
                        after_sep = true;
                        rest.push(arg.as_str());
                    } else if !after_sep && arg == "--json" {
                        continue;
                    } else {
                        rest.push(arg.as_str());
                    }
                }
                return Some(rest);
            }
            _ => return None,
        }
    }
    None
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wants_json = args.iter().any(|arg| arg == "--json");

    let result = if let Some(rest) = subcommand_args(&args, "theme") {
        theme::run(&rest, wants_json)
    } else if let Some(rest) = subcommand_args(&args, "import") {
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

#[cfg(test)]
mod tests {
    use super::subcommand_args;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn subcommand_args_accepts_leading_global_flags() {
        assert_eq!(
            subcommand_args(&vec_s(&["theme", "list"]), "theme"),
            Some(vec!["list"])
        );
        assert_eq!(
            subcommand_args(
                &vec_s(&["--workspace", "/tmp/ws", "theme", "list"]),
                "theme"
            ),
            Some(vec!["list"])
        );
        assert_eq!(
            subcommand_args(
                &vec_s(&["-C", "/tmp/ws", "--json", "theme", "list"]),
                "theme"
            ),
            Some(vec!["list"])
        );
        assert_eq!(
            subcommand_args(
                &vec_s(&[
                    "--workspace=/tmp/ws",
                    "import",
                    "src",
                    "--to",
                    "dst",
                    "--json"
                ]),
                "import"
            ),
            Some(vec!["src", "--to", "dst"])
        );
    }

    #[test]
    fn subcommand_args_rejects_missing_workspace_value_or_other_commands() {
        assert_eq!(subcommand_args(&vec_s(&["--workspace"]), "theme"), None);
        assert_eq!(
            subcommand_args(&vec_s(&["outline", "theme.md"]), "theme"),
            None
        );
        assert_eq!(
            subcommand_args(
                &vec_s(&["--workspace", "/tmp/ws", "read", "import.md"]),
                "import"
            ),
            None
        );
    }
}
