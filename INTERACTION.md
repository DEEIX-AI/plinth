# Interaction in Plinth

Desktop interaction rules for Plinth. Read alongside [DESIGN.md](DESIGN.md) for visual states and [AGENTS.md](AGENTS.md) for engineering and data safety. Start with macOS behavior. Preserve host shortcuts, window conventions and file dialogs on other platforms.

## Commands

- **M1 · Predict the next step.** Append `…` when the ordinary successful path requires another choice or input. “Save As…” needs a destination. “Save” on a named document writes directly. Opening a panel or submenu can itself complete a command. Inspect the handler and both locales before changing a label. Keep platform-standard names.
- **M2 · Bind the target.** Name the object each entry acts on. Right-clicking B while editing A must never silently operate on A. Recheck identity and eligibility when a picker returns. Test cancel and a changed target before testing success.
- **M3 · Show availability.** Keep familiar commands in stable positions when temporarily unavailable. Hide capabilities absent from the build or disabled module. Distinguish enabling a module from showing its panel. Show the effective shortcut and checked state for the current focus.
- **M4 · Make actions discoverable.** Keep core writing tasks usable with defaults. Group related variants under a recognizable parent. Give essential contextual actions an alternative route. Keep each More menu scoped to its target surface and preserve a path to infrequent actions.

## Focus and settings

- **F1 · Return control.** Handle active text composition before interpreting submission or dismissal. Close the top eligible layer first. On cancellation restore the invoking context if it still exists. Verify keyboard, pointer and assistive technology separately.
- **S1 · Preserve orientation.** Record each preference’s default, scope, activation time and recovery path. Keep one-off actions close to their targets. Clearing search should restore the prior page, selection and scroll position when still valid. Accept labels and aliases users encounter across menus and settings.

## Pointers and direct manipulation

- **P1 · Reserve the hand cursor for links.** Use `CursorIcon::Pointer` only for navigation links (external URLs, document links, `⌘`/`Ctrl`+hover links in live preview, note links in Base, and link tooltip/open actions). Use `Default` for buttons, switches, menus, toolbar controls, checkboxes, rows, pills, and non-link overlays — never let overlaid controls inside an editor fall through to `Text`. Use `Text` for editable text fields and selectable document text, `Grab`/`Grabbing` for draggable handles and pannable canvases, `ColResize`/`RowResize` for splitters and column dividers, `Crosshair` for color pickers, and `NotAllowed` for invalid drop targets inside the file tree. Never leave a busy cursor stuck during async work.
- **P2 · Separate press from release.** Show pressed feedback on pointer down while the pointer stays inside the target, allow dragging off to cancel, and commit discrete button actions (alerts, dialogs, banners, pinned tab unpin, tab close, window controls) on pointer up inside the hit target. Popup menus support both click-and-click (stationary release keeps the menu open) and press-hold-slide-release (`>= 4px` slide executes the target item on release).
- **P3 · Reserve focus rings for keyboard navigation.** Show high-contrast focus outlines for keyboard traversal (`InputModality::Keyboard`) and suppress noisy rings on routine pointer clicks outside active text inputs.
- **P4 · Keep feedback calm and hover synchronized.** Use consistent tooltip delays and fade rhythms, explain controls rather than duplicating visible labels, show full text tooltips only when truncated, dismiss tooltips on key presses, wheel events, clicks, focus loss, and occlusion, and refresh link/drag hovers and cursors on `ModifiersChanged` even with zero pointer movement.
- **P5 · Require a drag threshold and restore on cancel.** Require a `4px` threshold (`DRAG_THRESHOLD`) before starting reorder or resize drags, and pressing `Esc` cancels the active drag and restores the prior tab order, scroll offset, splitter size, or column preview.
- **P6 · Isolate overlay scrolling.** Wheel scroll and wheel zoom must stay scoped to the hovered scrollable surface or overlay and never leak through backdrops, floating cards, or popovers to the document behind. Clamp multiline text field scroll to content bounds.
- **P7 · Layer `Esc` and respect platform dialogs.** Clear active IME preedit before closing modals, dismissing popups, or cancelling drags. Close the top layer first. Place primary/action buttons at index `0` (`AlertButton::cancel` last) so macOS/Linux render primary on the right and Windows renders primary on the left.
- **P8 · Dim inactive window focus.** When the window is unfocused, hide active carets and soften selections, focus rings, and accent indicator bars across editors, terminals, trees, search results, right sidebar, tables, and fields.

## References

- Apple Human Interface Guidelines — [Pointing devices](https://developer.apple.com/design/human-interface-guidelines/pointing-devices)
- AppKit — [`NSCursor`](https://developer.apple.com/documentation/appkit/nscursor)
- Microsoft Windows UX Guide — [Mouse and Pointers](https://learn.microsoft.com/en-us/windows/win32/uxguide/inter-mouse)
- Win32 — [About Cursors](https://learn.microsoft.com/en-us/windows/win32/menurc/cursors)
- W3C — [CSS Basic User Interface Module Level 4: `cursor`](https://www.w3.org/TR/css-ui-4/#cursor)

For a changed interaction, record the initial state, action, expected target, visible result, persisted result, cancellation and evidence. Separate source inspection, component tests, offscreen snapshots and real app observations.
