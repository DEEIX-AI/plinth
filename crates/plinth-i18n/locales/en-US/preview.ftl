## Previews: image, SVG and Markdown previews.

## Preview mode

preview-mode-unsupported = Preview is only available for Markdown, HTML, SVG, Mermaid, JSON, Base, CSV, and TSV files
preview-split-too-narrow = Window is too narrow for split preview
preview-markdown-large-source = Switched to source mode because this document is too large or complex to preview.
preview-markdown-layout-loading = Laying out Markdown… { $percent }%
preview-json-loading = Building JSON graph…
preview-json-syntax = Expected valid JSON at line { $line }, column { $column }
preview-json-limit = This JSON exceeds the graph preview limits. Use the source view instead.
preview-json-fit = Fit to window
preview-mode-source = Source
preview-mode-split = Split
preview-mode-preview = Preview

## Reasons an image can’t be opened or decoded

preview-quick-look-missing-images = Some local images are unavailable. Finder may only allow access to this note. Open it in Plinth to view the original.
preview-image-format-unsupported = Unsupported image format
preview-image-not-regular-file = Not a regular file
preview-image-too-large = Image is too large
preview-image-decode-failed = Can’t decode image ({ $error })
preview-image-format-unknown = Unrecognized image format
preview-image-empty = Image is empty
preview-image-dimensions-too-large = { $width } × { $height }, dimensions too large
preview-image-size-mismatch = Decoded size doesn’t match the declared size
preview-image-palette-unexpanded = Palette not expanded
preview-image-truncated = File is incomplete
preview-image-size-unreadable = Can’t read image dimensions
preview-image-no-frames = Image contains no frames
preview-image-bitmap-header-unknown = Unrecognized bitmap header
preview-image-width-invalid = Invalid width
preview-image-bmp-compressed = Compressed BMP isn’t supported
preview-image-palette-incomplete = Palette is incomplete
preview-image-bmp-depth-unsupported = { $bits }-bit BMP isn’t supported
preview-image-icon-empty = Icon contains no images

## Reasons an SVG can’t be opened

preview-svg-nesting-too-deep = Elements nested more than { $max } levels deep
preview-svg-entities-too-large = Entities expand to too much content
preview-svg-xml-error = Malformed XML ({ $error })
preview-svg-not-svg = Not an SVG file

## SVG content that couldn’t be drawn (listed in the status bar)

preview-svg-missing-selectors = some CSS selectors
preview-svg-missing-too-many-effects = too many clips, masks, patterns and filters
preview-svg-missing-animation = animations
preview-svg-missing-foreign-object = embedded web content
preview-svg-missing-markers = markers
preview-svg-missing-remote-images = remote images
preview-svg-missing-image-not-found = missing images
preview-svg-missing-nested-svg = embedded SVG images
preview-svg-missing-image-undecodable = undecodable images
preview-svg-missing-images-too-large = too many embedded images
preview-svg-missing-filter-effects = some filter effects
preview-svg-missing-clip-text = text in clip paths
preview-svg-missing-text = text
preview-svg-missing-text-path = text on paths

## Markdown preview

preview-markdown-embed-loading = Looking up note
preview-markdown-embed-missing = Note not found
preview-markdown-embed-choose = Choose a matching note
preview-markdown-embed-root = Workspace root
preview-markdown-image-alt = Image
preview-markdown-diagram-expand = Show All
preview-markdown-diagram-collapse = Show Less
preview-markdown-toc-pin = Pin Outline
preview-markdown-toc-unpin = Unpin Outline
preview-markdown-code-plain = Plain text
preview-markdown-link-hint = { $key }-click the link, or click here to open
preview-markdown-heading-not-found = This heading isn’t in the document
preview-markdown-section-badge = H{ $level } · { $count ->
        [one] 1 block
       *[other] { $count } blocks
    }
preview-markdown-link-file-not-found = The linked file wasn’t found
preview-markdown-link-ambiguous = More than one note has this name. Include the folder in the link.
preview-markdown-link-open-failed = Couldn’t open the link: { $error }
preview-markdown-cache-folder-invalid = Invalid cache folder
preview-markdown-download-failed = Download failed
preview-image-preview = Preview image
preview-mermaid-preview = Preview diagram
preview-source-show = Source
preview-source-hide = Hide source
preview-source-copy = Copy source
preview-source-split-side = Side-by-side
preview-source-split-stack = Top & bottom
preview-code-copy = Copy code
preview-code-copied = Code copied

## Markdown table toolbar

preview-table-insert-row = Insert row
preview-table-insert-column = Insert column
preview-table-delete-row = Delete table row
preview-table-delete-column = Delete column
preview-table-delete = Delete table
preview-table-copied = Copied table
preview-table-row-copied = Copied row
preview-table-column-copied = Copied column
preview-table-row-cut = Cut row
preview-table-column-cut = Cut column
preview-callout-plain = Plain blockquote

## Table preview
preview-table-invalid = Not a valid xlsx file
preview-table-unsupported = Encrypted and zip64 xlsx files aren’t supported
preview-office-damaged = The file is damaged ({ $part })
preview-table-too-large = The file is too large
preview-table-no-sheets = The workbook has no sheets to show
preview-table-empty = This sheet is empty
preview-table-truncated = The table is too large; only the first part is shown
preview-table-sheet = Sheet { $number }

## Open in browser
preview-browser-open = Open in Browser
preview-html-static = Static HTML Preview
preview-browser-unsaved = Opened in the browser. It shows the last saved version; you have unsaved changes.
preview-browser-failed = Couldn’t open the browser: { $error }

## Word document preview

