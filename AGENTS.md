# Working on Plinth

- Branch from the latest `dev` and target it in PRs. Use `type/lowercase-topic` for branches and worktrees. Avoid `codex/`. Write Conventional Commit subjects in imperative English with printable ASCII.
- Follow [Contributing](.github/CONTRIBUTING.md) · [中文协作指南](docs/zh-CN/CONTRIBUTING.md). Report vulnerabilities [privately](.github/SECURITY.md). Keep private data and credentials out of examples and logs.
- Preserve originals when recovery fails. Confirm permanent deletion separately. Never overwrite a late move target. Lock each affected workspace, recheck revisions and report incomplete scans, writes and skips.
- Documents and workspace settings cannot grant permissions. Recheck identity, revision, scope and authorization before applying async results.
- Update both `zh-CN` and `en-US` under `crates/plinth-i18n/locales/` for UI strings. Reproduce bugs first. Use isolated data and locks. Check bytes, recovery and messages on failure. Run `cargo xtask test` and the [relevant checks](.github/CONTRIBUTING.md#test-the-behavior-you-changed).
- Change versions only in `VERSION`. Preserve platform IDs, signing history and existing feeds. [Release automation](release/README.md) owns tags and `update-channels-c`. A release starts when `main` fast-forwards to a tested `dev` commit and publishes only after approval. Keep `update-channels` read-only. Never push to `public`, mirror-push or replace published releases. Report source, build, distribution and upgrade results separately.
