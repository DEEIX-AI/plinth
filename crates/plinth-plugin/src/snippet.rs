//! 解析并展开 LSP 与 VS Code 格式的代码片段。

mod expand;
mod parser;
mod transform;

pub use expand::{Expansion, Stop, Variable};
pub use transform::Transform;

/// 已解析的代码片段，可用不同的文档上下文重复展开。
#[derive(Debug)]
pub struct Snippet(Vec<parser::Part>);

impl Snippet {
    /// 解析片段。无法识别的标记保留为文字。
    pub fn parse(source: &str) -> Self {
        Self(parser::parse(source).0)
    }

    /// 解析片段，标记不完整或不合法时返回 `None`。
    pub fn parse_checked(source: &str) -> Option<Self> {
        let (parts, invalid) = parser::parse(source);
        (!invalid).then_some(Self(parts))
    }

    /// 使用调用方提供的变量、当前行缩进及单级缩进展开片段。
    pub fn expand(
        &self,
        indent: &str,
        unit: &str,
        resolve: impl FnMut(&str) -> Variable,
    ) -> Expansion {
        expand::expand(&self.0, indent, unit, resolve)
    }
}

#[cfg(test)]
mod tests;
