# Plinth 原生 Mermaid 全图谱实景示例

本文档覆盖 **Plinth 当前原生支持的全部 17 种 Mermaid 图表**，全部采用真实工程结构、今日实测性能对比数据与标准协议定义编写，可直接用于预览渲染与全屏缩放核验。

---

## 1. 流程图（`flowchart`）：Markdown 到窗口呈现主链路

```mermaid
flowchart LR
  MD[".md 原文 (Rope)"] --> Parse["plinth-preview 解析"]
  Parse --> Typeset["plinth-typeset 统一排版"]
  subgraph Render["plinth-render 合成层"]
    direction TB
    Swash["swash 字形光栅化"] --> Canvas["CPU 像素画布"]
    Canvas --> Surface["macOS IOSurface"]
  end
  Typeset --> Render
  Surface --> CALayer["CALayer + 硬件光标子层"]
```

---

## 2. 状态图（`stateDiagram-v2`）：光标闪烁与空闲缓冲回收

```mermaid
stateDiagram-v2
  [*] --> Active: 窗口聚焦且开始输入
  Active --> Blinking: 停止输入 (硬件 CALayer 切换 hidden)
  Blinking --> SparePurged: 静置满 2s (备用 IOSurface 标为可清除)
  SparePurged --> IdleZero: 超过 10s (BLINK_STOP 光标常亮)
  IdleZero --> Active: 键盘或鼠标输入
  Blinking --> SoftwareFallback: 弹出查找栏/设置/右键菜单
  SoftwareFallback --> Blinking: 浮层关闭
```

---

## 3. 时序图（`sequenceDiagram`）：硬件光标闪烁与按帧原子提交

```mermaid
sequenceDiagram
  participant User as 用户
  participant App as plinth-app
  participant Render as plinth-render
  participant CA as macOS CoreAnimation

  User->>App: 在编辑区停止输入
  loop 每 530 ms (0..10 s)
    App->>App: sync_blink_redraw() 检查无浮层遮挡
    App->>Render: set_hardware_caret_visible(visible)
    Render->>CA: CATransaction 仅改 CALayer.hidden (0 IOSurface 重绘)
  end
  User->>App: 按下 Cmd+F 打开查找栏
  App->>Render: hardware_caret_eligible() == false
  Render->>CA: 同一 CATransaction 换帧并隐藏硬件光标层
```

---

## 4. 类图（`classDiagram`）：渲染与排版核心职责拆分

```mermaid
classDiagram
  class Diagram {
    <<enumeration>>
    Flow
    Sequence
    Pie
    Sankey
    XyChart
    Radar
  }
  class Cx {
    +diagram(source, width, env)
    +diagram_alone(source, zoom, env)
    -diagram_pass(diagram, size, look)
  }
  class Item {
    <<enumeration>>
    Text
    Fill
    Path
    Polygon
  }
  class Presenter {
    -surfaces: Vec~Surface~
    -carets: Vec~CALayer~
    +frame(timed, carets, zoom)
    +set_caret_visible(visible)
  }
  Diagram --> Cx : 统一排版输入
  Cx --> Item : 输出矢量图元
  Item --> Presenter : 合成并呈递窗口
```

---

## 5. 实体关系图（`erDiagram`）：本地纯文本知识库模型

```mermaid
erDiagram
  WORKSPACE ||--o{ FOLDER : "包含目录"
  WORKSPACE ||--o{ NOTE : "根级笔记"
  FOLDER ||--o{ NOTE : "组织归档"
  NOTE ||--o{ WIKILINK : "发出双链"
  NOTE ||--o{ YAML_PROP : "声明属性"
  NOTE ||--o{ MERMAID_BLOCK : "嵌入图表"
```

---

## 6. 思维导图（`mindmap`）：Plinth 产品定位与能力全景

```mermaid
mindmap
  root((Plinth))
    核心定位
      本地优先 Markdown
      Rust 原生渲染
      纯文本唯一事实来源
    写作体验
      所见即所得实时排版
      毫秒级全文检索
      16 种原生 Mermaid 图表
    性能工程
      macOS IOSurface 直写
      CALayer 硬件光标零唤醒
      大文件零卡顿滚动
    明确边界
      无账号与云锁定
      无重型关系数据库
      无侵入式 AI 弹窗
```

---

## 7. Git 提交图（`gitGraph`）：性能与图表专项演进

```mermaid
gitGraph
  commit id: "bench-harness"
  branch perf-idle
  checkout perf-idle
  commit id: "iosurface-caret-layer"
  commit id: "cpu-0pct-idle"
  checkout main
  merge perf-idle tag: "idle-0%"
  branch sidebar-polish
  checkout sidebar-polish
  commit id: "root-home-row"
  commit id: "flat-scroll-fix"
  checkout main
  merge sidebar-polish
  branch mermaid-16
  checkout mermaid-16
  commit id: "sankey-xy-quadrant"
  commit id: "timeline-kanban-radar-packet"
  checkout main
  merge mermaid-16 tag: "16-diagrams"
```

---

## 8. 甘特图（`gantt`）：今日专项攻克排期记录

```mermaid
gantt
  title Plinth 性能基线与图表扩展记录
  dateFormat YYYY-MM-DD
  section 黑盒性能对比
  搭建 ScreenCaptureKit 探针 :done, p1, 2026-12-03, 1d
  完成 Plinth vs Typora 36 轮压测 :done, p2, after p1, 1d
  硬件 CALayer 光标静置降到 0% :done, p3, after p2, 1d
  section 侧栏打磨
  根目录主页行与百叶窗图标 :done, s1, 2026-12-03, 1d
  修复平铺列表点击滚动回跳 :done, s2, after s1, 1d
  section 图表能力扩展
  新增 7 种 Mermaid 原生图表 :done, m1, 2026-12-03, 1d
```

