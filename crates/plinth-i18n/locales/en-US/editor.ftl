## Editor placeholders and welcome page.

editor-preview-failed = Couldn’t show the preview: { $reason }
editor-show-source = Show Source
editor-no-comment = { $language } has no comment syntax
editor-reading = Reading “{ $name }”…
editor-reading-progress = Reading “{ $name }”… { $percent }%
editor-reading-failed = Couldn’t load “{ $name }”
editor-open-in-browser = View in Browser
editor-open-anyway = Open as Text
editor-open-with-default-app = Open with Default App
editor-retry = Retry
editor-welcome-open = Open File or Folder
editor-welcome-open-file = Open File
editor-welcome-open-folder = Open Folder
editor-welcome-new-file = New Note
editor-welcome-go-to-file = Go to File
editor-welcome-find-in-files = Find in Files
editor-welcome-toggle-sidebar = Show or Hide Sidebar
editor-welcome-settings = Settings
editor-line-truncated = … Line too long; showing the first { $count } characters
editor-line-show-whole = Show Whole Line

## Find, replace, and multiple cursors.

editor-no-other-match = No other matches
editor-no-match = No matches
editor-too-many-matches = Too many matches; selected only the first { $count }
editor-too-many-cursors = Too many cursors; kept only { $count }
editor-find-large-filter = The file is too large to show only matching lines
editor-replace-none = No matches to replace
editor-replaced = Replaced { $count ->
        [one] { $count } occurrence
       *[other] { $count } occurrences
    }
editor-find-large-multiline = Multiline search isn’t supported in large files
editor-replace-all-pending = Search isn’t finished yet; try Replace All again shortly
editor-replace-all-too-many = More than 10,000 matches; can’t replace all
editor-replace-all-gave-up = The regular expression backtracked too much on some lines, so the results are incomplete; can’t replace all
editor-replace-too-long = The matched text is too long to replace
editor-large-no-multi-cursor = The file is too large for multi-cursor search

## Word wrap and folding.

editor-word-wrap-on-large = File too large to wrap
editor-word-wrap-on-pending = Word wrap on (large file mode)
editor-word-wrap-on-table = Column-aligned tables can’t be wrapped
editor-word-wrap-on = Word wrap on
editor-word-wrap-off = Word wrap off
editor-cjk-spacing-formatted = Formatted CJK & Latin spacing
editor-cjk-spacing-clean = Spacing already clean
spell-check-clean = No spelling issues found
spell-check-found = Found { $count ->
        [one] { $count } spelling issue
       *[other] { $count } spelling issues
    }
editor-fold-large = The file is too large to fold
editor-large-whole-file = The file is too large for this operation on the whole file

## Bookmarks, symbols, definitions, and usages.

editor-bookmark-added = Bookmark added
editor-bookmark-removed = Bookmark removed
editor-bookmark-none = No bookmarks in this file
editor-bookmark-cleared = Cleared { $count ->
        [one] { $count } bookmark
       *[other] { $count } bookmarks
    }
editor-no-open-file = No open file
editor-symbol-function = Function
editor-symbol-method = Method
editor-symbol-type = Type
editor-symbol-module = Module
editor-symbol-variable = Variable
editor-symbol-heading = Heading
editor-symbol-section = Section
editor-places-bookmarks-count = { $count ->
        [one] { $count } bookmark
       *[other] { $count } bookmarks
    }
editor-places-no-match = No matching locations
editor-places-bookmarks = Bookmarks

## Diff view.

editor-diff-identical = No Differences
editor-diff-unchanged-lines = { $count ->
        [one] { $count } unchanged line
       *[other] { $count } unchanged lines
    }
editor-diff-empty-file = Empty File

## Encodings.

