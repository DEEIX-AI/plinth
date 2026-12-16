//! 为 Winc 工具声明复用命令的授权、参数审阅和版本检查。
use crate::{Package, fields::supports_setting};
use plinth_config::{
    RunConfig,
    plugin::{
        Command, CommandOutput, CommandSave, CommandStdin, Platform, Plugin, Reference, Tool,
        permits_tool, references,
    },
    split_tool_command,
};
use plinth_i18n::t;

/// 手动向语言服务器发起的一次请求。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    /// 光标处的说明。
    Hover,
    /// 当前文档的诊断。
    Diagnostics,
    /// 格式化当前文档。
    Format,
    /// 光标处的候选列表。
    Completions,
}

/// 实际使用的进程协议，绝不从命令名推断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// 原清单的独立命令。
    Direct,
    /// 标准输入输出格式化。
    Formatter,
    /// 标准输入输出修复。
    Fixer,
    /// 语言服务器协议。
    Lsp(Query),
}

impl Operation {
    fn title(self, lang: &str) -> (&'static str, String) {
        match self {
            Self::Formatter => ("format", t!("plugin-format", language = lang)),
            Self::Fixer => ("fix", t!("plugin-fix", language = lang)),
            Self::Lsp(Query::Hover) => ("hover", t!("plugin-lsp-hover", language = lang)),
            Self::Lsp(Query::Diagnostics) => {
                ("diagnostics", t!("plugin-lsp-diagnostics", language = lang))
            }
            Self::Lsp(Query::Format) => ("lsp-format", t!("plugin-lsp-format", language = lang)),
            Self::Lsp(Query::Completions) => {
                ("completions", t!("plugin-lsp-completions", language = lang))
            }
            Self::Direct => unreachable!(),
        }
    }
}
pub(crate) fn valid_program(program: &str) -> bool {
    !program.is_empty()
        && !program.starts_with(['.', '-'])
        && program
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-+".contains(&c))
}

fn adapter(m: &Plugin, tool: &Tool, op: Operation, index: usize) -> Option<Command> {
    let setting = |k: &str| m.settings.iter().any(|s| s.key == k && supports_setting(s));
    if !tool.platforms.contains(Platform::LOCAL)
        || !tool.env.is_empty()
        || tool.local_bin.is_some()
        || !m.requires.is_empty()
        || !permits_tool(&m.permissions, &tool.command, cfg!(windows))
        || tool
            .when
            .settings
            .iter()
            .flatten()
            .any(|(k, _)| !setting(k))
    {
        return None;
    }
    let mut words = split_tool_command(&tool.command, None).ok()?.into_iter();
    let command = words.next()?;
    if !valid_program(&command) {
        return None;
    }
    let mut args = Vec::new();
    for word in words {
        if word.contains("{temp-file}") || word.contains("{rust-edition}") || word.contains('\0') {
            return None;
        }
        let word = word.replace("{file}", "${file:path}");
        if !references(&word).all(|(_, r)| match r {
            None | Some(Reference::Context(plinth_config::plugin::ContextVariable::FilePath)) => {
                true
            }
            Some(Reference::Setting(k)) => setting(k),
            _ => false,
        }) {
            return None;
        }
        args.push(word);
    }
    let mut when = tool.when.clone();
    when.languages = Some(vec![tool.language.clone()]);
    let output = match op {
        Operation::Formatter | Operation::Fixer | Operation::Lsp(Query::Format) => {
            CommandOutput::ReplaceDocument
        }
        _ => CommandOutput::Notify,
    };
    let (kind, name) = op.title(&tool.language);
    Some(Command {
        id: format!("@{kind}.{}.{index}", tool.language),
        run: RunConfig {
            name,
            command,
            args,
            cwd: None,
            env: Vec::new(),
        },
        shell: false,
        terminal: false,
        platforms: tool.platforms,
        stdin: CommandStdin::Document,
        output,
        save: CommandSave::None,
        problem_patterns: Vec::new(),
        run_on_save: None,
        when,
        confirm: None,
        requires: Vec::new(),
    })
}

pub(crate) fn collect(m: &Plugin) -> Vec<(Operation, Command)> {
    let mut result = Vec::new();
    let mut register = |tools: &[Tool], op| {
        for (i, t) in tools.iter().enumerate() {
            if let Some(cmd) = adapter(m, t, op, i) {
                result.push((op, cmd))
            }
        }
    };
    register(&m.formatters, Operation::Formatter);
    register(&m.fixers, Operation::Fixer);
    for q in [
        Query::Hover,
        Query::Diagnostics,
        Query::Format,
        Query::Completions,
    ] {
        register(&m.language_servers, Operation::Lsp(q));
    }
    result
}

impl Package {
    /// 按注册顺序枚举直接命令和当前平台的手动工具。
    pub fn actions(&self) -> impl Iterator<Item = (Operation, &Command)> {
        self.local_commands().map(|c| (Operation::Direct, c)).chain(
            self.tools
                .iter()
                .filter(|_| self.supported() && self.tier() == plinth_ext::Tier::L1)
                .map(|(op, cmd)| (*op, cmd)),
        )
    }
}
