## Common

workspace-open-folder-first = Open a folder first
workspace-no-open-file = No file is open
workspace-list-separator = { ", " }
workspace-quoted-name = “{ $name }”

## File tree and sidebar

workspace-tree-expand-limit = Too many folders. Only the first { $count } were expanded.
workspace-tree-invalid-name = Invalid name
workspace-tree-name-taken = An item with this name already exists
workspace-tree-cannot-rename = This item can’t be renamed
workspace-tree-cannot-move = This item can’t be moved
workspace-tree-move-into-itself = Can’t move an item into itself
workspace-tree-name-taken-in = “{ $folder }” already contains an item with this name
workspace-tree-target-outside = The destination isn’t in the current folder
workspace-tree-copy-into-itself = Can’t copy an item into itself
workspace-tree-cannot-copy = This item can’t be copied
workspace-tree-tool-new-file = New File
workspace-tree-tool-new-folder = New Folder
workspace-tree-tool-refresh = Refresh
workspace-tree-tool-collapse-all = Collapse All
workspace-tree-tool-locate = Locate
workspace-sidebar-files = Files
workspace-sidebar-search = Search
workspace-outline-title = Outline
workspace-flat-empty-body = No additional text
workspace-sidebar-no-folder = No Folder Open
workspace-tree-open-hint-key = { $key } to open a file or folder
workspace-tree-open-hint = Open a file or folder
workspace-tree-open-folder-hint-key = { $key } to open a folder
workspace-tree-open-folder-hint = Open a folder
workspace-tree-empty = This folder is empty
workspace-tree-empty-hint = Double-click here to create a file
workspace-tree-rename-file-title = Rename File
workspace-tree-rename-folder-title = Rename Folder
workspace-tree-rename-label = Name
workspace-tree-rename-placeholder = New name
workspace-tree-rename-button = Rename
workspace-tree-create-placeholder = Name (use / to create subfolders)
workspace-tree-copy-failed = Couldn’t copy “{ $name }”: { $error }
workspace-tree-copying-file = Copying “{ $name }”… { $done } of { $total }
workspace-tree-copying-folder = Copying “{ $name }”… { $done } copied
workspace-tree-copy-canceled = Copy canceled
workspace-tree-move-confirm-one = Move “{ $name }” to “{ $folder }”?
workspace-tree-move-confirm-many = { $count ->
        [one] Move { $count } item to “{ $folder }”?
       *[other] Move { $count } items to “{ $folder }”?
    }
workspace-tree-move = Move
workspace-tree-dont-ask = Don’t ask again
workspace-tree-copy-retained = Copied to { $path }, but couldn’t move the original to the { common-trash }. Both copies remain—check both before removing either. { $error }
workspace-tree-move-failed = Couldn’t move “{ $name }”: { $error }
workspace-tree-drag-items = { $count ->
        [one] { $count } item
       *[other] { $count } items
    }
workspace-tree-drag-copy = Copy { $name }

## Open folder

workspace-open-folder-where = Where do you want to open “{ $name }”?
workspace-open-folder-where-detail = Opening it in this window closes “{ $current }” and its tabs and terminals.
workspace-open-folder-this-window = This Window
workspace-open-folder-new-window = New Window

## Start page

workspace-start-settings = Settings
workspace-start-quick-open = Quick Open
workspace-start-new-file = New Document
properties-title = Properties
properties-date-display = { $year }-{ $month }-{ $day }
properties-calendar-month = { $year }-{ $month }
properties-weekdays = Su|Mo|Tu|We|Th|Fr|Sa
properties-today = Today
properties-clear = Clear
properties-invalid-value = This value does not match the property type
properties-choice-placeholder = Find or create an option…
properties-choice-caption = Select or create an option
properties-choice-empty = Type a name to create the first option
properties-choice-create = ＋  Create “{ $name }”
properties-add = Add property
properties-edit = Edit property
properties-name = Name
properties-name-placeholder = e.g. Author
properties-type = Type
properties-value = Value
properties-options = Options
properties-apply = Apply
properties-text = Text
properties-number = Number
properties-checkbox = Checkbox
properties-boolean = Boolean
properties-date = Date
properties-url = URL
properties-link = Link
properties-list = Text list
properties-array = Array
properties-object = Object
properties-null = Null
properties-add-item = Add item
properties-source-done = Done
properties-source-cancel = Cancel
properties-convert-to = Convert to
properties-reset-to = Reset to
properties-inline-flow = Inline flow
properties-insert-above = Insert above
properties-insert-below = Insert below
properties-select = Select
properties-multi-select = Multi-select
properties-check = Check
properties-uncheck = Uncheck
properties-unsupported-value = Complex YAML (preserved)
properties-item-placeholder = Add an item
properties-remove-item = Remove item
properties-delete-field = Delete property
properties-view-source = YAML source
properties-tab-fields = Fields
properties-tab-yaml = YAML
properties-empty-value = Empty
properties-invalid-yaml = Enter valid YAML properties before leaving the editor.
properties-cannot-edit = Couldn’t update this property safely. The existing YAML wasn’t changed—edit it in the YAML tab instead.
properties-move-up = Move up
properties-move-down = Move down
properties-toggle-list-style = Switch list style (inline / block)
properties-list-to-block = Switch to block list
properties-list-to-inline = Switch to inline list
properties-reset-warning = The current value can’t be kept for this type and will be cleared when you click Apply.

