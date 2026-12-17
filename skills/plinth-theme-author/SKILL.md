---
name: plinth-theme-author
description: Create, validate, and install declarative Plinth theme.toml themes, including light and dark appearances, Markdown typography, and package fonts.
---

# Plinth Theme Author

Read the [theme contract](../../docs/specs/theme-spec.md) and use the
[v1 schema](../../docs/schemas/theme-v1.schema.json) when adding fields. Use
[Han](../../examples/themes/plinth.han/theme.toml) for CJK typography and
[Ash](../../examples/themes/plinth.ash/theme.toml) for a paired appearance.

1. Scaffold the package with `cargo xtask theme init author.name --id author.name --name "Name" --scheme light|dark|auto`.
   Choose one scheme and keep the ID and directory name identical.
2. Set the five core colors before adding overrides. Keep frame, reading surface, and popup distinct.
   Avoid pure white or black reading surfaces and aim for body contrast of at least 7:1. Use
   comparable OKLCH lightness across syntax colors within an appearance and vary hue and chroma
   enough to distinguish keywords, strings, numbers, and functions. Check each appearance against
   its actual editor background.
3. Set typography and elements for the reading use case. For CJK, provide ordered system families
   per platform. For a serif or Kai emphasis face, set `typography.emphasis_font` and
   `elements.em.style = "font"`. If distributing fonts, include their license and keep paths
   relative to the package.
4. Run `cargo xtask theme check author.name --json`. Resolve every error and warning, including the
   description, cover, and font licenses. Recheck after changing colors, backgrounds, or font assets.
5. In a source checkout run `cargo xtask theme-preview author.name --out preview.png`. Inspect
   headings, inline emphasis, tables, quotes, syntax colors, and both variants for `auto`. Resize
   the rendered sample into a 5:4 `cover.webp` once the layout is ready.
6. To install, place the package in the directory opened by
   **Settings → Appearance → Theme directory**. Confirm it appears with
   `cargo xtask theme list --json` and choose it under the intended light and dark appearances.
