# Use Plinth with an AI assistant

Open the same folder in Plinth and in Claude Code, Codex, Cursor or another editor. Use the assistant’s normal file tools to read, search and edit Markdown. Plinth watches files on disk. Save pending edits in Plinth before another tool changes the same file. If both versions change, review the conflict in Plinth.

Sharing a folder requires no installation, agent hooks, skill or project setup. Keep Markdown and front matter free of tracking markers. Leave the user’s configuration and existing hidden folders alone.

## Optional desktop commands

Run `plinth --help` to check the desktop launcher. On macOS, install **Launcher Command (plinth)** in **Settings → General** if needed. You can also invoke the desktop executable by path. For a source build, run `cargo build -p plinth` and use `target/debug/plinth`.

| Command | Effect |
| --- | --- |
| `plinth open notes/draft.md:12:3` | Open the file at line 12, column 3. Both numbers start at 1 and are optional. A folder also works. |
| `plinth workspaces` | List registered workspaces with an active marker, ID, name and path. |
| `plinth workspaces "My Notes"` | Open a registered workspace in the desktop app. Use the ID if names repeat. |
| `plinth mv --dry-run notes/Old.md archive/New.md` | Preview the move and the number of links to update. Run from the workspace root. |
| `plinth mv notes/Old.md archive/New.md` | Move one file and update wiki links and relative Markdown references in the current folder tree. |
| `plinth config path` | Print the user configuration path without changing it. |
| `plinth --version` | Print the desktop version. |

Use `plinth -- mv` or `plinth ./mv` to open a file named like a command. For moves, keep both paths inside the working folder. Existing files and symlinks are protected. Save open notes first.

The command skips rewriting notes excluded by workspace search rules, including `.gitignore`. It leaves ambiguous wiki links alone and adds a path when a short name would lose its original target. If a note changes during the scan, Plinth reports the skipped rewrite. Check the reported files before retrying, as the move itself may already have completed. See the [workspace specification](specs/workspace-spec.md) for scan limits.

## Existing installations

Old attribution settings have no effect. Previously installed hooks can still call an older executable independently. If you configured those hooks, disable the Plinth tracking entries in the assistant’s settings. Leave unrelated automation and existing `.plinth/` data intact. Plinth continues to show readable legacy snapshots in Local History.