workspace-note-links-loading = Loading note links…
workspace-note-link-choose = Choose a note for this link…
workspace-notebook-search-empty = No matching notes
workspace-add-notebook = Open Folder…
workspace-new-managed = New Workspace…
workspace-manage-workspaces = Manage Workspaces…
workspace-personal-name = Personal
workspace-show-in-finder = Show in Finder
workspace-pin = Pin Workspace
workspace-unpin = Unpin Workspace
workspace-hide-from-list = Remove from List
workspace-hidden-toast = Removed “{ $name }” from the workspace list (local files untouched)
workspace-icloud-online-only = In iCloud only. Downloads when opened.
workspace-icloud-downloading = Downloading from iCloud
workspace-icloud-upload-issue = iCloud couldn’t upload “{ $name }”. Check its status in Finder.
workspace-library-create-failed = Could not create the note: { $error }
workspace-start-open-folder = Open…
workspace-start-empty = No recent items
workspace-start-version = Version { $version }
workspace-start-section-recent = Recent
workspace-start-recent-more = Show more
workspace-start-recent-less = Show less

## Global search

workspace-search-placeholder = Search
workspace-search-replace-placeholder = Replace
workspace-search-include = Include
workspace-search-include-example = e.g. src, *.rs
workspace-search-exclude = Exclude
workspace-search-include-ignored = Search Ignored Files (excluded by .gitignore and similar rules)
workspace-search-exclude-example = e.g. *.min.js, docs
workspace-search-searching = Searching…
workspace-search-summary = { $total ->
        [one] { $total }{ $more } result
       *[other] { $total }{ $more } results
    } in { $files ->
        [one] { $files } file
       *[other] { $files } files
    }
workspace-search-summary-searching = { $total ->
        [one] { $total }{ $more } result
       *[other] { $total }{ $more } results
    } in { $files ->
        [one] { $files } file
       *[other] { $files } files
    }, searching…
workspace-search-no-results = No results found
workspace-search-no-results-hint = Try different keywords, or adjust the match options and filters
workspace-search-no-results-hint-ignored = Try other keywords or match options. Ignored files are skipped; expand Filter files to turn them on next to Exclude.
workspace-search-not-utf8 = Not UTF-8 encoded; can’t replace
workspace-search-tool-refresh = Search again
workspace-search-tool-clear = Clear search results
workspace-search-hide-filters = Hide filters
workspace-search-filter-files = Filter files
workspace-search-row-replace-all = Replace all
workspace-search-row-replace = Replace
workspace-search-row-dismiss = Remove from results
workspace-search-regex-error = Invalid regular expression: { $error }
workspace-search-include-error = Invalid include pattern: { $error }
workspace-search-exclude-error = Invalid exclude pattern: { $error }
workspace-search-line-copied = Line copied
workspace-search-copy-stale = Could not copy this line. Search again.

## Global replace

workspace-replace-all-busy = The previous Replace All hasn’t finished; try again later
workspace-replace-all-searching = The search hasn’t finished; try Replace All again later
workspace-replace-all-too-many = More than { $max } results; narrow the search before replacing all
workspace-replace-all-nothing = No results to replace
workspace-replace-all-confirm-delete = Delete { $total ->
        [one] { $total } match
       *[other] { $total } matches
    } in { $files ->
        [one] { $files } file
       *[other] { $files } files
    }?
workspace-replace-all-confirm = Replace { $total ->
        [one] { $total } match
       *[other] { $total } matches
    } in { $files ->
        [one] { $files } file
       *[other] { $files } files
    } with “{ $replacement }”?
workspace-replace-all-button = Replace All
workspace-replace-all-delete-button = Delete Matches
workspace-replace-all-warning = { $opened ->
        [one] { $opened } open file will stay unsaved.
       *[other] { $opened } open files will stay unsaved.
    } Undo applies to each open file separately. { $closed ->
        [one] { $closed } closed file will be saved directly to disk.
       *[other] { $closed } closed files will be saved directly to disk.
    } Restore closed files from Local Version History.
workspace-replace-all-warning-open = Changes will stay unsaved. Use Undo in each open file separately.
workspace-replace-all-warning-closed = Changes will be saved directly to disk after a Local Version History snapshot. Editor Undo cannot reverse these changes.
workspace-replace-all-changed = The search results have changed; run Replace All again
workspace-replace-all-done = Replaced { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    } in { $files ->
        [one] { $files } file
       *[other] { $files } files
    }
workspace-replace-all-unsaved = , { $opened } of them open and not yet saved
workspace-replace-all-stale = { $stale ->
        [one] ; { $stale } changed after the search and wasn’t replaced
       *[other] ; { $stale } changed after the search and weren’t replaced
    }
