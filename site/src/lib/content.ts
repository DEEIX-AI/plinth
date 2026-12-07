export type Locale = "zh-CN" | "en";

export const REPO_URL = "https://github.com/DEEIX-AI/plinth";
export const RELEASES_URL = "https://github.com/DEEIX-AI/plinth/releases/latest";
export const WINC_URLS: Record<Locale, string> = {
  "zh-CN": "https://winc.si/zh-cn/",
  en: "https://winc.si/",
};
export const CPUI_URL = "https://cpui.io/";

export const PLINTH_PALETTE = {
  frame: "#E9EBEF",
  sidebar: "#EFEFF2",
  editor: "#FBFBFC",
  card: "#FFFFFF",
  text: "#333333",
  textMuted: "#737373",
  textDim: "#A0A4AC",
  accent: "#4183C4",
  accentFill: "#3673B2",
  selection: "#CFE2F8",
  border: "rgba(51, 51, 51, 0.08)",
  hover: "rgba(51, 51, 51, 0.05)",
  modifiedDot: "#3673B2",
  gitAdd: "#16805F",
} as const;

export interface AiSpan {
  start: number;
  end: number;
  agent: string;
  model: string;
}

export interface VaultSection {
  id: string;
  heading: string;
  body: string;
  aiSpans?: AiSpan[];
}

export interface VaultNote {
  id: string;
  filename: string;
  folder: string;
  kind: "md" | "json";
  title: string;
  topic?: string;
  updatedAt: string;
  status: string;
  tags: string[];
  reviewed: boolean;
  callout?: {
    kind: string;
    body: string;
    linkLabel?: string;
    linkTargetId?: string;
  };
  sections: VaultSection[];
  bullets?: string[];
  wikiLinks: { label: string; targetId: string }[];
  mathFormula?: {
    equations: { num: string; den: string; prefix?: string; suffix?: string }[];
  };
  mermaidNodes?: { label: string; edge?: string }[];
  table?: { headers: string[]; rows: string[][] };
  jsonRaw?: string;
  jsonHomeLines?: { key: string; value: string; isString?: boolean }[];
  backlinks: { noteId: string; filename: string; excerpt: string }[];
}

export interface FolderDeck {
  name: string;
  count: number;
  previewTitle: string;
  previewExcerpt: string;
}

export type ShowcaseTabId =
  | "prose"
  | "math"
  | "code"
  | "cjk"
  | "source"
  | "focus"
  | "home"
  | "search-light"
  | "reference"
  | "csv";

export interface RealShowcaseTab {
  id: ShowcaseTabId;
  label: string;
  image: string;
  alt: string;
  specs: string;
}

export interface PerfBarItem {
  label: string;
  plinthValue: string;
  otherValue: string;
  plinthPct: number;
  otherPct: number;
}

export interface ShortcutItem {
  keys: string;
  label: string;
}

export interface FocusRowItem {
  title: string;
  description: string;
}

export interface TrustPillar {
  id: "local" | "oss" | "native";
  title: string;
  description: string;
}

export interface SiteContent {
  nav: {
    links: { label: string; href: string }[];
    langSwitchLabel: string;
    ctaLabel: string;
  };
  hero: {
    eyebrow: string;
    title: string;
    subtitle: string;
    originNote: {
      prefix: string;
      wincLabel: string;
      middle: string;
      cpuiLabel: string;
    };
    primaryCta: string;
    secondaryCta: string;
    simulatorHint: string;
  };
  simulatorUi: {
    workspaceTitle: string;
    homeLabel: string;
    newFileLabel: string;
    sortAscTip: string;
    sortDescTip: string;
    searchPlaceholder: string;
    titlesOnlyLabel: string;
    previewToggleTip: string;
    searchKeysHint: string;
    searchResultsHeader: string;
    searchEmpty: string;
    backTip: string;
    forwardTip: string;
    propertiesTitle: string;
    addPropertyLabel: string;
    propTopic: string;
    propStatus: string;
    propDate: string;
    propTags: string;
    propReviewed: string;
    fitWindowLabel: string;
    folderCountLabel: string;
    agentConnectorLabel: string;
    settingsTip: string;
    themeToggleTip: string;
    focusModeLabel: string;
    viewPreviewTip: string;
    viewSplitTip: string;
    viewSourceTip: string;
    cleanMdLabel: string;
    aiAttributionBadge: string;
    simulateAgentBtn: string;
    simulatedAgentHeading: string;
    simulatedAgentBody: string;
    humanSplitHint: string;
    resizeHandleHint: string;
    settingsModal: {
      title: string;
      navAppearance: string;
      navEditor: string;
      navShortcuts: string;
      navAgent: string;
      navAbout: string;
      appearanceThemeLabel: string;
      appearanceLight: string;
      appearanceDark: string;
      editorFocusLabel: string;
      editorFocusDesc: string;
      editorModeLabel: string;
      agentSkillTitle: string;
      agentSkillBadge: string;
      agentSkillDesc: string;
      agentSkillCmd: string;
      agentPromptTitle: string;
      agentPromptDesc: string;
      agentPromptText: string;
      agentCliTitle: string;
      agentCliDesc: string;
      agentCliInstallLabel: string;
      agentCliInstalledLabel: string;
      agentCliInstalledHint: string;
      agentCliExamples: string;
      agentAttrTitle: string;
      agentAttrEnabledLabel: string;
      agentAttrEnabledDesc: string;
      agentAttrHighlightsLabel: string;
      agentAttrHighlightsDesc: string;
      agentHookLabel: string;
      agentHookCmd: string;
      copyLabel: string;
      copiedLabel: string;
      aboutDesc: string;
      shortcuts: { keys: string; label: string }[];
    };
    folders: FolderDeck[];
    notes: VaultNote[];
  };
  realShowcase: {
    title: string;
    tabs: RealShowcaseTab[];
  };
  advantages: {
    title: string;
    subtitle: string;
    perfCardTitle: string;
    perfHeadline: string;
    perfBars: PerfBarItem[];
    plinthLegend: string;
    otherLegend: string;
    stackComparison: {
      plinthLabel: string;
      plinthChain: string[];
      otherLabel: string;
      otherChain: string[];
    };
    cpuiNote: {
      badge: string;
      title: string;
      linkLabel: string;
      prefix: string;
      wincLabel: string;
      middle: string;
      cpuiLabel: string;
      suffix: string;
    };
    perfFootnote: string;
    focusCardTitle: string;
    focusRows: FocusRowItem[];
    shortcuts: ShortcutItem[];
  };
  trust: {
    title: string;
    pillars: TrustPillar[];
    wincAttribution: {
      prefix: string;
      linkLabel: string;
      suffix: string;
    };
    cliCommand: string;
    copyLabel: string;
    copiedLabel: string;
    downloadLabel: string;
    footer: {
      copyright: string;
      basedOnLabel: string;
      links: { label: string; href: string }[];
    };
  };
}

