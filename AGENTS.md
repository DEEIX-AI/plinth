# Working on Plinth

Start with a writer’s action. For an edit, what should happen to the text, caret and selection? What should Undo restore? Reproduce bugs with a small example.

Trace the action from its entry point to the code that handles it. Use the [source map](.github/CONTRIBUTING.md#source-map) for orientation, [NAMES.md](NAMES.md) for ambiguous terms, [DESIGN.md](DESIGN.md) for interface decisions and [INTERACTION.md](INTERACTION.md) for desktop interaction rules. For regressions, use the [symptom guide](docs/bug-patterns.md) to find [past fixes and their tests](docs/incidents.md).

## Keep the change easy to read

- Read a similar operation and its tests. Keep the change scoped to the requested behavior.
- Organize modules by responsibility. Put the main operation where readers can find it before the details. Comment on surprising costs, ordering or failure cases.
- Share a rule when callers must agree. For example, the document menu and settings should offer the same text widths. Each control can handle its own preview and commit timing.
- When changing work repeated on every keystroke, scroll or repaint, check which scans, copies and allocations grow with the document or workspace. Measure the affected interaction with representative data.
- Update both `zh-CN` and `en-US` for UI strings. Check both in a narrow window.

## Protect user data

- Documents and workspace settings cannot grant permissions. Recheck identity, revision, scope and authorization before applying async results.
- Lock each affected workspace and recheck revisions. Never overwrite a target that appeared during a move. Preserve originals if recovery fails. Confirm permanent deletion separately. Report incomplete scans, writes and skips.
- Use synthetic examples and test files. Keep credentials out of logs. Report vulnerabilities [privately](.github/SECURITY.md).

## Verify and deliver

Reproduce the bug with an existing test when possible. Add a case only for a failure that existing tests miss. Leave one-off probes out of the patch. Preserve coverage for data loss, wrong targets, undo and timing-sensitive edits. For a purely visual change, inspect the result and describe what you checked.

Reread the change in context. Update affected examples and tests. Keep exact values with their definitions. Use isolated data and locks. Check the bytes, recovery copy and message after a failed write. Run `cargo xtask test` and the [relevant checks](.github/CONTRIBUTING.md#test-the-behavior-you-changed). Report what ran and what remains unverified.

Follow [Contributing](.github/CONTRIBUTING.md) or the [中文协作指南](docs/zh-CN/CONTRIBUTING.md). Branch from the latest `dev` and target it in PRs. Use `type/lowercase-topic` for branches and worktrees. Avoid `codex/`. Write Conventional Commit subjects in imperative English with printable ASCII.

Change versions only in `VERSION`. Preserve platform IDs, signing history and existing feeds. [Release automation](release/README.md) owns tags and `update-channels-c`. A release starts when `main` fast-forwards to a tested `dev` commit and publishes only after approval. Keep `update-channels` read-only. Never push to `public`, mirror-push or replace published releases. Report source, build, distribution and upgrade results separately.
