---
name: plinth-design-system
description: "Design guidance for Plinth application chrome and interactive components on desktop and web."
metadata:
  version: "1.4.0"
---

# Design like Plinth

Writers should be able to look something up, change a setting and return to the same sentence. This guide covers the window and its controls. Markdown body typography has its own conventions.

## Keep the writer’s place

- Reveal a block handle in the margin without shifting the text or covering the caret or selection.
- Keep the active document recognizable as the pointer moves across tabs or the sidebar. Reveal secondary actions without moving the label under the pointer.
- In quick search, keep the query and selected result visible. When more results arrive, preserve the writer’s choice even if its position changes. Shorten secondary status text first in a narrow window.
- Use motion to explain a change in position. Make room before revealing a control, then fade it out before closing the gap. Reverse from the visible position. With motion off, the final state should be usable immediately.

## Decide when to interrupt

Show routine saves in the status bar. Keep nearby actions still as numbers change. If saving fails, say where the edits are and how to recover them. Distinguish a draft backup from a successful save.

Name the target and consequence of a destructive action. Keep the warning legible during hover and press. Make the active menu or dialog distinct, including in dark themes.

## Make the next action easy to find

Start and empty screens should offer a useful next step. In settings, keep each title close to its description and align the control with the pair. Separate groups with space. Use quiet dividers within a group.

Reuse familiar controls and the theme’s type, spacing, colors and shapes. Give small icons comfortable targets. When shortening translated labels, preserve whole characters and the words that distinguish similar choices.

Check text against the visible background, including translucent layers. Hints and empty states need to be readable. Reserve the faintest tones for decoration and disabled controls.

Reserve the hand cursor for navigation links. Use the default arrow on buttons, switches, menus, checkboxes, pills and non-link overlays, `Text` on editable fields and selectable text, `Grab`/`Grabbing` on handles and pannable canvases, resize cursors on splitters, `Crosshair` on color pickers and `NotAllowed` on invalid drops. Keep focus rings for keyboard traversal, not routine pointer clicks outside text inputs. See [INTERACTION.md](INTERACTION.md#pointers-and-direct-manipulation).
