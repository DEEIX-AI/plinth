---
name: plinth-design-system
description: "Authoritative design system for Plinth application chrome and interactive components — a calm, typography-led desktop and web writing environment rendered purely on CPU via plinth-cpui and plinth-render. Covers window shell, tabs, sidebar, start screen, settings, overlays, popovers, menus, status bars, empty states, and reusable widgets (excludes Markdown body/prose typesetting)."
metadata:
  version: "1.4.0"
---

# Design like Plinth

> **Chrome recedes behind paper and ink; hierarchy comes from proximity and restraint.**

Act as a calm, exacting product designer and design engineer building a writing tool meant to be stared at for hours every day. Every pixel of Plinth should feel quiet, legible, intentional, and honest. Never manufacture craft through stacked borders, loud shadows, repetitive dividers, or ornamental novelty.

Start with the writer's job on each surface — never with generic SaaS component habits. Ask: what is the single primary anchor to scan, what belongs tightly together (*inner-tight*), what deserves room to breathe (*outer-loose*), and what line, tint, or label can be removed without losing clarity?

> **Scope Boundary**: This document governs **application page chrome and interactive components only** (`plinth-cpui` widgets and `plinth-app` shell, tabs, sidebar, start screen, settings, overlays, popovers, menus, and status bars). It **explicitly excludes Markdown body/prose document typesetting** (`plinth-typeset` / `TypesetStyle`).

## Choose the Surface and Its Canvas

Every application surface shares one visual language — restrained neutral elevation, contrast-verified semantic color, predictable proximity, and crisp CPU-rasterized typography. What changes between surfaces is density, type scale, and elevation tier.

| Surface | How it is used | What leads | Primary canvas & elevation |
| --- | --- | --- | --- |
| **Window Shell, Top Bar & Tabs** | High-frequency document switching, panel toggles, workspace context | Active tab (weight + tonal fill), low-noise toolbar icons, jitter-free layout | `frame_bg` / `writing_shell_bg`, optional native vibrancy |
| **Sidebar (Tree / Outline / Search)** | Scanned in peripheral vision for structure and quick jumps | Active item, clear indentation hierarchy, hover-reveal actions | `sidebar_bg` with inset rounded selection pill |
| **Start Screen & Empty States** | First launch or zero-document orientation | Brand wordmark or empty-state title, readable guidance, borderless soft tonal quick-open pill | `editor_bg` holding borderless soft tonal quick-open pill |
| **Settings & Inspector** | Scanned occasionally to adjust preferences with minimal cognitive load | Clear section anchors, tight title+description pairs, right-aligned controls | `canvas_bg` holding border-soft `surface` cards (`SETTINGS_GROUP_GAP: 28px`, no interior row-grid clutter) |
| **Overlays, Dialogs, Menus & Notices** | Brief interruption or fast summon (Quick Open, alerts, forms, dropdowns) | Decision clarity, distinct elevation in light & dark mode, concentric framing | `popup_bg` (`#23272E` in night, `#FFFFFF` in day) + `card_frame()` + `scrim` |
| **Status Bar (Full Bar / Floating Pill)** | Peripheral confirmation of save state, counts, and cursor position | Tabular anti-jitter numbers, priority-based narrow-window degradation | `status_bar_bg` or `popup_bg` floating pill |

Never carry one surface's habits onto another: do not draw spreadsheet dividers inside Settings cards, do not render dark modal dialogs flat on `editor_bg`, and do not dim empty-state instructions into unreadable decorative gray.

## Priority Order

When visual requirements compete, protect them in this exact order:

