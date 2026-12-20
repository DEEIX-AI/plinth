<!-- Target the integration branch (dev where available). Use an English imperative title in printable ASCII, such as
     `fix: preserve the cursor column after undo`.
     For new features or substantial interaction changes, open an issue and discuss the scope
     before submitting a PR. Link the related issue under Change.
     See https://github.com/DEEIX-AI/plinth/issues/317 for the contribution policy.
     Small fixes and documentation changes can go directly to a PR.
     Remove sections that do not apply. -->

## Change

<!-- Describe what someone can do differently and why. Link related work if useful.
     Include before and after screenshots for visible changes. -->

## Failure and recovery

<!-- Which originals, recovery copies or caches could change? Where do moved or deleted
     items go? What survives a failed write, partial scan, concurrent edit or revoked
     permission? How can someone tell what happened and recover? -->

## Regression coverage

<!-- Name the test that fails on the previous implementation and what it asserts.
     List related paths checked, such as GUI, CLI, shortcuts, drag and drop,
     individual operations and batches. Explain any remaining gaps. -->

## Verification

<!-- List the commands and platforms you actually tested, with results. Separate skipped
     and blocked checks. Mention bilingual UI text and performance checks when relevant.

     Use these examples as a guide and replace them with your actual results.
     - `cargo fmt --all --check` passed.
     - `cargo test --locked -p plinth-i18n --lib` passed.
     - On macOS (Apple silicon), I changed the display language and checked that the settings
       labels updated. Windows and Linux were skipped.
     - Before and after screenshots are under Change.

     See .github/CONTRIBUTING.md for local checks. -->
