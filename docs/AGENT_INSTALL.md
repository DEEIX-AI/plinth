# Installing Plinth CLI & Skill for AI Agents

These instructions are for an AI coding agent (Claude Code, Codex, Cursor, or another assistant) when a user asks to connect or install the Plinth skill and CLI. Follow the steps in order. Ask the user before modifying their shell profile.

Plinth is a local-first Markdown writing workspace. Your notes stay standard `.md` files on disk, while **`plinth-cli`** adds what plain file tools cannot do on their own: querying & hot-reloading Plinth settings (`config schema/get/set`), jumping the desktop app to edited paragraphs (`open`), auditing & rolling back agent rounds (`.plinth/history/`), lossless YAML Front Matter (`props`), link-safe moving (`mv`), and keeping `.plinth/attribution/` sidecars synchronized. The `plinth` skill (`skills/plinth/`) teaches your agent how to use it without getting in the way of normal file editing.

---

## 1. Check or Install `plinth-cli`

First check if `plinth-cli` is already on `PATH`:

```sh
plinth-cli --version
```

If it prints `plinth-cli <version>`, proceed to Step 2. Otherwise:

- **macOS (Packaged App)**: Open Plinth and go to **Settings › Agent Connector › CLI (`plinth-cli`) › Install**, or link the bundled binary yourself (no administrator password needed):

  ```sh
  mkdir -p ~/.local/bin
  ln -sf /Applications/Plinth.app/Contents/MacOS/plinth-cli ~/.local/bin/plinth-cli
  ```

  If `~/.local/bin` is not in `PATH`, ask the user before adding `export PATH="$HOME/.local/bin:$PATH"` to `~/.zprofile`, and invoke `~/.local/bin/plinth-cli` in the meantime.
- **Windows**: `plinth-cli.exe` sits beside `plinth.exe` in the installation folder (or add it to user `PATH`).
- **Linux**: `plinth-cli` sits beside the `plinth` executable in the package's `bin/` directory. Symlink it to `~/.local/bin/plinth-cli`.
- **From Source Checkout**:

  ```sh
  cargo build --release -p plinth-cli
  mkdir -p ~/.local/bin
  ln -sf "$PWD/target/release/plinth-cli" ~/.local/bin/plinth-cli
  ```

---

## 2. Install the Plinth Skill

The universal skill lives in `skills/plinth/` (`SKILL.md`). Install it with the [skills](https://github.com/vercel-labs/skills) CLI (requires Node.js):

### Claude Code

```sh
npx skills add DEEIX-AI/plinth -g -a claude-code -y
```

### Codex

```sh
npx skills add DEEIX-AI/plinth -g -a codex -y
```

### Other Agents

```sh
npx skills add DEEIX-AI/plinth -g -y
```

Without Node.js, copy `skills/plinth/` directly into your agent's skills folder (e.g., `~/.claude/skills/plinth/` or `~/.agents/skills/plinth/`).

---

## 3. Optional: Auto-Track AI Edits via Agent Hooks

Even when your agent uses its built-in file editing tools (`Edit` / `Write`) instead of `plinth-cli write`, you can keep `.plinth/attribution/` accurate by wiring a `PostToolUse` (and optional `PreToolUse`) hook:

```sh
plinth-cli attr hook --workspace <WORKSPACE_DIR> --harness claude --event post --json
```

Supported harnesses: `claude`, `codex`, `cursor`. Read `plinth-cli guide` for exact `.claude/settings.json` / `.cursor/hooks.json` snippets.

---

## 4. Verify

```sh
plinth-cli --version
plinth-cli config schema --query indent --json
plinth-cli ls --workspace <WORKSPACE_DIR> --json
plinth-cli guide
```
