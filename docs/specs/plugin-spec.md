# Plinth 本地插件

桌面程序默认提供「设置 → 扩展」，总开关（`experimental.extensions`）默认关闭。开启后可手动安装本地 ZIP 或文件夹，也可点击「发现扩展」访问在线目录。选择目录条目只显示预览，安装和更新仍需单独确认。网页预览不提供扩展入口。

桌面程序只启用资源模式。实验构建额外支持本机命令。两种构建都识别 `plinth-extension.toml` 和 `plugin.json`，共用安装目录和启停状态。每个包只能放一种清单，安装目录名须与插件 ID 相同。

| 构建特性 | 可以使用的扩展 | 启用方式 |
| --- | --- | --- |
| `plinth-app/resource-extensions` | 主题、文件图标、独立的单语界面包、Markdown 写作片段 | 新发现的资源须逐个启用。通用设置中的「添加语言」会安装并切换。 |
| `plinth-app/experimental-modules` | 包含上述资源，并保留本文的命令、工具、Git 来源等实验能力 | 沿用原有开关与逐次授权。该特性也开启同步、批量导入等其他实验模块。 |

资源版按整个包判断。即使包内有可用主题，只要还声明命令、额外能力或程序权限，就不会加载其中任何资源。旧 TOML 包的快捷键和数学宏也只在完整实验版启用。资源版不提供 Git 安装入口，支持目录、ZIP、商店和备份恢复。已安装的命令包不会因为原有授权而在资源版执行。开发者命令行仍可检查和管理实验包，桌面端在扫描时重新判断。

## 从图标包开始

在仓库根目录运行开发工具，创建一个为 Markdown 文件提供图标的示例。以下命令中的安装步骤会写入当前用户的 Plinth 扩展目录。

```sh
cargo xtask plugin new paper --id example.paper
cargo xtask plugin check paper --json
cargo xtask plugin pack paper paper.zip
cargo xtask plugin install paper.zip
cargo xtask plugin list
cargo run -p plinth --features plinth-app/resource-extensions
```

在扩展页启用 `example.paper` 后，在「设置 → 外观 → 文件图标」选择 **Paper**。打开文件树，检查 Markdown 和其他类型的文件，再在扩展页停用示例。找不到主题或匹配项时回退到内置图标。原有系统图标选项仍可单独选择。

## 清单与兼容性

`plugin.json` 允许注释和末尾逗号。字段定义见 [JSON Schema](../schemas/plugin.schema.json)，也可用 `cargo xtask plugin schema` 导出。以 Winc `d39271e33` 的清单解析、诊断和补全规则为基线。`winc` 版本范围与兼容基线 `0.3.601` 比较，独立于 Plinth 的发行版本。

```json
{
  "id": "example.paper",
  "name": "Paper",
  "version": "1.0.0",
  "winc": ">=0.3.0",
  "contributes": {
    "iconThemes": [
      { "id": "paper", "label": "Paper", "path": "theme.json" }
    ]
  }
}
```

| 声明 | 桌面端实际行为 |
| --- | --- |
| `iconThemes` | Plinth 增加的贡献点。把图标主题列入外观菜单 |
| `snippets` | 按语言在命令面板提供片段，Markdown 另有斜杠入口。支持占位符、变量、候选和转换 |
| `themes` | 将 Winc JSONC 或 Plinth TOML 主题加入外观选项 |
| `formatters`、`fixers` | 从命令面板手动格式化或修复当前文档 |
| `languageServers` | 手动查看光标处的说明、补全候选、文档诊断或执行格式化 |
| `localizations` | 把 Fluent 界面语言包加入「设置 → 通用 → 显示语言」，仅限 L0 资源包 |
| `locales/*.json` | 按当前语言查找 `%key%` 格式的插件名称、说明和图标标签 |
| `commands` | 在命令面板提供支持的本机命令。可在后台处理文本，也可以启动一次性终端 |
| `menus`、`buttons`、`keybindings` | 将菜单、文档操作按钮、编辑区快捷键绑定到同包的命令或对话框 |
| `settings`、`inputs`、`dialogs` | 支持普通设置、运行前输入和带保存或命令按钮的分步对话框 |
| 其余 Winc 贡献 | 语言定义、语法片段等目前仅解析与校验 |
| 含进程权限的包 | 归入 L1，默认停用。仅允许经用户启用和逐次确认的手动调用。安装、扫描和检查均不会运行包内程序 |

