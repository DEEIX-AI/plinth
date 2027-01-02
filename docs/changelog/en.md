## 0.1.7 · 2027-01-02

### ✨ Feature

- Auto Save now defaults to **Immediately**. In Settings, choose a delay of 1, 2, 3, 5 or 10 seconds if you prefer. If you turned Auto Save off, it stays off.
- Hover over the outline in the left page margin to jump to a heading. Pin it to keep it open.
- Press Tab at the start of a paragraph or block quote to insert two full-width or half-width spaces.
- Create a theme, style overlay, file icon set or writing template project from **Settings → Extensions → … → New Extension Project**. Creating a project leaves it uninstalled.
- Drag tools in the right sidebar to reorder them. You can move or hide each extension panel independently.
- Choose a four-character first-line indent without changing the Markdown source.
- On Windows and Linux, show File, Edit and other menus in the custom title bar. They collapse into a single button when the window gets narrow.
- On Windows, choose the system title bar and window buttons in **Settings → Appearance**.
- Use the KDE Plasma global menu to control the active Plinth window.

### ⚡ Optimization

- Updates follow the installed build. The channel selector has been removed from Settings. Stable builds only receive stable updates. To try a beta, install it from GitHub Releases.
- Reopening a workspace restores expanded folders, sidebar views, link and tag filters, and your reading position in open notes.
- The default text column is narrower, with more space around it. Settings, sidebars and extension panels now share the same control styles.
- Theme Studio preserves inherited component styles. **Plinth now loads only V2 themes.** Book requires version 1.0.1. For custom V1 themes, keep the original and convert a copy with `cargo xtask theme migrate old.toml new.toml`.

### 🐛 Fixed

- Fenced code blocks inside lists and quotes now keep their indentation and quote markers when you press Enter or select a language.
- The sidebar footer is available when you open a single file.
- If the download server is unreachable, Plinth checks GitHub for updates.
- Read-only mode stays on when you switch or open notes in the same window. Leaving the mode keeps individual file locks in place.
- After a Plinth upgrade, Extensions still lists compatible older language packs. Existing translations remain active. Missing messages and messages with incompatible arguments appear in English.
- Typewriter mode keeps the current line about 45% down the editor from the first line. You can still scroll freely to read.
- Selections stay visible across highlighted text and image source markup.
- File type switches are available when the file tree uses custom filters, even if you have never changed the visibility setting.

## 0.1.6 · 2026-12-31

### ✨ Feature

- Filter extensions by category, use the Up and Down arrows to browse their details and load a repository’s README on demand.
- Draw Mermaid architecture diagrams (`architecture-beta`) with groups, services and directional connections.
- Add math to Mermaid flowchart node labels and use `linkStyle` to change the color and width of individual connections.
- Use more AMS symbols in math expressions and draw vertical and horizontal rules in LaTeX `array` environments with `|` and `\hline`.

### ⚡ Optimization

- In Appearance, find advanced text settings under **Typography and other fonts** and edit theme source files under **Manage Local Themes**.
- Pasting a large image reserves space for it so the text below stays in place. With remote images enabled, the local preview stays visible after upload until the remote image loads.
- The workspace **Replace All** confirmation distinguishes files you can undo individually from files that will be saved directly to disk.
- Extension downloads now work with more proxies that use Fake IP mode. If an address is blocked, Plinth explains how to check your proxy settings or install from a ZIP file.
- Plinth lays out long documents in batches, skips offscreen drawing work and reuses unchanged paragraphs as you type or split a paragraph.
- When you replace selected matches, Plinth stops searching after checking the last target.
- Moving a batch of files refreshes the file tree just once.
- Starting with the default theme skips loading the other color palettes.

### 🐛 Fixed

#### Writing and navigation

- Option+Enter or Alt+Enter no longer splits a table row. Shift+Enter inserts a line break within a cell and leaves the text and selection intact when the selection spans columns.
- Turning a paragraph into a list now includes a long indented paragraph that belongs to the new list.
- Selecting an entire run of bold or italic text and choosing **Clear Formatting** now removes the surrounding markers.
- **Start New Docs with H1** now inserts `# ` in blank Markdown notes created in a writing workspace.
- The right outline scrolls to the active heading when you change sections and respects manual scrolling within the same section.
- The highlighted item no longer flickers when you open a settings dropdown.

#### Images and export

- HTTPS images on the standard port can now load through a proxy that resolves hostnames in Fake IP mode.
- Pasted and dropped images can now upload automatically when saved to a custom attachment folder outside the workspace. Copies outside the workspace are always kept.
- PDF and long PNG exports now show local SVG illustrations and omit document properties when you choose **Body Only**.
- Exporting HTML or Markdown to another folder in the workspace now adjusts local links for the destination and preserves query strings and anchors.