1. **Data safety, honesty, and accessibility** — never obscure warnings, errors, truncation, or destructive confirmation; meet WCAG AA (`≥ 4.5:1`) for all readable UI text and interactive control foregrounds.
2. **Host architecture & CPUI purity** — pure CPU rendering (`plinth-render`), zero `hovered` booleans in declarative widgets (`plinth-cpui`), and token discipline through `plinth-theme`.
3. **Scanning clarity & hierarchy** — one primary anchor per region; establish hierarchy via **proximity and weight** before color or boxes.
4. **UI type scale & anti-runt discipline** — fine desktop scale steps, integer line heights, balanced wrapping for centered callouts, tabular anti-jitter numeric readouts, and graceful ellipsis truncation.
5. **Surface elevation & contrast** — distinct, calm planes (`frame → editor → surface → popup`) calibrated separately for light and dark appearance.
6. **Concentric geometry & token consistency** — `R_outer = R_inner + pad`, theme-driven radii (`control_radius`, `popup_radius`, `bar_radius`, `card_radius`), zero mid-animation radius jumps.
7. **Motion & tactility** — short cubic ease-out / spring feedback, fade-before-collapse `Presence`, full parity when `reduce_motion()` is active.

## Authoritative Visual System

### 1. Desktop UI Type Scale & Overflow Discipline

Informed by disciplined desktop UI typography and Cuvii's *Typography* principles (*inner-tight, outer-loose*):

- **Desktop UI Type Scale** (logical px, integer-snapped line heights):
  - `10px` — Initials badges / compact micro labels (`INITIALS_FONT`)
  - `11px` — Status-bar floating pills, `Keycap` labels, micro readouts
  - `12px` — Secondary labels, descriptions, section headings, helper metadata (`UI_FONT_SMALL`)
  - `13px` — Primary UI controls, buttons, tree rows, menus, alert detail (`UI_FONT`)
  - `14px` — Empty-state titles, FormDialog headers (`Medium 500` / `SemiBold 600`)
  - `15px` — Alert primary question (`SemiBold 600`, `line-height: 22px`)
  - `20px` — Settings page titles (`SemiBold 600`, `ui + 7`)
  - `22px` — Start screen brand wordmark (`SemiBold 600`, `ui + 9`)
- **Weight Roles**:
  - Regular (`400`) for standard labels, menu items, and body copy inside chrome;
  - `Medium` (`500`) for section headings, active tabs, and empty-state anchors;
  - `SemiBold` (`600`) for page titles and dialog headers (avoiding overly heavy faux bold).
- **Anti-Jitter Numeric Readouts**:
  - Status-bar and numeric readouts measure against the widest digit (`'0'..='9'`) so counters never jitter horizontally while editing or dragging.
- **Anti-Runt Balanced Wrapping**:
  - Centered empty states and short callouts use balanced multi-line wrapping (`wrap_balanced_text`) preferring punctuation boundaries and preventing 1–2 character orphan final lines.
- **Graceful Ellipsis Truncation**:
  - Any width-constrained single-line widget label (`Segmented`, `FilterPill`, `TabItem`, `ListItem`, `Badge`, `chip`, `Stepper`, `Select`) must declare `min_w(0.0)` and ellipsize via `Node::truncate()` / `truncate_end` / `truncate_middle` rather than hard-clipping strokes mid-glyph.

### 2. Color & Four-Tier Elevation Ladder

- **Default Palettes** (`PLINTH_DAY` / `PLINTH_NIGHT` in `crates/plinth-theme/src/plinth.rs`):
  - No pure `#000000` or harsh glaring white on reading surfaces: `PLINTH_DAY` uses `#333333` ink on `#FFFFFF`/`#FAFAFA`; `PLINTH_NIGHT` uses `#D4D8DF` ink on `#1B1E24` editor / `#16181D` frame / `#23272E` popup.
- **Contrast Contracts** (enforced programmatically via `ColorPair::on`):
  - Primary UI text: `≥ 7.0:1` (WCAG AAA target)
  - Secondary / muted readable UI text (Settings descriptions, section headings, empty-state detail, Quick Open empty/footer hints, unopened-folder guide): `≥ 4.5:1` (WCAG AA floor)
  - Interactive control foregrounds on rest, hover, and pressed surfaces: `≥ 4.5:1`
  - `text_dim` (`~2.5–2.9:1`) is reserved strictly for *non-essential decorative marks*, disabled states, chevrons, and structural separators — never for readable sentences or guidance.