`check` 报告中的 `compatible` 表示已满足平台和版本约束，`canActivate` 表示完整实验版有可以加载的资源或命令。`resourceIssue` 为 `null` 表示包满足资源版的准入规则，否则给出原因。`themes` 列出配色主题，`localCommands[].operation` 标明调用类型，`entryPoints` 列出可绑定的入口，`deferred` 列出还有未接入条目的贡献类型。实际显示仍取决于授权、文档上下文与可用按键。`plugin list` 列出 `plugin.json` 包，旧格式扩展可在桌面扩展页查看。用 `plugin enable ID` 或 `plugin disable ID` 切换单个包的状态，桌面端仍须打开扩展总开关。更新会保留已停用状态。

## 界面语言包

在支持扩展的桌面构建中开启「设置 → 扩展 → 启用扩展」。到「设置 → 通用 → 显示语言」选择「添加 日本語（预览）」等选项，可以离线安装并直接切换。日语、韩语、德语和法语预览包只翻译了部分常用界面。内置简体中文和英文无需安装。macOS 菜单栏的语言切换可能需要重启应用。

安装期间在任一窗口重新选择显示语言（包括重选当前语言或「跟随系统」），以最后一次选择为准。关闭扩展也会取消本次自动切换。安装成功时，若扩展开关已打开，新语言包仍会启用并列入语言菜单。若开关已关闭，则只保留安装文件。

也可以从「扩展」安装并启用语言包，再到语言菜单中选择。语言包不能声明进程权限。仅安装来源可信的译文。安装、更新、移除、程序授权和运行的确认框由应用提供文案，启用外部语言包时这些提示使用内置英语。插件名称、版本、来源和参数按实际包显示。

### 编写自己的翻译

每种语言用一个目录保存 UTF-8 的 `.ftl` 文件，目录相对于包根目录。资源版仅接收独立的单语包，完整实验版可在一个包中提供多种语言。用 BCP 47 标签标识语言，用该语言的自称作为 `name`。例如下面的 `plugin.json` 和 `ui/main.ftl` 就能提供一个法语包。

```json
{
  "id": "example.fr",
  "name": "Français",
  "version": "1.0.0",
  "winc": ">=0.3.0",
  "contributes": {
    "localizations": [
      { "locale": "fr-FR", "name": "Français", "dir": "ui" }
    ]
  }
}
```

```ftl
common-save = Enregistrer
settings-title = Réglages
settings-theme-removed = Thème { $id } supprimé
```

对照[内置英文消息](../../crates/plinth-i18n/locales/en-US/)保留原键名和参数。语言包只需要提供已经翻译的条目。缺失或格式化失败的消息会回退到英文。插件自身的名称、命令和说明继续通过 `locales/<语言标签>.json` 翻译，这些 JSON 文件无法覆盖应用界面。原有 TOML 语言包仍能使用。

```bash
cargo xtask plugin check crates/plinth-app/language-packs/fr-FR
cargo xtask plugin pack crates/plinth-app/language-packs/fr-FR french.zip
```

检查结果的 `localizations` 按语言报告有效键数 `translated`、内置总数 `total`、未识别的键 `unknown`。未识别键用于排查拼写错误和版本差异。无有效消息、语法损坏、参数不符或键重复会阻止安装和更新。覆盖数只反映键名和结构，不能衡量翻译质量。只供宿主确认框使用的键即使被识别，也不会覆盖确认框。