## 0.1.5 · 2026-12-31

While reading, follow links and explore tags in the right sidebar without losing your place in the file tree or changing your search.

Desktop usage reports are on by default. Daily reports include a random installation ID, app version, system details and a startup time range. They exclude notes, file paths and typed text. To opt out, turn off **Help Improve Plinth** in **Settings → About → Privacy**.

### ✨ Feature

#### Workspace and appearance

- Switch between Tree, Flat and Outline in the left sidebar. Expanded folders stay open when you reopen the workspace.
- Middle-click a file in the tree to open it in a new tab. Create a blank note or start from a template at the bottom of the sidebar.
- Filter Links in the right sidebar to see backlinks or outgoing links. Select a tag to see matching notes in place. Press Esc to go back.
- Add or edit properties for the current note in Properties. Right-click a heading in the outline to copy its text.
- Right-click the right sidebar toolbar to reorder tools or add Local History.
- In Workspace Appearance, choose Flat or Inset separately for the left sidebar and main area. Choose Pill or Joined for tabs. Each setting can follow the theme.
- Icon themes can change both file and interface icons. Turn off Show File Icons to hide file icons while keeping toolbar icons visible.
- On first launch, preview themes and text sizes, then create a workspace, open a folder or start a blank document.

#### Importing, writing and exporting

- Import Word documents, Markdown folders, Notion exports and Feishu exports. Review document counts, attachments and warnings before saving the import to a new folder.
- Choose two or four spaces per indent for Markdown lists, code blocks and source mode.
- Insert writing templates from plugins through the command palette or open a plugin’s template panel in the right sidebar.
- Turn off Keep Local Copy to remove copies of pasted or dropped images after automatic upload succeeds. Plinth keeps copies by default and always preserves originals and files that fail to upload.
- HTML exports now include a clickable table of contents by default. On narrow screens, expand it above the text.

### ⚡ Optimization

- Find and Replace start at the current occurrence of the word under the caret. If you select text first, Find matches it literally even when regular expressions are enabled.
- Plinth loads the workspace list on demand to keep typing and scrolling in Settings responsive when you have many workspaces.
- Hiding writing statistics skips full-document counts while you type. Show statistics again to refresh the counts from the current text.
- On macOS, switch between native menus and menus that follow your theme.
- Image previews have smoother edges at zoom levels between 1× and 2×.

### 🐛 Fixed

- In single-document mode, the More button stays in place when hovering in the top-right corner reveals the terminal button.
- Fixed cases where the caret fell out of sync with the text while typing, navigating or undoing in live preview. You can also move into blank paragraphs inside list items again.
- When the HTML copied from a web page is missing the end of your selection, Plinth pastes the full plain text. Pasting into inline code no longer adds formatting marks.
- Copying a long line from search results preserves the full line and its indentation. If the result is stale, Plinth asks you to search again and leaves the clipboard untouched.
- Mermaid flowcharts keep connections when arrows or node labels span multiple lines. Text stays in place as you zoom.
- Clicking an inline formula now puts the caret in the right place. Pressing Backspace before a closing math delimiter preserves formulas written on the opening line.
- Fixed pasting certain screenshots with transparency on Windows. Ctrl+T now inserts a table on Windows and Linux.
- If you use a stable release from 0.0.6 through 0.0.11, update to 0.1.4 first, restart, then check again. Windows installer and Linux AppImage users can update in the app. On Mac, follow the prompt to replace Plinth once.

## 0.1.4 · 2026-12-30

### 🐛 Fixed

- Fixed a startup failure on Windows when `VCRUNTIME140.dll` was missing. Plinth now starts without a separate Visual C++ runtime installation.

## 0.1.3 · 2026-12-27

Reorganize long notes by section, create notes from templates and work with tables, tasks and formulas in source view. After an automatic merge, you can review the draft you had before the merge.

On Plinth 0.1.0 through 0.1.2 stable, check for updates on the Stable channel. If you use 0.0.x or a 0.1.0 beta, save your work and quit Plinth. Install the package for the same architecture and installation method once, keeping your settings and workspaces.

### ✨ Feature

#### Sections and templates

- Drag a heading by its left handle to move the whole section, including nested headings. Hold Alt or Option to move just the heading.
- Plinth remembers collapsed sections when you reopen a note and expands them when you jump to a match, an outline entry or a heading link.
- Save a note as a workspace template, then create notes from it or type /template to insert it into the current document.
- Templates can fill in the title, date and time, set the caret position and merge properties into an existing note.

#### Markdown source view