editor-encoding-gb18030 = Simplified Chinese (GB18030)
editor-encoding-gbk = Simplified Chinese (GBK)
editor-encoding-big5 = Traditional Chinese (Big5)
editor-encoding-shift-jis = Japanese (Shift JIS)
editor-encoding-euc-jp = Japanese (EUC-JP)
editor-encoding-euc-kr = Korean (EUC-KR)
editor-encoding-windows-1252 = Western (Windows 1252)
editor-encoding-mac-roman = Western (Mac Roman)
editor-encoding-windows-1250 = Central European (Windows 1250)
editor-encoding-windows-1251 = Cyrillic (Windows 1251)
editor-encoding-koi8-r = Cyrillic (KOI8-R)
editor-encoding-windows-1253 = Greek (Windows 1253)
editor-encoding-windows-1254 = Turkish (Windows 1254)
editor-encoding-windows-1255 = Hebrew (Windows 1255)
editor-encoding-windows-1256 = Arabic (Windows 1256)
editor-encoding-windows-1257 = Baltic (Windows 1257)
editor-encoding-windows-1258 = Vietnamese (Windows 1258)
editor-encoding-windows-874 = Thai (Windows 874)
editor-encoding-lossy = Non-UTF-8
editor-encoding-binary = Binary
editor-encoding-unencodable = “{ $char }” can’t be saved in { $encoding }. The file wasn’t changed; use “Save with Encoding” to save as UTF-8.

## Reading and writing files.

editor-file-no-path = The file has no path yet
editor-remote-save-unconfirmed = The remote save is unconfirmed. Check the file on the server before retrying or save a copy.
editor-remote-save-unsupported = The server cannot verify file versions. Reconnect to an updated server or save a copy.
editor-original-changed = The file on disk was changed by another program after it was opened
editor-disk-not-file = The path now points to a directory, a link, or another special file
editor-disk-offline = Download the file from cloud storage and try again
editor-disk-lossy = Decoding would lose data. The editor has kept the previous text.
editor-large-identity = The file has multiple hard links or belongs to another user, and saving a large file replaces it, which would break the links or change the owner
editor-large-handed-save = Large files can’t be saved as administrator
editor-moved-while-saving = The file was moved while it was being saved
editor-large-cannot-compare = The file is too large to compare
editor-large-utf8-only = The file is too large; it can only be opened as UTF-8
editor-file-read-only = The file is read-only
editor-in-place-recovery = { $error }. Could not restore the original file. A recovery copy is available at { $path }.
editor-temp-file-failed = Couldn’t create a temporary file
editor-large-original-truncated = Reading the original file failed or it was truncated; the content is incomplete
editor-paste-cannot-copy = Can’t copy this item
editor-paste-into-itself = Can’t copy an item into itself
editor-open-binary = This file is binary and can’t be opened
editor-open-too-large = The file is too large ({ $size } MB); the limit is { $limit } GB
editor-unreadable-not-found = The file doesn’t exist
editor-unreadable-permission = No permission to read the file
editor-unreadable-failed = Reading failed ({ $error })
editor-unsupported-image = Image
editor-unsupported-workbook = Workbook
editor-unsupported-docx = Word document
editor-unsupported-docxml = DocxXML document
editor-unsupported-epub = EPUB book
editor-unsupported-pdf = PDF document
editor-unsupported-binary = Binary file or unsupported text encoding ({ $size }); can’t show a preview
editor-unsupported-too-large = The file is too large ({ $size } GB, limit { $limit } GB) to show a preview
editor-unsupported-unreadable = { $reason }; can’t show a preview
editor-size-bytes = { $count ->
        [one] { $count } byte
       *[other] { $count } bytes
    }

## External programs.

editor-process-timeout = Timed out
editor-process-too-large = Too much output
editor-process-cancelled = Cancelled

## Why a document is read-only or can’t be edited.

editor-readonly-pending = The file hasn’t been read yet
editor-readonly-unsupported = The file can’t be previewed or edited
editor-readonly-previewing = Previewing; switch to the source to edit
editor-readonly-tab = This tab is read-only
editor-readonly-all = All files are set to read-only
editor-readonly-locked = The file is set to read-only
editor-readonly-binary = Binary file; opened as read-only
editor-readonly-long-lines = The file has lines longer than 16 MB; opened as read-only
editor-readonly-not-utf8 = The file isn’t UTF-8 encoded; opened as read-only
editor-selection-too-large-to-edit = The selection is larger than 16 MB and can’t be edited

## Copy and paste.

editor-selection-copied = Copied selection
editor-selection-too-large-to-copy = The selection is larger than { $size } MB and can’t be copied
editor-paste-copied-item = Copied “{ $name }”
editor-paste-copied-items = { $count ->
        [one] Copied { $count } item
       *[other] Copied { $count } items
    }
editor-paste-cut-item = Cut “{ $name }”
editor-paste-cut-items = { $count ->
        [one] Cut { $count } item
       *[other] Cut { $count } items
    }