---

## 9. 饼图（`pie`）：Typora 1.14.18 打开 1 MB 文档内存构成（实测中位数）

```mermaid
pie showData
  title Typora 1.14.18 1 MB 文档物理内存构成 (MB)
  "WebKit Helper 进程" : 547
  "Typora 主进程" : 45
```

---

## 10. 桑基图（`sankey-beta`）：1 MB 文档下三款应用物理内存流向对比（MB）

```mermaid
sankey-beta
1 MB 实测样本,Plinth (release),68
1 MB 实测样本,Typora 1.14.18,592
1 MB 实测样本,Typora 2.0-beta2,552.6
Plinth (release),Plinth 单进程,68
Typora 1.14.18,Typora 1 主进程,45
Typora 1.14.18,Typora 1 WebKit Helpers,547
Typora 2.0-beta2,Typora 2 主进程,92
Typora 2.0-beta2,Typora 2 WebKit Helpers,460.6
```

---

## 11. XY 图表（`xychart-beta`）：不同文档体积的物理内存占用对比（MB）

```mermaid
xychart-beta
  title "不同文档体积下总物理内存占用对比（越低越好）"
  x-axis ["10 KB", "200 KB", "1 MB"]
  y-axis "物理内存 (MB)" 0 --> 620
  bar "Plinth (release)" [51, 53, 68]
  bar "Typora 1.14.18" [263, 316, 594]
  bar "Typora 2.0-beta2" [420.5, 386.4, 551.6]
```

---

## 12. 四象限图（`quadrantChart`）：剩余 Mermaid 图种扩展优先级矩阵

```mermaid
quadrantChart
  title Mermaid 图表扩展优先级评估
  x-axis 开发复杂度低 --> 开发复杂度高
  y-axis 写作使用频率低 --> 写作使用频率高
  quadrant-1 重点攻克
  quadrant-2 优先落地
  quadrant-3 暂缓排期
  quadrant-4 谨慎评估
  xychart-beta: [0.28, 0.90]
  timeline: [0.22, 0.82]
  quadrantChart: [0.18, 0.78]
  kanban: [0.25, 0.74]
  sankey-beta: [0.62, 0.72]
  radar-beta: [0.35, 0.60]
  packet-beta: [0.32, 0.44]
  treemap-beta: [0.68, 0.42]
  C4Context: [0.88, 0.55]
  requirementDiagram: [0.75, 0.22]
```

---

## 13. 时间轴（`timeline`）：Plinth 原生图表与架构演进

```mermaid
timeline
  title Plinth 图表与渲染体系演进
  section 基础 9 图
  第一批核心图 : flowchart 流程图 : sequenceDiagram 时序图 : pie 饼图 : stateDiagram 状态图
  第二批工程图 : classDiagram 类图 : erDiagram 实体关系图 : mindmap 思维导图 : gitGraph / gantt
  section 今日专项扩展
  新增 7 种图 : sankey-beta 桑基图 : xychart-beta 柱折图 : quadrantChart 四象限 : timeline 时间轴
  收尾补齐 : kanban 看板 : radar-beta 雷达图 : packet-beta 报文结构图
```

---

## 14. 看板图（`kanban`）：当前专项交付状态

```mermaid
kanban
  backlog[待后续评估]
    t1[treemap-beta 矩形树图]
    t2[block-beta 块状网格图]
    t3[大文件打字延迟与重元素压测]
  in_progress[持续打磨]
    t4[桌面端实景视觉走查]
    t5[更多主题与截图回归]
  done[今日已完成]
    t6[Plinth vs Typora 黑盒对比]
    t7[CALayer 硬件光标 0% 静置 CPU]
    t8[侧栏根目录主页行与百叶窗图标]
    t9[16 种 Mermaid 图表全量原生支持]
```

---

## 15. 雷达图（`radar-beta`）：1 MB 文档综合性能归一化评估（100 分制）

```mermaid
radar-beta
  title 1 MB Markdown 实测综合对比（越高越好）
  axis open["首帧启动"], mem["内存克制"], fps["滚动帧率"], cpu["低 CPU 开销"], huge["5 MB 完整性"]
  curve plinth["Plinth (release)"]{96, 98, 95, 96, 98}
  curve typora1["Typora 1.14.18"]{58, 35, 78, 72, 30}
  curve typora2["Typora 2.0-beta2"]{42, 38, 25, 35, 25}
  min 0
  max 100
  ticks 5
```

---

## 16. 数据包结构图（`packet-beta`）：标准 TCP 报文首部（RFC 9293）

```mermaid
packet-beta
  title TCP 报文首部 (RFC 9293)
  0-15: "Source Port (源端口)"
  16-31: "Destination Port (目的端口)"
  32-63: "Sequence Number (序列号)"
  64-95: "Acknowledgment Number (确认号)"
  96-99: "Offset"
  100-103: "Rsrv"
  104: "C"
  105: "E"
  106: "U"
  107: "A"
  108: "P"
  109: "R"
  110: "S"
  111: "F"
  112-127: "Window Size (窗口大小)"
  128-143: "Checksum (校验和)"
  144-159: "Urgent Pointer (紧急指针)"
```

## 17. C4 系统上下文图（`C4Context`）

```mermaid
C4Context
  title Plinth 本地优先架构上下文
  Person(writer, "写作者", "使用 Plinth 编辑本地 Markdown 笔记")
  System(plinth, "Plinth", "纯 Rust 原生实时排版编辑器")
  System_Ext(fs, "本地文件系统", "纯文本 .md 与 .base 文件")
  Rel(writer, plinth, "输入与排版")
  Rel(plinth, fs, "原子读写")
```
