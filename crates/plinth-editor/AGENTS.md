# 编辑器与 Markdown 预览的交界

- `Document::revision` 标识文本变动，历史栈位置用于判断脏状态。撤销回相同文本后，旧位置记录仍然过期。
- 选区和编辑事务用字符位置，预览用 UTF-8 字节位置。多处修改按应用顺序解释，每一步以此前已修改的文本为准。
- 改动 `byte_edit_since` 或 `byte_changes_since` 时，用 [cursors/tests.rs](src/document/editing/cursors/tests.rs) 的 `markdown_byte_` 用例核对替换范围、CRLF、多光标和撤销重做。预览端的消费路径见[行为矩阵 M-9](../../docs/specs/richtext-matrix.md)。
