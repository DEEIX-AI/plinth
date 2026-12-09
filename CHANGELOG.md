## 0.0.7 · 2026-12-09

### ✨ Feature

- Add Tailwind-style typography presets (font size, line height, letter spacing, content width, and paragraph spacing) with Auto (Follow Theme) and custom numeric inputs, and isolate Settings window zoom at 100% ([#146](https://github.com/DEEIX-AI/plinth/pull/146))
- Redesign the tab bar with flush folder-style connected active tabs, Obsidian-style empty New Tab (`+`), in-place active-tab navigation, and full split-pane support in writing workspaces ([#138](https://github.com/DEEIX-AI/plinth/pull/138), [#140](https://github.com/DEEIX-AI/plinth/pull/140), [#146](https://github.com/DEEIX-AI/plinth/pull/146))
- Default workspace Home view to a Home tab in the top tab strip and restore it when closing the last document tab ([#156](https://github.com/DEEIX-AI/plinth/issues/156))
- Open the sidebar in Outline mode automatically when opening or dropping a Markdown file directly, and locate its recorded workspace if known ([#64](https://github.com/DEEIX-AI/plinth/issues/64))
- Add native desktop application menus on macOS ([#81](https://github.com/DEEIX-AI/plinth/pull/81))
- Add a modal rename dialog for files and folders and persist sidebar outline state per workspace ([#74](https://github.com/DEEIX-AI/plinth/pull/74), [#132](https://github.com/DEEIX-AI/plinth/pull/132))
- Show live Markdown word and character statistics directly in the status bar and remove notice history ([#142](https://github.com/DEEIX-AI/plinth/pull/142))

### ⚡ Optimization

- Focus the default UI on core Markdown writing by gating deferred post-0.1.0 modules (terminal, AI agent/attribution, extensions, external import/Pandoc, and sync profiles) behind `experimental-modules` ([#161](https://github.com/DEEIX-AI/plinth/issues/161))
- Remove legacy IDE go-to-definition, find-usages, external code formatter/fixer modules, and file tree hover preview cards ([#144](https://github.com/DEEIX-AI/plinth/pull/144), [#163](https://github.com/DEEIX-AI/plinth/issues/163))
- Speed up text shaping and fallback caching, decoration rendering, and Markdown image probing and batching ([#75](https://github.com/DEEIX-AI/plinth/pull/75), [#83](https://github.com/DEEIX-AI/plinth/pull/83), [#88](https://github.com/DEEIX-AI/plinth/pull/88))
- Smooth-scroll outline heading jumps with top padding and make the sidebar footer hover flush with the window corner ([#150](https://github.com/DEEIX-AI/plinth/issues/150), [#151](https://github.com/DEEIX-AI/plinth/issues/151))
- Standardize Issue-First collaboration, categorized release notes, and automated website release syncing ([#141](https://github.com/DEEIX-AI/plinth/pull/141), [#148](https://github.com/DEEIX-AI/plinth/issues/148))

### 🐛 Fixed

- Fix wide Markdown table column overflow and add full-width horizontal table scrolling ([#54](https://github.com/DEEIX-AI/plinth/issues/54))
- Fix Linux Wayland Settings window activation and raising when already open or minimized ([#137](https://github.com/DEEIX-AI/plinth/issues/137))
- Remove stray top divider line on Start and Home pages when no tabs are open and flip popup menus upward when bottom space is tight ([#139](https://github.com/DEEIX-AI/plinth/pull/139), [#153](https://github.com/DEEIX-AI/plinth/issues/153))
- Fix blank notes stealing focus from sidebar file creation and other non-editor controls ([#133](https://github.com/DEEIX-AI/plinth/issues/133), [#136](https://github.com/DEEIX-AI/plinth/pull/136))
- Preserve single line breaks by default in Markdown preview and fix live editing selection, caret sync, list/task prefixes, callout/quote/heading empty lines, inline fences, `[TOC]` refresh, footnotes, and prose anchor clicks ([#78](https://github.com/DEEIX-AI/plinth/pull/78), [#94](https://github.com/DEEIX-AI/plinth/pull/94), [#95](https://github.com/DEEIX-AI/plinth/pull/95), [#102](https://github.com/DEEIX-AI/plinth/pull/102), [#111](https://github.com/DEEIX-AI/plinth/pull/111), [#117](https://github.com/DEEIX-AI/plinth/pull/117), [#121](https://github.com/DEEIX-AI/plinth/pull/121), [#126](https://github.com/DEEIX-AI/plinth/pull/126), [#129](https://github.com/DEEIX-AI/plinth/pull/129), [#131](https://github.com/DEEIX-AI/plinth/pull/131), [#145](https://github.com/DEEIX-AI/plinth/pull/145))
- Fix inline `data:image/` rendering, external disk image refresh, untitled document links, and session live updates ([#87](https://github.com/DEEIX-AI/plinth/pull/87), [#105](https://github.com/DEEIX-AI/plinth/issues/105), [#106](https://github.com/DEEIX-AI/plinth/issues/106), [#107](https://github.com/DEEIX-AI/plinth/issues/107))
- Fix Windows Focus Mode hit-testing, sidebar dragging over the image viewer, and overlay command routing ([#77](https://github.com/DEEIX-AI/plinth/pull/77), [#84](https://github.com/DEEIX-AI/plinth/pull/84), [#85](https://github.com/DEEIX-AI/plinth/pull/85))
- Harden custom theme and HTML export escaping, import SSRF/curl boundaries, and E2EE CSPRNG nonce generation ([#79](https://github.com/DEEIX-AI/plinth/pull/79), [#82](https://github.com/DEEIX-AI/plinth/pull/82), [#147](https://github.com/DEEIX-AI/plinth/pull/147))

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.7)

## 0.0.6 · 2026-12-08

### ✨ Feature

- Default Markdown tables to full width with draggable column widths ([#38](https://github.com/DEEIX-AI/plinth/pull/38))
- Add a clickable virtual trailing blank line in live Markdown editing without dirtying the file, and dim blank lines in Focus Mode ([#71](https://github.com/DEEIX-AI/plinth/pull/71))
- Add LaTeX delimiter (`\(...\)`, `\[...\]`) and table math protection in Markdown parsing ([#59](https://github.com/DEEIX-AI/plinth/pull/59))
- Add sidebar file hover preview cards (excerpt, modified time, and word count), redesign the writing status bar, and add a persistent top-bar Settings button ([#68](https://github.com/DEEIX-AI/plinth/pull/68), [#70](https://github.com/DEEIX-AI/plinth/pull/70), [#71](https://github.com/DEEIX-AI/plinth/pull/71))
- Enable auto-save and persistent tabs by default, create notes in the active folder, embed dropped images into the workspace attachments directory, and support custom theme letter spacing
- Add workflow commands for recent projects, save/reload all files, and moving a tab with unsaved edits and undo history to a new window ([#53](https://github.com/DEEIX-AI/plinth/pull/53))
- Add Windows Scoop installation support and bucket manifest ([#28](https://github.com/DEEIX-AI/plinth/issues/28))
- Associate `.md` and `.markdown` files with document icons by default in Windows installers ([#31](https://github.com/DEEIX-AI/plinth/issues/31))
- Add the L0 extension system (`plinth-ext`) and standalone `plinth-richtext` host example ([#60](https://github.com/DEEIX-AI/plinth/pull/60))

### ⚡ Optimization

- Speed up CJK and grid text scrolling draw paths ([#12](https://github.com/DEEIX-AI/plinth/issues/12))
- Clamp the sidebar file tree to the panel width without horizontal scrolling and update the Focus Mode icon ([#71](https://github.com/DEEIX-AI/plinth/pull/71))
- Automatically dock right-side terminals to the bottom when the window is narrow ([#70](https://github.com/DEEIX-AI/plinth/pull/70))
- Extract standalone `plinth-markdown` and decouple Markdown/typeset layers ([#57](https://github.com/DEEIX-AI/plinth/pull/57), [#58](https://github.com/DEEIX-AI/plinth/pull/58))

### 🐛 Fixed

- Draw rounded Linux Wayland window corners and outer border ([#62](https://github.com/DEEIX-AI/plinth/issues/62))
- Remove the misleading empty status bar toggle from Appearance settings ([#63](https://github.com/DEEIX-AI/plinth/issues/63))
- Prevent IME preedit and overshot scroll typing jitter in live Markdown editing ([#70](https://github.com/DEEIX-AI/plinth/pull/70))
- Preserve blank lines inside Markdown lists and fix list blank-line deletion ([#38](https://github.com/DEEIX-AI/plinth/pull/38))
- Preserve CRLF/LF line endings, UTF-8 BOM, and read-only file permissions in `plinth-cli` ([#6](https://github.com/DEEIX-AI/plinth/issues/6), [#17](https://github.com/DEEIX-AI/plinth/issues/17))
- Enforce `plinth-cli` workspace confinement against relative symlinks, Unix backslash filenames, and non-regular files or named pipes ([#18](https://github.com/DEEIX-AI/plinth/issues/18), [#19](https://github.com/DEEIX-AI/plinth/issues/19), [#20](https://github.com/DEEIX-AI/plinth/issues/20))
- Fix `plinth-cli` outline inline fences, option value parsing, and lock timeouts ([#45](https://github.com/DEEIX-AI/plinth/pull/45))
- Harden ZIP, EPUB, PDF, SVG, diagram, and fence preview parsers ([#39](https://github.com/DEEIX-AI/plinth/pull/39))
- Harden ConPTY buffering/writes, OSC guards, and `SIGCHLD` handling ([#44](https://github.com/DEEIX-AI/plinth/pull/44))
- Harden sync/workspace path validation, cursor/keypath safety, and backend VFS handling ([#40](https://github.com/DEEIX-AI/plinth/pull/40))
- Fix backup exit data loss, Windows terminal injection, Pandoc deadlock, and preview panics ([#46](https://github.com/DEEIX-AI/plinth/pull/46))
- Preserve external edits during background saves of large GB18030 files and fix batch-save lock and regex replacement edge cases ([#53](https://github.com/DEEIX-AI/plinth/pull/53))

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.6)

## 0.0.5 · 2026-12-06

### ✨ Feature

- Select, drag-reorder, and convert Markdown blocks from gutter handles while preserving line endings and untouched code blocks
- Edit YAML properties with nested lists and objects and transfer fields via YAML code blocks
- Edit Markdown tables with row and column handles, use WikiLink and slash suggestions, preview math as you type, and view images in a lightbox
- Manage cloud folders in Files & Sync (skipping online-only files while indexing and merging non-overlapping edits) with optional Git, GitHub, S3-compatible, or WebDAV sync backends
- Import Notion and Feishu exports, Word documents, and Markdown via desktop app or CLI; export PDF, HTML, images, or Markdown bundles with reusable export presets

### ⚡ Optimization

- Speed up live previews when editing long Markdown lists
- Improve multilingual text shaping and bidirectional layout across the editor and previews

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.5)

## 0.0.4 · 2026-12-05

### ✨ Feature

- Redesign Theme settings with separate light and dark theme selectors, random theme generation and live preview, custom theme saving, and six built-in themes (three light, three dark)

### ⚡ Optimization

- Truncate long home folder card titles at the end instead of the middle ([#7](https://github.com/DEEIX-AI/plinth/issues/7))
- Improve secondary text contrast in Quick Open ([#8](https://github.com/DEEIX-AI/plinth/issues/8)) and link contrast in `Plinth Day` ([#10](https://github.com/DEEIX-AI/plinth/issues/10))
- Refresh the application icon and update the official website domain

### 🐛 Fixed

- Separate reciprocal Mermaid flowchart arrows and align back-edges ([#9](https://github.com/DEEIX-AI/plinth/issues/9))
- Restore `Command-P` for Quick Open in the macOS IDEA keymap ([#11](https://github.com/DEEIX-AI/plinth/issues/11))
- Keep line edit commands inside fenced code blocks ([#13](https://github.com/DEEIX-AI/plinth/issues/13))
- Preserve dollar signs in currency ranges such as `$5–$10` instead of parsing them as inline math ([#14](https://github.com/DEEIX-AI/plinth/issues/14))
- Keep multiline plain-text pastes inside a single Markdown table cell ([#15](https://github.com/DEEIX-AI/plinth/issues/15))
- Refine task list outdenting (keeping child items under their parent), caret/IME tracking on new blank lines including inside quotes, and literal heading/task markers in focused table cells ([#21](https://github.com/DEEIX-AI/plinth/pull/21))
- Add outer spacing between macOS traffic lights and the sidebar toggle

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.4)

## 0.0.3 · 2026-12-04

### ✨ Feature

- Edit Markdown tables in place: insert and remove rows or columns, sort by column, copy or clear cell ranges, and read rows on demand during keyboard navigation in large tables
- Choose a code block language from its badge or while typing the opening fence ([#4](https://github.com/DEEIX-AI/plinth/pull/4))
- Add a native macOS menu bar showing active shortcuts, reorganize desktop settings, and add adjustable Markdown letter spacing
- Share a workspace write lock between desktop and CLI saves and report the saved revision when CLI attribution metadata fails to save
- Update the Sound & Acoustics Lab web demo at `/` (English) and `/zh` (Simplified Chinese) with display pixel-ratio rendering

### ⚡ Optimization

- Display table headers and column alignment in note cards and search previews, restore recently visited folders faster, and keep attachment labels stable while previews load
- Refine start home layout, icons, and heading separators
- Move Agent Connector under Experimental Features and remove the Telegram connector ([#1](https://github.com/DEEIX-AI/plinth/pull/1))

### 🐛 Fixed

- Allow opening the outline view for standalone Markdown files ([#5](https://github.com/DEEIX-AI/plinth/pull/5))
- Scale images inside Markdown table columns ([#3](https://github.com/DEEIX-AI/plinth/pull/3))
- Keep recent note edits visible in search results while the search index updates

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.3)

## 0.0.2 · 2026-12-03

### ✨ Feature

- Expand live Markdown editing with input rules and incremental parsing on documents with reference links
- Add native rendering for 7 Mermaid diagram types and full syntax highlighting inside Markdown code blocks
- Add the `.plinth/` workspace specification, character-level AI content attribution UI, Agent settings, and bundled `plinth-cli` in macOS app and DMG packages
- Add a performance HUD, default `.md` file association on macOS, hover workspace footer, flat list and outline toggles, and a Settings entry in the sidebar workspace menu
- Add the `plinth-web` WebAssembly live canvas showcase

### ⚡ Optimization

- Add macOS `CALayer` hardware caret overlay for smoother caret rendering
- Remove legacy Git GUI, SSH/WSL, Vim, and hex editor modules to focus on local-first Markdown writing

### 🐛 Fixed

- Fix blank-line arrow navigation jumps and list insertion line-joining issues in live Markdown editing
- Fix macOS hardware caret Y-axis flip and `wasm32` thread/VFS compatibility issues

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.2)

## 0.0.1 · 2026-12-02

Plinth’s first public release is a local-first Markdown workspace for macOS, Linux, and Windows.

### ✨ Feature

- Open an existing folder and browse notes in the library while keeping files as ordinary Markdown on disk
- Write with live formatting, YAML properties, WikiLinks, math, and diagrams
- Search note titles and contents, and preview reference files alongside your notes

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.1)