workspace-replace-all-failed = { $count ->
        [one] ; { $count } file wasn’t replaced ({ $error })
       *[other] ; { $count } files weren’t replaced ({ $error })
    }
workspace-replace-stale = The file changed after the search and this no longer matches; search again
workspace-replace-failed = Couldn’t replace: { $error }
workspace-replace-failed-file = { $name }: { $error }

## Find bar and prompt bar

workspace-find-regex-invalid = Invalid regex
workspace-find-searching = Searching…
workspace-find-no-results = No results
workspace-find-count = { $count ->
        [one] { $count }{ $more } match
       *[other] { $count }{ $more } matches
    }
workspace-find-placeholder = Find
workspace-find-replace-placeholder = Replace
workspace-find-match-case = Match case
workspace-find-whole-word = Match whole word
workspace-find-use-regex = Use regular expression
workspace-find-previous = Previous match
workspace-find-next = Next match
workspace-find-filter-lines = Show only matching lines
workspace-find-close = Close
workspace-find-replace = Replace
workspace-find-replace-all = Replace all
workspace-goto-title = Go to Line
workspace-goto-placeholder = line:column
workspace-goto-total = { $count ->
        [one] { $count } line
       *[other] { $count } lines
    }
workspace-notice-cancel = Cancel
workspace-notice-release-notes = View Release Notes
workspace-release-notes-title = Release Notes
workspace-release-notes-missing = There are no release notes for { $version } yet. Earlier releases are shown below.
workspace-release-notes-updated = Plinth was updated to { $version }

## Quick open

workspace-picker-languages = { $count ->
        [one] { $count } language
       *[other] { $count } languages
    }
workspace-picker-commands = { $count ->
        [one] { $count } command
       *[other] { $count } commands
    }
workspace-picker-symbols = { $count ->
        [one] { $count } symbol
       *[other] { $count } symbols
    }
workspace-picker-headings = { $count ->
        [one] { $count } heading
       *[other] { $count } headings
    }
workspace-picker-folder-count = { $count ->
        [one] { $count } folder
       *[other] { $count } folders
    }
workspace-picker-files-matched = { $total ->
        [one] { $matched } / { $total } file
       *[other] { $matched } / { $total } files
    }
workspace-picker-files = { $count ->
        [one] { $count } file
       *[other] { $count } files
    }
workspace-picker-placeholder = Search files, workspaces, settings or commands…
workspace-picker-unified-results = { $count ->
        [one] { $count } result
       *[other] { $count } results
    }
workspace-search-dialog-placeholder-home = Search files, workspaces, settings or commands…
workspace-picker-no-results = No matching results
workspace-search-command = Command
workspace-search-run = Run
workspace-search-workspace = Workspace
workspace-search-open-document = Open document
workspace-picker-group-files = Document
workspace-picker-confirm-enter = Press { common-key-enter } again to confirm
workspace-picker-indexing = Indexing files…
workspace-picker-goto-line-column = Go to line { $line }, column { $column }
workspace-picker-goto-line = Go to line { $line }
workspace-picker-folder-empty = No files in this folder
workspace-picker-no-matching-files = No matching files. Ignored files aren’t searched.
workspace-picker-recently-opened = Recently opened
workspace-picker-no-matching-commands = No matching commands
workspace-picker-no-matching-languages = No matching languages
workspace-picker-recently-used = Recently used
workspace-picker-symbols-too-large = File too large to list symbols
workspace-picker-no-symbols = No symbols found in this file
workspace-picker-no-matching-symbols = No matching symbols
workspace-picker-folders-placeholder = Search by name or path…
workspace-picker-languages-placeholder = Select a language…
workspace-picker-folders-new-window = { $platform ->
    [macos] ⌥↩
   *[other] Alt+Enter
} Open in New Window
workspace-picker-no-recent-folders = No recently opened folders or files
workspace-picker-no-matching-folders = No matching folders or files
workspace-conflict-modified = “{ $name }” was changed by another app

## Tooltips

workspace-tip-expand = Expand
workspace-tip-collapse = Collapse
workspace-tip-right-sidebar-show = Show Right Sidebar
workspace-tip-right-sidebar-hide = Hide Right Sidebar
workspace-tip-search = Search
workspace-tip-new-note = New Note
workspace-tip-sort = Sort and Display
workspace-tip-flat = Flat
workspace-tip-tree = Tree
workspace-tip-settings = Settings
workspace-tip-menu = Menu
workspace-tip-more = More
workspace-tip-readonly = Document is read-only and protected from edits
workspace-tip-replace = Replace
workspace-tip-hide-replace = Hide Replace
workspace-tip-terminal-show = Terminal
workspace-tip-terminal-hide = Hide Terminal
workspace-tip-maximize = Maximize
workspace-tip-restore = Restore
workspace-tip-previous-change = Previous
workspace-tip-next-change = Next
workspace-tip-diff-inline = Inline
workspace-tip-diff-side-by-side = Side by Side
workspace-tip-expand-unchanged = Expand
workspace-tip-collapse-unchanged = Collapse
workspace-tip-all-tabs = All Tabs

