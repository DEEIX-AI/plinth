## Text shared across areas: common buttons and options.

common-cancel = Cancel
common-dont-ask = Don’t ask again
common-open = Open
common-save = Save
common-save-as-label = Save As:
common-list-separator = {", "}
common-reveal-in-finder = Reveal in Finder
common-reveal-in-folder = { $platform ->
    [windows] Reveal in File Explorer
   *[other] Show in Folder
}
common-key-enter = { $platform ->
    [macos] ↩
   *[other] Enter
}
common-close = Close
common-close-dialog-first = Close the open dialog first

## Move to Trash

common-trash = { $platform ->
    [windows] Recycle Bin
   *[other] Trash
}
common-trash-confirm-folder = Move the folder “{ $name }” and its contents to the { common-trash }?
common-trash-confirm-item = Move “{ $name }” to the { common-trash }?
common-trash-confirm-items = { $count ->
        [one] Move this item to the { common-trash }?
       *[other] Move these { $count } items to the { common-trash }?
    }
common-trash-confirm-detail = You can restore items from the { common-trash }.
common-trash-move = Move to { common-trash }
common-trash-workspace-confirm-folder = Move the folder “{ $name }” and its contents to workspace .trash/?
common-trash-workspace-confirm-item = Move “{ $name }” to workspace .trash/?
common-trash-workspace-confirm-items = { $count ->
        [one] Move this item to workspace .trash/?
       *[other] Move these { $count } items to workspace .trash/?
    }
common-trash-workspace-confirm-detail = Items will be kept inside this workspace’s .trash/ directory.
common-trash-mixed = Select items inside and outside .trash/ separately. Items in .trash/ are permanently deleted after confirmation.
common-trash-workspace-changed = The workspace changed. Select the items to delete again.
common-trash-unsaved = This location has unsaved changes in open tabs. Save, save a copy elsewhere, or close them before deleting.
common-trash-item-changed = The item changed. Confirm deletion again.
common-trash-workspace-moved = { $count ->
        [one] Moved 1 item to workspace .trash/
       *[other] Moved { $count } items to workspace .trash/
    }
common-trash-workspace-move = Move to .trash/
workspace-links-confirm-title = Update links to “{ $name }”?
workspace-links-confirm-detail = { $links ->
        [one] Found 1 link
       *[other] Found { $links } links
    } in { $files ->
        [one] 1 note
       *[other] { $files } notes
    } to the previous path. Closed notes are saved to disk with a Local Version History snapshot; skipping keeps the new location with links unchanged.
workspace-links-confirm-button = Update Links
workspace-links-skip-button = Skip
common-trash-moved-item = Moved to { common-trash }: { $name }
common-trash-moved-items = { $count ->
        [one] Moved { $count } item to the { common-trash }
       *[other] Moved { $count } items to the { common-trash }
    }
common-delete-confirm-folder = Permanently delete the folder “{ $name }” and its contents?
common-delete-confirm-item = Permanently delete “{ $name }”?
common-delete-confirm-items = { $count ->
        [one] Permanently delete this item?
       *[other] Permanently delete these { $count } items?
    }
common-delete-confirm-detail = This skips the { common-trash } and can’t be undone.
common-delete-button = Delete Permanently
common-deleted-item = Deleted: { $name }
common-deleted-items = { $count ->
        [one] Deleted 1 item
       *[other] Deleted { $count } items
    }
common-trash-delete-failed = Couldn’t delete “{ $name }”: { $error }
common-trash-invalid-path = Invalid path
common-trash-no-file-manager = The system file service is unavailable
common-trash-failed = Couldn’t move to the { common-trash }
common-trash-failed-code = Couldn’t move to the { common-trash } (error { $code })
common-trash-cancelled = Cancelled; nothing was moved to the { common-trash }
common-trash-unsupported = Moving to the { common-trash } isn’t supported on this platform
common-trash-in-progress = Deletion is already in progress

## Opening links (terminal, Markdown preview)
common-link-scheme-not-allowed = Only http, https, and mailto links are supported

## New Worktree and New Branch dialogs

## Move to the Applications folder

app-move-title = Move Plinth to the Applications folder?
app-move-detail = Plinth can’t update itself while running from “{ $folder }”. Moving it copies Plinth to Applications (moving any existing copy there and the original to the Trash) and restarts Plinth.
app-move-detail-image = Plinth can’t update itself while running from a disk image. Moving it copies Plinth to Applications (moving any existing copy there to the Trash), ejects the disk image, and restarts Plinth.
app-move-button = Move to Applications Folder
app-move-stay = Don’t Move
app-move-failed = Couldn’t move to the Applications folder: { $error }
app-move-target-running = The copy of Plinth in the Applications folder is running. Quit it first
app-move-trash-failed = Couldn’t move “{ $path }” to the Trash
app-move-copy-failed = Copying failed ({ $status })
app-move-relaunch-failed = Couldn’t relaunch Plinth: { $error }
app-move-unknown-location = Couldn’t determine where Plinth is
close-confirm-quit = Quit?
close-confirm-window = Close this window?
net-proxy = Couldn’t connect to the proxy server
net-proxy-auth = The proxy server requires authentication
net-tls = TLS handshake failed (curl 35)
net-tool-exit = { $tool } request failed (code { $code })
net-tool-start = Can’t run downloader (error { $code })
net-certificate = Couldn’t verify the server’s certificate
net-timeout = The connection timed out
net-network = Couldn’t reach the server
net-server = The server returned an error
net-invalid = The response wasn’t valid
