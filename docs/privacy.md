# Privacy and feedback

[简体中文](zh-CN/privacy.md)

Plinth opens your existing folders. Your notes remain ordinary Markdown files on disk. The app also
keeps settings, recent files, recovery copies and crash logs locally. Plinth includes no built-in telemetry,
usage analytics, or automatic crash reporting; diagnostic details are only shared when you choose to
include them in a feedback report.

## When Plinth connects to the network

- Installed builds with an update source check it for releases. Where silent installation is supported, Plinth downloads and verifies updates in the background for installation on quit. Select Update to restart Plinth sooner. System-wide Windows MSI installations require you to start the update. To prevent future automatic checks and downloads, turn off automatic checks in Settings or set `"update": {"autoCheck": false}` in your user configuration. Downloads already in progress and scheduled installations will continue.
- Markdown previews leave remote images off by default. Select the placeholder to open **Load Remote Images** in Settings. Enabling it sends requests to image hosts across all notes. To opt in from your user configuration, set `"markdown": {"remoteImages": true}`.
- Browsing the extension catalog or downloading extensions or fonts contacts the catalog or download host. The built-in language packs work offline.
- In builds that support workspace sync, syncing a folder sends files to the service you configure.
- Opening an external link, importing an article, or choosing a remote Git or SSH operation can contact the relevant service. In-app release notes are bundled with the app and can be read offline.

Merge these keys into your existing `config.json` so your other settings are preserved. Its usual
location is `~/Library/Application Support/Plinth` on macOS, `%APPDATA%\Plinth` on Windows, or
`~/.config/plinth` on Linux (`$XDG_CONFIG_HOME/plinth` if set). On a case-sensitive Mac, Plinth continues to use the old lowercase folder if it is the only one present.

## Finder previews on macOS

Finder can preview Markdown without starting Plinth. The sandboxed Quick Look extension reads the selected file (up to 2 MiB) without opening a workspace. WebKit requires the network client entitlement to start in the sandbox. The preview disables scripts and navigation and does not fetch network resources. It rebuilds standalone `<img>` tags from the image source and description, discarding other HTML.

The preview supports embedded PNG, JPEG, GIF and WebP images. A relative path must stay within the note’s folder, without symlinks. Finder may grant access only to the note. When a local image is unavailable, the preview shows its description or filename. Open the note in Plinth to view the original. To share a self-contained copy, enable **Settings → Export → Inline HTML Assets** and export to HTML.

In **Settings → General → Operating System → Finder Quick Look**, choose **Manage** to check registered previews locally. Finder chooses the provider independently of the default editor. Plinth never changes other apps’ extensions.

## Local storage

| Platform | Recovery copies and local history | Cache | Crash logs |
| --- | --- | --- | --- |
| macOS | `~/Library/Application Support/Plinth` | `~/Library/Caches/io.github.loosand.plinth` | `~/Library/Logs/Plinth` |
| Windows | `%LOCALAPPDATA%\Plinth` | `%LOCALAPPDATA%\Plinth\Cache` | `%LOCALAPPDATA%\Plinth\Logs` |
| Linux | `$XDG_STATE_HOME/plinth` | `$XDG_CACHE_HOME/plinth` | `$XDG_STATE_HOME/plinth/logs` |

Linux defaults to `~/.local/state` and `~/.cache`. The Windows portable ZIP keeps these files beside the executable under `data`. New portable settings go in `data\config`. Existing flat installations keep their settings and recovery copies directly under `data`.

When you search note contents, Plinth can store a local SQLite cache under `quick-search-v2` in the cache directory above. It includes hashes of file paths, headings, aliases, excerpts and searchable text extracted from Markdown. The text is readable without opening the original files. Plinth skips this disk cache for workspaces with remote folders.

To clear the search cache, quit all Plinth instances and remove only the `quick-search-v2` subdirectory. This clears the search index for all local workspaces and leaves your notes and recovery copies intact. The next content search rebuilds the index and may take longer.

On Linux, downloaded and imported fonts and custom tags live in `$XDG_DATA_HOME/plinth/fonts` (by default `~/.local/share/plinth/fonts`). If only the older `$XDG_STATE_HOME/plinth/fonts` directory exists, Plinth continues to use it.

Recovery copies, discarded drafts and local history can contain note text. Workspace locks use the system runtime or temporary directory by default. Upgrading leaves old files in place. See the [test isolation guide](../.github/CONTRIBUTING.md#test-isolation) for directory overrides.

### Workspace history

Workspace tracking is off by default. Opening a folder or browsing history does not start a review scan or import older snapshots. Normal saves, conflict protection and recovery copies still work.

For one Markdown note, choose **Keep a copy in this tab** in History. This keeps the current draft, including unsaved edits, in memory. The limit is 1 MiB per document and eight copies per window. Clear the copy or close or replace the original tab to release it. Comparisons include your own edits. Restoring still protects your current draft.

Choose **Workspace history → Start workspace tracking** to track a local folder on this device. Plinth uses the current saved Markdown files as a starting point. It skips hidden and ignored files, symlinks and nested Git repositories. File names and previous text are stored under `history` in the app data directory (on Linux, `~/.local/share/plinth/history` by default). Stopping clears pending reviews and retains existing history. Restarting uses a fresh starting point.

A manual workspace archive covers saved files in the tracked scope. It leaves pending reviews open. Plinth does not archive the workspace on idle or exit. Restoring an earlier revision protects the current draft locally first. Old snapshots remain readable without conversion.

Before you confirm, Plinth estimates the file count and size on disk. Each workspace can track up to 10,000 files and 256 MiB of current content. Initial setup reserves the estimate, then accounts for duplicate content. All workspaces share a 2 GiB limit for tracked content objects. Indexes, ordinary save snapshots and separate raw recovery copies are outside that limit. Oversized or non-text files only have metadata.

After stopping, choose **Clear comparison data** to preview the estimated space and confirm permanent removal. This removes the stopped baseline and its exclusive content. Notes, shared data, save points, archives and recovery copies are preserved.

The history panel can read local Git revisions. It does not stage, commit or push files. Keep a separate backup if you need to recover from device loss.

## Reporting a problem

Use [GitHub Issues](https://github.com/DEEIX-AI/plinth/issues/new/choose) for public feedback. Include the
Plinth version from Settings → About, operating system, installer type and steps that reproduce the
problem. Use a small synthetic example when possible. Before attaching screenshots or excerpts,
remove usernames, paths, hostnames, credentials, document contents and terminal output that reveals
private information. A crash log is local and may contain details from the error message.

For security reports, follow the [private reporting instructions](../.github/SECURITY.md).