## Status bar

workspace-status-spaces = Spaces: { $size }
workspace-update-downloading = Downloading
workspace-status-update = Update
workspace-update-restart-tip = Restart to finish updating · v{ $version }
workspace-update-restarting = Preparing to restart…
workspace-update-save-first = Resolve unsaved changes or file conflicts in “{ $name }” before restarting.
workspace-update-restart-failed = Couldn’t restart. Try again later or quit Plinth to finish updating.
workspace-status-update-verifying = Verifying
workspace-status-update-restart = Restart
workspace-status-update-retry = Retry
workspace-status-update-pacman = Run sudo pacman -Syu to update Plinth
workspace-status-update-scoop = Run scoop update plinth to update Plinth
workspace-status-not-shown = Not shown: { $features }
workspace-status-position-selected = { $position } ({ $count } selected)
workspace-status-words =
    { $count ->
        [one] { $count } word
       *[other] { $count } words
    }
workspace-status-words-selected = { $selected } / { $count } words
workspace-status-chars =
    { $count ->
        [one] { $count } char
       *[other] { $count } chars
    }
workspace-status-chars-selected = { $selected } / { $count } chars
workspace-status-lines =
    { $count ->
        [one] { $count } line
       *[other] { $count } lines
    }
workspace-status-read-time = ~{ $minutes } min read
workspace-status-date-just-now = Just now
workspace-status-date-minutes-ago = { $minutes }m ago
workspace-status-date-today = Today { $time }
workspace-status-date-yesterday = Yesterday { $time }
workspace-status-no-document = No document open
workspace-status-selections = { $count ->
        [one] { $count } selection
       *[other] { $count } selections
    }
workspace-status-selections-chars = { $count ->
        [one] { $count } selection ({ $chars } selected)
       *[other] { $count } selections ({ $chars } selected)
    }
workspace-status-readonly = Read-Only
workspace-status-large-file = Large File
workspace-status-saving = Saving…
workspace-status-unsaved = Unsaved
workspace-status-editing = Editing
workspace-status-saved = Saved
workspace-status-outline-tip = Jump to heading in current document
workspace-status-outline-empty = No headings in document
workspace-status-position-tip = Go to line
workspace-status-modified = Last modified
workspace-status-created = Created
workspace-status-save-state-tip = File status, version history, and reveal location
workspace-status-save-saved-title = Saved to disk
workspace-status-save-backed-up = Draft backed up. Changes haven’t been saved to the file.
workspace-status-save-backed-up-local = Draft backed up. No file created yet.
workspace-status-save-conflict = External changes need review
workspace-status-save-unsaved-title = Unsaved changes
workspace-status-save-unsaved-local = Unsaved document (not yet saved to disk)
workspace-status-recovery = Recover Documents
workspace-status-open-history = Browse Version History…
workspace-status-toggle-readonly = Read-Only Mode
workspace-status-encoding-tip = Encoding and line endings
workspace-status-encoding-header = Encoding: { $encoding }
workspace-status-eol-lf = Unix Line Ending (LF)
workspace-status-eol-crlf = Windows Line Ending (CRLF)
workspace-status-reopen-encoding = Reopen with Encoding
workspace-status-save-encoding = Save with Encoding
workspace-status-spell-issues =
    { $count ->
        [one] 1 issue
       *[other] { $count } issues
    }
workspace-status-spell-clean = No spelling issues
workspace-status-spell-tip = Spell check actions
workspace-status-spell-jump-first = Jump to First Issue
workspace-status-spell-check-now = Recheck Document
workspace-status-spell-as-you-type = Check Spelling While Typing
workspace-status-focus-tip = Cycle Focus Mode
workspace-status-typewriter-tip = Toggle Typewriter Mode
workspace-status-text-direction-tip = Choose Text Direction
workspace-status-direction-auto = Auto
workspace-status-direction-ltr = LTR
workspace-status-direction-rtl = RTL
workspace-status-stats-words = Words: { $value }
workspace-status-stats-chars = Characters (No Spaces): { $value }
workspace-status-stats-chars-spaces = Characters (With Spaces): { $value }
workspace-status-stats-lines = Lines: { $value }
workspace-status-stats-read-time = Reading Time: ~{ $minutes } min
workspace-reopen-discard = Discard Changes and Reopen
workspace-reopen-confirm = Discard changes and reopen with a different encoding?
workspace-reopen-confirm-detail = All unsaved changes will be lost.
workspace-reopen-dirty = There are unsaved changes; save or undo them before reopening
workspace-reopen-changed = Document changed. Reopen canceled.
workspace-reopen-failed = Couldn’t reopen: { $error }
workspace-reopen-lossy = Some content couldn’t be decoded as { $encoding }; opened as read-only
workspace-indent-detected = Detected indentation from content: { $indent }

## Breadcrumbs