export const SITE_CONTENT: Record<Locale, SiteContent> = {
  "zh-CN": {
    nav: {
      links: [
        { label: "实机演示", href: "#showcase" },
        { label: "原生与专注", href: "#focus" },
        { label: "本地与开源", href: "#trust" },
      ],
      langSwitchLabel: "EN",
      ctaLabel: "下载",
    },
    hero: {
      eyebrow: "本地优先 · Markdown 写作工作区",
      title: "原生、安静的\nMarkdown 写作。",
      subtitle: "Rust 原生渲染，所见即所得，笔记始终是本地 .md。",
      originNote: {
        prefix: "基于",
        wincLabel: "Winc",
        middle: "二次开发 · 界面范式源自",
        cpuiLabel: "cpui.io",
      },
      primaryCta: "下载 Plinth",
      secondaryCta: "GitHub",
      simulatorHint: "直接浏览「声音与声学工作台」中文示例工作区：点击文件夹或笔记体验实时排版、LaTeX、Mermaid、JSON 结构图与 CSV 表格；按 ⌘P 搜索或 ⌘, 打开设置。",
    },
    simulatorUi: {
      workspaceTitle: "Plinth 工作区",
      homeLabel: "主页",
      newFileLabel: "新建文件",
      sortAscTip: "按名称升序",
      sortDescTip: "按名称降序",
      searchPlaceholder: "搜索笔记标题或正文…",
      titlesOnlyLabel: "仅搜索标题",
      previewToggleTip: "切换右侧预览",
      searchKeysHint: "↑ ↓ 选择　　↵ 打开　　Esc 关闭",
      searchResultsHeader: "搜索结果",
      searchEmpty: "没有符合条件的笔记",
      backTip: "后退",
      forwardTip: "前进",
      propertiesTitle: "属性",
      addPropertyLabel: "+ 添加属性",
      propTopic: "topic",
      propStatus: "status",
      propDate: "date",
      propTags: "tags",
      propReviewed: "reviewed",
      fitWindowLabel: "适应窗口",
      folderCountLabel: "{n} 项",
      agentConnectorLabel: "连接 Agent",
      settingsTip: "设置 (⌘,)",
      themeToggleTip: "切换深浅外观",
      focusModeLabel: "专注",
      viewPreviewTip: "实时排版预览",
      viewSplitTip: "源码 / 预览分栏",
      viewSourceTip: "纯净 .md 源码",
      cleanMdLabel: "0 尾注 · 100% 纯净 .md",
      aiAttributionBadge: "AI 归属已追踪",
      simulateAgentBtn: "运行 plinth-cli write",
      simulatedAgentHeading: "Codex CLI 实时补充",
      simulatedAgentBody:
        "这段文字由外部 Codex Agent 通过 plinth-cli write --expect-rev 写入：正文 .md 依然干净无注释，区间与模型信息仅落盘于 .plinth/attribution/。",
      humanSplitHint: "试着把光标点进高亮段落里敲几个字——新输入内容会即时退回人类归属。",
      resizeHandleHint: "拖动窗口两侧或底边调整尺寸，双击手柄复位",
      settingsModal: {
        title: "设置",
        navAppearance: "外观",
        navEditor: "编辑器",
        navShortcuts: "快捷键",
        navAgent: "连接 Agent",
        navAbout: "关于",
        appearanceThemeLabel: "界面外观",
        appearanceLight: "浅色",
        appearanceDark: "深色",
        editorFocusLabel: "专注模式",
        editorFocusDesc: "只高亮当前正在编辑的段落，淡化上下文干扰",
        editorModeLabel: "默认视图模式",
        agentSkillTitle: "安装 Skill",
        agentSkillBadge: "推荐",
        agentSkillDesc: "把这行粘贴给你的 Agent，它会自动装好 Plinth Skill 并学会用 CLI 读写笔记。",
        agentSkillCmd: "npx skills add DEEIX-AI/plinth",
        agentPromptTitle: "让 Agent 自己配置",
        agentPromptDesc: "或者把下面这句话复制发给 Claude Code / Codex / Cursor。",
        agentPromptText:
          "Install the Plinth skill and CLI by following https://github.com/DEEIX-AI/plinth/blob/main/docs/AGENT_INSTALL.md",
        agentCliTitle: "CLI (plinth-cli)",
        agentCliDesc: "Skill 配套的命令行工具：支持 ls、read、write（乐观锁）与工作区归属同步。",
        agentCliInstallLabel: "安装命令行工具",
        agentCliInstalledLabel: "已安装",
        agentCliInstalledHint: "已软链到 ~/.local/bin/plinth-cli，无需管理员密码",
        agentCliExamples:
          "plinth-cli ls\nplinth-cli read notes/Agent Collaboration.md --json\nplinth-cli guide",
        agentAttrTitle: "AI 内容归属与 Hooks",
        agentAttrEnabledLabel: "AI 内容归属追踪",
        agentAttrEnabledDesc: "把 AI 区间记录到工作区 .plinth/attribution/，不污染 .md 正文",
        agentAttrHighlightsLabel: "显示 AI 归属标记",
        agentAttrHighlightsDesc: "在实时预览与源码视图中柔和高亮 AI 段落，手改即转回人类",
        agentHookLabel: "Claude / Codex / Cursor Hook",
        agentHookCmd: "plinth-cli attr hook --workspace . --harness claude --event post --json",
        copyLabel: "复制",
        copiedLabel: "已复制",
        aboutDesc: "Plinth — Rust 原生绘制 · CPUI · Apache-2.0 开源（本地模拟器预览，非完整桌面进程）",
        shortcuts: [
          { keys: "⌘P", label: "快速检索" },
          { keys: "⌘,", label: "打开设置 / 连接 Agent" },
          { keys: "⌘B", label: "收起 / 展开侧栏" },
          { keys: "⌘/", label: "切换源码 / 实时排版" },
        ],
      },
      folders: [
        {
          name: "Architecture",
          count: 3,
          previewTitle: "Text Layout Engine",
          previewExcerpt: "增量块级排版让大体积 Markdown 文档在实时编辑、表格、公式与图表下依然流畅。",
        },
        {
          name: "Essays",
          count: 3,
          previewTitle: "Latency Budgets",
          previewExcerpt: "每一次敲击都以单帧时间预算为目标，让长文档书写轻快从容。",
        },
        {
          name: "Reading",
          count: 3,
          previewTitle: "A Pattern Language",
          previewExcerpt: "将建筑学中经久不衰的结构模式应用到软件工艺与写作工具设计。",
        },
        {
          name: "Research",
          count: 3,
          previewTitle: "Compartmental ODEs",
          previewExcerpt: "比较 SIR、SEIR 与分年龄结构传染病动力学模型的传播特征。",
        },
      ],
      notes: [
        {
          id: "agent-collab",
          filename: "Agent Collaboration.md",
          folder: "",
          kind: "md",
          title: "Agent Collaboration",
          topic: "Agent + Writing",
          updatedAt: "2026-12-02",
          status: "Active",
          tags: ["plinth-cli", "Attribution"],
          reviewed: true,
          callout: {
            kind: "TIP",
            body: "外部 CLI 与粘贴带来的 AI 区间只保存在 .plinth/attribution/，不向 .md 写任何尾注；在下方蓝色高亮段落中敲字即可实时拆分。查看 ",
            linkLabel: "Evergreen Writing Core",
            linkTargetId: "evergreen-core",
          },
          sections: [
            {
              id: "human-lead",
              heading: "人类起草的框架",
              body: "这篇笔记由你本地起草，所有结构与核心观点都保留在你自己的纯文本目录里，不依赖任何专有数据库。",
            },
            {
              id: "ai-draft",
              heading: "Claude Code 生成的补充段落",
              body: "当你通过 plinth-cli 或 Agent Hook 协作修订时，AI 生成的词句会带着柔和的高亮标识；一旦你在任意位置手动改写或插入文字，新敲入的字符会立刻转回人类归属。",
              aiSpans: [
                {
                  start: 0,
                  end: 78,
                  agent: "claude-code",
                  model: "claude-sonnet-4-5",
                },
              ],
            },
          ],
          wikiLinks: [{ label: "Evergreen Writing Core", targetId: "evergreen-core" }],
          backlinks: [],
        },
        {
          id: "reading-list",
          filename: "2026 Reading List.md",
          folder: "Reading",
          kind: "md",
          title: "2026 Reading List",
          topic: "Reading",
          updatedAt: "2026-11-24",
          status: "Active",
          tags: ["Books", "Craft"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "今年重点精读的排版、数据系统与建筑模式经典书籍清单：",
            },
          ],
          bullets: [
            "The Elements of Typographic Style",
            "Designing Data-Intensive Applications",
            "A Pattern Language",
          ],
          wikiLinks: [],
          backlinks: [],
        },
        {
          id: "field-notes",
          filename: "Field Notes Guide.md",
          folder: "",
          kind: "md",
          title: "Field Notes Guide",
          topic: "Workflow",
          updatedAt: "2026-11-26",
          status: "Published",
          tags: ["Guide", "Local-First"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "把调研日志、阅读摘录与架构草案一起放在普通本地文件夹中。",
            },
          ],
          bullets: [
            "使用 ⌘P 快速跳转到工作区中的任意笔记",
            "使用 [[WikiLinks]] 建立相关笔记双向关联",
            "无需离开桌面即可直接预览 JSON 与数据文件",
          ],
          wikiLinks: [{ label: "Evergreen Writing Core", targetId: "evergreen-core" }],
          backlinks: [],
        },
        {
          id: "sir-modeling",
          filename: "SIR Epidemic Modeling.md",
          folder: "",
          kind: "md",
          title: "SIR Epidemic Modeling",
          topic: "Epidemiology",
          updatedAt: "2026-11-20",
          status: "Reviewed",
          tags: ["Modeling", "ODE", "Public Health"],
          reviewed: true,
          callout: {
            kind: "Note",
            body: "均匀混合假设下的确定性仓室模型。另请参阅 ",
            linkLabel: "Evergreen Writing Core",
            linkTargetId: "evergreen-core",
          },
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Kermack 与 McKendrick 提出了经典的 SIR 模型，用三个耦合仓室解释传染病暴发阈值：易感者 (S)、感染者 (I) 与康复者 (R)。当基本再生数 R₀ = β / γ 大于 1 时，疫情持续扩散直到达到群体免疫阈值 H。",
            },
          ],
          mathFormula: {
            equations: [
              { prefix: "", num: "dS", den: "dt", suffix: " = −" },
              { prefix: "", num: "βSI", den: "N", suffix: "," },
              { prefix: "   ", num: "dI", den: "dt", suffix: " = " },
              { prefix: "", num: "βSI", den: "N", suffix: " − γI," },
              { prefix: "   H = 1 − ", num: "1", den: "R₀", suffix: "" },
            ],
          },
          mermaidNodes: [
            { label: "Susceptible (S)", edge: "βSI/N" },
            { label: "Infectious (I)", edge: "γI" },
            { label: "Recovered (R)" },
          ],
          table: {
            headers: ["Pathogen", "R₀ Range", "Herd Immunity H", "Mean Infectious Period"],
            rows: [
              ["Seasonal Influenza", "1.3 – 1.8", "23% – 44%", "3 – 5 days"],
              ["SARS-CoV-2 (Original)", "2.5 – 3.5", "60% – 71%", "5 – 8 days"],
              ["Measles", "12 – 18", "92% – 94%", "7 – 9 days"],
            ],
          },
          wikiLinks: [{ label: "Evergreen Writing Core", targetId: "evergreen-core" }],
          backlinks: [
            {
              noteId: "evergreen-core",
              filename: "Architecture/Evergreen Writing Core.md",
              excerpt: "Related: SIR Epidemic Modeling.",
            },
          ],
        },
        {
          id: "workspace-config",
          filename: "workspace-config.json",
          folder: "",
          kind: "json",
          title: "workspace-config.json",
          updatedAt: "2026-12-01",
          status: "JSON",
          tags: ["Config"],
          reviewed: true,
          sections: [],
          wikiLinks: [],
          backlinks: [],
          jsonHomeLines: [
            { key: "app", value: '"Plinth"', isString: true },
            { key: "engine", value: "{4}" },
            { key: "writing", value: "{3}" },
            { key: "previews", value: "[6]" },
          ],
          jsonRaw: `{
  "app": "Plinth",
  "engine": {
    "renderer": "Rust + CPU Rasterizer",
    "storage": "Plain .md files",
    "workspace": "Local folder"
  },
  "writing": {
    "liveFormat": true,
    "frontmatter": "YAML",
    "links": ["Markdown", "WikiLinks"]
  },
  "previews": [
    "Markdown",
    "LaTeX",
    "Mermaid",
    "PDF",
    "DOCX",
    "JSON Graph"
  ]
}`,
        },
        {
          id: "evergreen-core",
          filename: "Evergreen Writing Core.md",
          folder: "Architecture",
          kind: "md",
          title: "Evergreen Writing Core",
          topic: "Architecture",
          updatedAt: "2026-11-28",
          status: "Core",
          tags: ["Rust", "Local-First"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "保持编辑器快速、可预测，并始终扎根于磁盘上的纯文本 .md 文件。",
            },
            {
              id: "s2",
              heading: "核心原语",
              body: "单步原子撤销、增量块级排版、纯本地文件夹监听与零闪烁页面切换。",
            },
          ],
          bullets: [
            "磁盘上的纯正 .md 文件",
            "所见即所得实时排版编辑",
            "单步撤销与增量排版布局",
            "极速全文搜索与 [[WikiLinks]]",
          ],
          wikiLinks: [{ label: "SIR Epidemic Modeling", targetId: "sir-modeling" }],
          backlinks: [],
        },
        {
          id: "text-layout",
          filename: "Text Layout Engine.md",
          folder: "Architecture",
          kind: "md",
          title: "Text Layout Engine",
          topic: "Typeset",
          updatedAt: "2026-11-27",
          status: "Reviewed",
          tags: ["Typeset", "CJK"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "增量块级排版让大体积 Markdown 文档在实时编辑、表格、公式与图表下依然流畅。",
            },
          ],
          wikiLinks: [],
          backlinks: [],
        },
        {
          id: "latency-budgets",
          filename: "Latency Budgets.md",
          folder: "Essays",
          kind: "md",
          title: "Latency Budgets",
          topic: "Engineering",
          updatedAt: "2026-11-25",
          status: "Published",
          tags: ["Performance"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "每一次敲击都以单帧时间预算为目标，让长文档书写轻快从容。",
            },
          ],
          wikiLinks: [],
          backlinks: [],
        },
        {
          id: "pattern-language",
          filename: "A Pattern Language.md",
          folder: "Reading",
          kind: "md",
          title: "A Pattern Language",
          topic: "Notes",
          updatedAt: "2026-11-21",
          status: "Notes",
          tags: ["Architecture"],
          reviewed: false,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "将建筑学中经久不衰的结构模式应用到软件工艺与写作工具设计。",
            },
          ],
          wikiLinks: [],
          backlinks: [],
        },
        {
          id: "compartmental-odes",
          filename: "Compartmental ODEs.md",
          folder: "Research",
          kind: "md",
          title: "Compartmental ODEs",
          topic: "Epidemiology",
          updatedAt: "2026-11-19",
          status: "Draft",
          tags: ["ODE", "Math"],
          reviewed: false,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "比较 SIR、SEIR 与分年龄结构传染病动力学模型的传播阈值与峰值特征。",
            },
          ],
          wikiLinks: [{ label: "SIR Epidemic Modeling", targetId: "sir-modeling" }],
          backlinks: [],
        },
      ],
    },
    realShowcase: {
      title: "所见，即实机。",
      tabs: [
        {
          id: "prose",
          label: "简洁正文",
          image: "/screenshots/zh/prose.webp",
          alt: "Plinth 简洁 Markdown 正文排版：《泛音列、纯律与十二平均律》中文长文与复古声学图版插画",
          specs: "泛音列与律制 · 复古声学图版 · 引用块 · 内嵌 SVG 波谱",
        },
        {
          id: "math",
          label: "公式与图表",
          image: "/screenshots/zh/math.webp",
          alt: "Plinth 采样与量化中文笔记：YAML 属性面板、提示块、LaTeX 公式、Mermaid 信号链与 PCM 对比表格",
          specs: "YAML 属性 · 提示块 · LaTeX 公式 · Mermaid 信号链 · 对齐表格",
        },
        {
          id: "code",
          label: "代码与推导",
          image: "/screenshots/zh/code.webp",
          alt: "Plinth 用 Rust 实现零分配双二阶滤波器笔记：数学推导、行内代码与 Rust DSP 代码块",
          specs: "Rust DSP 语法高亮 · 行内代码 · Biquad 滤波器推导",
        },
        {
          id: "cjk",
          label: "中文排版",
          image: "/screenshots/zh/cjk.webp",
          alt: "Plinth 简体中文界面与房间三维驻波、Schroeder 频率声学治理长文的中英文混排",
          specs: "真粗体 · 中英文间距 · 标点挤压 · 房间模态公式与矢量频响图",
        },
        {
          id: "source",
          label: "源码模式",
          image: "/screenshots/zh/source.webp",
          alt: "Plinth 源码模式：收起侧栏后的纯白无干扰 Markdown 源码视图，展示中文 Rust DSP 笔记与行号高亮",
          specs: "⌘/ 切换源码 · 收起侧栏 · 行号与语法高亮 · 标准纯文本",
        },
        {
          id: "focus",
          label: "专注模式",
          image: "/screenshots/zh/focus.webp",
          alt: "Plinth 专注模式与打字机模式：收起侧栏，在《为什么大七和弦听起来松弛》长文中淡化前后段并居中高亮当前段",
          specs: "收起侧栏 · 专注模式淡化前后段 · 打字机居中 (F8 / F9)",
        },
        {
          id: "home",
          label: "纸页主页",
          image: "/screenshots/zh/home.webp",
          alt: "Plinth 主页视图：左侧展示「声音与声学工作台」目录树，主区以叠放纸页文件夹与卡片呈现声学、录音史、乐理与 DSP 笔记",
          specs: "真实本地文件夹 · 5:6 纸页卡片 · 叠放文件夹 · 历史导航",
        },
        {
          id: "search-light",
          label: "⌘P 检索",
          image: "/screenshots/zh/search-light.webp",
          alt: "Plinth 浅色外观下的 Cmd+P 全文快速检索弹窗：搜索「泛音」跨目录命中声学与乐理笔记并同步预览正文",
          specs: "⌘P 全文快搜 · Aa 仅搜标题 · 右侧实时正文预览",
        },
        {
          id: "reference",
          label: "JSON 结构图",
          image: "/screenshots/zh/reference.webp",
          alt: "Plinth 内置交互式 JSON 结构图预览：录音棚时钟、话放、合成器与监听路由树",
          specs: "可缩放折叠 JSON 节点图 · 录音棚信号路由 · 支持源码分栏对照",
        },
        {
          id: "csv",
          label: "原生表格",
          image: "/screenshots/zh/csv.webp",
          alt: "Plinth 内置本地 CSV 表格预览：31 段三分之一倍频程房间声学实测中文矩阵",
          specs: "31 段房间声学 CSV 矩阵 · XLSX · PDF · DOCX · SVG 同窗查阅",
        },
      ],
    },
    advantages: {
      title: "原生、轻快、专注",
      subtitle: "没有浏览器内核，只有纯粹的 Rust 桌面体验。",
      perfCardTitle: "性能与架构对比（模拟参考基线）",
      perfHeadline: "0 MB WebView",
      perfBars: [
        {
          label: "冷启动到首帧",
          plinthValue: "~119 ms",
          otherValue: "~1,200 ms",
          plinthPct: 12,
          otherPct: 96,
        },
        {
          label: "10 万行常驻内存",
          plinthValue: "~52 MB",
          otherValue: "~540 MB",
          plinthPct: 11,
          otherPct: 94,
        },
        {
          label: "105 KiB 输入延迟 (p50)",
          plinthValue: "~12 ms",
          otherValue: "~42 ms",
          plinthPct: 26,
          otherPct: 86,
        },
      ],
      plinthLegend: "Plinth (Rust · CPUI 渲染)",
      otherLegend: "典型 Electron 编辑器",
      stackComparison: {
        plinthLabel: "Plinth",
        plinthChain: ["Rope 缓冲区", "CPUI 声明式 UI", "CPU 光栅化", "IOSurface"],
        otherLabel: "Electron",
        otherChain: ["Chromium", "V8 + Node", "整页 DOM", "GPU 进程"],
      },
      cpuiNote: {
        badge: "CPUI",
        title: "CPU 渲染的声明式桌面界面层",
        linkLabel: "cpui.io",
        prefix: "基于 ",
        wincLabel: "Winc",
        middle: " 二次开发（Winc 亦将其界面范式抽象为 ",
        cpuiLabel: "cpui.io",
        suffix: "）：Flexbox 布局、局部脏区重绘与帧间像素缓存，零浏览器与 GPU 驱动开销。",
      },
      perfFootnote: "示例参考对比 · 仓库内置 cargo xtask bench 可在你的设备上实测复现",
      focusCardTitle: "专注写作",
      focusRows: [
        {
          title: "纸页目录",
          description: "真实文件夹即工作区，支持前进后退历史与 iCloud 徽标。",
        },
        {
          title: "专注与大纲",
          description: "专注模式淡化前后段落；左侧极简进度横线悬停展开目录。",
        },
        {
          title: "中文排版与 IME",
          description: "真粗体、中英文自动间距、标点挤压，输入法光标精准跟随。",
        },
        {
          title: "多格式内置预览",
          description: "图片、SVG、PDF、Word、表格与交互式 JSON 结构图同窗查阅。",
        },
      ],
      shortcuts: [
        { keys: "⌘P", label: "全文快搜" },
        { keys: "⌘B", label: "收起侧栏" },
        { keys: "⌘[ / ⌘]", label: "文件夹历史" },
        { keys: "⌘N", label: "新建笔记" },
        { keys: "⌘+", label: "缩放字号" },
      ],
    },
    trust: {
      title: "属于你自己的本地文件",
      pillars: [
        {
          id: "local",
          title: "纯本地 .md",
          description: "无账号、无专有数据库、无云端绑定。文件始终留在你自己的目录。",
        },
        {
          id: "oss",
          title: "Apache 2.0 开源",
          description: "Rust 2024 编写，源码完全公开可审计，最初基于 Winc 演进。",
        },
        {
          id: "native",
          title: "三端原生构建",
          description: "面向 macOS、Linux 与 Windows 提供原生桌面安装包与源码编译。",
        },
      ],
      wincAttribution: {
        prefix: "Rust 2024 编写，源码公开可审计；基于 ",
        linkLabel: "Winc",
        suffix: " 二次开发，完整保留原始许可与署名。",
      },
      cliCommand: "cargo run --release -- ~/Notes",
      copyLabel: "复制",
      copiedLabel: "已复制",
      downloadLabel: "下载最新版",
      footer: {
        copyright: "© 2026 Plinth · Apache License 2.0",
        basedOnLabel: "基于 Winc",
        links: [
          { label: "GitHub", href: REPO_URL },
          { label: "Releases", href: RELEASES_URL },
          { label: "cpui.io", href: CPUI_URL },
          { label: "License", href: `${REPO_URL}/blob/main/LICENSE` },
        ],
      },
    },
  },
  en: {
    nav: {
      links: [
        { label: "Captures", href: "#showcase" },
        { label: "Speed & Focus", href: "#focus" },
        { label: "Local & OSS", href: "#trust" },
      ],
      langSwitchLabel: "中文",
      ctaLabel: "Download",
    },
    hero: {
      eyebrow: "Local-First Markdown Workspace",
      title: "Fast, calm\nMarkdown writing.",
      subtitle: "Native Rust rendering. Live formatting. Plain .md on disk.",
      originNote: {
        prefix: "Built on",
        wincLabel: "Winc",
        middle: "· UI paradigm from",
        cpuiLabel: "cpui.io",
      },
      primaryCta: "Download Plinth",
      secondaryCta: "GitHub",
      simulatorHint: "Explore the live Sound & Acoustics Lab workspace—browse folders, edit formatted Markdown, LaTeX, Mermaid, JSON graphs & CSV sweeps, press ⌘P / ⌘,, or drag edges to resize.",
    },
    simulatorUi: {
      workspaceTitle: "Plinth Workspace",
      homeLabel: "Home",
      newFileLabel: "New file",
      sortAscTip: "Sort: A → Z",
      sortDescTip: "Sort: Z → A",
      searchPlaceholder: "Search note titles or content…",
      titlesOnlyLabel: "Titles only",
      previewToggleTip: "Toggle reading preview",
      searchKeysHint: "↑ ↓ Select　　↵ Open　　Esc Close",
      searchResultsHeader: "Search results",
      searchEmpty: "No matching notes",
      backTip: "Back",
      forwardTip: "Forward",
      propertiesTitle: "Properties",
      addPropertyLabel: "+ Add property",
      propTopic: "topic",
      propStatus: "status",
      propDate: "date",
      propTags: "tags",
      propReviewed: "reviewed",
      fitWindowLabel: "Fit to window",
      folderCountLabel: "{n} items",
      agentConnectorLabel: "Agent Connector",
      settingsTip: "Settings (⌘,)",
      themeToggleTip: "Toggle light / dark appearance",
      focusModeLabel: "Focus",
      viewPreviewTip: "Live formatted preview",
      viewSplitTip: "Split source & preview",
      viewSourceTip: "Clean .md source",
      cleanMdLabel: "0 annotations · 100% plain .md",
      aiAttributionBadge: "AI Attribution tracked",
      simulateAgentBtn: "Run plinth-cli write",
      simulatedAgentHeading: "Codex CLI Live Addition",
      simulatedAgentBody:
        "Written by an external Codex agent via plinth-cli write --expect-rev: the .md file stays completely plain while provenance lives in .plinth/attribution/.",
      humanSplitHint: "Click inside the highlighted paragraph and type—your own edits immediately split back to human authorship.",
      resizeHandleHint: "Drag side or bottom handles to resize · double-click to reset",
      settingsModal: {
        title: "Settings",
        navAppearance: "Appearance",
        navEditor: "Editor",
        navShortcuts: "Shortcuts",
        navAgent: "Agent Connector",
        navAbout: "About",
        appearanceThemeLabel: "Theme",
        appearanceLight: "Light",
        appearanceDark: "Dark",
        editorFocusLabel: "Focus Mode",
        editorFocusDesc: "Keep the active paragraph crisp while gently dimming surrounding prose",
        editorModeLabel: "Default View",
        agentSkillTitle: "Install the skill",
        agentSkillBadge: "Recommended",
        agentSkillDesc: "Paste this line to your agent. It installs itself and learns how to use Plinth.",
        agentSkillCmd: "npx skills add DEEIX-AI/plinth",
        agentPromptTitle: "Let your agent set it up",
        agentPromptDesc: "Or copy this instruction to Claude Code, Codex, or Cursor.",
        agentPromptText:
          "Install the Plinth skill and CLI by following https://github.com/DEEIX-AI/plinth/blob/main/docs/AGENT_INSTALL.md",
        agentCliTitle: "CLI (plinth-cli)",
        agentCliDesc: "The command the skill uses: list, read, write with optimistic locking, and sync attribution.",
        agentCliInstallLabel: "Install Command",
        agentCliInstalledLabel: "Installed",
        agentCliInstalledHint: "Linked to ~/.local/bin/plinth-cli, no password needed",
        agentCliExamples:
          "plinth-cli ls\nplinth-cli read \"Agent Collaboration.md\" --json\nplinth-cli guide",
        agentAttrTitle: "AI Attribution & Hooks",
        agentAttrEnabledLabel: "AI Content Attribution",
        agentAttrEnabledDesc: "Store AI spans in .plinth/attribution/ without modifying plain .md files",
        agentAttrHighlightsLabel: "Show AI Highlights",
        agentAttrHighlightsDesc: "Tint AI-authored spans in preview & source; manual typing splits spans immediately",
        agentHookLabel: "Claude / Codex / Cursor Hook",
        agentHookCmd: "plinth-cli attr hook --workspace . --harness claude --event post --json",
        copyLabel: "Copy",
        copiedLabel: "Copied",
        aboutDesc: "Plinth — Native Rust · CPUI · Apache-2.0 (interactive web simulator preview)",
        shortcuts: [
          { keys: "⌘P", label: "Quick Search" },
          { keys: "⌘,", label: "Settings / Agent Connector" },
          { keys: "⌘B", label: "Toggle Sidebar" },
          { keys: "⌘/", label: "Switch Source / Live View" },
        ],
      },
      folders: [
        {
          name: "Architecture",
          count: 3,
          previewTitle: "Text Layout Engine",
          previewExcerpt: "Incremental block layout keeps large Markdown files smooth across live edits, tables, math, and diagrams.",
        },
        {
          name: "Essays",
          count: 3,
          previewTitle: "Latency Budgets",
          previewExcerpt: "Every keystroke targets a single-frame budget so large documents feel effortless.",
        },
        {
          name: "Reading",
          count: 3,
          previewTitle: "A Pattern Language",
          previewExcerpt: "Timeless structural patterns from architecture applied to software craft.",
        },
        {
          name: "Research",
          count: 3,
          previewTitle: "Compartmental ODEs",
          previewExcerpt: "Comparing SIR, SEIR, and age-structured transmission models.",
        },
      ],
      notes: [
        {
          id: "agent-collab",
          filename: "Agent Collaboration.md",
          folder: "",
          kind: "md",
          title: "Agent Collaboration",
          topic: "Agent + Writing",
          updatedAt: "2026-12-02",
          status: "Active",
          tags: ["plinth-cli", "Attribution"],
          reviewed: true,
          callout: {
            kind: "TIP",
            body: "AI spans from CLI or paste are stored in .plinth/attribution/ while keeping your .md file 100% plain. Type anywhere inside the tinted paragraph below to split it back to human authorship. See ",
            linkLabel: "Evergreen Writing Core",
            linkTargetId: "evergreen-core",
          },
          sections: [
            {
              id: "human-lead",
              heading: "Human-authored structure",
              body: "This note starts on your local disk as plain Markdown. Your outline, thoughts, and voice stay inside an ordinary folder with zero database lock-in.",
            },
            {
              id: "ai-draft",
              heading: "Drafted via Claude Code",
              body: "When an external agent drafts or edits through plinth-cli or hooks, only its contributed words receive a subtle tint; the moment you type inside that paragraph, your new keystrokes immediately turn back into normal human prose.",
              aiSpans: [
                {
                  start: 0,
                  end: 232,
                  agent: "claude-code",
                  model: "claude-sonnet-4-5",
                },
              ],
            },
          ],
          wikiLinks: [{ label: "Evergreen Writing Core", targetId: "evergreen-core" }],
          backlinks: [],
        },
        {
          id: "reading-list",
          filename: "2026 Reading List.md",
          folder: "Reading",
          kind: "md",
          title: "2026 Reading List",
          topic: "Reading",
          updatedAt: "2026-11-24",
          status: "Active",
          tags: ["Books", "Craft"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Core books on typography, systems, and structural craft:",
            },
          ],
          bullets: [
            "The Elements of Typographic Style",
            "Designing Data-Intensive Applications",
            "A Pattern Language",
          ],
          wikiLinks: [],
          backlinks: [],
        },
        {
          id: "field-notes",
          filename: "Field Notes Guide.md",
          folder: "",
          kind: "md",
          title: "Field Notes Guide",
          topic: "Workflow",
          updatedAt: "2026-11-26",
          status: "Published",
          tags: ["Guide", "Local-First"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Keep research logs, reading takeaways, and architecture drafts side by side in ordinary folders.",
            },
          ],
          bullets: [
            "Use ⌘P to jump across every note",
            "Link related ideas with [[WikiLinks]]",
            "Preview data files without leaving your desk",
          ],
          wikiLinks: [{ label: "Evergreen Writing Core", targetId: "evergreen-core" }],
          backlinks: [],
        },
        {
          id: "sir-modeling",
          filename: "SIR Epidemic Modeling.md",
          folder: "",
          kind: "md",
          title: "SIR Epidemic Modeling",
          topic: "Epidemiology",
          updatedAt: "2026-11-20",
          status: "Reviewed",
          tags: ["Modeling", "ODE", "Public Health"],
          reviewed: true,
          callout: {
            kind: "Note",
            body: "Deterministic compartmental model under homogeneous mixing. See also ",
            linkLabel: "Evergreen Writing Core",
            linkTargetId: "evergreen-core",
          },
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Kermack and McKendrick formulated the classic SIR model to explain epidemic thresholds using three coupled compartments: Susceptible (S), Infectious (I), and Recovered (R). When the basic reproduction number R₀ = β/γ exceeds 1, an outbreak grows until herd immunity H is reached.",
            },
          ],
          mathFormula: {
            equations: [
              { prefix: "", num: "dS", den: "dt", suffix: " = −" },
              { prefix: "", num: "βSI", den: "N", suffix: "," },
              { prefix: "   ", num: "dI", den: "dt", suffix: " = " },
              { prefix: "", num: "βSI", den: "N", suffix: " − γI," },
              { prefix: "   H = 1 − ", num: "1", den: "R₀", suffix: "" },
            ],
          },
          mermaidNodes: [
            { label: "Susceptible (S)", edge: "βSI/N" },
            { label: "Infectious (I)", edge: "γI" },
            { label: "Recovered (R)" },
          ],
          table: {
            headers: ["Pathogen", "R₀ Range", "Herd Immunity H", "Mean Infectious Period"],
            rows: [
              ["Seasonal Influenza", "1.3 – 1.8", "23% – 44%", "3 – 5 days"],
              ["SARS-CoV-2 (Original)", "2.5 – 3.5", "60% – 71%", "5 – 8 days"],
              ["Measles", "12 – 18", "92% – 94%", "7 – 9 days"],
            ],
          },
          wikiLinks: [{ label: "Evergreen Writing Core", targetId: "evergreen-core" }],
          backlinks: [
            {
              noteId: "evergreen-core",
              filename: "Architecture/Evergreen Writing Core.md",
              excerpt: "Related: SIR Epidemic Modeling.",
            },
          ],
        },
        {
          id: "workspace-config",
          filename: "workspace-config.json",
          folder: "",
          kind: "json",
          title: "workspace-config.json",
          updatedAt: "2026-12-01",
          status: "JSON",
          tags: ["Config"],
          reviewed: true,
          sections: [],
          wikiLinks: [],
          backlinks: [],
          jsonHomeLines: [
            { key: "app", value: '"Plinth"', isString: true },
            { key: "engine", value: "{4}" },
            { key: "writing", value: "{3}" },
            { key: "previews", value: "[6]" },
          ],
          jsonRaw: `{
  "app": "Plinth",
  "engine": {
    "renderer": "Rust + CPU Rasterizer",
    "storage": "Plain .md files",
    "workspace": "Local folder"
  },
  "writing": {
    "liveFormat": true,
    "frontmatter": "YAML",
    "links": ["Markdown", "WikiLinks"]
  },
  "previews": [
    "Markdown",
    "LaTeX",
    "Mermaid",
    "PDF",
    "DOCX",
    "JSON Graph"
  ]
}`,
        },
        {
          id: "evergreen-core",
          filename: "Evergreen Writing Core.md",
          folder: "Architecture",
          kind: "md",
          title: "Evergreen Writing Core",
          topic: "Architecture",
          updatedAt: "2026-11-28",
          status: "Core",
          tags: ["Rust", "Local-First"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Keep the editor fast, predictable, and grounded in plain .md files on disk.",
            },
            {
              id: "s2",
              heading: "Core Primitives",
              body: "Plain .md files on disk, live-formatted WYSIWYG editing, single-step undo, and fast full-text search.",
            },
          ],
          bullets: [
            "Plain .md files on disk",
            "Live-formatted WYSIWYG editing",
            "Single-step undo & incremental layout",
            "Fast full-text search & WikiLinks",
          ],
          wikiLinks: [{ label: "SIR Epidemic Modeling", targetId: "sir-modeling" }],
          backlinks: [],
        },
        {
          id: "text-layout",
          filename: "Text Layout Engine.md",
          folder: "Architecture",
          kind: "md",
          title: "Text Layout Engine",
          topic: "Typeset",
          updatedAt: "2026-11-27",
          status: "Reviewed",
          tags: ["Typeset", "CJK"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Incremental block layout keeps large Markdown files smooth across live edits, tables, math, and diagrams.",
            },
          ],
          wikiLinks: [],
          backlinks: [],
        },
        {
          id: "latency-budgets",
          filename: "Latency Budgets.md",
          folder: "Essays",
          kind: "md",
          title: "Latency Budgets",
          topic: "Engineering",
          updatedAt: "2026-11-25",
          status: "Published",
          tags: ["Performance"],
          reviewed: true,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Every keystroke targets a single-frame budget so large documents feel effortless.",
            },
          ],
          wikiLinks: [],
          backlinks: [],
        },
        {
          id: "pattern-language",
          filename: "A Pattern Language.md",
          folder: "Reading",
          kind: "md",
          title: "A Pattern Language",
          topic: "Notes",
          updatedAt: "2026-11-21",
          status: "Notes",
          tags: ["Architecture"],
          reviewed: false,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Timeless structural patterns from architecture applied to software craft.",
            },
          ],
          wikiLinks: [],
          backlinks: [],
        },
        {
          id: "compartmental-odes",
          filename: "Compartmental ODEs.md",
          folder: "Research",
          kind: "md",
          title: "Compartmental ODEs",
          topic: "Epidemiology",
          updatedAt: "2026-11-19",
          status: "Draft",
          tags: ["ODE", "Math"],
          reviewed: false,
          sections: [
            {
              id: "s1",
              heading: "",
              body: "Comparing SIR, SEIR, and age-structured transmission models.",
            },
          ],
          wikiLinks: [{ label: "SIR Epidemic Modeling", targetId: "sir-modeling" }],
          backlinks: [],
        },
      ],
    },
    realShowcase: {
      title: "Real app captures.",
      tabs: [
        {
          id: "prose",
          label: "Clean Prose",
          image: "/screenshots/prose.webp",
          alt: "Harmonic Series & Temperament note in Plinth featuring a vintage standing-wave engraving plate, prose, and embedded overtone spectrum SVG",
          specs: "Harmonic Series & Tuning · Editorial Engraving Plate · Inline SVG Spectrum",
        },
        {
          id: "math",
          label: "Math & Diagrams",
          image: "/screenshots/math.webp",
          alt: "Sampling, Nyquist & Aliasing note in Plinth with YAML properties, callout, LaTeX equations, Mermaid converter signal chain, and PCM format table",
          specs: "YAML Properties · Callouts · LaTeX Math · Mermaid Diagrams · Tables",
        },
        {
          id: "code",
          label: "Code & DSP",
          image: "/screenshots/code.webp",
          alt: "Zero-Allocation Biquad Filter in Rust note showing bilinear transform math, inline code badges, and syntax-highlighted Rust DSP code",
          specs: "Rust DSP Code Fences · Inline Code · Bilinear Transform Math",
        },
        {
          id: "cjk",
          label: "CJK Typography",
          image: "/screenshots/cjk.webp",
          alt: "Simplified Chinese UI and room-acoustics essay with mixed CJK-Latin spacing, punctuation squeeze, 3D room-mode math, and comparison table",
          specs: "Real Bold · CJK Spacing · Punctuation Squeeze · Simplified Chinese UI",
        },
        {
          id: "source",
          label: "Source Mode",
          image: "/screenshots/source.webp",
          alt: "Plinth Source Mode with collapsed sidebar, clean white editor surface, line numbers, and Markdown syntax highlighting on the Rust Biquad DSP note",
          specs: "⌘/ Source Mode · Collapsed Sidebar · Line Numbers & Syntax Highlighting",
        },
        {
          id: "focus",
          label: "Focus Mode",
          image: "/screenshots/focus.webp",
          alt: "Plinth Focus Mode and Typewriter Mode on the Chinese Major-7th harmony essay with collapsed sidebar and dimmed surrounding paragraphs",
          specs: "Collapsed Sidebar · Focus Mode Dimming · Typewriter Centering (F8 / F9)",
        },
        {
          id: "home",
          label: "Paper Library",
          image: "/screenshots/home.webp",
          alt: "Plinth Home view showing the Sound & Acoustics Lab sidebar tree, stacked folder decks, and flagship root note cards",
          specs: "Real Disk Folders · 5:6 Paper Cards · Stacked Folder Decks · History",
        },
        {
          id: "search-light",
          label: "⌘P Search",
          image: "/screenshots/search-light.webp",
          alt: "Plinth light mode Cmd+P quick search overlay matching Harmonic across Acoustics, Tuning, and Theory notes with a live preview pane",
          specs: "Instant Full-Text ⌘P · Titles-Only Filter · Live Preview Pane",
        },
        {
          id: "reference",
          label: "JSON Graph",
          image: "/screenshots/reference.webp",
          alt: "Plinth interactive JSON graph preview of studio-rig-routing.json showing master clocking, preamps, synthesizers, and monitoring calibration",
          specs: "Zoomable Collapsible JSON Graph · Studio Signal Routing · Split Source",
        },
        {
          id: "csv",
          label: "Spreadsheets",
          image: "/screenshots/csv.webp",
          alt: "Plinth native CSV spreadsheet grid previewing the 31-band 1/3-octave acoustic room sweep dataset",
          specs: "31-Band Room Sweep CSV · XLSX · PDF · DOCX · SVG Previews",
        },
      ],
    },
    advantages: {
      title: "Native, light, focused",
      subtitle: "No browser runtime—just pure Rust desktop craft.",
      perfCardTitle: "Performance & Stack Comparison (Mock Profile)",
      perfHeadline: "0 MB WebView",
      perfBars: [
        {
          label: "Cold start to first frame",
          plinthValue: "~119 ms",
          otherValue: "~1,200 ms",
          plinthPct: 12,
          otherPct: 96,
        },
        {
          label: "100k-line resident memory",
          plinthValue: "~52 MB",
          otherValue: "~540 MB",
          plinthPct: 11,
          otherPct: 94,
        },
        {
          label: "105 KiB typing latency (p50)",
          plinthValue: "~12 ms",
          otherValue: "~42 ms",
          plinthPct: 26,
          otherPct: 86,
        },
      ],
      plinthLegend: "Plinth (Rust · CPUI)",
      otherLegend: "Typical Electron App",
      stackComparison: {
        plinthLabel: "Plinth",
        plinthChain: ["Rope Buffer", "CPUI Declarative UI", "CPU Raster", "IOSurface"],
        otherLabel: "Electron",
        otherChain: ["Chromium", "V8 + Node", "Full DOM", "GPU IPC"],
      },
      cpuiNote: {
        badge: "CPUI",
        title: "CPU-Rendered Declarative UI",
        linkLabel: "cpui.io",
        prefix: "Built on ",
        wincLabel: "Winc",
        middle: " (which also abstracted this UI paradigm into ",
        cpuiLabel: "cpui.io",
        suffix: "): Flexbox layout, dirty-rect redraw, and surface caching with zero WebView or GPU driver overhead.",
      },
      perfFootnote: "Illustrative profile · run cargo xtask bench locally for hardware measurements",
      focusCardTitle: "Focused Writing",
      focusRows: [
        {
          title: "Paper Library",
          description: "Real folders as your workspace, with navigation history and iCloud badges.",
        },
        {
          title: "Focus & Outline",
          description: "Focus Mode dims surrounding text; margin dashes expand into a pinnable TOC.",
        },
        {
          title: "CJK & IME",
          description: "Real bold weights, CJK spacing, punctuation squeeze, and crisp IME.",
        },
        {
          title: "Reference Previews",
          description: "Images, SVG, PDF, Word, sheets, and interactive JSON graphs offline.",
        },
      ],
      shortcuts: [
        { keys: "⌘P", label: "Quick Search" },
        { keys: "⌘B", label: "Toggle Sidebar" },
        { keys: "⌘[ / ⌘]", label: "Folder History" },
        { keys: "⌘N", label: "New Note" },
        { keys: "⌘+", label: "Zoom Text" },
      ],
    },
    trust: {
      title: "Yours, on your disk",
      pillars: [
        {
          id: "local",
          title: "Plain .md Files",
          description: "No accounts, no proprietary database, no cloud lock-in.",
        },
        {
          id: "oss",
          title: "Apache 2.0",
          description: "Open-source Rust 2024, originally based on Winc.",
        },
        {
          id: "native",
          title: "Native Desktop",
          description: "Prebuilt binaries and source builds for macOS, Linux, and Windows.",
        },
      ],
      wincAttribution: {
        prefix: "Open-source Rust 2024, built on ",
        linkLabel: "Winc",
        suffix: " with all original license and attribution notices preserved.",
      },
      cliCommand: "cargo run --release -- ~/Notes",
      copyLabel: "Copy",
      copiedLabel: "Copied",
      downloadLabel: "Download Latest",
      footer: {
        copyright: "© 2026 Plinth · Apache License 2.0",
        basedOnLabel: "Based on Winc",
        links: [
          { label: "GitHub", href: REPO_URL },
          { label: "Releases", href: RELEASES_URL },
          { label: "cpui.io", href: CPUI_URL },
          { label: "License", href: `${REPO_URL}/blob/main/LICENSE` },
        ],
      },
    },
  },
};
