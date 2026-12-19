# Markdown 预览

从[行为矩阵](../../../../../../docs/specs/richtext-matrix.md)定位交互，涉及版本或重绘时看 M-9 和 M-10。

- `pipeline.rs` 接收异步解析，`live.rs` 分发键盘，`../../../view/preview/markdown` 记录绘制命中区。新解析提交后，上一帧命中区仍可能存在。
- 依赖绘制位置的写入要核对生成目标时的文档、修订和解析代数。延迟菜单和按下后再抬起的动作还要核对原目标，同一帧内的数组下标不能跨帧标识控件。
- 回归用例放在 [interleaving.rs](../../snapshot/preview/interleaving.rs)。分别覆盖不绘制、仅令解析追平、重绘后再触发，保留正常操作的正例。根目录运行 `scripts/check-markdown-editor.sh --quick`。
- 对同一串按键比较三种时序，用 [replay.rs](../../snapshot/preview/replay.rs) 的 `compare`。保留失败种子，并将缩减后的输入固化为小用例。