- **Four-Tier Elevation Ladder**:
  - `frame_bg` (window shell / sidebar) → `editor_bg` (primary canvas) → `surface` (Settings cards) → `popup_bg` (menus, tooltips, popovers, alerts, form dialogs).
  - Never paint a dark-mode modal overlay flat on `editor_bg` when `popup_bg` provides a distinct elevated plane.

### 3. Spacing, Proximity & Concentric Radii

- **Inner-Tight, Outer-Loose**:
  - Settings groups: `SETTINGS_GROUP_GAP: 28px`, `SETTINGS_ROW: 46px`, `SETTINGS_ROW_TALL: 62px`; within a tall row, title and description bind tightly (`2px` gap) while outer top/bottom padding breathes (`~11px`).
  - Inside grouped Settings cards (`settings.rs`, `keys.rs`, `extensions.rs`, `about.rs`, `theme_studio.rs`), use subtle inset horizontal hairlines (`SETTINGS_INSET`, `theme.divider` at `5.5–6%` alpha) between sibling rows so left labels pair cleanly with right-aligned controls without cluttering the card edges.
  - Alert cards: `24px` outer padding, `8px` title-to-detail inner gap, `22px` content-to-footer gap.
- **Concentric Corners** (`R_outer = R_inner + pad`):
  - `Segmented`: inner `row_radius`, padding `2px`, outer `row_radius + 2px`.
  - `Popover`: inner `ListItem` `row_radius`, default `pad: 4px`, outer `row_radius + pad`.
  - `Dialog` / `Alert` / `QuickOpen`: resolve `Card::radius(&app.palette)` (`p.popup_radius` / `p.bar_radius`) consistently for both static frames and transition snapshots so radii never jump at animation boundaries.
- **Minimum Hit Targets**:
  - Toolbar/row icon buttons: `24px` (`BUTTON_SMALL`); header/dialog close buttons: `28px` (`BUTTON`); inline search clear buttons: `≥ 22px` hit area while keeping glyph compact (`6–7px`).

### 4. Components & Interaction States

- **5-State Contract**: every interactive control (`Button`, `IconButton`, `Switch`, `Select`, `Segmented`, `FilterPill`, `Stepper`, `TabItem`, `ListItem`) defines coherent `normal`, `hover`, `pressed (active)`, `focus_visible`, and `disabled` states.
- **Preserve Semantic Text Color on Hover & Press**: when a `Ghost`/`Normal` `Button` or `ListItem` explicitly sets `text_color` (e.g. `accent` or `error`), hover and pressed states apply background tint and re-verify contrast via `ColorPair::on` without washing the custom foreground back to neutral gray.
- **Outer Focus Rings on Translucent Fields**: never paint a focus ring inside a translucent dark input fill where alpha blending muddies the hue. Offset or frame the ring cleanly outside the fill (`SearchBox`, `paint_search_chrome`, `field_box`).
- **Narrow-Width Graceful Degradation**:
  - `SearchBar`: reserve `≥ 52px` minimum input width; truncate long match/status copy with `ellipsize` or hide when `< 16px` remains.
  - `Segmented` / `FilterPill` / `TabItem` / `ListItem` / `Stepper` / `Badge` / `chip`: ellipsize cleanly (`…`) inside constrained widths without spilling or slicing glyphs.
- **Borderless Tonal Controls**:
  - Inline controls (`Select`, `Stepper`, `FilterPill`, `Keycap`, `Badge`, `chip`, `TabItem`, `Button::Secondary`, Start QuickOpen) use **borderless tonal fills**, typography weight, and spacing — never `1px` outline cages.
  - Reserve `1px` hairlines strictly for floating elevated overlays (`card_frame()` on `Popover`, `Dialog`, `Alert`, `PopupMenu`), structural grouping cards (`Card` on Settings canvas), and keyboard `:focus-visible` rings.
  - `Keycap` renders at a crisp `11px` default with borderless tonal fill and `min_w(height)` square proportion for single-key glyphs.
  - `Badge` renders borderless tinted pills across all 5 tones (`Neutral`, `Accent`, `Success`, `Warning`, `Danger`) with `ColorPair::on` foreground verification.
  - `Select` keeps its trailing chevron visually subordinate (`text_muted`) to the active label and uses tonal fill shift (`pressed`) when `open`.
  - `Stepper` rounds inner interactive slots concentrically (`radius - 1px`) so `focus_visible` rings never clip abruptly against the outer pill.

