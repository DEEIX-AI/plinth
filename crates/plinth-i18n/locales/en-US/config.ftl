## Problems found while reading the configuration file.

config-read-failed = Couldn’t read the configuration file ({ $error }); using default settings
config-invalid-json = The configuration file isn’t valid JSON; using default settings
config-root-not-object = The top level of the configuration file should be an object; using default settings
config-unknown-key = Unknown setting { $key }; ignored
config-project-read-failed = Couldn’t read ({ $error }); ignored
config-project-invalid-json = Not a valid JSON object; ignored
config-project-unsupported-key = Project settings support only format and attribution; ignored { $key }

## Problems with setting values.

config-theme-invalid = { $name } must be auto, dark, or light; ignored
config-render-whitespace-invalid = { $name } must be none, selection, trailing, or all; ignored
config-auto-save-invalid = { $name } must be off, onFocusChange, or afterDelay; ignored
config-startup-behavior-invalid = { $name } must be "new-file", "restore-folders", or "restore-files-and-folders"; ignored
config-external-file-open-invalid = { $name } must be "standalone", "new-tab", or "new-window"; ignored
config-drop-folder-invalid = { $name } must be ask, add, or open; ignored
config-keymap-invalid = { $name } must be idea or vscode; ignored
config-shortcuts-invalid = { $name } should be an object whose values are arrays of keys; ignored
config-shortcut-unknown-command = Unknown command “{ $name }” in keyboard.shortcuts; ignored
config-shortcut-invalid-key = “{ $key }” in keyboard.shortcuts.{ $name } is not a valid key; ignored
config-text-width-invalid = { $name } must be standard, wide, or full; ignored
config-pdf-page-size-invalid = { $name } must be "a4", "letter", or "a5"; ignored
config-front-matter-export-invalid = { $name } must be "keep" or "strip"; ignored
config-sync-conflict-policy-invalid = { $name } must be "auto-merge" or "always-ask"; ignored
config-eol-invalid = { $name } must be "lf" or "crlf"; ignored
config-files-visibility-invalid = { $name } must be "all", "supported", or "custom"; ignored
config-language-invalid = { $name } must be auto, zh-CN, or en-US; ignored
config-not-integer = { $name } should be an integer (currently { $value }); ignored
config-not-string = { $name } should be a string; ignored
config-terminal-position-invalid = { $name } should be "bottom" or "right"; ignored
config-title-bar-style-invalid = { $name } should be "custom" or "native"; ignored
config-option-as-meta-invalid = { $name } should be "left", "right", "both", or "none"; ignored
config-not-array = { $name } should be an array; ignored
config-item-not-string = Items in { $name } should be strings; ignored
config-not-object = { $name } should be an object; ignored
config-duplicate-language = “{ $language }” in { $name } refers to the same language as another entry; using “{ $language }”
config-unknown-language = Unknown language “{ $language }” in { $name }; ignored
config-empty = { $name } is empty; ignored
config-not-bool = { $name } should be true or false; ignored
config-not-number = { $name } should be a number; ignored
config-out-of-range = { $setting } is outside the { $label } range ({ $range }); ignored
config-label-font-size = font size
config-label-font-weight = font weight
config-label-zoom = zoom
config-label-tab-width = tab width
config-label-lines = line count
config-label-contrast = contrast
config-label-line-height = line height
config-label-content-width = content width
config-label-paragraph-spacing = paragraph spacing

config-label-letter-spacing = letter spacing
config-drop-file-action-invalid = { $name } must be "open", "insertLink", or "ask"
config-layout-preset-invalid = { $name } must be "minimal", "document", or "workbench"; ignored
config-tab-bar-mode-invalid = { $name } must be "multi-only" or "always"; ignored
config-tree-menu-style-invalid = { $name } must be "note-first" or "file-explorer"; ignored
config-accent-color-invalid = { $name } must be a #RRGGBB hex color; ignored
config-word-count-unit-invalid = { $name } must be "words", "characters", or "characters-with-spaces"; ignored
config-focus-mode-invalid = { $name } must be "off", "sentence", "paragraph", or a boolean; ignored
config-link-click-invalid = { $name } must be "edit" or "open"; ignored
config-front-matter-view-invalid = { $name } must be "properties", "source", or "hidden"; ignored
config-bullet-marker-invalid = { $name } must be "-", "*", or "+"; ignored
config-math-align-invalid = { $name } must be "center" or "left"; ignored
