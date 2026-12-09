<!-- Open pull requests against `dev`. Use a `type: subject` or `type(scope): subject` title
     in printable ASCII, for example `fix: keep the cursor column after undo`. -->

## Summary

<!-- What does this change, and why? Link the issue it resolves, for example "Closes #123":
     a pull request without one becomes a draft. -->

Closes #

## Change type

- [ ] Bug fix
- [ ] Feature
- [ ] Performance
- [ ] Refactor
- [ ] Documentation
- [ ] Build / tooling

## Verification

<!-- Check what you ran, and name the platforms you tested on. -->

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo xtask test --all`
- [ ] Tested by hand on: <!-- macOS / Linux / Windows -->

## Screenshots

<!-- For visible changes, add before and after screenshots. Delete this section otherwise. -->

## Checklist

- [ ] The resolved issue was created/claimed before coding and is linked above (or this is an exempt maintenance/release-prep PR).
- [ ] The change is small, focused on a single concern, and excludes unrelated refactoring or formatting.
- [ ] Tests cover the fixed bug or the new behavior.
- [ ] New interface text is added in both English and Simplified Chinese.
- [ ] Startup time, memory use, and large files are not made slower (run `cargo xtask bench` when in doubt).