editor-paste-copy-failed = Couldn’t copy “{ $name }”: { $error }
editor-paste-failed = Couldn’t paste “{ $name }”: { $error }
editor-image-prompt-title = Image name
editor-image-prompt-hint = ↵ Save · Esc Cancel
editor-image-prompt-invalid = Enter a valid filename without a path
editor-image-prompt-stale = The note or destination changed. Paste the image again.
editor-image-folder-unsafe = Cannot save images here. Check the location and workspace boundaries.
editor-paste-image-save-first = Save the document before pasting an image
editor-paste-image-markdown-only = Images can only be pasted into Markdown files or the file tree
editor-paste-image-save-failed = Couldn’t save the image: { $error }
editor-paste-clipboard-empty = The clipboard is empty
editor-paste-clipboard-unavailable = Couldn’t write to the system clipboard
editor-paste-copy-name = { $stem } copy{ $ext }
editor-paste-copy-name-numbered = { $stem } copy { $number }{ $ext }

## Disk conflicts & diff navigation.

editor-read-file-failed = Couldn’t read “{ $name }”: { $error }
editor-disk-conflict-compare = Compare
editor-disk-conflict-take-disk = Use Version on Disk
editor-disk-conflict-keep-mine = Keep My Changes
editor-disk-conflict-keep-both = Keep Both
editor-disk-review-disk-short = On Disk
editor-disk-review-draft-short = My Draft
editor-disk-review-later = Decide Later
editor-disk-review-mine = Keep My Changes
editor-disk-review-use-hint = Replace the draft. You can undo this.
editor-disk-review-backup-hint = Back up draft, open read-only
editor-disk-review-both-hint = Keep the version on disk and save your draft as a separate copy
editor-disk-review-mine-hint = Next save overwrites the disk version (a recovery copy is saved)
editor-disk-review-stale = File changed on disk
editor-disk-review-draft-changed = Draft changed
editor-disk-review-deleted = File deleted from disk. Your draft is still in the original tab.
editor-disk-review-refresh = Compare Again
editor-disk-review-busy = Working…
editor-disk-review-finished = File closed or conflict resolved
editor-disk-review-close = Close Comparison
editor-disk-conflict-review-again = Saving paused. The file may have changed again. Compare the versions before saving.
editor-disk-conflict-kept-mine = Kept your changes; the next save will overwrite the version on disk
editor-disk-conflict-kept-both = Saved your changes to “{ $name }” and reloaded the disk version
editor-disk-copy-pending = Saved a copy at “{ $path }”. The draft or disk version changed, so the file was not reloaded.
editor-disk-copy-reload-failed = Wrote a copy to “{ $path }”. Could not reload the file. { $error }
editor-disk-copy-invalid = Could not verify the copy at “{ $path }”. Your draft is still open. { $error }
editor-disk-recovered-original = Saved your changes. The previous file is available at “{ $path }”
editor-disk-recovered-draft = Loaded the file from disk. Undo is unavailable. Your draft was saved at “{ $path }”
editor-disk-open-copy = Open Copy
editor-disk-conflict-keep-both-failed = Could not save conflict copy: { $error }
editor-disk-conflict-side-disk = Version on Disk
editor-disk-conflict-side-unsaved = Unsaved Changes
editor-disk-conflict-identical = “{ $name }” matches the version on disk; the conflict is resolved
editor-disk-conflict-compare-title = Compare: { $name }
editor-disk-conflict-took-disk-key = “{ $name }” now uses the version on disk. Press { $key } to restore your unsaved changes
editor-disk-conflict-took-disk = “{ $name }” now uses the version on disk. Undo to restore your unsaved changes
editor-disk-conflict-reloaded = Reloaded “{ $name }”; unsaved changes were discarded
editor-disk-conflict-overwrite = Overwrite Disk Version
editor-disk-conflict-modified = “{ $name }” was modified by another app
editor-disk-conflict-modified-detail = Saving replaces the file on disk with your draft. Plinth saves a recovery copy of the overwritten file.
editor-disk-conflict-choose-first = “{ $name }” was modified by another app. Choose which version to keep before saving.
editor-merge-review = Review Changes
editor-merge-undo = Undo Merge
editor-merge-before = Draft before merge
editor-merge-after = Draft after merge
editor-merge-title = { $name } · External Changes
editor-merge-undo-detail = Undo restores your draft and leaves the file on disk unchanged.
editor-merge-stale = The document or comparison has changed. Action canceled.
editor-disk-conflict-auto-merged = Merged external changes into { $names }
editor-diff-no-next = Already at the last change
editor-diff-no-previous = Already at the first change
editor-diff-identical-sides = Both sides are identical