### 官方包的唯一来源

[公开扩展仓库](https://github.com/DEEIX-AI/plinth-extensions)的 `official/language-<tag>/ui/main.ftl` 是日、韩、德、法四种预览翻译的编辑入口。社区可提交单条翻译建议，或在该仓库向原语言包提 PR。包 ID 保持不变。修改后递增包版本，应用版本仍由根目录 `VERSION` 管理。

应用仓库的 `crates/plinth-app/language-packs/` 保存从同一批官方 ZIP 导入的离线快照。编译和安装内置语言都不访问网络，也无需旁边有公开仓库。请勿在此手工改译文。每个包的 ID、版本、附件名和 SHA-256 保存在 `lock.json`。脚本按目录构建器固定的 ZIP 格式重建摘要。CI 和发版预检都执行离线检查。

### 维护与发布

以下命令从应用仓库运行，`EXT` 指向本地的扩展仓库。翻译基准导出界面分组、中英文 Fluent 原文与变量，排除仅用于宿主可信提示的消息。标记为 `referenceOnly` 的词条须与引用它的消息一起翻译。应用按全部内置消息统计覆盖率，社区按开放消息统计。译者可以在扩展仓库独立运行检查，详见该仓库的 `translations/README.md`。

```sh
export EXT=../plinth-extensions
cargo test --locked -p plinth-i18n --lib
cargo run --locked -p plinth-i18n --example translation-baseline -- "$EXT/translations/baseline.json"
(
  cd "$EXT"
  python3 -m venv .venv
  .venv/bin/python -m pip install --require-hashes -r translations/requirements.txt
  .venv/bin/python scripts/translations.py --coverage
  .venv/bin/python -m unittest discover -s scripts
  .venv/bin/python scripts/catalog.py
)
python3 scripts/language-packs.py sync --dist "$EXT/dist"
python3 scripts/language-packs.py check --dist "$EXT/dist"
python3 scripts/language-packs.py check
python3 -B scripts/test-language-packs.py
cargo test --locked -p plinth-plugin --lib language_pack
cargo test --locked -p plinth-app --features resource-extensions --lib app::plugins::resource_tests
```

1. 基准更新时先比较旧版，核对新增、变更和废弃键。对缺键、复数、长文本和安装提示进行桌面验收，安排母语审校。
2. `sync` 先核对全部四包的官方来源、版本、身份、文件集合和摘要，再写出离线文件。修改已锁定包要升版。遇到本地改动先检查差异。提交时一并纳入快照与锁文件。
3. 发版前将已发布的 `index.json` 和其中对应的四个 ZIP 放在同一目录，用 `python3 scripts/language-packs.py check --dist <目录>` 核对。候选目录只验证待发布内容。线上索引由扩展仓库的发布流程更新。保留旧版本 ZIP，禁止原地替换。

「跟随系统」会按系统语言偏好匹配已安装且启用的语言。手动选择的语言按插件 ID 和语言标签保存。关闭或移除该包时恢复内置语言，重新启用同一包后可恢复选择。切换至内置语言会清除外部语言偏好。语言包覆盖使用 Fluent 的界面文案，未接入 Fluent 的内容、系统对话框和发行说明由各自来源决定。

## Markdown 片段与配色

资源版要求 JSON 清单将片段语言指定为 `markdown` 或 `md`。支持普通文本、编号占位符、`$0`、`$TM_SELECTED_TEXT` 和日期变量 `$CURRENT_YEAR`、`$CURRENT_MONTH`、`$CURRENT_DATE`。不支持路径变量、选项列表和正则变换。检查会进入嵌套默认值。下文完整示例中的其他语法只适用于实验版。

运行 `cargo xtask plugin install docs/examples/plugins/notebook`，在桌面端启用扩展。这个示例不需要启动外部程序。

- 打开 `周报.md`，在空行输入 `/meeting` 或 `/会议`，选择 **Meeting notes**。标题会带上文件主名和当天日期。用 Tab 前进、Shift+Tab 返回，停在 TODO 时用上下方向键切换 TODO 和 DONE。到 `$0` 结束，Esc 可提前退出。
- 选中文字，在命令面板搜索 **Quote selection**。片段会引用选区，并选中来源占位符。未选中文字时可直接填写引文。
- 清单用 `language` 指定语言，`*` 表示任意语言。单条片段可以用 `"scope": "rust,c"` 进一步限定，只有同时满足两处声明才会显示。检查报告的 `snippets` 是片段总数，`markdownSnippets` 是其中适用于 Markdown 的数量。
- 片段支持 `${1:默认值}`、同号镜像、`${2|甲,乙|}`、嵌套、正则转换和 `$0`。可读取选区、文件名、行号、工作区路径、日期时间和 UUID 等变量。宿主不会为片段读取剪贴板。既有 TOML 写作扩展沿用原语法。
- 在外观设置中选择 **Lake**。示例 [lake.json](../examples/plugins/notebook/lake.json) 按 Winc 配色令牌声明界面与语法颜色。支持 `#RGB`、`#RGBA`、`#RRGGBB` 和 `#RRGGBBAA`。基础色采用 Plinth Day 或 Night，其他基底和无法映射的颜色会在检查报告中提示。主题标识由包 ID 与主题相对路径生成，改名、换色或升级版本时保持不变。

## 格式化、修复与语言服务

本节和本机命令一节需要完整实验版。

```sh
cargo xtask plugin install docs/examples/plugins/format-markdown
cargo xtask plugin install docs/examples/plugins/c-language
```

这两个示例需要在本机 PATH 中分别提供 `prettier` 和 `clangd`。安装插件不会安装工具。按下文的授权步骤启用所需插件，打开有路径的对应文档，在命令面板按插件 ID 搜索。

- **格式化和修复**　以当前编辑内容作为标准输入，使用标准输出替换文档。`{file}` 作为参数传入，中文路径和空格不会被二次拆分。示例用 Prettier 的 `--stdin-filepath` 识别 Markdown。输出与原文相同时不产生撤销记录，空输出不会清空非空文档。
- **语言服务**　打开 `.c` 文件，试用符号说明、文档诊断、补全候选和格式化。每次确认后启动一次服务，发送含未保存编辑的文档快照。按服务器能力请求诊断或等待推送。补全最多列出 24 个候选，诊断最多列出 16 条。只有格式化会改动文档，编辑范围按协商的字符编码换算，越界或重叠时放弃整批改动。请求最长等待 15 秒，整次交互最长 30 秒。宿主拒绝服务器主动请求的工作区修改和打开文档操作。
- **当前边界**　没有常驻服务、自动弹出的补全或保存时执行。工具声明中的 `localBin`、自定义环境、包依赖、`{temp-file}` 和 `{rust-edition}` 暂不支持。程序本身使用当前用户的权限，可以访问磁盘和网络。

## 本机命令

桌面端仍需打开实验扩展。以下三个示例演示普通命令、终端和表单。下方命令会把示例复制到本机 Plinth 配置目录。

```sh
cargo xtask plugin install docs/examples/plugins/uppercase
cargo xtask plugin install docs/examples/plugins/git-status
cargo xtask plugin install docs/examples/plugins/transform
cargo xtask plugin list --json
```

1. 打开设置中的扩展页，启用示例。先检查安装位置、权限、程序、参数和文本用途。启用后仍需对每次调用单独确认。
2. 在 macOS 或 Linux 上选中一段含英文的正文，按 ⇧⌘P 或 Ctrl+Shift+P 搜索 `example.uppercase`。确认后，宿主将选区经标准输入发送给 `tr a-z A-Z`，用成功返回的文本替换选区。撤销一次即可恢复。没有选区时不显示此命令。
3. 打开根目录含 `.git` 的工作区并打开内置终端开关。在命令面板搜索 `example.git-status` 或点击文档右上角的分支按钮。示例沿用 Winc 脚手架的命令和按钮声明，在新的终端标签内执行 `git status --short --branch`。恢复会话不会重放命令。
4. 在 macOS 或 Linux 上选中 `one two` 中的 `two`。右键选「映射所选字符」，或按 Ctrl+Alt+Shift+U。保留默认替换字符 `A-Z`，核对运行参数后执行，结果为 `one TWO`。若要更改原字符，可在命令面板搜索 `example.transform` 并选「配置插件」，也可在工具栏点「编辑字符映射」同时填写两组字符。
5. 在扩展页停用，或运行 `cargo xtask plugin disable ID` 取消授权。删除命令注册项后，尚未写回的结果失效，正在运行的插件终端也会关闭。

### 在浏览器中打开 HTML

Plinth 可以直接预览 `.html`、`.htm` 和 `.xhtml` 的标题、段落、列表、表格和本地图片。工具栏可切换源码、分栏和只读预览。静态预览使用 Plinth 的排版，支持常见的行内强调，加载同目录或子目录里的相对图片。完整的网页样式和脚本交给浏览器。工具栏已有「在浏览器中打开」，使用系统默认浏览器读取已保存的版本。

[Safari 示例](../examples/plugins/html-browser/plugin.json) 演示如何用插件指定浏览器。macOS 上可用 `cargo xtask plugin install docs/examples/plugins/html-browser` 安装，在扩展页授权后，从命令面板运行「在 Safari 中打开已保存的 HTML 文件」。这个命令仅用于 HTML 文件，每次运行前都会确认。

### 入口与表单

- 菜单可指定文件、文件夹、文档标签、编辑区、选区或项目。文件树和后台标签使用点中的路径，只有活动文档能提供编辑器文本。支持放在内置菜单项之前或之后。
- `toolbar`、`tabBar` 和 `statusBar` 按钮在 Plinth 共用文档右上角的操作区，根据宽度最多显示六个。可以提供包内 SVG 或 `winc:` 图标名，缺少对应图标时显示拼图。窄窗口可通过命令面板调用同一目标。
- 编辑区先处理用户绑定和内置快捷键。插件只响应含 Ctrl、⌘ 或 Meta 的单段快捷键及功能键。输入法组字期间暂停响应。两个插件争用同一按键时不执行，改用命令面板选择。
- 在命令面板按插件 ID 查找「配置插件」或对话框。表单按清单顺序逐项填写，支持文本、数字、布尔、单选与多选。最多三个选项的单选用按钮，更多选项填写实际值。多选填写 JSON 字符串数组。校验包括必填、范围、模式和候选值。对话框可通过 `when.values` 按草稿值显示字段，页脚可保存或调用同一包的命令。
- `${setting:source}` 从设置读取，`${input:target}` 在运行前询问。整项参数引用布尔开关或多选时可以展开为多个参数。保存设置或确认执行后才写入 `extensions-state.json`，设置全局共享，输入按工作区根目录隔离。`remember` 默认为 `true`，设为 `false` 或未打开工作区时不保存输入。取消、文档切换、撤销授权或发现磁盘状态变化时放弃草稿。请勿在普通字段填写密钥。
- 暂未接入密钥、路径选择、多行设置、动态发现、对话框内嵌按钮行，以及指向其他插件、内置命令或片段的入口。

### 授权范围

本机进程使用当前用户的权限运行，可访问文件和网络。只启用信任的插件和程序。程序名和参数前缀限定宿主可以启动的命令，程序启动后的行为由程序本身决定。

- 桌面端和 `cargo xtask plugin` 共用 `extensions-state.json`。在终端中先用 `cargo xtask plugin list --json` 查看已安装包的 `localCommands`、`permissions` 和 `grantHash`，再用 `cargo xtask plugin enable ID --grant HASH` 启用。普通 `enable ID` 只能启用无执行权限的包。
- 授权绑定本机平台、安装目录和插件包内容。安装另一份包或修改包后需要重新审阅。确认运行时会显示实际程序路径、参数数组、工作目录和文本用途。尚不支持远端工作区或远端文件。
- 当前仅支持通过本机 PATH 直接查找的单个程序名，参数通过 `args` 逐项传入。即使清单省略 `shell`，也不拼接 shell 命令行。含 shell 表达式、额外环境变量、保存前置条件或不支持的表单字段的命令不会注册。`runOnSave` 不会触发自动执行。
- 支持当前文件路径、目录、文件名、文件主名、行号、项目根目录、主机系统和架构变量。支持平台、语言、文件名、扩展名、设置值和无通配符的项目文件条件。只在当前工作区或有路径的文件目录下运行。
- 后台命令支持 `stdin` 的 `none`、`selection`、`document` 及 `output` 的 `notify`（可用 `{"to":"notify","title":false}` 省略标题）、`insert`、`replaceSelection`、`replaceDocument`。每窗口同时运行一个后台命令。输入和输出各限 16 MiB，超时为 60 秒。非零退出、无效 UTF-8 和含 NUL 的结果均不写回。
- 文本处理限单光标普通文档。等待期间可以继续编辑。文档切换、版本或选区变化、权限撤销和包变更会使旧结果失效。一次写回只产生一条撤销记录。

## 图标映射

`path` 相对于插件根目录。映射中的 PNG 或独立 SVG 路径相对于映射文件所在目录，均使用 `/` 分隔。下面的示例需要另行提供相应图像。

```json
{
  "defaults": {
    "fileNames": { "README.md": "readme.svg" },
    "fileExtensions": { "md": "paper.svg" },
    "folderNames": { "assets": "assets.png" },
    "folderNamesExpanded": { "assets": "assets-open.png" },
    "folder": "folder.svg",
    "folderExpanded": "open.svg"
  },
  "dark": { "fileExtensions": { "md": "paper-dark.svg" } }
}
```

- 文件按完整文件名、最后一个扩展名、`file` 的顺序匹配。文件名区分大小写，扩展名忽略 ASCII 大小写。隐藏 Markdown 后缀不影响匹配。
- 展开的目录依次查找专属展开图标、专属普通图标、通用展开图标和通用普通图标。每一级先用 `light` 或 `dark` 覆盖，再查 `defaults`。
- 选择保存到 `ui.fileIconTheme`，值形如 `example.paper:paper`。选择内置或系统图标时清除这个值。
- 每包最多 32 个图标主题、512 个不同的图标文件和 8192 条映射。每个图标最多 256 KiB，PNG 每边最多 1024 像素。SVG 不支持嵌套图片、脚本、外部对象和 `use`。

## 安装、更新与恢复

### 在桌面端管理插件

在启用了 `plinth-app/experimental-modules` 的桌面构建中，打开「设置」→「扩展」，开启「启用扩展」。以下操作适用于 `plugin.json` 插件。旧版 `plinth-extension.toml` 扩展仍可通过「打开文件夹」放入文件，再点「重新加载」。

1. 点「安装扩展…」，选择 ZIP、扩展文件夹或 HTTPS Git 仓库。文件夹或仓库根目录须有 `plugin.json`。Git 需要本机已安装 Git，地址中不能带凭据。
2. 确认前核对名称、ID、版本、来源和权限。Git 来源还会显示提交号。取消会丢弃暂存副本。安装不会启动插件程序。
3. 资源插件可以直接提供图标、配色或片段，之前停用过的插件会保留停用状态。带本机命令的插件默认停用。点「权限」查看申请的权限和命令，开启时单独授权，运行前仍需确认。关掉该插件会撤销授权。
4. 点击已安装扩展的名称展开详情，点「更新…」重新选择相同 ID 的包，核对新旧版本。更新和移除会保留本机备份。点「恢复备份…」可恢复该 ID 最近的一份备份。移除后仍可在扩展页找到对应条目。更换或恢复命令插件后须重新授权。

确认期间，如果已安装版本或暂存内容发生变化，操作会停止。重新加载后再选包。本地安装不记录 Git 仓库地址。备份保留在本机扩展目录的隐藏子目录中，会占用磁盘空间。

### 扩展商店与发布

Plinth 的用户界面统一使用「扩展」（Extensions）。主题、图标、语言包、写作辅助和工具可作为同一扩展提供的不同能力。清单、命令和社区话题沿用 `plugin.json`、`cargo xtask plugin` 和 `plinth-plugin`。

- 「已安装」和「扩展商店」共用搜索框。用 ⌘F（Windows 和 Linux 上用 Ctrl+F）聚焦，输入只在本机筛选。点击「已安装」可折叠或展开列表，搜索时会临时显示匹配项。商店分类只筛选商店列表，已经安装的扩展在上方管理。
- 点击商店列表中的名称或说明，在弹窗中查看版本、来源仓库和扩展 ID。关闭弹窗会保留筛选条件和滚动位置。可以在列表或弹窗中点击安装或更新。四个官方语言包用应用随附的菜单文案与当前界面对照，在线版本的实际译文可能不同。主题可以通过目录中的 `themePreview` 提供六个 RGB 色样。预览不会下载扩展包、加载远程说明或切换当前语言与主题。
- 已安装扩展的开关独立于详情，点名称可查看权限、显示所在文件夹、更新、恢复和移除。已授权的命令扩展若声明设置，可直接点开关旁的齿轮逐项修改，确认后统一保存。此流程不会运行命令。
- 点击「发现扩展」「可用更新」或从外观、语言菜单进入特定分类时，桌面端才访问 [GitHub 目录](https://github.com/DEEIX-AI/plinth-extensions/blob/main/index.json)。只发送目录请求，不上传本地扩展清单和搜索词。在同一窗口中，成功获取的索引复用 24 小时，点击「刷新」可立即重新获取。刷新失败会保留已有目录，仍可管理本地扩展。
- 更新按扩展 ID 和语义化版本比较。下载仅限索引中指定的 GitHub Release。桌面端验证 ZIP 的 SHA-256、最低 Plinth 版本、ID、版本和权限声明，再复用本地安装的解包、确认和备份流程。摘要校验用于识别被替换的文件，仍应核对发布者和申请的权限。更新不会自动安装。
- 官方资源包由 [DEEIX-AI/plinth-extensions](https://github.com/DEEIX-AI/plinth-extensions) 发布。第三方作者按[收录说明](https://github.com/DEEIX-AI/plinth-extensions/blob/main/CONTRIBUTING.md)发布自己的 ZIP，再向目录提交登记文件。添加 GitHub 话题可帮助搜索，不会自动上架。网站将主题单独展示，仍复用相同的 ID、版本和发行包。

### 使用命令行管理插件

`plugin install SOURCE` 支持本地目录、ZIP 和无内嵌凭据的 HTTPS Git 仓库。Git 读取仓库根目录的插件，输出包含提交号。ZIP 可多包一层目录。本地打包会包含目录中非隐藏的普通文件，发布前请检查目录内容。包总大小上限为 20 MiB，最多 4096 个目录和文件，不允许符号链接。

重复安装拒绝覆盖。用 `plugin update example.paper SOURCE` 显式替换同一 ID 的插件。新包先在临时目录校验，成功后输出旧版本的 `backup` 路径。再次更新时可把该路径用作来源。用 `plugin remove example.paper` 移出已装目录，保留一份可用 `plugin install` 恢复的副本。备份留在本机，插件扫描会跳过它们。
