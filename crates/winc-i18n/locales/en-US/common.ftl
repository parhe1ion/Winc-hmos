## Text shared across areas: common buttons and options.

common-button-mnemonic = { $title } ({ $key })
common-cancel = Cancel
common-dont-ask = Don’t ask again
common-open = Open
common-save = Save
common-save-as-label = Save As:
common-list-separator = {", "}
common-open-with-default-app = Open with Default App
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
common-action-unavailable = “{ $action }” is unavailable on this platform

## HarmonyOS document saving and recovery

ohos-recovered-edited = Recovered edits · { $name }
ohos-recovered-original = Recovered original · { $name }
ohos-recovered-notice = Copies from the previous save were restored as drafts. Check them before using Save As.
ohos-recovery-incomplete = Some copies could not be verified and were kept in the app’s private folder.
ohos-no-private-dir = Cannot access the private Winc folder.
ohos-draft-lock = Another window is using the drafts folder.
ohos-draft-interrupted = Saving drafts was interrupted.
ohos-folder-expired = Folder access has expired. Select the folder again.
ohos-some-expired = Access to some files or folders has expired. Select them again.
ohos-draft-unreadable = A draft could not be read. The original backup was kept.
ohos-draft-changed = The original file has changed. Use Save As to keep this draft.
ohos-draft-blocked = Cannot save drafts safely. Check the available storage.
ohos-workspace-write = Could not save the workspace. { $error }
ohos-preedit-outside = The input method selected text outside the composition.
ohos-choose-local = Select a local document or folder.
ohos-choose-picker = Use the system file picker to grant access to a local file.
ohos-invalid-path = Invalid file path.
ohos-choose-no-links = Select a folder whose path does not contain symbolic links.
ohos-file-access = Cannot access the selected file. { $error }
ohos-choose-regular = Select an authorized regular file or folder.
ohos-picker-closed = The file picker request has ended.
ohos-save-first = Close local terminals, save or close modified local files and wait for file operations to finish.
ohos-bad-event = Unrecognized window event.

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
common-trash-delete-failed-many = Couldn’t delete { $count } items, including “{ $name }”: { $error }
common-trash-invalid-path = Invalid path
common-trash-no-file-manager = The system file service is unavailable
common-trash-failed = Couldn’t move to the { common-trash }
common-trash-failed-code = Couldn’t move to the { common-trash } (error { $code })
common-trash-cancelled = Cancelled; nothing was moved to the { common-trash }
common-trash-unsupported = Moving to the Recycle Bin isn’t supported on this platform

## Opening links (terminal, Markdown preview)
common-link-scheme-not-allowed = Only http, https, and mailto links are supported
common-link-invalid = This link couldn’t be opened because its address is invalid

## New Worktree and New Branch dialogs

common-dialog-new-worktree = New Worktree
common-dialog-new-branch = New Branch
common-dialog-branch = Branch
common-dialog-name = Name
common-dialog-base = Based On
common-dialog-location = Location
common-dialog-worktree-placeholder = New or existing branch name
common-dialog-branch-placeholder = New branch name
common-dialog-branch-name = branch-name
common-dialog-copy-ignored = Copy Ignored Files
common-dialog-open-in-new-window = Open in New Window
common-dialog-checkout-after-create = Check Out After Creating
common-dialog-track-remote = Track Selected Remote Branch
common-dialog-upstream-hint = Upstream: {$upstream}
common-dialog-no-upstream-hint = No upstream
common-dialog-creating = Creating…
common-dialog-error-title = Error Details
common-dialog-error-details = Details
common-dialog-copy-error = Copy Error

## Move to the Applications folder

app-move-title = Move Winc to the Applications folder?
app-move-detail = Winc is running directly from “{ $folder }” and can’t update itself. After it moves to the Applications folder, the original is moved to the Trash and only this copy of Winc stays on your Mac.
app-move-detail-image = Winc is running from a disk image and can’t update itself. After it moves to the Applications folder, the disk image is ejected and only this copy of Winc stays on your Mac.
app-move-button = Move to Applications Folder
app-move-stay = Don’t Move
app-move-failed = Couldn’t move to the Applications folder: { $error }
app-move-target-running = The copy of Winc in the Applications folder is running. Quit it first
app-move-trash-failed = Couldn’t move “{ $path }” to the Trash
app-move-copy-failed = Copying failed ({ $status })
app-move-relaunch-failed = Couldn’t relaunch Winc: { $error }
app-move-unknown-location = Couldn’t determine where Winc is
close-confirm-quit = Quit?
close-confirm-window = Close this window?
net-proxy = Couldn’t connect to the proxy server
net-proxy-auth = The proxy server requires authentication
net-certificate = Couldn’t verify the server’s certificate
net-tls = Couldn’t establish a secure connection to the server
net-timeout = The connection timed out
net-network = Couldn’t reach the server
net-server = The server returned an error
net-rate-limited = Too many requests. Try again later
net-invalid = The response wasn’t valid