workspace-breadcrumb-read-failed = Couldn’t read: { $error }
workspace-breadcrumb-empty = Empty folder
workspace-breadcrumb-more = { $count ->
        [one] { $count } more item not shown
       *[other] { $count } more items not shown
    }
workspace-key-path-copied = Copied { $path }
workspace-key-path-none = The cursor isn’t in a JSON, YAML, or TOML key

## Compare files

workspace-compare-read-failed = Couldn’t read “{ $name }”: { $error }
workspace-compare-too-large = “{ $name }” is too large to compare
workspace-compare-binary = “{ $name }” is a binary file and can’t be compared
workspace-compare-identical = “{ $left }” and “{ $right }” are identical

## Opening and saving files

workspace-open-default-app-failed = Couldn’t open with the default app: { $error }
workspace-reveal-failed = { $action } failed: { $error }
workspace-add-folder-none = Open a folder first
workspace-add-folder-remote = Adding folders isn’t supported for remote folders yet
workspace-add-folder-overlaps = That folder is already in the window, or contains a folder that is
workspace-open-overlaps-window = { $name } overlaps { $other }, which is open in this window; it was not opened again
workspace-add-folder-failed = Couldn’t add “{ $name }”: { $error }
workspace-add-folder-skipped = These folders are no longer available and were not restored: { $names }
workspace-group-rename-title = Rename This Folder Group
workspace-group-rename-label = Name
workspace-group-rename-placeholder = Leave empty to use the folder name
workspace-group-rename-button = Rename
workspace-group-count = { $name } +{ $count }
workspace-drop-folder-ask = Add “{ $name }” as a folder, or open it?
workspace-drop-folder-ask-copy = Add “{ $name }” as a folder, or copy it into “{ $folder }”?
workspace-drop-folder-ask-detail = An added folder is listed beside the current one; opening replaces the current folder.
workspace-drop-folder-add = Add to Workspace
workspace-drop-folder-open = Open Folder
workspace-drop-folder-copy = Copy Here
workspace-drop-folder-copy-detail = Adding lists the folder beside the current one without changing files on disk. Copying duplicates its contents into the target folder.
workspace-terminal-app-fallback = Terminal
workspace-open-app-failed = Couldn’t open “{ $app }”: { $error }
workspace-deleted-on-disk-key = “{ $name }” was deleted from disk and wasn’t auto-saved; press { $key } to recreate it
workspace-watch-limit = “{ $name }” has too many folders to watch live and updates when you return to the window; raise fs.inotify.max_user_watches in the distribution
workspace-deleted-on-disk = “{ $name }” was deleted from disk and wasn’t auto-saved. Save it to recreate the file.
workspace-deleted-banner = “{ $name }” was deleted on disk
workspace-deleted-recreate = Recreate
workspace-deleted-close = Close Tab
workspace-deleted-recreate-title = Recreate “{ $name }”?
workspace-deleted-recreate-detail = This file and any removed parent folders no longer exist on disk. Recreate them with the contents of this tab?
workspace-deleted-recreate-confirm = Recreate File
workspace-deleted-tabs = { $names } were deleted from disk
workspace-save-as-dirty-elsewhere = Couldn’t save as “{ $name }”: that file has unsaved changes in another tab
workspace-save-conflict = Couldn’t save “{ $name }”: the file was changed by another app; choose which version to keep first
workspace-save-failed = Couldn’t save “{ $name }”: { $error }
workspace-notice-save-as = Save As…
workspace-save-locked = Another save is in progress in this workspace. Try saving again in a moment.
workspace-saved = Saved { $name }
workspace-drop-to-open = Drag a file or folder into the window to open it
workspace-picker-unavailable = No file chooser is available. Install xdg-desktop-portal, or drag files and folders into the window to open them
workspace-picker-failed = Couldn’t open the file chooser: { $error }
workspace-switch-folder-changed = The destination folder changed. The current window was kept open.
workspace-open-folder-failed = Couldn’t open folder “{ $name }”: { $error }
workspace-recent-missing = Couldn’t find “{ $path }”; removed it from the recent list
workspace-folder-missing = Couldn’t find “{ $path }”
workspace-jump-list-recent = Recent Folders
workspace-jump-list-recent-files = Recent Files
workspace-reloaded = Reloaded { $names }
workspace-links-skipped = { $files ->
        [one] Skipped 1 note that changed or could not be written safely. Check its links.
       *[other] Skipped { $files } notes that changed or could not be written safely. Check their links.
    }
workspace-links-updated = { $links ->
        [one] Updated 1 link
       *[other] Updated { $links } links
    } in { $files ->
        [one] 1 note
       *[other] { $files } notes
    }
workspace-disk-conflicts = { $names } changed on disk and conflict with unsaved changes; switch to each tab to choose which version to keep

## Closing

workspace-close-save-one = Do you want to save the changes you made to “{ $name }”?
workspace-close-save-recoverable = “Don’t Save” leaves the original files unchanged. Nonempty text drafts are kept for 30 days in Settings → Files → Recover Drafts.
workspace-close-save-detail = Your changes will be lost if you don’t save them.
workspace-close-save = Save
workspace-close-more-files = { $count ->
        [one] …and { $count } more file
       *[other] …and { $count } more files
    }
