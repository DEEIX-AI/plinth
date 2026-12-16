//! 插件运行参数与命令分词。
use crate::Json;

/// 一个运行配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunConfig {
    /// 名字，在同一个文件中唯一。
    pub name: String,
    /// 交给 shell 执行的命令行。
    pub command: String,
    /// 追加在命令行之后的参数，每项按原样传给程序。
    pub args: Vec<String>,
    /// 工作目录，相对路径相对于打开的目录；`None` 表示打开的目录。
    pub cwd: Option<String>,
    /// 额外的环境变量，每项是（键，值），按键排序。
    pub env: Vec<(String, String)>,
}

impl RunConfig {
    /// 返回运行内容的原文：用户同意运行后记下，命令、参数、目录或环境变量改变时重新询问。
    ///
    /// 名字不在其中。各部分前面记有种类和个数，每项前面记有长度：内容在相邻的项、参数与环境
    /// 变量之间移动时原文不同。
    pub fn approval(&self) -> String {
        let mut text = String::new();
        let mut add = |item: &str| {
            text.push_str(&item.len().to_string());
            text.push(':');
            text.push_str(item);
        };
        add(&self.command);
        add(self.cwd.as_deref().unwrap_or_default());
        add(&format!("args {}", self.args.len()));
        self.args.iter().for_each(|arg| add(arg));
        add(&format!("env {}", self.env.len()));
        for (key, value) in &self.env {
            add(key);
            add(value);
        }
        text
    }
}

pub(crate) fn text(value: &Json) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.contains('\0'))
        .map(str::to_owned)
}

mod command;
pub use command::split_tool_command;
