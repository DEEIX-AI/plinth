---
name: plinth
description: Assist users with Plinth Markdown workspaces and app settings using `plinth-cli`: answer "can Plinth do X?" and live-edit settings via config schema, jump the desktop app directly to edited headings/lines, safely edit YAML front matter, move notes without breaking wikilinks, audit authorship, and batch-revert agent edits.
---

# Plinth Agent Guide (`plinth-cli`)

Plinth keeps notes as **100% pure plain-text Markdown** on disk. You do **not** need `plinth-cli` for ordinary reading or editing of `.md` files—use your own native `Read` / `Edit` / `Write` / search tools directly. With Plinth's Agent Hooks wired, those edits are automatically tracked in `.plinth/attribution/` and `.plinth/history/`.

Use `plinth-cli` for everything plain file tools cannot do safely or cleanly on their own.

## Check availability

```sh
plinth-cli --version
```

---

## 1. Answer feature questions & live-edit settings (`config`)

When a user asks whether Plinth supports a setting or asks you to change an app preference (for example: *"Can Plinth indent the first line of paragraphs by 4 spaces? Turn it on."*):

```sh
plinth-cli config schema --query "缩进" --json      # search English/Chinese descriptions, types, ranges, defaults
plinth-cli config schema --section markdown --json  # browse a specific section
plinth-cli config get markdown.firstLineIndent --json
plinth-cli config set markdown.firstLineIndent 4 --json
plinth-cli config unset markdown.firstLineIndent --json
plinth-cli config path --json
```

- Always inspect `config schema` before guessing key names or value formats.
- Pass `--dry-run` to preview changes without modifying `config.json`.
- Plinth watches its global `config.json` and hot-reloads changes immediately without restarting.

---

## 2. Jump the Plinth desktop window to what you edited (`open`)

After editing a note or finding a relevant section, reveal it right in the user's Plinth window with a highlight pulse on the target line:

```sh
plinth-cli open path/to/note.md --heading "Summary"
plinth-cli open path/to/note.md --match "firstLineIndent"
plinth-cli open path/to/note.md:42:1
plinth-cli open path/to/note.md --line 42 --dry-run --json
```

---

## 3. Authorship audit & batch rollback (`.plinth/history/`)

Every human save, Hook-tracked agent edit, and `plinth-cli` write is recorded in `.plinth/history/` with `author`, `agent`, `model`, and `batch_id` **once the user opts in** (`attribution.enabled = true`, default **OFF** with zero writes until enabled):

```sh
plinth-cli history log [FILE] [--by claude|human] [--batch ID] [--limit 20] [--json]
plinth-cli history show <EVENT_ID|@0> [--json]
plinth-cli history diff <FILE> [FROM [TO]] [--json]
plinth-cli history blame <FILE> [--json]
plinth-cli history revert (<EVENT_ID|@0> | --batch <BATCH_ID>) [--take FILE]... [--dry-run] [--json]
```

- `history revert --batch <BATCH_ID>` cleanly undoes an entire agent round while preserving later human edits via 3-way line merge (conflicting files are skipped unless passed with `--take FILE`).

---

## 4. Safe YAML Front Matter (`props`) & link-safe move (`mv`)

```sh
plinth-cli props note.md --json
plinth-cli props note.md --set status=published --add tags=rust,notes --expect-rev REV --dry-run --json
plinth-cli props note.md --rename old_key=new_key --unset draft

plinth-cli mv notes/Old.md archive/New.md [--no-update-links] [--dry-run] [--json]
```

- `props` patches only the changed YAML lines, preserving comments, key order, and formatting.
- `mv` migrates attribution and updates wiki links and relative Markdown links. Read `updatedFiles` and `skippedFiles` in the JSON result. If a note changed or became unavailable after the scan, the move can succeed while the note is skipped. Reopen the skipped notes and check their links before editing them.

---

## 5. Automatic Agent Hooks & optional guarded `read`/`write`

Wire `PreToolUse` and `PostToolUse` hooks so your native `Edit` / `Write` tools automatically record `.plinth/attribution/` and `.plinth/history/` whenever the user has opted in (`attribution.enabled = true`, global or `.plinth/config.json`; when disabled, hooks are a zero-write no-op):

### Claude Code (`.claude/settings.json` or `~/.claude/settings.json`)

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Edit|Write",
        "hooks": [{ "type": "command", "command": "plinth-cli attr hook --harness claude --event pre" }]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "Edit|Write",
        "hooks": [{ "type": "command", "command": "plinth-cli attr hook --harness claude --event post" }]
      }
    ]
  }
}
```

### Codex (`$CODEX_HOME/hooks.json`), Cursor (`.cursor/hooks.json`), or custom harness

Use `plinth-cli attr hook --harness <codex|cursor|NAME> --event pre|post`.

For optimistic concurrency (`--expect-rev`), line-sliced reads, or manual attribution queries:

```sh
plinth-cli init [--workspace DIR]
plinth-cli ls [SUBDIR] [--json]
plinth-cli outline FILE [--json]
plinth-cli read FILE [--lines START-END] [--json]
plinth-cli write FILE (--text STR | --stdin | --from PATH) [--expect-rev REV] [--dry-run] [--source human|ai|quote|mixed] [--agent NAME] [--model ID] [--json]
plinth-cli attr status|mark|record|clear FILE ...
plinth-cli guide
```

### Rules of thumb

1. **Never hand-edit `.plinth/`**: let `plinth-cli` and Plinth manage `.plinth/attribution/` and `.plinth/history/` under the machine-local write lock.
2. **Preview risky changes**: pass `--dry-run` on `config set`, `props`, `mv`, `history revert`, and `write`.
3. **Always verify exit codes**: `0` success, `1` I/O/internal, `2` usage/validation, `3` not found, `4` revision conflict (`--expect-rev`).