workspace-close-save-many = { $count ->
        [one] Do you want to save the changes to the following { $count } file?
       *[other] Do you want to save the changes to the following { $count } files?
    }
workspace-close-save-all = Save All
workspace-close-dont-save = Don’t Save
workspace-reopen-tab-none = No closed tabs to reopen

## Notices and window

workspace-font-missing-key = Couldn’t use the configured fonts { $fonts }; using the default font instead (press { $key } to open Settings)
workspace-font-missing = Couldn’t use the configured fonts { $fonts }; using the default font instead
workspace-font-missing-item = { $key } “{ $name }”
workspace-font-unusable = This font can’t be used; choose another font
workspace-stdin-title = Standard Input
workspace-stdin-read-failed = Couldn’t read standard input: { $error }
workspace-stdin-truncated = Only the first { $size } MB of standard input was read
workspace-backup-locked = This folder is open in another Plinth window; unsaved changes in this window won’t be backed up automatically
workspace-backup-unreadable = Some drafts could not be restored. Check the backup files at { $paths }.
workspace-backup-interrupted = The backup task stopped before confirming the write.
workspace-backup-unavailable = The draft backup is unavailable. Keep the tab open and try saving a copy.
workspace-backup-failed = Couldn’t back up unsaved changes: { $error }
workspace-notebook-more-folders = More Folders…
workspace-search-scope-name = File name
workspace-search-scope-content = Full text
workspace-search-name-results =
    { $files ->
        [one] { $files }{ $more } matching file
       *[other] { $files }{ $more } matching files
    }
workspace-notebook-open-tabs = Open Documents
workspace-notebook-open-folder = Open Folder…
workspace-search-scope = Scope
workspace-search-start-name = Search note file names
workspace-search-start-content = Search note contents
workspace-search-show-more = Show { $count } more
workspace-tree-name-ascending = Name · A to Z
workspace-tree-name-descending = Name · Z to A
workspace-tree-show-hidden = Show Hidden Files
workspace-tree-respect-gitignore = Respect .gitignore
workspace-tree-hide-code-config = Hide Code & Config Files
workspace-notebook-new-tab = New Tab
workspace-notebook-flat-empty = No notes in this folder yet
workspace-notebook-time-just-now = Just now
workspace-notebook-time-minutes = { $count }m ago
workspace-notebook-time-hours = { $count }h ago
workspace-notebook-time-yesterday = Yesterday
workspace-notebook-time-days = { $count } days ago

properties-copy-yaml = Copy as YAML code block
properties-paste-yaml = Paste YAML code block
properties-conversion-resets = Requires resetting the value

workspace-reload-all-detail = { $count ->
        [one] 1 open file has unsaved changes. Reloading will discard those changes.
       *[other] { $count } open files have unsaved changes. Reloading will discard those changes.
    }
workspace-reload-all-discard = Discard Changes and Reload
workspace-save-all-conflicts = { $count ->
        [one] Skipped 1 file because it changed or is missing on disk. Review it before saving.
       *[other] Skipped { $count } files because they changed or are missing on disk. Review them before saving.
    }

workspace-picker-path-not-found = The file does not exist at that path

menu-open-default-app = Open with Default App

menu-copy-image-pixels = Copy Image
menu-copy-link-text = Copy Link Text
menu-copy-link-address = Copy Link Address
menu-copy-heading = Copy Heading Text
menu-image-pixels-copied = Image copied
menu-copy-image-failed = Could not copy the image

menu-copy-folder-prompt = Copy Folder Contents as Markdown
workspace-prompt-no-files = This folder has no eligible text files
workspace-prompt-copied = { $count ->
        [one] Copied 1 text file
       *[other] Copied { $count } text files
    }
workspace-prompt-copied-limited = { $count ->
        [one] Copied 1 text file and reached the clipboard export limit
       *[other] Copied { $count } text files and reached the clipboard export limit
    }

workspace-tree-modified-order = Modified Time (Newest First)
workspace-new-tab = New tab
workspace-recent-cleared = Cleared recent files and folders
workspace-local-history-placeholder = Filter local snapshots by time or snippet…
workspace-local-history-empty = No local snapshots for this file yet (created on save)
workspace-legacy-history-incomplete = Some older workspace versions could not be shown. The history may be incomplete, unavailable, or too large.
workspace-local-history-read-failed = Could not read this version. The document was left unchanged.
workspace-history-unavailable = Local history is unavailable. The file was left unchanged.
workspace-history-required = Could not save or verify the previous version. The file was left unchanged. { $error }
workspace-links-incomplete = Link scan incomplete. Some references may still need updating.
workspace-base-incomplete = The table only shows notes that could be read.
workspace-backlinks-incomplete = Backlink scan incomplete. Reference counts are unavailable.
workspace-scan-limit = Only the first { $limit } notes were scanned.
workspace-scan-large = { $count ->
        [one] 1 note exceeded the size limit: { $path }.
       *[other] { $count } notes exceeded the size limit, including { $path }.
    }