- Move between table cells with Tab and Shift+Tab. Tab adds a row after the last cell, and the header and active column name stay visible as you scroll.
- Align table source in one step using the display widths of Latin and CJK characters, keeping each column’s alignment.
- Click a task checkbox to toggle it without leaving source view. You can undo the change.
- Peek at formulas, local images, linked notes and heading targets in place. Press Esc to dismiss the preview.
- Fold YAML or TOML front matter and fenced code blocks. Hover over a block to copy the code or open a Mermaid diagram full screen.

#### Finding and organizing files

- Press ⌘P or Ctrl+P to search file names and contents in one window. Narrow the search by folder and preview notes, code or local images alongside the results.
- Preview recent documents in the search window even when you open a single file without a workspace.
- Filter the sidebar and search results together by notes, attachments, code or custom file types. You can also respect .gitignore.
- Preview where a tab will land as you drag it into a pane in another window.

#### Images, appearance and recovery

- Set up a host under Settings → Images & Attachments → Image Upload. Right-click to upload one image or use Format → Image for a batch. Hosts include PicGo, PicList, GitHub, R2 and S3.
- Enable automatic uploads separately for each host. Only newly inserted local images qualify. Opening a note or pasting a Markdown link never triggers an upload.
- Under Settings → Appearance, open the current colors and styles in the web theme editor or export a TOML file to share or back up the theme.
- Theme authors can style window borders, shadows and content blocks and add dots, grids or ruled lines to backgrounds.
- After an automatic merge, open the notification to compare your draft before and after the merge. You can undo the merge before saving or editing further.
- Open version history, recently closed documents and recovery folders from the save status menu.

### ⚡ Optimization

#### Long notes and large files

- Editable preview now supports local UTF-8 Markdown files up to 32 MiB, up from 16 MiB, when the document passes a complexity check.
- When you type in notes with footnotes, formulas, long lists or many links, Plinth reflows nearby text where possible to reduce pauses between keystrokes.
- While you type in Markdown files of 128 KiB or more, the status bar groups word count updates and catches up when you pause.
- Wrapping, selections and the minimap reuse decoded text to reduce repeated work when scrolling or resizing large files.

#### Reading and typography

- Markdown source opens in a centered column with wrapping and indented continuations. Choose sparse, full or hidden line numbers. Comparisons still default to no wrapping.
- SVG, CSV, TSV, JSON and HTML files open in preview by default. Plinth remembers when you switch to source or split view.
- Wiki links and local file links appear as buttons, while web links and heading anchors use an underline.
- Mixed CJK and Latin text uses more consistent punctuation spacing and glyph sizes. Plinth uses true italics and bold italics when the font provides them.
- The source editor supports programming ligatures in monospaced fonts. On Windows, text follows the system’s ClearType and font smoothing settings.
- Expand and search font groups in place while previews load in the background. Adjust body weight, letter spacing, line height and paragraph spacing in typography settings.
- Use ⌘ or Ctrl with the plus and minus keys or the mouse wheel to resize Markdown preview, source and terminal text independently.

#### Diagrams, files and system integration

- Selected settings and the empty search view have clearer borders and icons in both light and dark appearances.
- Editor scrollbars widen inward on hover and drag without shifting the text.
- Mermaid diagrams show front matter titles consistently. Pie charts can move small percentages outside the circle, and multi-day Gantt charts mark dates at midnight.
- Choose how to handle a batch of dropped files once. Copies in the same workspace run in order, and you can cancel while waiting.
- Windows reuses the font catalog to reduce font scanning at startup.
- Official language packs match your Plinth version. On macOS, the application, Window and Dock menus refresh as soon as you switch languages.
- Automatic appearance on Linux follows the desktop’s light or dark preference.

### 🐛 Fixed

#### Documents and drafts

- If you edit or move a file while confirming a change of encoding, Plinth cancels the reopen and keeps your latest draft.
- If only the draft backup succeeds, the save menu makes clear that the original file is still unsaved and offers recovery options.
- Edited tabs stay open when you browse other notes after saving or undoing an edit. Files created with Save As also appear in Recent Files.
- If a cut cannot write to the clipboard, the selected text, blocks, table rows, columns or cells stay in place.
- Failed exports preserve existing files. PNG export reports images taller than 16,384 pixels and stops before it can save a cropped result.
- Inserting a template preserves YAML comments and line endings. Resizing a Bases column also keeps handwritten comments and property names.

#### Typing, lists and folding

