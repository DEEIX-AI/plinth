# Privacy and feedback

[简体中文](zh-CN/privacy.md)

Plinth opens your existing folders. Your notes remain ordinary Markdown files on disk. The app also
keeps settings, recent files, recovery copies and crash logs locally. Plinth includes no built-in telemetry,
usage analytics, or automatic crash reporting; diagnostic details are only shared when you choose to
include them in a feedback report.

## When Plinth connects to the network

- Installed builds with an update source check it for releases. Where silent installation is supported, Plinth downloads and verifies updates in the background for installation on quit. Select Update to restart Plinth sooner. System-wide Windows MSI installations require you to start the update. To prevent future automatic checks and downloads, turn off automatic checks in Settings or set `"update": {"autoCheck": false}` in your user configuration. Downloads already in progress and scheduled installations will continue.
- Markdown previews leave remote images off by default. Select the placeholder to open **Load Remote Images** in Settings. Enabling it sends requests to image hosts across all notes. To opt in from your user configuration, set `"markdown": {"remoteImages": true}`.
- With extensions enabled, browsing the online extension catalog or opening the interface language menu may refresh the public catalog from GitHub. Downloading extensions or fonts contacts the download host. The built-in language packs work offline.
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

## The .plinth folder in a workspace

Opening a workspace or editing and saving ordinary notes does not create `.plinth/`. Saving workspace image settings writes `.plinth/config.json` and adds `.plinth/.gitignore` if missing. Plinth upgrades only exact matches for older built-in ignore templates and preserves custom rules. Clearing the last setting leaves existing files in place. The configuration limit is 4 MiB for both reads and writes.

Older versions may have stored note text or excerpts in `history/`, `attribution/` and `cache/baselines/`. Plinth leaves those files in place. Opening the history panel reads up to 4 MiB and 8,192 lines of legacy logs and displays at most 30 legacy versions with an 8 MiB preview budget. The panel warns when a limit is reached. New history lives in the local storage listed above.

If you have the CLI installed, run `plinth config inspect-workspace` from the workspace root. This on-demand report counts files and bytes without reading file contents or printing filenames. It marks results as incomplete and exits with code 2 if it skips entries such as links or cloud placeholders, encounters access errors or exceeds limits of 50,000 entries or 32 levels. Before removing anything, back up the folder and check note references and recovery needs, especially for attachments or custom files grouped under `other`.

With experimental sync enabled, object storage includes only the direct children `config.json` and `.gitignore` of each `.plinth/` folder. Git sync stops if other metadata files are tracked or unignored. Ignore rules cannot remove previously committed data. Check the settings of any third-party sync tools separately.

## Reporting a problem

Use [GitHub Issues](https://github.com/DEEIX-AI/plinth/issues/new/choose) for public feedback. Include the
Plinth version from Settings → About, operating system, installer type and steps that reproduce the
problem. Use a small synthetic example when possible. Before attaching screenshots or excerpts,
remove usernames, paths, hostnames, credentials, document contents and terminal output that reveals
private information. A crash log is local and may contain details from the error message.

For security reports, follow the [private reporting instructions](../.github/SECURITY.md).