workspace-scan-cloud = { $count ->
        [one] 1 note needs downloading: { $path }.
       *[other] { $count } notes need downloading, including { $path }.
    }
workspace-scan-decode = { $count ->
        [one] 1 note could not be decoded without loss: { $path }.
       *[other] { $count } notes could not be decoded without loss, including { $path }.
    }
workspace-scan-permission = { $count ->
        [one] Access denied for 1 entry: { $path }.
       *[other] Access denied for { $count } entries, including { $path }.
    }
workspace-search-incomplete = Some folders or files could not be searched. Check permissions, file sizes and offline files, then search again.
workspace-scan-read = { $count ->
        [one] 1 entry could not be read: { $path }.
       *[other] { $count } entries could not be read, including { $path }.
    }
workspace-local-history-move-failed = The item moved, but some version history could not be moved. Check the file before restoring a version. { $error }
workspace-local-history-no-file = Save the document before viewing local version history
workspace-local-history-restored = Restored local snapshot from { $time }
workspace-local-history-count =
    { $count ->
        [1] 1 version
       *[other] { $count } versions
    }
workspace-history-author-human = You
workspace-history-author-external = External

workspace-drop-files-ask = Open the dropped files or insert relative links?
workspace-drop-file-insert-link = Insert Relative Link
workspace-drop-file-open = Open File
workspace-drop-action-new-tab = Open in New Tab
workspace-drop-action-insert-link = Insert Link
workspace-drop-action-embed-image = Insert Image
workspace-drop-action-open = Open
workspace-drop-action-split = Open in Split
workspace-drop-action-folder = Add or Open Folder
workspace-drop-action-insert-text = Insert Text
workspace-drop-action-remote-tab-move = Move Tab Here
workspace-drop-action-remote-tab-copy = Copy Tab Here

workspace-picker-themes = { $count ->
        [one] { $count } theme
       *[other] { $count } themes
    }
workspace-picker-themes-placeholder = Type a theme name…
workspace-picker-no-matching-themes = No matching themes
workspace-picker-theme-builtin = Built-in
workspace-picker-theme-custom = Custom

workspace-status-backlinks = { $count ->
        [one] 1 backlink
       *[other] { $count } backlinks
    }
workspace-status-words-tip = View document statistics and change count unit
workspace-status-zoom-tip = Adjust zoom level
workspace-status-backlinks-tip = Show backlinks in sidebar

workspace-tree-created-order = Sort by Created Time
workspace-merged-note-stem = Merged Notes
workspace-notes-merged = Merged { $count } notes into “{ $name }”
workspace-sidebar-pinned = Pinned
workspace-search-dialog-placeholder = Search files in { $workspace }, workspaces, settings or commands…
workspace-search-dialog-placeholder-empty = Search files…
workspace-search-dialog-placeholder-commands = Search commands…
workspace-search-dialog-only-documents = Documents
workspace-search-dialog-only-attachments = Attachments
workspace-search-dialog-documents = Documents
workspace-search-dialog-attachments = Attachments
workspace-search-dialog-other = Other
workspace-search-dialog-show-all = Show all
workspace-search-dialog-preview-empty = No text preview available for this file
workspace-search-dialog-kind-pdf = PDF Document
workspace-search-dialog-kind-spreadsheet = Spreadsheet
workspace-search-dialog-kind-document = Document
workspace-search-dialog-kind-audio = Audio File
workspace-search-dialog-kind-video = Video File
workspace-search-dialog-kind-archive = Archive
workspace-search-dialog-kind-image = Image File
workspace-search-dialog-preview-open-tab = Open in Tab
workspace-search-dialog-preview-start-writing = Start Writing
workspace-search-dialog-preview-blank-title = Empty Note
workspace-search-dialog-preview-blank-hint = This note has no content yet. Open it to start writing.
workspace-search-dialog-preview-run-hint = { common-key-enter } Run command
workspace-search-dialog-preview-setting-hint = { common-key-enter } Open setting
workspace-search-dialog-preview-open-hint = { common-key-enter } Open
workspace-search-dialog-goto-hint = { common-key-enter } Go to position
workspace-search-dialog-no-results-hint = Try a shorter query or widen your filters and folder scope
workspace-search-dialog-indexing = Indexing content…
workspace-search-dialog-partial = Partial content index
workspace-search-dialog-placeholder-body = Search document content…
workspace-search-dialog-scope-workspace = In { $workspace }
workspace-search-dialog-scope-all = Entire workspace
workspace-search-dialog-scope-search-placeholder = Search folders…
workspace-search-dialog-scope-no-folders = No matching folders
workspace-search-dialog-current-doc = Current
workspace-search-dialog-copied-path = Copied path: { $path }
workspace-search-dialog-footer-select = Select
workspace-search-dialog-footer-open = Open
workspace-search-dialog-footer-new-tab = New tab
workspace-search-dialog-title-only = File names only
workspace-search-dialog-add-filter = Filter
workspace-search-dialog-scope-all-workspaces = All workspaces
workspace-search-dialog-filter-type = File type
workspace-search-dialog-filter-modified = Modified
workspace-search-dialog-modified-7d = Past 7 days
workspace-search-dialog-modified-30d = Past 30 days
workspace-search-dialog-recent = Recent
workspace-search-dialog-workspaces = Workspaces
workspace-notebook-recent-workspaces = Recent Workspaces

