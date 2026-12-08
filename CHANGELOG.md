## 0.0.6 · 2026-12-08

- Refined live Markdown writing: added a virtual trailing blank line entered immediately on click without dirtying the file, focus-mode dimming on blank lines, full-width resizable tables, LaTeX delimiter and table math protection, preserved list blank lines, and jitter-free IME typing with clamped scroll.
- Upgraded the workspace and sidebar: added rich hover preview cards for files with excerpts, modified timestamps, and word counts; clamped the file tree to the sidebar width without horizontal scrolling; redesigned the writing status bar with a persistent top-bar Settings button; and updated the focus mode icon.
- Improved daily writing workflows: auto-save is enabled by default with persistent tabs, new notes are created in the active folder, dropped images embed via the workspace attachments folder, custom themes support letter spacing, and right-docked terminals automatically fall back to the bottom when the window is narrow.
- Added Linux Wayland rounded window corners and outer border, default `.md` file associations in Windows installers, Windows Scoop support, and the L0 extension system (`plinth-ext`).
- Improved CJK scrolling performance and hardened `plinth-cli` (workspace confinement, EOL/BOM preservation), PTY/ConPTY handling, document preview parsers, and backup safety.

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.6)

## 0.0.5 · 2026-12-06

- Move, select, and convert Markdown blocks from the gutter. Moves preserve line endings and untouched code blocks. Edit YAML properties with nested lists and objects, and transfer fields through YAML code blocks.
- Write in long lists with faster live previews. Edit tables with row and column handles, use WikiLink and slash suggestions, preview math as you type, and open images in a lightbox.
- Manage cloud folders in Files & Sync. Plinth skips online-only files while indexing and can merge non-overlapping file edits. Configure Git, GitHub, S3-compatible storage, or WebDAV as optional sync backends.
- Import Notion and Feishu exports, Word documents, and Markdown through the desktop app or CLI. Export PDF, HTML, images, or Markdown bundles, and save settings as reusable export presets.
- Improved shaping and bidirectional layout for multilingual text in the editor and previews.

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.5)

## 0.0.4 · 2026-12-05

- Redesigned theme settings. Choose separate light and dark themes, preview a randomly generated theme, and save it as a custom theme. Plinth includes six built-in themes, three light and three dark.
- Refined Markdown task lists. Empty items exit one level at a time, existing child items keep their parent, and the caret and input method follow the new blank line, including inside quotes.
- Improved Markdown table and code-block editing. Pasting multiline text keeps it in one cell, focused cells retain literal heading and task markers, and line commands stay inside code fences. Currency amounts retain their dollar signs.
- Fixed Mermaid flowcharts with arrows in both directions. Improved text and link contrast, kept the beginning of long folder names visible, and restored Command-P for Quick Open in the macOS IDEA keymap.
- Updated the app icon and the website address.

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.4)

## 0.0.3 · 2026-12-04

- Edit Markdown tables in place. Insert and remove rows and columns, sort by a column, and copy or clear a range of cells. Keyboard navigation reads rows on demand in large tables.
- Resize images inside Markdown tables, choose a code block language from its badge or while typing the opening fence, and open the outline for a standalone Markdown file.
- See table headers and column alignment in note cards and search previews. The library restores recently visited folders faster and keeps attachment labels stable as previews load.
- Use the native macOS menu bar and the reorganized desktop settings. Markdown letter spacing is adjustable, and the macOS menu bar shows the active shortcuts.
- Keep recent note edits in search results while the index updates. Desktop and CLI saves now share a workspace write lock, and the CLI reports the saved revision when its attribution metadata fails to save.
- Enable the Agent Connector through Experimental Features. The Telegram connector has been removed.
- Explore the updated Sound & Acoustics Lab demo on the website. English is at the site root, Simplified Chinese is at `/zh`, and the demo renders at the display's pixel ratio.

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.3)

## 0.0.2 · 2026-12-03

- Expanded live Markdown editing with input rules, incremental parsing on documents with reference links, smoother list editing, and fixed blank-line arrow navigation.
- Added native rendering for 7 Mermaid diagram types and full syntax highlighting inside Markdown code blocks.
- Added `.plinth/` workspace metadata, character-level AI content attribution UI, Agent settings, and bundled `plinth-cli` in macOS app/DMG packages.
- Added macOS CALayer hardware caret overlay, performance HUD, default `.md` file association, hover workspace footer, flat list/outline toggles, and a Settings entry in the sidebar workspace menu.
- Removed legacy Git GUI, SSH/WSL, Vim, and hex editor modules to keep the workspace focused on local-first Markdown writing.

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.2)

## 0.0.1 · 2026-12-02

Plinth’s first public release is a local-first Markdown workspace for macOS, Linux, and Windows.

- Open an existing folder and browse notes in the library. Your notes stay in ordinary Markdown files.
- Write with live formatting, YAML properties, WikiLinks, math, and diagrams.
- Search note titles and contents, and preview reference files alongside your notes.

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.1)