### 5. Motion & Tactility

- Keep transitions short and grounded (`180ms` module fade, cubic ease-out, spring settling where physical momentum helps).
- **Fade before collapse** (`Presence`): exit fades content inside its original width before collapsing space; entrance expands space before revealing content.
- **Honest accessibility**: respect `reduce_motion()` everywhere — collapse animations directly to final state without delayed inputs.
- **Tactile press**: `Button`, `Select`, `FilterPill`, `ListItem`, and `Switch` all provide subtle pressed feedback (`active`).

## Reject Generated-Design Reflexes

Explicitly avoid these common AI-slop defaults in Plinth chrome and widgets:

- **Do NOT** slap `1px` borders around inline controls (`Select`, `Stepper`, `FilterPill`, `Keycap`, `Badge`, `TabItem`, Start QuickOpen) — rely on calm borderless tonal fills, weight, and spacing instead.
- **Do NOT** use heavy full-bleed row rules inside Settings cards — use subtle inset hairlines (`SETTINGS_INSET`, `5.5–6%` alpha) so rows stay airy while pairing left labels with right controls.
- **Do NOT** hardcode `Color::hex(0x000000).alpha(0.44)` or `Color::hex(0xFFFFFF).alpha(0.48)` for readable text — always derive from theme tokens checked with `ColorPair::on`.
- **Do NOT** use `text_dim` (`~2.5:1`) for empty-state instructions, version labels, Quick Open hints, or unopened-folder guides.
- **Do NOT** let hover or pressed states wash semantic-colored ghost buttons or destructive list items back to neutral gray.
- **Do NOT** leave 1–2 character orphan runts hanging alone on the final line of a centered empty state.
- **Do NOT** allow flex, tab, pill, list, badge, or stepper labels to spill past their container or slice glyphs without ellipsis (`…`).
- **Do NOT** hardcode raw `RADIUS_*` or magic `8.0` constants in overlay animations or popovers where `ThemeLayout` / `Palette` concentric tokens apply.
- **Do NOT** render dark-mode modal dialogs on `editor_bg` flat against the editor behind them.
- **Do NOT** invent decorative gradients, neon glows, oversized drop shadows, or unnecessary badges.

- **Unified Token Scales** (`crates/plinth-app/src/theme/tokens.rs`, `crates/plinth-cpui/src/widgets.rs`, `crates/plinth-app/src/app/animation.rs`):
  - **Shadow Scale (`ShadowLevel`)**: never hardcode ad-hoc `(blur, offset_y, alpha)` shadow tuples in views. Choose from the semantic elevation ladder — `Edge` (`6/0`), `Subtle` (`4/1`), `Lift` (`6/2`), `Tooltip` (`8/2`), `QuickOpen` (`10/2`), `Popover` (`12/4`), `Dialog` (`CARD_SHADOW_BLUR=16 / CARD_SHADOW_OFFSET_Y=4`), `Media` (`20/6`), plus dual-layer `sheet_shadows()` and `knob_shadows()`.
  - **Tint Scale (`TintTier`)**: replace ad-hoc `if p.dark { 0.16 } else { 0.10 }` fills with `p.tint_neutral / p.tint_accent / p.tint_danger(Subtle | Soft | Hover | Active)` and `p.hairline_border()`.
  - **Radius Scale**: derive nested and inner arcs through `p.nested_radius(inner, pad)` (preserving `0px` for square themes) and `p.inner_radius(outer, pad)` alongside `p.control_radius`, `p.tab_radius`, `p.pill_tab_radius`, `p.bar_radius`, `p.card_radius()`, `p.tooltip_radius()`, and `p.popup_radius`.
  - **Motion Scale (`MOTION_*`)**: derive transition clocks from the shared ladder in `animation.rs` (`MOTION_INSTANT` 70ms → `MOTION_FAST` 100ms → `MOTION_SNAPPY` 120ms → `MOTION_BASE` 150ms → `MOTION_SMOOTH` 160ms → `MOTION_SLOW` 200ms → `MOTION_DELIBERATE` 220ms).
  - **Spacing Scale (`plinth_cpui::space`)**: align chrome layouts and widget padding/gaps onto the 4px ladder — `HAIRLINE` (`2px`), `XS` (`4px`), `SM` (`6px`), `MD` (`8px`), `LG` (`12px`), `XL` (`16px`), `XXL` (`20px`), `SECTION` (`24px`), `GROUP` (`28px`).