editor-table-formatted = Table aligned
source-table-col = Col { $col }
source-table-col-named = Col { $col } · { $name }
source-table-align-tip = Format and align table
source-fence-preview = Preview Mermaid diagram
source-preview-math = Math Preview
source-preview-mermaid = Mermaid Preview
source-preview-image = Image Preview
source-preview-link = Link Preview
source-preview-esc-hint = Esc to dismiss
source-folded-lines = { $count ->
        [one] 1 line
       *[other] { $count } lines
    }
source-fold-tip-heading = Section: { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    } · { $words ->
        [one] 1 word
       *[other] { $words } words
    }
source-fold-tip-frontmatter = Frontmatter · { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    }
source-fold-tip-fence = Code block · { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    }
source-fold-tip-fence-lang = { $lang } code block · { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    }

## PicGo / PicList
upload-image-send = Upload
upload-image-select = Choose individually…
upload-image-include = Include “{ $name }”?
upload-image-keep = Include
upload-image-skip = Skip
upload-image-cancel-all = Cancel Upload
upload-image-scan = Checking images in this document…
upload-image-confirm = Upload { $files ->
        [one] 1 image
       *[other] { $files } images
    } ({ $size }) and update { $refs ->
        [one] 1 reference
       *[other] { $refs } references
    }?
upload-image-policy = { $names }. Send image copies to { $destination }. Originals stay local. Undo restores only the document. { $skipped }
upload-image-none = No eligible local images. Only inline Markdown and single-source HTML images are supported. { $skipped }
upload-image-skipped = Skipped { $unavailable ->
        [one] 1 unavailable or out-of-scope reference
       *[other] { $unavailable } unavailable or out-of-scope references
    }, { $unsupported ->
        [one] 1 unsupported format
       *[other] { $unsupported } unsupported formats
    } and { $oversized ->
        [one] 1 file over 20 MiB
       *[other] { $oversized } files over 20 MiB
    }.
upload-image-document = Open an editable, locally saved Markdown document up to 8 MiB.
upload-image-limit = Check the document folder. Each upload supports up to 100 images, 128 MiB in total and 1,000 local references.
upload-image-stale = The file or reference changed. The link was left untouched.
upload-image-cleanup-kept = Local copy kept because it is still referenced, history changed, or the file could not be verified.
upload-image-cleanup-failed = Uploaded, but could not remove the local copy: { $error }
upload-image-insert-rejected = Upload rejected
upload-image-insert-unavailable = Uploader unavailable
upload-image-insert-transport = Check your connection
upload-image-insert-credential = Credentials unavailable
upload-image-progress = Uploading…
upload-image-busy = An image upload is in progress…
upload-image-sending = Uploading { $name } ({ $index }/{ $total })…
upload-image-cancelled = Stopped queued uploads. Requests already sent may still complete.
upload-image-summary = Uploaded { $sent }/{ $total } { $total ->
        [one] image
       *[other] images
    }. Updated { $count }/{ $refs } { $refs ->
        [one] reference
       *[other] references
    }.
upload-image-preview-off = Remote image previews are off.
upload-image-stopped = Upload stopped. No links were changed.
upload-image-retry = Retry failed
upload-image-details = Results
upload-image-copy = Copy links
upload-image-copy-failed = Could not copy image links.
upload-image-source = Check the file for changes, image format and read access.
upload-image-unavailable = Cannot connect to the local uploader. Check the app and port.
upload-image-rejected = Upload rejected. Check the image host settings.
upload-image-unknown = Outcome unknown. Check the image host before retrying.
upload-image-invalid = The uploader did not return a valid HTTPS image link.
upload-image-finalization = Image delivered. Check final processing in PicList.
upload-image-test-title = Upload a sample image?
upload-image-test-confirm = Send a sample image to { $destination }. The host may retain it permanently.
upload-image-testing = Testing upload…
upload-image-tested = Received an image link from { $host }
upload-image-not-verified = The host returned a link. Plinth did not request it or verify public access.
spell-check-failed = Dictionary unavailable. Run Check Document Now to retry.
spell-check-truncated = Showing the first 8,192 spelling issues
spell-check-pending = Checking spelling…