- When you replace text across wrapped lines with an input method, the caret stays with the composition and earlier lines keep their breaks more consistently.
- Heading markers stay in place while you type. Plinth applies the heading style when you leave the paragraph, reducing jumps during editing and undo.
- When you press Enter or Backspace or adjust indentation in nested lists, headings, continuation paragraphs and child lists stay with their parent item.
- Pressing Enter twice at the end of a quote exits one level and preserves blank lines you added by hand.
- Pasting an opening code fence on a blank line above prose adds a missing closing fence so the following paragraphs stay outside the block.
- Characters typed at the end of inline code or inside unfinished front matter are preserved as entered.
- Fixed preview misalignment and crashes during edits involving multibyte text, footnotes or uncommon line endings.
- Collapsing a section clears hidden table selections so Backspace cannot erase cells you can no longer see.

#### Source, tables and diagrams

- Formatting Markdown tables preserves line endings and handles escaped pipes and inline code. Caret movement and paste respect the active cell in tables inside quotes and lists.
- Copying a long code block in source view stops at the closing fence, leaving the following paragraphs off the clipboard.
- If a Mermaid edit introduces a syntax error, Plinth keeps the last valid diagram visible, marks it as out of date and preserves its expanded state while you fix it.
- Mermaid labels keep their line breaks more reliably as you zoom. The page outline hides while viewing diagrams or images full screen and returns when you close the viewer.

#### Workspaces and system integration

- Clicking empty sidebar space keeps the current page open. Double-click the sidebar in an empty writing workspace to create a file.
- When folder monitoring is unavailable, returning to the window refreshes the file tree and Quick Open. Background settings refreshes also leave save errors visible.
- Images copied into the attachment folder follow your naming and date templates and leave existing files with the same name intact.
- Bulk note edits skip .plinth workspace data, and supported image references from older workspaces continue to work.
- When a terminal drop needs confirmation, Plinth waits before sending any file paths to the target pane. Cancelling leaves the entire batch unsent.
- Older official language packs load again. Users of the original German, French, Japanese and Korean packs can also get updates for their desktop version.

## 0.1.2 · 2026-12-23

On Plinth 0.1.0 or 0.1.1 stable, check for updates on the Stable channel. If you use 0.0.x or a 0.1.0 beta, save your work, quit Plinth and manually install the matching package once. Keep your settings and workspaces.

### ✨ Feature

- Search across a workspace to match note titles first, preview matching Markdown passages inline, and jump straight to the matching passage.
- Browse redesigned Settings with tree navigation, dedicated Appearance, Layout and Extensions views, category filters, quick theme apply, manifest editing, and clearer beta labels.
- Configure separate Latin and CJK font overrides, pick quick fonts, and apply expanded theme manifests and style overlays in the editor and HTML export.
- Compare conflicting external edits side by side and resolve them directly in the comparison view.
- Reserve bottom whitespace before a page fills, choose callout kinds from an updated menu, copy code blocks cleanly, and click rendered images to select them or open their source drawer.

### ⚡ Optimization

- Lower macOS idle memory by roughly 20% by making spare graphics surfaces purgeable while idle, and stop unnecessary idle file-watcher wakeups.
- Open large files over 64 MiB faster by computing full-file integrity hashes in the background without blocking the first frame.
- Reduce reflow, highlight scans, and incremental layout work when typing in long Markdown notes with many broken links.
- Download additional languages from the online catalog instead of bundling offline packs, and align the standalone-window sidebar with the workspace sidebar.

### 🐛 Fixed

- Protect drafts and carets across saves and sync: defer autosave during IME composition, preserve original bytes and external changes on conflict or recovery, and keep carets steady when saving or appending a final newline.
- Keep currency cells, quoted rows, pasted formulas, hard breaks, and writable lines intact across block exits and undo in Markdown.
- Reopen windows without an unintended sidebar slide animation, and honor third-party default file managers when revealing paths on Windows.
- Remove the unused local image cleanup command to simplify attachment management.

## 0.1.1 · 2026-12-22

On Plinth 0.1.0 stable, check for updates on the Stable channel. If you use 0.0.x or a 0.1.0 beta, save your work, quit Plinth and manually install the matching package once. Keep your settings and workspaces.

### ✨ Feature

- On macOS, select a Markdown file in Finder and press Space to preview it. Manage competing preview extensions in Settings → General → Finder Quick Look.
- Open a single note and expand the sidebar to browse nearby files without adding the folder to a workspace.
- In Images & Attachments, choose a save location with the system folder picker. Open Naming & Links to preview the Markdown or HTML that pasting an image will insert.

### ⚡ Optimization

- Scrolling through large Markdown documents with many headings or links is smoother. On macOS, scrolling follows the refresh rate of the current display.
- Remote images now stay blocked by default. Plinth keeps your explicit preference. Click a placeholder to open settings or retry a failed load.
- New profiles save pasted images in an `assets/` subfolder beside the document. Existing profiles keep their settings and files stay in place.
- An update action appears in the main window when a new version is available. Supported platforms can prepare updates in the background. Plinth checks for unsaved edits and file conflicts before restarting.