preview-docx-invalid = Not a valid docx file
preview-docx-unsupported = Encrypted and zip64 docx files aren’t supported
preview-docx-too-large = The file is too large
preview-docx-comment = Comment ({ $author }):
preview-docx-chart = Chart
preview-docx-chart-titled = Chart: { $title }
preview-docx-chart-series = { $count } series: { $names }
preview-docx-chart-category = Category
preview-docx-image-unsupported = The image “{ $name }” is in { $format } format and can’t be previewed

## EPUB book preview

preview-epub-invalid = Not a valid EPUB file
preview-epub-unsupported = Encrypted and zip64 EPUB files aren’t supported
preview-epub-drm = Books protected by DRM can’t be previewed
preview-epub-too-large = The file is too large
preview-epub-chapter-damaged = Can’t read “{ $name }”: the file is damaged

## PDF preview

preview-pdf-unsupported = PDF preview isn’t supported on this system
preview-pdf-invalid = Not a valid PDF file
preview-pdf-zoom = PDF zoom { $zoom }%
preview-pdf-page = Page { $page } of { $total }
preview-picture-zoom = Image zoom { $zoom }%
preview-pdf-encrypted = Encrypted PDFs can’t be previewed
preview-pdf-empty = The PDF has no pages
preview-pdf-render-failed = The page couldn’t be rendered
preview-pdf-render-failed-code = The page couldn’t be rendered (error { $code })

## Writing commands opened with /

preview-slash-heading-1 = Heading 1
preview-slash-heading-2 = Heading 2
preview-slash-heading-3 = Heading 3
preview-slash-bullet = Bulleted list
preview-slash-ordered = Numbered list
preview-slash-task = Checklist
preview-slash-image = Insert image…
preview-slash-file = Link file…
preview-slash-quote = Blockquote
preview-slash-callout = Callout
preview-slash-details = Collapsible section
preview-slash-code = Code block
preview-slash-table = Table
preview-slash-divider = Divider
preview-slash-date = Date
preview-slash-diagram = Mermaid diagram
preview-slash-math = LaTeX math block

## Selection toolbar

preview-tool-bold = Bold
preview-tool-italic = Italic
preview-tool-strike = Strikethrough
preview-tool-code = Inline Code
preview-tool-highlight = Highlight
preview-tool-link = Link

preview-mermaid-unsupported = This Mermaid diagram could not be rendered
preview-mermaid-stale-notice = Last valid preview — current edits are not shown yet
preview-mermaid-error-empty = Diagram source is empty
preview-mermaid-error-unknown = Unrecognized diagram type: { $kind }
preview-mermaid-error-unsupported = { $kind } diagrams are not supported yet
preview-mermaid-error-limit = Diagram exceeds preview size limit
preview-mermaid-error-syntax = Incomplete syntax or no valid elements


## Obsidian Bases (.base)

base-new-note = + New
base-filter-placeholder = Filter rows…
base-group-by = Group
base-group-none = No grouping
base-group-empty = (Empty)
base-sort-asc = Sort ascending
base-sort-desc = Sort descending
base-sort-clear = Reset sort
base-summary = Summary
base-summary-none = None
base-summary-count = Count
base-summary-empty = Empty
base-summary-filled = Filled
base-summary-unique = Unique
base-summary-sum = Sum
base-summary-average = Average
base-summary-min = Min
base-summary-max = Max
base-summary-median = Median
base-summary-range = Range
base-summary-checked = Checked
base-summary-unchecked = Unchecked
base-item-count = { $count ->
        [one] 1 item
       *[other] { $count } items
    }
base-empty = No matching notes
base-parse-error = Cannot parse Base file
base-untitled = Untitled
base-filter = Filter
base-filter-all = All
base-filter-any = Any
base-filter-match = Match
base-filter-add = + Add filter
base-filter-clear = Clear
base-filter-value-placeholder = Value…
base-filter-empty = No filters in this view
base-op-is = is
base-op-is-not = is not
base-op-contains = contains
base-op-not-contains = does not contain
base-op-is-empty = is empty
base-op-is-not-empty = is not empty
base-op-gt = >
base-op-gte = ≥
base-op-lt = <
base-op-lte = ≤
base-op-in-folder = in folder
base-properties = Properties
base-col-hide = Hide column
base-col-move-left = Move column left
base-col-move-right = Move column right
base-view-table = Table view
base-view-cards = Cards view
base-view-list = List view
base-view-duplicate = Duplicate view
base-view-delete = Delete view
base-embed-open = Open
base-embed-no-workspace = No workspace open
base-embed-open-workspace = Open workspace
base-embed-view-missing = View “{ $view }” not found
base-embed-not-found = Referenced Base file was not found
base-embed-more = { $count ->
        [one] +1 more note
       *[other] +{ $count } more notes
    }

## Syntax-hidden writing mode & popovers

preview-syntax-hidden-on = Markdown syntax hidden
preview-syntax-hidden-off = Showing Markdown syntax at cursor
popover-link-title = Edit Link
popover-link-text = Text
popover-link-url = URL
popover-link-apply = Apply
popover-link-copied = Link copied
popover-link-remove = Unlink
popover-math-title = Edit Math
popover-math-latex = LaTeX
popover-math-placeholder = Enter LaTeX expression…
popover-math-apply = Apply
popover-cancel = Cancel
preview-remote-image-off = Remote images off
preview-remote-image-loading = Loading image…
preview-remote-image-address = Address blocked
preview-remote-image-proxy = Check proxy
preview-remote-image-denied = Access denied
preview-remote-image-missing = Image not found
preview-remote-image-size = Over 20 MB
preview-remote-image-failed = Image unavailable
preview-remote-image-settings = Settings
preview-remote-image-retry = Retry

preview-slash-template = Template
