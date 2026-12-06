# Plinth 富文本内核架构提纯实施计划（R1 → R6）

> 类型：实施计划（主要路径已接入，验收边界见[富文本覆盖矩阵](../specs/richtext-matrix.md)）
>
> 前置依赖：[`docs/architecture/plinth-system-guide.md`](../architecture/plinth-system-guide.md)｜[`docs/specs/richtext-matrix.md`](../specs/richtext-matrix.md)
>
> 参考规范：[`docs/README.md`](../README.md)｜目标契约落点（结项时同步）：[`docs/specs/richtext-matrix.md`](../specs/richtext-matrix.md)

本实施计划聚焦将 [`docs/architecture/plinth-system-guide.md`](../architecture/plinth-system-guide.md) 确立的 **6 项富文本内核工程抽象** 落地到 Plinth 现有代码骨架中，同时严格守住 Plinth 的 **2 条底层路线红线**。计划按 **R1 → R6** 分阶段拆分，提供干净的 Rust 类型/Trait 抽象草案、现状代码锚点、防错清单与量化验收口径，可直接拆 PR 执行。

---

## 1. 背景、总体目标与两条架构红线

### 1.1 现状盘点：已跑通的部分 vs 现存架构债

Plinth 当前已经完成了最艰难的冷启动期并建立了 **M-1 ~ M-7** 全量契约矩阵：行内原生显隐（[`reveal.rs`](../../crates/plinth-preview/src/markdown/reveal.rs)）、增量位置映射（[`ChangeMap`](../../crates/plinth-richtext/src/mapping.rs#L75)/[`Assoc`](../../crates/plinth-richtext/src/mapping.rs#L63)）、两段式可单步撤销输入规则（[`InputRulePlan`](../../crates/plinth-richtext/src/input_rules.rs#L22)）、局部窗口增量解析（[`reparse_local`](../../crates/plinth-preview/src/markdown/incremental.rs#L511)）与 YAML 属性局部 patch（[`properties.rs`](../../crates/plinth-preview/src/markdown/properties.rs)）。

但对照 [`plinth-system-guide.md`](../architecture/plinth-system-guide.md)，代码层面仍集中存在 **6 处高杠杆改进点**：

1. **块级操作缺少独立块边界消歧守护，且含非局部规范化暗坑**：[`blocks.rs`](../../crates/plinth-preview/src/markdown/blocks.rs#L639-L641) 在删除切块后执行全局 `out.replace("\n\n\n", "\n\n")`，会误伤未触及段落/代码块中的连续空行，且拼接处硬编码 `\n` 未透传 `CRLF`；同时缺少 `---` 顶行消歧、未闭合围栏前置闭合、延迟续行拖出守卫，以及面向非 Markdown 熟手的左侧手柄一键转换块类型能力。
2. **YAML 属性面板缺少无损类型转换探测与代码块双向流转**：用户切换属性类型时无法事先分辨「安全无损直转」还是「需重置值」，也尚未打通属性条目 ↔ 正文 `yaml` 代码块的结构化双向迁移。
3. **坐标系统长期依赖裸 `usize` 传参，缺少编译期防混用护栏**：[`mapping.rs`](../../crates/plinth-richtext/src/mapping.rs#L70-L78) 注释仍靠调用方自觉区分字符偏移与 UTF-8 字节偏移；CJK 与 Emoji 场景下的偏移混用隐患尚未收口到 Rust 类型系统。
4. **`plinth-app` 交互层胶水过重且使用内部魔法字符串路由**：[`crates/plinth-app/src/app/preview/markdown/`](../../crates/plinth-app/src/app/preview/markdown) 中 `live.rs`、`suggest.rs`、`properties.rs`、`block_ops.rs`、`table.rs`、`slash.rs` 各自维护互斥布尔条件与按键拦截，属性面板内部交互通过 `"\u{1}property:nval:..."` 伪链接前缀编码。
5. **`reparse_local` 在长列表/大纲文档下窗口颗粒度偏粗**：当前安全隔离窗口停留在顶层块（`doc.ranges[..main]`）；面对数百行的单棵大纲列表（只有一个顶层 `Block::List`），每次敲字仍可能卷入整列表重解析甚至退回全文 `parse`。
6. **无头会话境界尚待彻底收口**：`LiveState<D>` 已从 `App` 拆出，但 `DecorationSet`、浮层所有权、视图生命周期挂载/卸载和统一输入输出管线仍分散在 `plinth-app` 与 `plinth-richtext` 之间。

### 1.2 两条不可逾越的架构红线与通用约束

- **红线 1 — 绝不向 `.md` 写入 `U+200B`（ZWSP）等不可见控制符**：宁可通过内存瞬态（如 [`EditTransient`](../../crates/plinth-richtext/src/session.rs#L44)）表达可收回空段，也不允许为迎合排版向纯文本注入隐形垃圾。
- **红线 2 — 绝不推翻 `Rope` 纯文本唯一真值路线**：不将保存流改为块树 AST 反解析写回，守住原生 `CRLF` 保留、零格式化噪声以及与 `.plinth/attribution/` / `plinth-cli` 字节偏移的天然对齐。
- **工程门禁红线**：
  - 全工作区遵守 `unsafe_code = "deny"` 与 `missing_docs = "warn"`；
  - `plinth-richtext` 严禁引入 `winit` 或应用层依赖；`plinth-cli` 严禁引入任何 GUI 依赖；`plinth-web` 必须维持 `wasm32-unknown-unknown` 编译通过；
  - 未经产品拍板，严禁擅自更改 [`richtext-matrix.md`](../specs/richtext-matrix.md) 中已锁定的 **B-01 ~ B-14** 手感契约。

---

## 2. 已拍板的 6 项架构决策（D1–D6）与清洁 Rust 抽象蓝图

> 注：下文中标注「目标新增」的模块、结构体与 Trait 为各阶段要落地的目标 API 草案，设计上严格保持依赖方向自底向上干净收敛。

### D1 · 块边界消歧守卫、严格局部拼接与块转换规划（`plinth-preview` + `plinth-richtext`）

针对 [`blocks.rs`](../../crates/plinth-preview/src/markdown/blocks.rs#L601-L720) 与 [`commands.rs`](../../crates/plinth-richtext/src/commands.rs)：

1. **消除全局空行清洗与硬编码 `\n`**：
   - 将 [`remove_spans_from_body`](../../crates/plinth-preview/src/markdown/blocks.rs#L601) 中 `out.replace("\n\n\n", "\n\n")` 删除，改为仅在每段 `cut` 衔接边界局部检查并折叠紧邻接缝的多余分隔空行，**保证未触碰区间（包括代码块内部连续空行）字节级 0 变动**；
   - 所有换行拼接显式传入文档原生 `eol: &str`（`"\r\n"` / `"\n"`）。
2. **引入纯函数块边界消歧守卫（目标新增：`crates/plinth-preview/src/markdown/blocks/guard.rs`）**：

```rust
/// 目标新增：块级删除、插入与拖拽拼接落盘前的 CommonMark 块边界消歧规划器。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuardOptions {
    /// 目标文档是否已存在有效 YAML Frontmatter。
    pub has_frontmatter: bool,
    /// 当前文档原生行尾序列（"\n" 或 "\r\n"）。
    pub eol: &'static str,
    /// 若插在列表后方或列表中间，两邻接同标记列表的边界策略。
    pub keep_separate_lists: bool,
}

/// 目标新增：单次局部拼接经消歧修正后的安全结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedSplice {
    /// 若前邻块需要补全状态（如补上缺失的代码围栏闭行），记录追加在 before 尾部的文本。
    pub prefix_fix: String,
    /// 经过消歧与缩进归一化后的待插入文本。
    pub body: String,
    /// 若后邻块需要消歧改写（如删去首段后 `---` 顶行变成 YAML 头风险），记录局部后缀修复。
    pub after_prefix_replace: Option<(usize, String)>,
}

pub fn guard_splice(before: &str, inserted: &str, after: &str, opts: GuardOptions) -> GuardedSplice;
pub fn guard_after_delete(before: &str, after: &str, opts: GuardOptions) -> Option<DeleteEdgeFix>;

/// 目标新增：切口左侧块暴露给后继块的文法尾态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClosingEdge {
    pub leaf: ClosingLeaf,                  // None | Paragraph | Definition | Table | IndentedCode | Fence | Html
    pub continuation_col: Option<usize>,    // 若未闭合容器存在缩进续接列，记录最小捕获列宽
    pub open_list: Option<ListMarkerKind>,  // 若末尾仍挂着开放列表，记录其标记族
    pub open_quote: bool,
}

/// 目标新增：切口右侧块首行暴露给前驱块的文法首态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpeningEdge {
    pub kind: OpeningKind,                  // Text | LinkTitle | AtxHeading | Fence | ThematicBreak | BlockQuote | ListItem | Html | Definition | FootnoteDef | IndentedCode | Table
    pub interrupts_paragraph: bool,
    pub col: usize,
    pub frontmatter_fence: Option<FrontmatterFence>, // "---" | "+++"
}

/// 给定左右暴露边界，返回安全隔离所需的最小空行数；返回 `None` 表示任意空行均无法隔离，必须触发结构改写。
pub fn required_blank_lines(
    left: &ClosingEdge,
    right: &OpeningEdge,
    list_ctx: Option<ListBoundaryCtx>,
) -> Option<usize>;
```

守卫以 `ClosingEdge × OpeningEdge` 有限文法边界状态机为核心，系统性覆盖以下规则：
- **`LeadingRuleDisambiguation`**：当 `!opts.has_frontmatter`、移入/删除后 `---` 紧挨文档首行、且后文存在 `---` 时，将其改写为 `----`（同等渲染为分割线，零误触 YAML 头）；
- **`UnclosedFenceClosure`**：扫描 `before` 末尾若停在一个未闭合的顶层 ```` ``` ```` / `~~~` / `$$` 围栏中，生成对应长度闭合行写入 `prefix_fix`，防止新块或新建空段被吞进代码块；若文末未闭合围栏以空行结尾且文件无尾换行，则自动补齐文档原生 `eol` 防止语义截断；
- **`LazyContinuationNormalization`**：把原本挂在引用或缩进列表下的延迟续行（如 `> foo\n===`）拖出至顶层时，剥离残留续行标记，并对可能触发 Setext 畸变的孤立 `---`/`===` 做分隔行隔离或安全前缀转义；同时明确 **Type-7 完整 HTML 块不能打断延迟续行段落**（CommonMark 4.6 / 5.1），前驱为开放引用/容器且末叶为段落时强制补足 `>= 1` 空行；
- **`AdjacentListBoundary`**：删去隔开两段相同标记列表（如两段独立的 `- ` 列表）的唯一中间段落时，锁定可预测的分隔策略并写入契约测试，不产生隐式粘连歧义。

3. **块类型一键转换规划器（目标新增：`plinth_richtext::commands::plan_block_convert`）**：
   - 基于 [`EditPlan`](../../crates/plinth-richtext/src/commands.rs#L188)，为普通段落、H1–H6、无序列表、有序列表、任务列表、引用块与 Callout 提供幂等且单步可 Undo 的就地转换规划，供左侧 6 点手柄单击菜单直接复用。

---

### D2 · YAML 属性无损类型转换探测与 `yaml` 代码块双向流转（`plinth-preview`）

针对 [`crates/plinth-preview/src/markdown/properties.rs`](../../crates/plinth-preview/src/markdown/properties.rs)：

1. **无损转换矩阵与探测 API（目标新增）**：

```rust
/// 目标新增：某个现有属性节点在转换为目标类型前的安全评估结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionOption {
    pub kind: Kind,
    /// true 表示当前值可直接无损映射，不会清空或降级丢失原信息。
    pub lossless: bool,
    /// 可选：若无损转换，给出转换后的规范文本/标签预览。
    pub preview: Option<String>,
}

/// 评估 `node` 从 `current` 切换至其他 `Kind` 的无损兼容性，供宿主 UI 区分展示。
pub fn convertible_targets(node: &YamlNode, current: Kind) -> Vec<ConversionOption>;
```

判定原则：
- `Text` 若能按 [`Kind::Number`] / [`Kind::Checkbox`] / [`Kind::Date`] / [`Kind::Url`] / [`Kind::Link`] 规则完整解析且无尾随垃圾字符 → `lossless = true`；
- `Number` / `Checkbox` / `Date` / `Url` / `Link` → `Text` / `Select` 恒 `lossless = true`；
- 非空标量 → `List` / `MultiSelect` 包装为单元素列表，恒 `lossless = true`；
- 仅含 1 个标量元素的 `List` / `MultiSelect` → `Text` / `Select` 恒 `lossless = true`；含多个元素转为单值类型 → `lossless = false`；
- 嵌套 `YamlNode::Mapping` / 对象序列禁止静默强转，需显式提示清空或降级。

2. **YAML 条目 ↔ `yaml` 代码块双向流转（目标新增）**：
   - `export_property_to_yaml_fence(header: &str, path: &[PathStep], eol: &str) -> Option<String>`：把属性面板中的顶层字段、子映射或对象列表按原键值导出为标准 ```` ```yaml ```` 代码块；
   - `import_yaml_fence_to_header(doc: &str, fence_body: &str, eol: &str) -> Option<HeaderImportPlan>`：校验合法 YAML 映射片段后，通过既有局部 patch 逻辑合并或追加到 Frontmatter（**严格保留其余字段原文本格式与注释，若全篇尚无 Frontmatter 则自动在文首建头**）。

3. **Flow ↔ Block 级联不变量与离焦结算**：
   - **向下强制 Flow + 显式 `null`**：将集合折叠为行内 Flow（`[...]` / `{...}`）时，必须递归将所有嵌套子集合切换为 Flow，并将数组内空值项补写为显式 `null`（避免生成非法 `[ , ]`）；
   - **向上级联展开 Block**：将嵌套子集合展开为多行 Block 布局时，必须向上级联把所有 Flow 祖先节点一并展开为 Block（YAML 语法禁止在 Flow 括号内嵌套 Block 语法）；
   - **离焦结算（Leave-Field Settlement）**：在标量输入框输入过程中不中途重写引号或格式化，仅当光标离开该字段后执行一次局部规范化与类型收敛；若仅语义标签变化而文本内容等价，只更新元数据而不产生多余文本替换。

---

### D3 · 编译期强类型坐标与泛型 `ChangeMap<U>`（`plinth-richtext::coords`）

针对 [`mapping.rs`](../../crates/plinth-richtext/src/mapping.rs) 与 [`decorations.rs`](../../crates/plinth-richtext/src/decorations.rs) / [`session.rs`](../../crates/plinth-richtext/src/session.rs)：

1. **零成本 Newtype（目标新增模块：`crates/plinth-richtext/src/coords.rs`）**：

```rust
/// 目标新增：封闭坐标单位标记，阻止字节偏移与字符偏移在编译器隐式混用。
pub trait CoordUnit: Copy + Eq + Ord + std::fmt::Debug {}

/// 原文 UTF-8 字节偏移（适用于 Markdown::ranges、SourceMap、Decoration、AiAttribution）。
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ByteOffset(pub usize);

/// 原文 Unicode 标量（char）偏移（适用于 plinth_core::Selection、Change）。
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CharOffset(pub usize);

/// 排版后的可视显示字符偏移（隐藏语法定界符之后）。
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct VisualOffset(pub usize);

pub type ByteRange = std::ops::Range<ByteOffset>;
pub type CharRange = std::ops::Range<CharOffset>;
```

2. **泛型化 `ChangeMap<U>` 与显式桥接**：
   - 将 [`ChangeMap`](../../crates/plinth-richtext/src/mapping.rs#L75) 演进为 `pub struct ChangeMap<U: CoordUnit = ByteOffset>`（附带平滑类型别名 `pub type ByteChangeMap = ChangeMap<ByteOffset>;` 与 `pub type CharChangeMap = ChangeMap<CharOffset>;`）；
   - 将所有跨单位换算统一收口进 [`SourceBridge`](../../crates/plinth-richtext/src/mapping.rs#L256) 方法（如 `char_to_byte(CharOffset) -> ByteOffset`、`byte_to_char(ByteOffset) -> CharOffset`），在边界外杜绝手写 `rope.byte_to_char(...)` / `rope.char_to_byte(...)` 与裸加减法。

---

### D4 · 统一浮层所有权、导航键委托与 `ControlHandle` 协议（`plinth-richtext::overlay`）

针对 [`crates/plinth-app/src/app/preview/markdown/`](../../crates/plinth-app/src/app/preview/markdown) 的 6 个分散交互文件与 [`properties.rs`](../../crates/plinth-preview/src/markdown/properties.rs#L13-L47) 的魔法前缀：

1. **强类型 `ControlHandle` 替代 `\u{1}property:...` 魔法前缀（目标新增：`crates/plinth-richtext/src/overlay.rs`）**：

```rust
/// 目标新增：预览视图内全部可交互内嵌控件的强类型句柄，替代内部伪链接编码。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ControlHandle {
    PropertyPanelToggle,
    PropertyPanelMode { source_view: bool },
    PropertyPanelAdd,
    PropertyScalar { path: Vec<properties::path::PathStep> },
    PropertyKey { path: Vec<properties::path::PathStep> },
    PropertyBool { path: Vec<properties::path::PathStep> },
    PropertyTypeMenu { path: Vec<properties::path::PathStep> },
    PropertyContainerAddKey { path: Vec<properties::path::PathStep> },
    PropertyContainerAddItem { path: Vec<properties::path::PathStep> },
    PropertyDelete { path: Vec<properties::path::PathStep> },
    CodeLanguageBadge { leaf: ByteRange },
    CalloutKindBadge { block: ByteRange },
    BlockGutter { unit: ByteRange },
    TableAxis { table: ByteRange, axis: TableAxis, index: usize },
}
```

2. **单活跃浮层所有权 + 导航键委托表（目标新增）**：

```rust
/// 目标新增：同一时刻编辑器内最多只允许一个活跃的浮层/临时模式持有者。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveOverlay<D> {
    None,
    /// 由文内输入触发的候选浮层（`/`、`[[`、`> [!`、代码语言筛选），不抢编辑器主焦点。
    Trigger(TriggerSession<D>),
    /// 控件弹出的结构化浮层（属性编辑、类型切换、块手柄菜单、表格轴菜单）。
    Control(ControlSession<D>),
    /// 表格多格临时选区。
    TableSelection(TableSelectionSnapshot<D>),
    /// 左侧块手柄 / 边缘框选临时块选区。
    BlockSelection(BlockSelectionSnapshot<D>),
}

/// 触发型浮层向编辑器内核声明委托接管的按键掩码（IME 组合态下普通输入与确认回车永不拦截）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayKeyMask {
    pub up_down: bool,
    pub page_up_down: bool,
    pub enter: bool,
    pub tab: bool,
    pub escape: bool,
}
```

关键规则收口进 `OverlayState` 与交互管道：
- **互斥激活**：开启任何新 `Trigger` / `Control` 时自动关闭先前的活跃浮层，彻底消灭 `block_ops.rs` 手写 `context_menu || picker || suggest_card` 避让清单的做法；
- **导航键委托 & IME 安全门**：`route_overlay_key(key, mods, ime_composing: bool)` 在 `ime_composing == true` 时直接返回「透传正文/IME」，绝不破坏 M-6.2 组字状态；
- **失焦保留 `TriggerId`**：主编辑器发生 `Blur`（如属性面板弹窗或外部输入子框临时获取焦点）时保留 `trigger_id` 以便确认后精确回填；唯有点击正文、执行撤销切换文档、或进入只读模式才清空触发会话；
- **`OverlayEpoch` 与独立撤销步**：在 `OverlayState` 中维护单调递增 `epoch: u64`，任何延后锚点测量或异步补全提交必须同时校验 `epoch` 与 `trigger_id`；确认补全写回正文时包裹为独立撤销步（不与前面输入的触发字符合并撤销）；发生 `Paste`、`Drop`、正文主点击或切换只读时立即清理活跃触发态；
- **手势期显隐冻结（Gesture Reveal Freeze）**：在指针按下、拖选以及双击/三击选词期间，在会话状态中锁定当前显隐快照（`gesture_reveal_lock`），防止刚按下时定界符突然展开导致行宽突变、鼠标下文字横移；指针抬起后依据「按下瞬间该元素的定界符是否已展开」执行端点规范化——原先隐藏则自动将紧贴内容边缘的选区端扩展包纳隐藏定界符，原先已展开则保留用户对纯内容的精确选区；
- **剪贴板输入净化**：粘贴纯文本时将 `NUL`（`\0`）规范化为 `U+FFFD`（CommonMark 安全字符规范）；当系统剪贴板同时携带代码编辑器 Markdown 来源标记（如 `vscode-editor-data` 中 `mode: "markdown"`）时，优先按原始 Markdown 文本接入而非解析其语法高亮 HTML。

---

### D5 · 顶层列表项级增量边界与长列表增量解析/排版（`plinth-preview` + `plinth-typeset`）

针对 [`incremental.rs`](../../crates/plinth-preview/src/markdown/incremental.rs) 与 [`crates/plinth-richtext/src/layout.rs`](../../crates/plinth-richtext/src/layout.rs)：

1. **顶层列表项切分的增量建模**：
   - 在 `Markdown` 或附属索引结构中为顶层 `Block::List` 的每个顶层列表项维护 `ListItemMeta { range: Range<usize>, hash: u64 }`；
   - 新增列表项级增量入口（目标新增：`reparse_list_items_local`），作为 [`reparse_local`](../../crates/plinth-preview/src/markdown/incremental.rs#L511) 在命中 `Block::List` 内部编辑时的首选快路径：
     - **前置安全条件**（全部满足才进入快路径，否则立即退回现有顶层窗口或全文 `parse`）：
       1. 编辑完全落在单一顶层 `Block::List` 的连续少量顶层 `Item` 范围内，且不越出列表外边界；
       2. 新旧切片均不含全局语法（`has_global_or_fence_syntax`）且不改变目标列表项的首行标记类型/缩进深度（防止与前项或后项合并拆分、或触发 Tight ↔ Loose 列表整体翻转）；
       3. 不改变受影响列表的起始编号语义（或可 O(1) 沿用 `start_num` 推导后继项）。
     - **输出等价性保障**：拼接 `items`、`hashes`、`leaves`、`blank_rows` 并在开发/测试期经受与全量 `parse` 逐字段断言。
2. **项级排版复用（`plinth-typeset`）**：
   - 为大型列表的 `LaidBlock` 开放按顶层 `ListItem` 粒度的子块缓存键 `(item_hash, inner_width, style_key)`，令几百项长清单内的单条编辑在解析与排版双阶段均维持 $O(1)$ 延迟。

---

### D6 · Headless `DocumentSession` 边界收口（`plinth-richtext::session`）

针对 [`crates/plinth-richtext/src/session.rs`](../../crates/plinth-richtext/src/session.rs) 与 [`crates/plinth-app/src/app/preview/markdown/`](../../crates/plinth-app/src/app/preview/markdown)：

```rust
/// 目标新增：彻底脱离窗口与宿主的无头富文本编辑会话。
pub struct DocumentSession<D> {
    pub doc_id: D,
    pub live: LiveState<D>,
    pub decorations: DecorationSet,
    pub overlays: OverlayState<D>,
    parsed: Arc<Markdown>,
    laid: Option<Box<Laid>>, // 可选挂载：切后台、虚拟化卸载或纯 CLI/测试运行可释放 Laid 而不丢状态
}

/// 目标新增：统一无副作用输出指令，由 plinth-app / plinth-web 宿主薄层执行。
pub enum SessionEffect {
    ApplyPlans(Vec<EditPlan>),
    EnsureCaretVisible(ScrollFollow),
    OpenOverlayUi(OverlayRenderDesc),
    NavigateLink { target: String },
    DispatchControl(ControlHandle),
}
```

收益：桌面端（`plinth-app`）、网页端（[`plinth-web`](../../crates/plinth-web/src/lib.rs)）、快速搜索右侧预览与 **M-1 ~ M-7 无头自动化测试套件** 全部共享同一套确定性状态机，并内置两项会话运行时不变量：

- **修正收敛后统一结算（Batched Settlement）**：单次用户输入触发多轮内部规划修正（如输入规则 + 选区规范化 + 标量收敛）时，待全部修正收敛后再一次性触发增量解析与装饰迁移，避免中间瞬态反复刷写排版；
- **恒等事务不入撤销栈**：当多步合并后退化为空区间的空替换（净变化为 0）时，直接从 `History` 丢弃，避免出现按 `⌘Z` 无视觉变化的“空撤销步”。

---

## 3. 现状代码锚点地图

| 模块 / 文件 | 现有关键符号 | 演进与改造归属 |
| :--- | :--- | :--- |
| [`crates/plinth-preview/src/markdown/blocks.rs`](../../crates/plinth-preview/src/markdown/blocks.rs) | `remove_spans_from_body`、`splice_chunk_into_body`、`adapt_unit_text`、`renumber_ordered_lists` | **R1**：拆除全局 `\n\n\n` 替换、透传 `LineEnding`、挂载 `guard` 块边界消歧 |
| [`crates/plinth-richtext/src/commands.rs`](../../crates/plinth-richtext/src/commands.rs) | `LiveKey`、`LiveKeyAction`、`route_live_key`、`EditPlan`、`plan_select_all` | **R1 / R4**：新增 `plan_block_convert`；对接 `OverlayState` 导航键委托与控件命令 |
| [`crates/plinth-preview/src/markdown/properties.rs`](../../crates/plinth-preview/src/markdown/properties.rs) | `PROPERTY`/`NESTED_*` 魔法常量、`Kind`、`YamlNode` | **R2 / R4**：新增 `convertible_targets`、`yaml` 代码块双向流转；逐步淘汰 `\u{1}property:...` 编码 |
| [`crates/plinth-richtext/src/mapping.rs`](../../crates/plinth-richtext/src/mapping.rs) | `ChangeMap`、`ChangeSeq`、`Assoc`、`SourceBridge`、`LiveLeaf` | **R3**：升级为 `ByteOffset`/`CharOffset` 强类型坐标与泛型 `ChangeMap<U>` |
| [`crates/plinth-richtext/src/decorations.rs`](../../crates/plinth-richtext/src/decorations.rs) | `DecorationSet`、`DecorationKind`、`WidgetAction` | **R3 / R6**：切换强类型 `ByteRange` 并纳入 `DocumentSession` |
| [`crates/plinth-richtext/src/session.rs`](../../crates/plinth-richtext/src/session.rs) | `LiveState<D>`、`DocCursor`、`NavMemory`、`EditTransient` | **R3 / R6**：收口坐标类型并演进出 `DocumentSession<D>` |
| [`crates/plinth-richtext/src/layout.rs`](../../crates/plinth-richtext/src/layout.rs) | `Laid`、`Laid::build`、`LayoutInput` | **R5 / R6**：接入长列表项级缓存复用与可卸载视图绑定 |
| [`crates/plinth-preview/src/markdown/incremental.rs`](../../crates/plinth-preview/src/markdown/incremental.rs) | `plan_local`、`reparse_local`、`continues_or_merges_list` | **R5**：增加顶层 `ListItem` 级增量重解析快路径与安全回退 |
| [`crates/plinth-preview/src/markdown/types.rs`](../../crates/plinth-preview/src/markdown/types.rs) | `Markdown`、`Block`、`Item`、`LeafRange` | **R5**：视需补充 `ListItem` 源码范围与项哈希字段 |
| [`crates/plinth-app/src/app/preview/markdown/`](../../crates/plinth-app/src/app/preview/markdown) | `live.rs`、`suggest.rs`、`properties.rs`、`block_ops.rs`、`table.rs`、`slash.rs` | **R1 / R2 / R4 / R6**：接入块转换菜单、属性转换徽标，并将浮层控制退化为薄适配层 |

---

## 4. 分阶段实施路线（R1 → R6）

```mermaid
flowchart LR
    R1["R1 块边界消歧 + 块转换 + 局部拼接保真"]
    R2["R2 YAML 无损转换提示 + 代码块流转"]
    R3["R3 强类型坐标 Newtype + ChangeMap 泛型化"]
    R4["R4 统一 Overlay 所有权 + 导航键委托 + ControlHandle"]
    R5["R5 顶层列表项级长列表增量解析与排版"]
    R6["R6 Headless DocumentSession 收口"]

    R3 --> R4
    R4 --> R6
    R3 --> R6
    R1 -.-> R6
```

### 阶段 R1：块边界消歧守卫、严格局部拼接与块转换命令

- **目标与产出物**：修复 `blocks.rs` 全局空行误改写与 CRLF 漏洞；落地 `guard.rs` 块边界消歧守卫；新增左侧手柄单击「转换为…」菜单与 `plan_block_convert`。
- **主要改动文件**：
  - `crates/plinth-preview/src/markdown/blocks.rs` + 新增 `blocks/guard.rs`
  - `crates/plinth-richtext/src/commands.rs`（或子模块 `commands/convert.rs`）
  - `crates/plinth-app/src/app/preview/markdown/block_ops.rs`
- **实施步骤**：
  1. 抽取切口局部空行折叠 helper，删去 `out.replace("\n\n\n", "\n\n")`，全链路透传 `eol`；
  2. 实现 `ClosingEdge × OpeningEdge` 有限文法边界状态机与 `guard_splice` / `guard_after_delete`，覆盖 `---` 顶行改 `----`、未闭合围栏前置闭合与文末尾换行补全、延迟续行拖出、Type-7 HTML 块空行隔离及相邻同型列表分隔边界；
  3. 实现 `plan_block_convert` 并接入 6 点手柄单击动作菜单（不破坏既有拖拽 `>4px` 阈值与 B-14 契约）；
  4. 补充对应单元与端到端最小 Diff 断言。
- **验证命令与通过标准**：
  - `cargo xtask test`（`plinth-preview`、`plinth-richtext`、`plinth-app` 相关用例全部通过）
  - 新增用例验证：含 `\r\n` 与代码块内 3 连空行的文档经拖拽后，未触碰字节 100% 一致。

### 阶段 R2：YAML 属性无损转换探测与代码块双向流转

- **目标与产出物**：属性类型切换菜单清晰标记「可无损转换」项；支持属性 ↔ `yaml` 代码块安全复制/粘贴/导出。
- **主要改动文件**：
  - `crates/plinth-preview/src/markdown/properties.rs`
  - `crates/plinth-app/src/app/preview/markdown/properties.rs` & `properties/popup.rs`
- **实施步骤**：
  1. 实现 `convertible_targets` 矩阵及对应单元测试（覆盖 `Text`/`Number`/`Checkbox`/`Date`/`Url`/`Link`/`List`/`Select`/`MultiSelect` 互转边界）；
  2. 在 `properties/popup.rs` 为非无损项展示轻量降级提示，避免误点清空；
  3. 实现 `export_property_to_yaml_fence` 与 `import_yaml_fence_to_header` 局部 patch；
  4. 落实 Flow ↔ Block 级联转换（向下显式补 `null`、向上级联展开祖先）与标量离焦结算逻辑。
- **验证命令与通过标准**：
  - `cargo xtask test`（属性与 YAML 嵌套测试集全绿）
  - `cargo clippy --workspace --all-targets -- -D warnings` 无警告。

### 阶段 R3：强类型坐标 Newtype 与泛型 `ChangeMap<U>`

- **目标与产出物**：在 `plinth-richtext` 编译期彻底隔离 `ByteOffset`、`CharOffset` 与 `VisualOffset`。
- **主要改动文件**：
  - 新增 `crates/plinth-richtext/src/coords.rs`
  - `crates/plinth-richtext/src/lib.rs`、`mapping.rs`、`decorations.rs`、`session.rs`
- **实施步骤（三步平滑迁移）**：
  1. 新增 `coords.rs` 与 `SourceBridge` 强类型重载接口，保留旧接口薄转发（标记局部过渡注释）；
  2. 迁移 `ChangeMap<U>` / `ChangeSeq<U>`、`DecorationSet` 及 `LiveState` 内部字段为强类型坐标；
  3. 收口 `plinth-richtext` 对外接口与 `plinth-app` 调用点，清理过渡期裸 `usize` 坐标参数。
- **验证命令与通过标准**：
  - `cargo xtask test --all`
  - `cargo check -p plinth-web --target wasm32-unknown-unknown`（确保 `wasm32` 无损编译）。

### 阶段 R4：统一浮层所有权、导航键委托与 `ControlHandle` 协议

- **目标与产出物**：消灭 `\u{1}property:...` 魔法伪链接；将补全、斜杠、Callout、语言选择、块菜单、表格菜单与属性面板收口到统一 `OverlayState` 与 `OverlayKeyMask`。
- **主要改动文件**：
  - 新增 `crates/plinth-richtext/src/overlay.rs`
  - `crates/plinth-preview/src/markdown/properties.rs` & `crates/plinth-typeset/src/properties.rs`
  - `crates/plinth-app/src/app/preview/markdown/{live,suggest,properties,block_ops,table,slash}.rs`
- **实施步骤**：
  1. 在 `plinth-richtext` 落地 `ControlHandle`、`ActiveOverlay`、`OverlayState` 与 `route_overlay_key`；
  2. 先把块菜单、表格选区与触发浮层（`/`、`[[`、`[!`、代码语言）接入 `OverlayState` 互斥生命周期与导航键委托；
  3. 逐步把属性面板触发链路从 `\u{1}property:...` 迁移到 `ControlHandle`，保留兼容测试覆盖；
  4. 删除 `plinth-app` 中手写的多浮层互相避让补丁代码，并补齐 `OverlayEpoch` 防竞态与独立撤销提交、`gesture_reveal_lock` 手势期显隐冻结，以及剪贴板 `NUL` 净化与 `vscode-editor-data` Markdown 直读。
- **验证命令与通过标准**：
  - `cargo xtask test --all`
  - 专项验证：开启 `/` 后切换至属性弹窗，旧触发态自动清理；中文 IME 组字态下在 `[[` / `/` 浮层中按 `Space`/`Enter` 正常上屏组字而不误提交候选。

### 阶段 R5：顶层列表项切分与长列表增量解析/排版

- **目标与产出物**：顶层 `Block::List` 支持 `ListItem` 级别局部增量重解析与项级排版缓存。
- **主要改动文件**：
  - `crates/plinth-preview/src/markdown/types.rs`、`incremental.rs`
  - `crates/plinth-typeset/src/`、`crates/plinth-richtext/src/layout.rs`
- **实施步骤**：
  1. 在解析阶段为顶层 `Block::List` 的每个顶层 `Item` 产出 `range` 与 `hash`；
  2. 实现 `reparse_list_items_local` 并在首行条件、全局语法及松紧翻转检查失败时安全回退；
  3. 编写属性随机/模糊对拍测试：构造涵盖单层、多层嵌套、代码块子块、表格子块的长列表编辑序列，强制断言 `reparse_local == parse` 逐字段等价；
  4. 为 `plinth-typeset` / `Laid` 补齐项级排版缓存复用并运行基准测试。
- **验证命令与通过标准**：
  - `cargo xtask test`（`incremental` 等价性对拍套件全绿）
  - `cargo xtask bench`（500+ 项长列表样本编辑延迟可测下降）。

### 阶段 R6：Headless `DocumentSession` 边界收口

- **目标与产出物**：`plinth-richtext::session::DocumentSession` 成为完整的无头富文本编辑控制器，支撑桌面多视图、分屏、`plinth-web` 与无头回归矩阵。
- **主要改动文件**：
  - `crates/plinth-richtext/src/session.rs`
  - `crates/plinth-app/src/app/preview/markdown/live.rs`、`viewer.rs`
  - `crates/plinth-web/src/lib.rs`
- **实施步骤**：
  1. 封装 `DocumentSession<D>`（含 `mount_view` / `unmount_view` 与统一 `dispatch(SessionInput) -> SessionEffects`），落地多轮修正后的统一结算与恒等撤销过滤；
  2. 将 `plinth-app` 的实时按键/鼠标事件拆成薄适配器；
  3. 把 M-1 ~ M-7 核心状态流测试收敛为纯 `DocumentSession` 无头用例；
  4. **契约回写**：同步更新 [`docs/specs/richtext-matrix.md`](../specs/richtext-matrix.md) 状态。
- **验证命令与通过标准**：
  - `cargo xtask test --all`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo check -p plinth-web --target wasm32-unknown-unknown`
  - `cargo xtask bench`。

---

## 5. 避坑清单（Pitfalls）

1. **长列表局部解析的「松紧翻转」陷阱（R5）**：在列表最后或中间增删一条空行可能瞬间让整个列表从 Tight（无 `<p>` 包裹）变为 Loose（每项包 `<p>`），`reparse_list_items_local` 必须严格校验目标 `Item` 前后空行数及邻居列表项结构；一旦存在松紧切换可能，**必须放弃快路径并回退**，绝不能破坏 `reparse_local == parse` 不变量。
2. **保护代码块内多空行与 CRLF（R1）**：移除 `blocks.rs` 全局 `\n\n\n` 替换时，不可把「紧邻切口的空行折叠」写成「全切片扫描折叠」；同时注意 `Rope` 在 `CRLF` 文件中行尾占 2 字节，一切切口偏移与 `eol` 长度计算严禁写死 `+ 1`。
3. **魔法字符串迁移期的 `⌘A` 与嵌套路径兼容（R4）**：`ControlHandle` 替换 `\u{1}property:...` 时，[`properties/path.rs`](../../crates/plinth-preview/src/markdown/properties/path.rs) 的嵌套映射与数组序列寻址测试、以及 `⌘A` 跳过隐藏属性头的 `body_start` 边界（B-13）不可出现回归。
4. **中文 IME `preedit` 与导航键委托的微妙竞态（R4）**：macOS / Windows 下拼音组字阶段按 `Space`、`Enter`、`Esc` 或数字键具有特定 IME 含义（上屏候选/取消组合态）。`route_overlay_key` 必须由底层先确认 `preedit` 为空才允许触发浮层动作，且在用户按 `Esc` 仅仅为了取消 IME 组字时不误关底层 `/` 或 `[[` 菜单。
5. **严格守住零依赖边界（R3–R6）**：`plinth-preview` 与 `plinth-richtext` 严禁依赖 `winit` 或 `plinth-app`；验证时每次均须带上 `plinth-cli`（确认零 GUI 编译）与 `plinth-web`（`wasm32-unknown-unknown`）。
6. **Lint 门禁（全阶段）**：工作区开启了 `missing_docs = "warn"`、`broken_intra_doc_links = "warn"` 与 `clippy::doc_markdown = "warn"`，所有新增公开结构体、枚举字段与函数必须规范撰写中文文档注释并用反引号包裹代码标识符。
7. **不借重构擅改 B 类手感（全阶段）**：B-01 ~ B-14 属于产品明确拍板的交互边界（如表格 `Shift+Enter` 插入 `<br>`、实时态屏蔽 Setext `---`/`===`、接触显隐标记等），除非产品重新拍板更新 [`richtext-matrix.md`](../specs/richtext-matrix.md)，否则仅可保持行为等价。
8. **YAML Flow/Block 嵌套非法语法陷阱（R2）**：切 Flow 未递归压平子集合或未把空数组元素补写为 `null`，或切 Block 未向上级联展开 Flow 祖先，都会产出无法被 `serde_yaml` 解析的损坏 Frontmatter。
9. **指针拖选/双击触发定界符展开导致的选区横移陷阱（R4）**：未在 `pointerdown` ~ `pointerup` 期间冻结显隐几何时，双击加粗词或链接会因隐藏符号瞬间撑开行宽而导致选区错位甚至误点链接。

---

## 6. 验收矩阵与契约回写

在 R1–R6 全量落地或任一核心阶段收官时，除保证既有 **M-1 ~ M-7** 矩阵全绿外，必须将以下**三项硬核验收卡**固化进 [`docs/specs/richtext-matrix.md`](../specs/richtext-matrix.md) 的自动回归集：

| 验收卡 | 核心验证场景 | 量化通过断言 |
| :--- | :--- | :--- |
| **1. 深层嵌套抗塌压力回归** | 引用（2 层）→ 列表（含子表、围栏代码块、`$$` 公式）内执行 `Enter` / `Tab` / 手柄拖拽出容器 / 单步转换 / 连续 `Undo` | 结构不塌、不误变 Setext 标题、不吞并后文；全链路 `Undo` 100% 无损回到初始 `Rope` |
| **2. 严格最小 Diff 字节保真** | 在含混用列表符号（`*`/`-`）、代码块内部连续空行及 `CRLF` 行尾的文档中，仅编辑某一段或拖拽一个块 | 未触碰段落、未触碰代码块空行、原有列表风格与未涉足区域的 `CRLF` **0 字节变化** |
| **3. 中文 IME × 全容器 × 浮层回归** | 在段落、嵌套列表项、表格单元格与 `/`、`[[` 浮层弹出态下进入中文 `preedit` 组合，混合 `Space` / `Backspace` / `Esc` / 上屏 / `Undo` | `preedit` 期间浮层不误提交、输入规则不误触发、光标与视口零跳变、字节偏移不切裂字素簇 |