### 🐛 Fixed

- Pressing Enter in an empty note now moves the caret by one paragraph, even with a custom font size or line spacing.
- In Live Preview, pressing Enter twice to leave a list now leaves a blank line for typing. The next paragraph stays in place, and moving the caret no longer changes paragraph spacing.
- Keep the caret steady when typing. Toggling a task checkbox, undoing or redoing it preserves the selection and scroll position.
- Resume typing after leaving source or split view. Pressing Enter in a nested list keeps its children at the correct level.
- Restore single-file and workspace window positions separately so reopening a folder keeps its window in place.
- Separate arrows and lines that point to nested Mermaid subgraphs from those that lead to nodes inside them.

## 0.1.0 · 2026-12-20

If you're upgrading from an earlier version, save your work, quit Plinth and install the matching package once. Keep your workspaces and settings. Plinth 0.1.0 uses a new update signing key. The macOS builds use ad hoc signing without Apple notarization. The Windows installers do not include a publisher certificate.

### ✨ Feature

- Plinth is open source again under GPL-3.0-or-later. You can browse its development history, build it from source and contribute changes.
- Open local HTML files in a read-only preview, split the editor by dragging a note to an edge, and install native Windows and Linux builds on ARM64.

### ⚡ Optimization

- Get results sooner on the first search in large workspaces. On macOS, graphics initialization now overlaps with startup.

### 🐛 Fixed

- Keep the original file when a move encounters a new destination, and report incomplete workspace scans before applying bulk changes.
- Keep window controls and sidebar actions responsive as the pointer moves across the header.
- Restart through the normal quit flow when applying an update from Settings.

## 0.1.0-beta.7 · 2026-12-19

### ✨ Feature

- Drop a folder anywhere in the window to add it alongside the current workspace or open it in place. Drag notes from the sidebar or your file manager to any edge of the editor to open them in a split pane.
- Preview static `.html` files directly in Plinth, and query workspace outlines, search, and note properties from the built-in `plinth` CLI.
- Added native Linux ARM64 and Windows ARM64 installers, and lowered the Linux baseline to `glibc 2.28` (Ubuntu 20.04, Debian 10, RHEL 8, and newer).

### ⚡ Optimization

- YAML front matter now starts collapsed. Content width options in the editor's More menu match Settings, the sidebar and first tab align cleanly, confirmation dialogs include a "Don't ask again" checkbox, and native system file icons are limited to macOS to keep other installers lean.
- Faster cold startup and first-frame display. Scanning shared images across notes now runs in the background so image-heavy workspaces stay responsive.

### 🐛 Fixed

- Restored the bundled `plinth-pty` helper so the built-in terminal starts in packaged apps.
- Fixed update channel switching when rolling back across versions, clearing queued updates from another channel, and hiding the channel switch in single-channel builds.
- Fixed punctuation shortcuts during IME composition, CJK line-break handling after inline code, cursor zoom offset, and narrow popover arrow alignment.
- Hardened crash-draft recovery, export asset path checks, cross-workspace "Move to…" actions, and multi-folder note search, and fixed edge cases when dismissing the narrow-window sidebar sheet and context menus.

**Updating on Mac**　On beta.4, beta.5, or beta.6, check for updates on the beta channel. If an older version reports a signature error, save your work, quit Plinth, and install the DMG for your Mac after verifying SHA256SUMS.

## 0.1.0-beta.6 · 2026-12-17

### ✨ Feature

- Pick up a recent note from the workspace start page. A narrower window leaves more room for reference material alongside your draft.
- Preview the palettes included with a theme and choose the ones you want to use.

### ⚡ Optimization

- Upload and download icons pause their animations when you switch away from Plinth, reducing idle CPU usage.
- With multiple notes open, typing redraws less of the tab bar. File checks also run faster on Macs with Apple silicon.

### 🐛 Fixed

- Image cleanup skips attachments outside the scanned folder to protect images used by other workspaces.
- The sidebar highlight stays aligned with the selected file when clicking a note or expanding and collapsing folders.

**Updating on Mac**　If an older version reports a signature error, save your work, quit Plinth and download the DMG for your Mac from this release. Verify it against SHA256SUMS before replacing the app. On beta.4 or beta.5, check for updates on the beta channel.

## 0.1.0-beta.5 · 2026-12-16

### ✨ Feature

- Font previews — Compare installed fonts using the same sample and filter for fonts that cover every character. Download fonts from the Online tab or import TTF, OTF, and ZIP font packs for use in Plinth only.
- Writing settings — Hover over a setting to see how automatic spacing between Chinese and English, paired punctuation, or typewriter mode works as you type.
- Four new themes — Try Compass, Type, Cloud, and Study. Click a swatch to fine-tune a color, then save the result as your own theme.
- Document outline — Hover over the left margin to see your headings and click one to jump there. Pin the outline beside the text when working on a longer piece.

