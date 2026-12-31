# Mermaid 图表变体

与 [18 份基础图例](mermaid-all-diagrams.md) 按编号对应，每种再列两例。每段围栏可单独复制到编辑器。

## 01B · 流程图 · 先连线后声明子图

```mermaid
flowchart TD
  Start[开始] --> Cache
  subgraph Cache[缓存层]
    direction RL
    A[磁盘] --> B[内存]
  end
  Cache --> End[结束]
```

## 01C · 流程图 · 两组反向与跨组连线

```mermaid
flowchart LR
  subgraph Left[写入]
    direction TB
    A[输入] --> B[保存]
  end
  subgraph Right[读取]
    direction BT
    C[解析] --> D[呈现]
  end
  Left -->|传递| Right
  B -.-> C
```

## 02B · 状态图 · 起点与终点

```mermaid
stateDiagram-v2
  [*] --> Draft
  Draft --> Done : 提交
  Done --> [*]
```

## 02C · 状态图 · 复合状态

```mermaid
stateDiagram-v2
  [*] --> Editing
  state Editing {
    [*] --> Typing
    Typing --> Saved : 保存
    Saved --> Typing : 修改
  }
  Editing --> [*]
```

## 03B · 时序图 · 人物与回应

```mermaid
sequenceDiagram
  actor A as 作者
  participant B as 编辑器
  A->>B: 请求保存
  B-->>A: 已写入
```

## 03C · 时序图 · 分支和旁注

```mermaid
sequenceDiagram
  participant A
  participant B
  Note over A,B: 同步
  alt 已连接
    A->>B: 写入
    B-->>A: 成功
  else 离线
    A->>A: 暂存
  end
```

## 04B · 类图 · 继承与方法

```mermaid
classDiagram
  Document <|-- Markdown
  Document : +String title
  Markdown : +render()
```

## 04C · 类图 · 命名空间与组合

```mermaid
classDiagram
  direction LR
  namespace Library {
    class Folder
    class Note
  }
  Folder "1" *-- "*" Note : contains
  Note --> Tag
```

## 05B · 实体关系图 · 键和字段

```mermaid
erDiagram
  NOTE {
    int id PK
    string title
  }
  NOTE ||--o{ TAG : has
```

## 05C · 实体关系图 · 多对多

```mermaid
erDiagram
  AUTHOR }o--o{ NOTE : writes
  NOTE ||..o{ VERSION : saves
  AUTHOR ||--|| PROFILE : owns
```

## 06B · 思维导图 · 根与叶子

```mermaid
mindmap
  root((书))
    序言
    正文
    附录
```

## 06C · 思维导图 · 多层分支

```mermaid
mindmap
  root[写作]
    A(草稿)
      段落
      标题
    B[定稿]
      校对
        标点
        数字
```

## 07B · Git提交图 · 线性与标签

```mermaid
gitGraph
  commit id: "start"
  commit id: "draft"
  commit id: "ship" tag: "v1"
```

## 07C · Git提交图 · 交叉提交与合并

```mermaid
gitGraph
  commit
  branch edit
  checkout edit
  commit id: "new"
  checkout main
  commit id: "old"
  merge edit
```

## 08B · 甘特图 · 串行任务

```mermaid
gantt
  dateFormat YYYY-MM-DD
  起草 :a, 2026-03-01, 2d
  校对 :b, after a, 1d
```

## 08C · 甘特图 · 并行与里程碑

```mermaid
gantt
  dateFormat YYYY-MM-DD
  section 文案
  审阅 :crit, a, 2026-03-01, 3d
  发布 :milestone, m, after a, 0d
  section 美术
  制图 :active, b, 2026-03-02, 2d
```

## 09B · 饼图 · 三个等分

```mermaid
pie
  "甲" : 1
  "乙" : 1
  "丙" : 1
```

## 09C · 饼图 · 小数与小扇区

```mermaid
pie showData
  title 工时分配
  "写作" : 84.5
  "校对" : 14
  "整理" : 1.5
```

## 10B · 桑基图 · 一分为二

```mermaid
sankey-beta
草稿,保留,8
草稿,删除,2
```

## 10C · 桑基图 · 先合并再分流

```mermaid
sankey-beta
A,C,3
B,C,2
C,D,1.5
C,E,3.5
```

## 11B · XY图 · 折线与负值