workspace-template-folder-outside = Templates folder resolves outside the workspace.
workspace-template-folder-not-dir = Templates path is not a folder: { $path }
workspace-template-read-invalid = Template must be a regular file (symlinks are skipped).
workspace-template-too-large = Template exceeds the 1 MiB size limit.
workspace-template-scan-incomplete = Template scan truncated ({ $skipped } skipped)
workspace-template-scan-truncated = Template scan reached the limit; some files omitted
workspace-template-scan-skipped = Skipped { $skipped } unreadable or unsupported template entries
workspace-template-no-active-doc = Open a note before inserting a template.
workspace-template-readonly-doc = The active document is read-only.
workspace-template-no-workspace = Open a workspace folder to use templates.
workspace-template-scan-failed = Could not read templates folder: { $error }
workspace-template-read-failed = Could not read template: { $error }
workspace-template-merge-failed = Could not merge the YAML properties. Check the note and template. Nothing was inserted.
workspace-template-no-change = The template has no text or new properties to insert. The note is unchanged.
workspace-paste-table-pending = The table is still updating. Nothing was pasted. Try again in a moment.
workspace-paste-table-boundary = Pasting here would change the table. Try another position inside the cell.
workspace-template-invalid-position = Place the cursor in the note body or a single table cell before inserting a template.
workspace-template-create-failed = Could not create note from template: { $error }
workspace-template-saved = Saved template to { $path }
workspace-template-save-failed = Could not save template: { $error }
workspace-template-folder-created = Created templates folder: { $path }
workspace-template-folder-create-failed = Could not create templates folder: { $error }
workspace-template-folder-ready = Templates folder is ready: { $path }
workspace-picker-templates = { $count ->
    [one] 1 template
   *[other] { $count } templates
}
workspace-picker-templates-new-placeholder = Choose a template for a new note…
workspace-picker-templates-insert-placeholder = Choose a template to insert…
workspace-picker-templates-empty = No templates in { $folder } — press Enter to open the templates folder
workspace-picker-no-matching-templates = No matching templates
workspace-export-private-asset = Export stopped. A linked .plinth file could not be included safely. Move the attachment into a regular folder and update the link.

workspace-tip-new-menu = New…
workspace-tip-forget-recent = Remove from Recent
workspace-tip-close-tab = Close Tab
workspace-tip-clear = Clear
workspace-tip-filter-toggle = Toggle Filters
workspace-tip-quick-preview = Toggle Preview
workspace-tip-copy-path = Copy Path
workspace-tip-open-file = Open File
workspace-tip-pdf-thumbnails = Thumbnails
workspace-tip-zoom-reset = Reset Zoom
workspace-tip-add-view = Add View
workspace-tip-link-copy = Copy Link
workspace-tip-link-edit = Edit Link
workspace-tip-link-unlink = Unlink
workspace-tip-viewer-prev = Previous Image
workspace-tip-viewer-next = Next Image
workspace-tip-viewer-fit = Fit to Window

sidebar-tools-move-left = Move Left
sidebar-tools-move-right = Move Right
sidebar-tools-tooltip = { $name } · Drag to reorder or right-click to customize
sidebar-tools-visible = Visible tools
sidebar-tools-reset = Reset Toolbar
sidebar-tools-incoming = Backlinks
sidebar-tools-outgoing = Outgoing links
sidebar-tools-tags = Tags
sidebar-tools-properties = Properties
sidebar-tools-plugins = Plugins
sidebar-tools-links = Links
sidebar-tools-history = Local History
sidebar-new-short = New
sidebar-links-all = All
sidebar-links-in = In
sidebar-links-out = Out
sidebar-drill-back = Back
workspace-flat-truncated = Showing first { $count } notes
sidebar-tools-empty = No items
sidebar-tools-add = Add property
sidebar-tools-unsupported = View properties in source
sidebar-tools-folder = Open a folder to get started
sidebar-tools-loading = Reading notes…
workspace-setup-next = Continue
workspace-setup-back = Back
workspace-setup-skip = Skip setup
workspace-setup-sample = Morning walk
workspace-setup-body = A heron stood still at the water’s edge.
workspace-setup-where = Where would you like to start?
workspace-setup-personal = Create a personal workspace
workspace-setup-folder = Open an existing folder
workspace-setup-write = Start with a blank document
workspace-setup-create-error = Couldn’t create a personal workspace. Try another folder.
workspace-setup-appearance-step = 1 / 2   Appearance and type
workspace-setup-workspace-step = 2 / 2   Workspace
