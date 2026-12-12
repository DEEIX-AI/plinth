## 读取配置文件时发现的问题。

config-read-failed = 无法读取配置文件（{ $error }），已使用默认设置
config-invalid-json = 配置文件不是有效的 JSON，已使用默认设置
config-root-not-object = 配置文件的顶层应为对象，已使用默认设置
config-unknown-key = 无法识别 { $key }，已忽略
config-project-read-failed = 无法读取（{ $error }），已忽略
config-project-invalid-json = 不是有效的 JSON 对象，已忽略
config-project-unsupported-key = 项目设置仅支持 format 和 attribution，已忽略 { $key }

## 各项设置的值不符合要求时。

config-theme-invalid = { $name } 的值只能是 auto、dark 或 light，已忽略
config-render-whitespace-invalid = { $name } 的值只能是 none、selection、trailing 或 all，已忽略
config-auto-save-invalid = { $name } 的值只能是 off、onFocusChange 或 afterDelay，已忽略
config-startup-behavior-invalid = { $name } 的值只能是 "new-file"、"restore-folders" 或 "restore-files-and-folders"，已忽略
config-external-file-open-invalid = { $name } 的值只能是 "standalone"、"new-tab" 或 "new-window"，已忽略
config-drop-folder-invalid = { $name } 的值只能是 ask、add 或 open，已忽略
config-keymap-invalid = { $name } 的值只能是 idea 或 vscode，已忽略
config-shortcuts-invalid = { $name } 应为对象，各项的值为按键写法的数组，已忽略
config-shortcut-unknown-command = keyboard.shortcuts 中的命令「{ $name }」不存在，已忽略
config-shortcut-invalid-key = keyboard.shortcuts.{ $name } 中的「{ $key }」不是有效的按键写法，已忽略
config-text-width-invalid = { $name } 的值只能是 standard、wide 或 full，已忽略
config-pdf-page-size-invalid = { $name } 的值只能是 "a4"、"letter" 或 "a5"，已忽略
config-front-matter-export-invalid = { $name } 的值只能是 "keep" 或 "strip"，已忽略
config-sync-conflict-policy-invalid = { $name } 的值只能是 "auto-merge" 或 "always-ask"，已忽略
config-eol-invalid = { $name } 的值只能是 "lf" 或 "crlf"，已忽略
config-files-visibility-invalid = { $name } 的值只能是 "all"、"supported" 或 "custom"，已忽略
config-language-invalid = { $name } 的值只能是 auto、zh-CN 或 en-US，已忽略
config-not-integer = { $name } 应为整数（当前为 { $value }），已忽略
config-not-string = { $name } 应为字符串，已忽略
config-terminal-position-invalid = { $name } 应为 "bottom" 或 "right"，已忽略
config-title-bar-style-invalid = { $name } 应为 "custom" 或 "native"，已忽略
config-option-as-meta-invalid = { $name } 应为 "left"、"right"、"both" 或 "none"，已忽略
config-not-array = { $name } 应为数组，已忽略
config-item-not-string = { $name } 中的项应为字符串，已忽略
config-not-object = { $name } 应为对象，已忽略
config-duplicate-language = { $name } 中「{ $language }」与另一项指向同一种语言，已使用「{ $language }」
config-unknown-language = { $name } 中有无法识别的语言「{ $language }」，已忽略
config-empty = { $name } 为空，已忽略
config-not-bool = { $name } 应为 true 或 false，已忽略
config-not-number = { $name } 应为数字，已忽略
config-out-of-range = { $setting } 超出{ $label }范围（{ $range }），已忽略
config-label-font-size = 字号
config-label-font-weight = 字重
config-label-zoom = 界面缩放
config-label-tab-width = 制表符长度
config-label-lines = 行数
config-label-contrast = 对比度
config-label-line-height = 行高
config-label-content-width = 内容宽度
config-label-paragraph-spacing = 段落间距

config-label-letter-spacing = 字间距
config-drop-file-action-invalid = { $name } 应为 "open"、"insertLink" 或 "ask"
config-layout-preset-invalid = { $name } 的值只能是 "minimal"、"document" 或 "workbench"，已忽略
config-tab-bar-mode-invalid = { $name } 的值只能是 "multi-only" 或 "always"，已忽略
config-tree-menu-style-invalid = { $name } 的值只能是 "note-first" 或 "file-explorer"，已忽略
config-accent-color-invalid = { $name } 应为 #RRGGBB 格式颜色值，已忽略
config-word-count-unit-invalid = { $name } 的值只能是 "words"、"characters" 或 "characters-with-spaces"，已忽略
config-focus-mode-invalid = { $name } 的值只能是 "off"、"sentence"、"paragraph" 或布尔值，已忽略
config-link-click-invalid = { $name } 的值只能是 "edit" 或 "open"，已忽略
config-front-matter-view-invalid = { $name } 的值只能是 "properties"、"source" 或 "hidden"，已忽略
config-bullet-marker-invalid = { $name } 的值只能是 "-"、"*" 或 "+"，已忽略
config-math-align-invalid = { $name } 的值只能是 "center" 或 "left"，已忽略