```mermaid
xychart-beta
  x-axis [A, B, C, D]
  y-axis -5 --> 10
  line [-2, 0, 6, 4]
```

## 11C · XY图 · 柱线混排

```mermaid
xychart-beta
  title "每周页数"
  x-axis [Mon, Tue, Wed]
  y-axis "页" 0 --> 12
  bar [4, 9, 6]
  line [3, 7, 10]
```

## 12B · 四象限图 · 四个象限

```mermaid
quadrantChart
  x-axis Low --> High
  y-axis Low --> High
  A: [0.2, 0.2]
  B: [0.8, 0.2]
  C: [0.8, 0.8]
  D: [0.2, 0.8]
```

## 12C · 四象限图 · 轴线与边界

```mermaid
quadrantChart
  title 任务
  x-axis 慢 --> 快
  y-axis 低 --> 高
  Center: [0.5, 0.5]
  Left: [0.08, 0.9]
  Right: [0.92, 0.1]
```

## 13B · 时间轴 · 单事件

```mermaid
timeline
  2024 : 开始
  2025 : 测试
  2026 : 发布
```

## 13C · 时间轴 · 分段多事件

```mermaid
timeline
  title 展览
  section 准备
    三月 : 邀请 : 选稿
    四月 : 布展
  section 开放
    五月 : 开幕 : 导览
```

## 14B · 看板图 · 两列

```mermaid
kanban
  todo[待办]
    a[准备素材]
  done[完成]
    b[校对]
```

## 14C · 看板图 · 空列与长卡片

```mermaid
kanban
  todo[待确认]
  doing[进行中]
    a[在两个独立窗口里检查中英文混排效果]
    b[校色]
  done[完成]
    c[建立文档]
```

## 15B · 雷达图 · 三轴单曲线

```mermaid
radar-beta
  axis a["质量"], b["效率"], c["成本"]
  curve one["样本"]{4, 2, 3}
  min 0
  max 5
```

## 15C · 雷达图 · 四轴双曲线

```mermaid
radar-beta
  axis a["A"], b["B"], c["C"], d["D"]
  curve s["夏季"]{6, 2, 7, 4}
  curve w["冬季"]{1, 7, 4, 9}
  min 0
  max 10
  ticks 5
```

## 16B · 数据包结构图 · 单行字段

```mermaid
packet-beta
  0-7: "Type"
  8-15: "Flags"
  16-31: "Length"
```

## 16C · 数据包结构图 · 跨行与单比特

```mermaid
packet-beta
  0: "A"
  1-3: "Tag"
  4-39: "Message"
  40-63: "Footer"
```

## 17B · C4上下文图 · 多人物与外部系统

```mermaid
C4Context
  title 多人协作
  Person(a, "作者", "写作")
  Person(b, "校对员", "审阅")
  System(n, "笔记库", "本地 Markdown")
  System_Ext(x, "备份", "异地副本")
  System_Ext(y, "导出", "静态网页")
  Rel(a, n, "撰写")
  Rel(b, n, "校对")
  Rel(n, x, "归档")
  Rel(n, y, "发布")
```

## 17C · C4上下文图 · 边界与长说明

```mermaid
C4Context
  title 内容流转
  Person(writer, "编辑", "负责整理并核对所有准备发布的长篇笔记")
  Enterprise_Boundary(team, "工作室") {
    System(notes, "笔记系统", "以本地文件保留草稿、历史修订和引用的附件")
    System(review, "审阅台", "逐条校验参考资料和图表")
  }
  System_Ext(outbox, "公共站点", "展示最终稿")
  Rel(writer, notes, "写入")
  Rel(notes, review, "提交")
  Rel(review, outbox, "发布", "HTTPS")
```

## 18B · 架构图 · 嵌套分组和连接点

```mermaid
architecture-beta
  group cluster(cloud)[集群]
  group data[存储] in cluster
  service a(disk)[主盘] in data
  service b(disk)[备份] in data
  junction fork in cluster
  service writer(server)[写入] in cluster
  align column a b
  writer:R --> L:fork
  fork:T --> L:a
  fork:B --> L:b
```

## 18C · 架构图 · 文字图标和自环

```mermaid
architecture
  service app("API")[接口]
  service cache(database)[缓存]
  align row app cache
  app:R -[查询]-> L:cache
  cache:T -[重试]-> T:cache
```
