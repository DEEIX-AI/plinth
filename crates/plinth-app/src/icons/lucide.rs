//! Typed Lucide SVG icon registry (`https://lucide.dev`, ISC License).
//!
//! All bundled SVG files under `crates/plinth-app/assets/icons/` are embedded at compile time,
//! parsed once per icon into [`SvgIcon`], and rendered through `plinth_render` with uniform stroke
//! weights and dynamic theme colors.

use std::sync::LazyLock;

use plinth_render::{Color, Frame, Rect};

use super::svg::SvgIcon;

/// Canonical bundled Lucide UI icons (`crates/plinth-app/assets/icons/<name>.svg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LucideIcon {
    ArrowLeft,
    ArrowRight,
    ArrowUpNarrowWide,
    ChevronsDownUp,
    Cloud,
    CodeXml,
    Crosshair,
    Ellipsis,
    Eye,
    FilePlus,
    Folder,
    FolderPlus,
    FolderTree,
    Globe,
    Info,
    Keyboard,
    LayoutList,
    ListTree,
    Lock,
    LockOpen,
    Menu,
    PanelLeft,
    Plus,
    RefreshCw,
    Search,
    Settings,
    Terminal,
    X,
}

macro_rules! lucide_table {
    ($( $variant:ident => $file:literal ),* $(,)?) => {
        impl LucideIcon {
            /// Every bundled Lucide icon variant (verified against `assets/icons/*.svg` in tests).
            #[cfg(test)]
            pub const ALL: &'static [Self] = &[
                $( Self::$variant ),*
            ];

            /// Bundled SVG stem filename without extension.
            #[cfg(test)]
            pub const fn asset_name(self) -> &'static str {
                match self {
                    $( Self::$variant => $file, )*
                }
            }

            fn parsed(self) -> &'static SvgIcon {
                match self {
                    $(
                        Self::$variant => {
                            static ICON: LazyLock<SvgIcon> = LazyLock::new(|| {
                                SvgIcon::parse(include_str!(concat!(
                                    "../../assets/icons/",
                                    $file,
                                    ".svg"
                                )))
                                .expect(concat!("bundled Lucide SVG must parse: ", $file, ".svg"))
                            });
                            &ICON
                        }
                    )*
                }
            }
        }
    };
}

lucide_table! {
    ArrowLeft => "arrow-left",
    ArrowRight => "arrow-right",
    ArrowUpNarrowWide => "arrow-up-narrow-wide",
    ChevronsDownUp => "chevrons-down-up",
    Cloud => "cloud",
    CodeXml => "code-xml",
    Crosshair => "crosshair",
    Ellipsis => "ellipsis",
    Eye => "eye",
    FilePlus => "file-plus",
    Folder => "folder",
    FolderPlus => "folder-plus",
    FolderTree => "folder-tree",
    Globe => "globe",
    Info => "info",
    Keyboard => "keyboard",
    LayoutList => "layout-list",
    ListTree => "list-tree",
    Lock => "lock",
    LockOpen => "lock-open",
    Menu => "menu",
    PanelLeft => "panel-left",
    Plus => "plus",
    RefreshCw => "refresh-cw",
    Search => "search",
    Settings => "settings",
    Terminal => "terminal",
    X => "x",
}

#[inline]
fn stroke_for_size(size: f32) -> f32 {
    if size <= 10.5 {
        1.18
    } else if size <= 13.5 {
        1.25
    } else {
        1.35
    }
}

/// Draws a static Lucide icon centered at `center` scaled to square `size`.
pub fn draw(
    frame: &mut Frame<'_>,
    icon: LucideIcon,
    center: (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    icon.parsed()
        .draw(frame, center, size, stroke_for_size(size), color, clip);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    #[test]
    fn every_bundled_lucide_svg_parses_within_viewbox_bounds() {
        for &icon in LucideIcon::ALL {
            let parsed = icon.parsed();
            assert!(
                !parsed.elements.is_empty(),
                "Lucide icon {} has no elements",
                icon.asset_name()
            );
            for elem in &parsed.elements {
                match elem {
                    crate::icons::svg::SvgElement::Circle { cx, cy, r } => {
                        assert!(*cx >= 0.0 && *cx <= 24.0 && *cy >= 0.0 && *cy <= 24.0);
                        assert!(*r > 0.0 && *r <= 12.0);
                    }
                    crate::icons::svg::SvgElement::Polylines(lines) => {
                        assert!(!lines.is_empty(), "empty path in {}", icon.asset_name());
                        for pts in lines {
                            for &(x, y) in pts {
                                assert!(
                                    (-2.0..=26.0).contains(&x) && (-2.0..=26.0).contains(&y),
                                    "out-of-bounds point ({x}, {y}) in {}",
                                    icon.asset_name()
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn assets_icons_directory_has_no_unregistered_orphan_svgs() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
            .expect("assets/icons dir exists")
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                (path.extension().and_then(|e| e.to_str()) == Some("svg"))
                    .then(|| path.file_stem()?.to_str().map(str::to_owned))
                    .flatten()
            })
            .collect();
        let registered: BTreeSet<String> = LucideIcon::ALL
            .iter()
            .map(|i| i.asset_name().to_owned())
            .collect();
        assert_eq!(on_disk, registered);
    }

    #[test]
    fn every_lucide_icon_generates_non_empty_strokes() {
        for &icon in LucideIcon::ALL {
            let strokes = icon.parsed().collect_strokes((32.0, 32.0), 16.0);
            assert!(
                !strokes.is_empty(),
                "expected non-empty strokes for {}",
                icon.asset_name()
            );
        }
    }
}