### ⚡ Optimization

- The sidebar now uses system file icons by default and can shrink further to give you more room to write. On Mac, you can adjust the sidebar’s translucency.
- Typing is smoother in long notes with many broken links. Workspace search skips ignored folders.
- The caret now follows clicks and arrow keys immediately in both source and live preview.

### 🐛 Fixed

- When you save a recovered draft, Plinth warns you if another app changed the file, even if its size and modification time stayed the same.
- Reference links and local version history now follow notes when you move them or rename a folder. A new note at the old path starts with its own history.
- Image cleanup now checks unsaved notes and discards outdated results if a note changes or an image is replaced before you confirm.
- Nested items and tasks keep their indentation when a numbered list goes from 9 to 10.
- Editing an empty table cell now puts text in the correct column.
- Superscripts and subscripts like `x^2^` and `H~2~O` now display as x² and H₂O.
- Editing a LaTeX formula preserves its original delimiters. Mermaid flowcharts now show separate connections and labels even when several share a line.
- Fixed an issue where installing or upgrading Plinth with the Windows MSI could uninstall Winc ([#312](https://github.com/DEEIX-AI/plinth/issues/312)).

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.5)

## 0.1.0-beta.4 · 2026-12-14

### ✨ Feature

- Redesign workspace shell with a floating editor card, top workspace switcher dropdown, collapsible in-document outline drawer, narrow-window sidebar sheet, and unified single-column `⌘P` search and command palette
- Embed Winc-style pill tabs inside the editor card, refine the collapsed sidebar header with hover-to-reveal right tools, and align flush-left joined tabs
- Adopt the MingCute icon set with smart, regular, and filled styles across the workspace and sidebar
- Add visual theme customization with synchronized TOML editing, floating color picker, multi-layer harmonious randomizer, expanded built-in presets, improved local font discovery and filters, paragraph first-line indent, and numeric typography controls with one-click Reset Defaults
- Add BiDi text direction and RTL block mirroring, and redesign the dual-mode status bar (full bar and floating capsules with customizable chips and date formats) ([#294](https://github.com/DEEIX-AI/plinth/issues/294))
- Unify spring drag-and-drop animations and refined drop-slot visuals across the file tree, tables, and tabs

### ⚡ Optimization

- Reduce Beta memory retention and per-frame scanning across live Markdown editing and workspace views
- Enable scroll blitting and damage culling in Markdown preview, eliminating blank image flashes and stabilizing scroll frame pacing
- Introduce a three-phase CPUI interaction pipeline and migrate search dialogs, keycaps, filter pills, and settings views to reusable widgets

### 🐛 Fixed

- Fix theme import error localization and prompt before replacing existing theme packages
- Fix outer-only editor card shadows, in-document outline clicks, heading marker preservation, HTML heading margins, and omit the leading icon on the Home tab
- Fix platform-relative sidebar trigger coordinates on Linux and Windows and gate native-only helpers cleanly under `wasm32`

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.4)

## 0.1.0-beta.3 · 2026-12-13

### ✨ Feature

- Add syntax-hidden seamless Markdown writing mode ([#260](https://github.com/DEEIX-AI/plinth/issues/260))
- Add New from Template, Page Setup, and Print support, plus smart quotes, smart dashes, text replacements, spell auto-correct, and sentence focus dimming in Markdown source mode ([#275](https://github.com/DEEIX-AI/plinth/issues/275))
- Allow Beta users who switch back to the Stable update channel to downgrade directly to the latest stable release in-app ([#283](https://github.com/DEEIX-AI/plinth/issues/283))

### ⚡ Optimization

- Modernize the rendering engine with a parallel glyph pool, partial damage regions with scroll blitting, HarfRust/Skrifa text shaping with LCD subpixel antialiasing, and vector/gradient primitives ([#264](https://github.com/DEEIX-AI/plinth/issues/264), [#265](https://github.com/DEEIX-AI/plinth/issues/265), [#267](https://github.com/DEEIX-AI/plinth/issues/267), [#270](https://github.com/DEEIX-AI/plinth/issues/270))
- Move rolling Beta update feeds to the dedicated `update-channels` branch and build all platforms before tagging maintenance releases ([#281](https://github.com/DEEIX-AI/plinth/issues/281))

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.3)

## 0.1.0-beta.2 · 2026-12-13

### ✨ Feature

- Overhaul Settings into 13 writing-focused sections and 4 dedicated subpages (Font Fallback Chains, Status Bar Customization, Export Presets, and Sync Profiles) with segmented controls and live interactive previews ([#246](https://github.com/DEEIX-AI/plinth/issues/246))
- Redesign the overall window layout with three presets (Minimal, Document, Workbench), a compact wireframe sidebar, a bottom workspace switcher, and inline file-tree rename ([#246](https://github.com/DEEIX-AI/plinth/issues/246))
- Add a Chinese & CJK writing typography suite (auto-spacing with two-step undo, CJK punctuation pairing and corner quotes, fullwidth prefix shortcuts, and one-click spacing formatter), 3-mode Focus Mode in live preview (Off / Sentence / Paragraph), and offline English spell checking ([#246](https://github.com/DEEIX-AI/plinth/issues/246))
- Redesign the desktop menu bar and in-window app menu with expanded writing, formatting, document, and view commands, plus a quick installed-theme switcher, multi-select Merge Notes, and a floating micro-capsule status bar ([#246](https://github.com/DEEIX-AI/plinth/issues/246))
- Add local note pinning in both tree and flat lists, protected pinned tabs, and `Cmd+/` / `Ctrl+/` to toggle Markdown source mode ([#246](https://github.com/DEEIX-AI/plinth/issues/246))
- Add visual configuration YAML writeback and embedded Markdown blocks for Obsidian Bases (`.base`), plus a bottom thumbnail strip in the image lightbox ([#247](https://github.com/DEEIX-AI/plinth/pull/247))

### ⚡ Optimization

- Optimize Obsidian Bases embedded layout, async I/O, and query evaluation ([#247](https://github.com/DEEIX-AI/plinth/pull/247))

### 🐛 Fixed

- Fix offline English negative contraction recognition in spell checking ([#272](https://github.com/DEEIX-AI/plinth/issues/272))

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.0-beta.2)

## 0.0.11 · 2026-12-19

### ✨ Feature

- Drop a folder anywhere in the window to add it alongside the current workspace or open it in place. Drag notes from the sidebar or your file manager to any edge of the editor to open them in a split pane.
- Preview static `.html` files directly in Plinth, and query workspace outlines, search, and note properties from the built-in `plinth` CLI.
- Added native Linux ARM64 and Windows ARM64 installers, and lowered the Linux baseline to `glibc 2.28` (Ubuntu 20.04, Debian 10, RHEL 8, and newer).

### ⚡ Optimization

- YAML front matter now starts collapsed. Content width options in the editor's More menu match Settings, the sidebar and first tab align cleanly, confirmation dialogs include a "Don't ask again" checkbox, and native system file icons are limited to macOS to keep other installers lean.
- Faster cold startup and first-frame display. Scanning shared images across notes now runs in the background so image-heavy workspaces stay responsive.

### 🐛 Fixed

- Restored the bundled `plinth-pty` helper so the built-in terminal starts in packaged apps.
- Fixed update channel switching when rolling back across versions, clearing queued updates from another channel, and hiding the channel switch in single-channel builds.
- Fixed punctuation shortcuts during IME composition, CJK line-break handling after inline code, cursor zoom offset, and narrow popover arrow alignment.
- Hardened crash-draft recovery, export asset path checks, cross-workspace "Move to…" actions, and multi-folder note search, and fixed edge cases when dismissing the narrow-window sidebar sheet and context menus.

## 0.0.10 · 2026-12-16

### ✨ Feature

- Pick up a recent note from the workspace start page. A narrower window leaves more room for reference material alongside your draft.
- Preview the palettes included with a theme and choose the ones you want to use.

### ⚡ Optimization

- Upload and download icons pause their animations when you switch away from Plinth, reducing idle CPU usage.
- With multiple notes open, typing redraws less of the tab bar. File checks also run faster on Macs with Apple silicon.

### 🐛 Fixed

- Image cleanup skips attachments outside the scanned folder to protect images used by other workspaces.
- The sidebar highlight stays aligned with the selected file when clicking a note or expanding and collapsing folders.

## 0.0.9 · 2026-12-16

### 🐛 Fixed

- Image cleanup now stays within the folder it scanned. Plinth stops the cleanup if it cannot read every note in that folder or if the results change before you confirm.
- Plinth pauses iCloud transfer animations when you switch away and stops drawing folder transitions after you open a note. This reduces background CPU usage.

## 0.0.8 · 2026-12-12

### ✨ Feature

- Add an in-app Stable / Beta update channel switcher in Settings › General › Updates so users can opt into Beta builds early ([#266](https://github.com/DEEIX-AI/plinth/issues/266))
- Add native Obsidian Bases (`.base`) database view preview and two-way property editing ([#256](https://github.com/DEEIX-AI/plinth/issues/256))
- Add local version history snapshots, an Always on Top toggle in the View menu, and a command to clear recent items ([#223](https://github.com/DEEIX-AI/plinth/issues/223))
- Support detaching and merging tabs across windows and reopening recently closed drafts ([#217](https://github.com/DEEIX-AI/plinth/issues/217))
- Add heading search in Quick Open, Tab escape for inline Markdown formatting, Setext heading support in Outline, and expanded file-open preferences ([#222](https://github.com/DEEIX-AI/plinth/issues/222))
- Automatically recalculate relative image and link paths when copying across notes, insert relative links when dragging files into prose, and add unused image cleanup ([#220](https://github.com/DEEIX-AI/plinth/issues/220), [#221](https://github.com/DEEIX-AI/plinth/issues/221))
- Automatically archive discarded unsaved drafts for 30 days to protect against accidental loss ([#218](https://github.com/DEEIX-AI/plinth/issues/218))
- Add startup behavior and default folder preferences, remember draft sidebar state, unify New Window and encoding menu entries, and persist folderless window sessions ([#195](https://github.com/DEEIX-AI/plinth/issues/195), [#213](https://github.com/DEEIX-AI/plinth/issues/213))
- Add an independent toggle for Markdown code block line numbers ([#203](https://github.com/DEEIX-AI/plinth/issues/203))
- Center newly opened Settings windows over their source window ([#224](https://github.com/DEEIX-AI/plinth/issues/224))
- Add native Word (`.docx`) XML reading and import support and unify library file card styling ([#182](https://github.com/DEEIX-AI/plinth/issues/182))
- Add folder hover action icons, sidebar drag reordering, and card dragging, plus spring animations, delayed handles, and edge autoscroll for Markdown block dragging ([#181](https://github.com/DEEIX-AI/plinth/issues/181), [#185](https://github.com/DEEIX-AI/plinth/issues/185), [#202](https://github.com/DEEIX-AI/plinth/issues/202))

### ⚡ Optimization

- Move sync, import, export, and move-to-trash operations off the UI thread for smoother everyday editing ([#49](https://github.com/DEEIX-AI/plinth/issues/49))
- Align Markdown reading margins to consistent vertical rails and unify vertical spacing rhythm ([#184](https://github.com/DEEIX-AI/plinth/issues/184))
- Slim down release installers by removing unused dependencies and excluding deferred experimental modules from default builds ([#176](https://github.com/DEEIX-AI/plinth/issues/176), [#178](https://github.com/DEEIX-AI/plinth/issues/178))

### 🐛 Fixed

- Fix `plinth-cli` rejecting `--workspace` before `theme`/`import` subcommands and prevent `outline` from misparsing YAML/TOML frontmatter ([#262](https://github.com/DEEIX-AI/plinth/issues/262))
- Fix potential hangs during Windows single-instance window handoff by using timed asynchronous named-pipe communication ([#51](https://github.com/DEEIX-AI/plinth/issues/51))
- Fix plain-text paste escaping, HTML table pasting, inline delimiter pairing, clipboard file path decoding, and multi-format copy options ([#196](https://github.com/DEEIX-AI/plinth/issues/196), [#215](https://github.com/DEEIX-AI/plinth/issues/215))
- Fix external file opens overwriting the active workspace, new-window file routing, nested workspace opens across windows, leftover draft backups after closing a folder, and move-to-trash edge cases ([#193](https://github.com/DEEIX-AI/plinth/issues/193), [#209](https://github.com/DEEIX-AI/plinth/issues/209), [#210](https://github.com/DEEIX-AI/plinth/issues/210), [#219](https://github.com/DEEIX-AI/plinth/issues/219))
- Fix cache and backlink sync on case-only renames, prompt to recreate externally deleted files, close broken symlink tabs, preserve original file encoding when saving both conflict copies, and fix focus, reload, baseline, and read-only recovery bugs in conflict resolution ([#208](https://github.com/DEEIX-AI/plinth/issues/208), [#211](https://github.com/DEEIX-AI/plinth/issues/211), [#212](https://github.com/DEEIX-AI/plinth/issues/212), [#214](https://github.com/DEEIX-AI/plinth/issues/214))
- Fix add-property input positioning on notes without existing frontmatter ([#189](https://github.com/DEEIX-AI/plinth/issues/189))
- Fix disappearing list markers when focusing inline-formatted list items and missed preceding blocks during incremental Markdown reparsing ([#180](https://github.com/DEEIX-AI/plinth/issues/180), [#183](https://github.com/DEEIX-AI/plinth/issues/183))
- Fix font family resolution to prefer Regular faces instead of bold or italic variants ([#201](https://github.com/DEEIX-AI/plinth/issues/201))

[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.0.8)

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
