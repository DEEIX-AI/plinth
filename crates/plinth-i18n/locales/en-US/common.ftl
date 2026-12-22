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
common-trash-mixed = Select items inside and outside .trash/ separately. Permanent deletion requires confirmation.
common-trash-workspace-changed = The workspace changed. Select the items to delete again.
common-trash-unsaved = Save the unsaved documents in this location before deleting it.
common-trash-item-changed = The item changed. Confirm deletion again.
common-trash-workspace-moved = Moved { $count } to workspace .trash/
common-trash-workspace-move = Move to .trash/
workspace-links-confirm-title = Update links to “{ $name }”?
workspace-links-confirm-detail = Found { $links } link(s) across { $files } note(s) referencing the previous path.
workspace-links-confirm-button = Update Links
common-trash-moved-item = Moved to { common-trash }: { $name }
common-trash-moved-items = { $count ->
        [one] Moved { $count } item to the { common-trash }
       *[other] Moved { $count } items to the { common-trash }
    }
common-delete-confirm-folder = Permanently delete the folder “{ $name }” and its contents?
common-delete-confirm-item = Permanently delete “{ $name }”?
common-delete-confirm-items = Permanently delete these { $count } items?
common-delete-confirm-detail = This skips the { common-trash } and can’t be undone.
common-delete-button = Delete Permanently
common-deleted-item = Deleted: { $name }
common-deleted-items = Deleted { $count } items
common-trash-delete-failed = Couldn’t delete “{ $name }”: { $error }
common-trash-invalid-path = Invalid path
common-trash-no-file-manager = The system file service is unavailable
common-trash-failed = Couldn’t move to the { common-trash }
common-trash-failed-code = Couldn’t move to the { common-trash } (error { $code })
common-trash-cancelled = Cancelled; nothing was moved to the { common-trash }
common-trash-unsupported = Moving to the Recycle Bin isn’t supported on this platform
common-trash-in-progress = Deletion is already in progress

## Opening links (terminal, Markdown preview)
common-link-scheme-not-allowed = Only http, https, and mailto links are supported

## New Worktree and New Branch dialogs

## Move to the Applications folder

app-move-title = Move Plinth to the Applications folder?
app-move-detail = Plinth is running directly from “{ $folder }” and can’t update itself. After it moves to the Applications folder, the original is moved to the Trash and only this copy of Plinth stays on your Mac.
app-move-detail-image = Plinth is running from a disk image and can’t update itself. After it moves to the Applications folder, the disk image is ejected and only this copy of Plinth stays on your Mac.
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
net-certificate = Couldn’t verify the server’s certificate
net-timeout = The connection timed out
net-network = Couldn’t reach the server
net-server = The server returned an error
net-invalid = The response wasn’t valid
