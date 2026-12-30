# Desktop icon themes

Register an icon theme in `plugin.json` under `contributes.iconThemes`. Each entry needs an `id`, a `label` and a `path` pointing to a [mapping file](schemas/icon-theme-v1.schema.json). A pack may provide interface icons, file icons or both.

```json
{
  "defaults": {
    "uiIcons": {
      "sidebar-open": "ui/open.svg",
      "sidebar-close": "ui/close.svg",
      "folder-tree": "ui/tree.svg",
      "flat-list": "ui/list.svg",
      "outline": "ui/outline.svg",
      "search": "ui/search.svg",
      "settings": "ui/settings.svg",
      "bold": "ui/bold.svg"
    },
    "fileExtensions": { "md": "files/note.png" }
  },
  "dark": {
    "uiIcons": { "search": "ui/search-dark.png" }
  }
}
```

Paths are relative to the mapping file. Plinth looks up each interface icon in the active `light` or `dark` map, then in `defaults`, then in the built-in set. Disabling **Show File Icons** leaves interface icons in place. Older builds that reject unknown mapping fields need a pack without `uiIcons`.

Use standalone SVGs with a square view box. Setting a `fill` or `stroke` attribute to `currentColor` turns the entire interface SVG into a monochrome mask. Plinth supplies the foreground color for each control state. For fixed colors use a PNG or an SVG with explicit colors. Keep the image legible at 14–18 logical pixels. The host controls size, hit targets, selection backgrounds, animation and native window controls.

The [icon registry](../crates/plinth-app/src/icons/registry.rs) lists the available names in quotes. The directory tab uses `folder-tree`, the workspace chooser uses `folder` for a local directory, and directory rows use the separate `folder` and `folderExpanded` file mappings. The right sidebar toggle uses `sidebar-right-open` and `sidebar-right-close`. Unknown names are ignored after validation. Use lowercase ASCII letters and digits separated by single hyphens, up to 64 characters.