## Foundation Values & Source of Truth

| Domain | Source of Truth | Key Tokens / APIs |
| --- | --- | --- |
| Color palettes & contrast | `crates/plinth-theme/src/plinth.rs`, `interaction.rs` | `PLINTH_DAY`, `PLINTH_NIGHT`, `ColorPair::on`, `CONTROL_CONTRAST` (4.5) |
| Shadow, tint, radius & spacing tokens | `crates/plinth-app/src/theme/tokens.rs`, `theme.rs`, `crates/plinth-cpui/src/widgets.rs` | `ShadowLevel`, `ShadowSpec`, `TintTier`, `tint_{neutral,accent,danger}`, `nested_radius`, `inner_radius`, `card_radius`, `tooltip_radius`, `CARD_SHADOW_BLUR`, `plinth_cpui::space` |
| Desktop chrome & layout tokens | `crates/plinth-app/src/theme.rs` | `ViewFonts`, `TOP_BAR`, `SETTINGS_GROUP_GAP`, `SETTINGS_ROW*`, `Palette::resolve` |
| Declarative UI & widgets | `crates/plinth-cpui/src/widgets/` | `Button`, `Switch`, `Segmented`, `FilterPill`, `Select`, `Stepper`, `SearchBox`, `TabItem`, `ListItem`, `Dialog`, `Popover`, `Keycap`, `Badge`, `chip` |
| Text truncation & wrapping | `crates/plinth-cpui/src/{node,layout,wrap}.rs` | `Node::truncate()`, `truncate_end`, `truncate_middle` |
| Motion & presence | `crates/plinth-app/src/app/animation.rs`, `presence.rs` | `MOTION_{INSTANT,FAST,SNAPPY,BASE,SMOOTH,SLOW,DELIBERATE}`, `Card::radius(&Palette)`, `Presence`, `reduce_motion()` |
| Overlays, Settings & Start | `crates/plinth-app/src/view/{settings,alert,dialog,overlays,popup_menu,primitives,status,workspace}.rs` | `desc_color`, `section_heading`, `wrap_balanced_text`, `draw_search_bar`, `draw_shadow`, `paint_shadow` |

## Pre-Ship Visual Self-Audit

Before landing any page or component UI change, verify all 10 items on 2× Retina screenshots in both light and dark modes:

1. Readable secondary text, descriptions, empty states, Quick Open hints, and section headings pass `≥ 4.5:1` contrast.
2. Title-to-description pairs feel *inner-tight* and sibling groups feel *outer-loose*.
3. Grouped Settings cards use subtle inset row hairlines (`SETTINGS_INSET`, `~5.5–6%` alpha) to connect left labels with right controls while inline controls remain borderless tonal fills.
4. Overlay cards (`Alert`, `Dialog`, `Popover`, `Notice`) visibly elevate above the editor in dark mode (`popup_bg`).
5. Nested rounded corners follow `R_outer = R_inner + pad` without pinched or mismatched arcs.
6. Custom semantic `text_color` buttons and `ListItem` rows keep their semantic hue on hover and press.
7. Focus rings sit cleanly outside translucent dark input fills and follow concentric slot radii inside compound controls (`Stepper`).
8. Narrow windows (`≤ 420px`) preserve usable search input width and ellipsize `Segmented`, `FilterPill`, `TabItem`, `ListItem`, `Badge`, `chip`, and `Stepper` labels cleanly.
9. Centered empty states and short callouts have zero single-character orphan runts.
10. Animations respect `reduce_motion()` and never jump radii on open/close boundaries.
