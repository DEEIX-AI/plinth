#!/usr/bin/env python3
"""Synchronize bundled MingCute SVG icons (`regular/` and `filled/`) and generate the
3 Plinth-authored MingCute-proportioned search glyphs (`regex`, `replace`, `replace-all`).

Usage:
    HTTPS_PROXY=http://127.0.0.1:7890 python3 scripts/sync-icons.py
"""

from __future__ import annotations

import math
import os
import urllib.request
import xml.etree.ElementTree as ET
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

MINGCUTE_VERSION = "v1.60"
MINGCUTE_BASE = (
    "https://raw.githubusercontent.com/mingcute-design/mingcute-icons/main/assets/svg"
)

ROOT = Path(__file__).resolve().parent.parent
ICONS_DIR = ROOT / "crates" / "plinth-app" / "assets" / "icons"
REGULAR_DIR = ICONS_DIR / "regular"
FILLED_DIR = ICONS_DIR / "filled"

# Target filename stem -> upstream path relative to `assets/svg/core/{regular,filled}/`.
MINGCUTE_ICONS: dict[str, str] = {
    "align-left": "editing/align_left.svg",
    "arrow-down": "arrow/arrow_down.svg",
    "arrow-left": "arrow/arrow_left.svg",
    "arrow-left-right": "arrow/transfer.svg",
    "arrow-right": "arrow/arrow_right.svg",
    "arrow-up": "arrow/arrow_up.svg",
    "arrow-up-narrow-wide": "editing/sort_ascending.svg",
    "binary": "development/binary.svg",
    "bold": "editing/bold.svg",
    "bookmark": "education/bookmark.svg",
    "box": "files/box_3.svg",
    "braces": "development/braces.svg",
    "brackets": "development/brackets.svg",
    "calendar": "business/calendar.svg",
    "certificate": "system/certificate.svg",
    "check-circle": "system/check_circle.svg",
    "chevrons-down-up": "arrow/chevrons_down_up.svg",
    "chevrons-up-down": "arrow/chevrons_up_down.svg",
    "clipboard": "files/clipboard.svg",
    "close-circle": "system/close_circle.svg",
    "cloud": "weather/cloud.svg",
    "code": "development/code.svg",
    "code-xml": "development/brackets_angle.svg",
    "columns-2": "design/columns_2.svg",
    "command": "development/command.svg",
    "compose-new": "editing/edit_2.svg",
    "contrast": "design/contrast.svg",
    "copy": "files/copy_2.svg",
    "corner-down-left": "arrow/corner_down_left.svg",
    "crosshair": "locations/aiming_2.svg",
    "cube": "system/cube.svg",
    "database": "devices/storage.svg",
    "download": "files/download_2.svg",
    "ellipsis": "system/more_1.svg",
    "eraser": "editing/eraser.svg",
    "external-link": "files/external_link.svg",
    "eye": "system/eye.svg",
    "file-code": "files/file_code.svg",
    "file-music": "files/file_music.svg",
    "file-plus": "files/file_new.svg",
    "file-spreadsheet": "files/file_spreadsheet.svg",
    "file-text": "files/document.svg",
    "file-video": "files/file_video_camera.svg",
    "file-x": "files/file_forbid.svg",
    "file-zip": "files/file_zip.svg",
    "files": "files/documents.svg",
    "folder": "files/folder.svg",
    "folder-open": "files/folder_open.svg",
    "folder-plus": "files/new_folder.svg",
    "folder-tree": "files/folder_tree.svg",
    "folders": "files/folders.svg",
    "font": "editing/font.svg",
    "fullscreen": "arrow/fullscreen_2.svg",
    "fullscreen-exit": "arrow/fullscreen_exit_2.svg",
    "funnel": "system/filter_2.svg",
    "git-branch": "development/git_branch.svg",
    "globe": "locations/earth_2.svg",
    "hash": "editing/hashtag.svg",
    "heading-1": "editing/heading_1.svg",
    "heading-2": "editing/heading_2.svg",
    "heading-3": "editing/heading_3.svg",
    "highlighter": "design/mark_pen.svg",
    "home": "buildings/home_3.svg",
    "image": "files/pic.svg",
    "info": "system/information.svg",
    "italic": "editing/italic.svg",
    "key": "system/key_2.svg",
    "keyboard": "devices/keyboard.svg",
    "layout-bottom": "design/layout_bottom.svg",
    "layout-list": "editing/list_check_2.svg",
    "layout-right": "design/layout_right.svg",
    "layout-top": "design/layout_top.svg",
    "link": "files/link_2.svg",
    "list": "editing/list_check_3.svg",
    "list-ordered": "editing/list_ordered.svg",
    "list-tree": "editing/list_expansion.svg",
    "list-x": "editing/list_x.svg",
    "lock": "system/lock.svg",
    "lock-open": "system/unlock.svg",
    "markdown": "files/markdown.svg",
    "menu": "editing/menu.svg",
    "minus": "system/minimize.svg",
    "package": "files/package.svg",
    "panel-left": "design/layout_left.svg",
    "paperclip": "files/attachment.svg",
    "pencil": "editing/pencil.svg",
    "pin": "files/pin.svg",
    "plus": "system/add.svg",
    "printer": "devices/print.svg",
    "puzzle": "devices/plugin_2.svg",
    "quote": "editing/quote_left.svg",
    "radiobox": "system/radiobox.svg",
    "redo-2": "arrow/forward_2.svg",
    "refresh-cw": "system/refresh_2.svg",
    "rows-2": "design/rows_2.svg",
    "scissors": "design/scissors.svg",
    "search": "files/search.svg",
    "settings": "system/settings_1.svg",
    "sigma": "editing/formula.svg",
    "square-check": "editing/list_todo.svg",
    "square-chevron-right": "arrow/square_arrow_right.svg",
    "square-terminal": "development/terminal_box.svg",
    "strikethrough": "editing/strikethrough.svg",
    "table": "editing/table.svg",
    "teacup": "food/teacup.svg",
    "terminal": "development/terminal.svg",
    "trash-2": "system/delete_2.svg",
    "underline": "editing/underline.svg",
    "undo-2": "arrow/back_2.svg",
    "upload": "files/upload_2.svg",
    "warning": "system/warning.svg",
    "workflow": "development/sitemap.svg",
    "x": "system/close.svg",
    "zoom-in": "files/zoom_in.svg",
    "zoom-out": "files/zoom_out.svg",
}


def build_opener() -> urllib.request.OpenerDirector:
    proxies = {
        scheme: val
        for scheme in ("http", "https")
        if (val := os.environ.get(f"{scheme.upper()}_PROXY") or os.environ.get(f"{scheme}_proxy"))
    }
    if proxies:
        return urllib.request.build_opener(urllib.request.ProxyHandler(proxies))
    return urllib.request.build_opener()


def rounded_rect_path(x: float, y: float, w: float, h: float, r: float) -> str:
    r = min(r, w * 0.5, h * 0.5)
    x2, y2 = x + w, y + h
    return (
        f"M{x + r:.2f} {y:.2f}H{x2 - r:.2f}"
        f"A{r:.2f} {r:.2f} 0 0 1 {x2:.2f} {y + r:.2f}"
        f"V{y2 - r:.2f}"
        f"A{r:.2f} {r:.2f} 0 0 1 {x2 - r:.2f} {y2:.2f}"
        f"H{x + r:.2f}"
        f"A{r:.2f} {r:.2f} 0 0 1 {x:.2f} {y2 - r:.2f}"
        f"V{y + r:.2f}"
        f"A{r:.2f} {r:.2f} 0 0 1 {x + r:.2f} {y:.2f}Z"
    )


def ring_rect_path(x: float, y: float, w: float, h: float, r: float, t: float) -> str:
    outer = rounded_rect_path(x, y, w, h, r)
    inner = rounded_rect_path(x + t, y + t, w - 2 * t, h - 2 * t, max(0.4, r - t * 0.7))
    return f"{outer} {inner}"


def capsule_path(x0: float, y0: float, x1: float, y1: float, hw: float) -> str:
    dx, dy = x1 - x0, y1 - y0
    length = math.hypot(dx, dy)
    nx, ny = -dy / length * hw, dx / length * hw
    return (
        f"M{x0 + nx:.2f} {y0 + ny:.2f}"
        f"L{x1 + nx:.2f} {y1 + ny:.2f}"
        f"A{hw:.2f} {hw:.2f} 0 0 1 {x1 - nx:.2f} {y1 - ny:.2f}"
        f"L{x0 - nx:.2f} {y0 - ny:.2f}"
        f"A{hw:.2f} {hw:.2f} 0 0 1 {x0 + nx:.2f} {y0 + ny:.2f}Z"
    )


def wrap_svg(body: str) -> str:
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" '
        f'fill="currentColor" viewBox="0 0 24 24">{body}</svg>\n'
    )


def custom_search_svgs() -> dict[str, tuple[str, str]]:
    """Build deterministic MingCute-proportioned regular/filled SVG pairs for regex, replace, replace-all."""
    # 1. regex: dot at bottom-left + 6-spoke rounded asterisk centered at (14.5, 10.0).
    def make_regex(dot_r: float, hw: float) -> str:
        cx, cy, span = 14.5, 10.0, 5.1
        spokes = [
            capsule_path(cx, cy - span, cx, cy + span, hw),
            capsule_path(
                cx - span * math.cos(math.pi / 6),
                cy - span * math.sin(math.pi / 6),
                cx + span * math.cos(math.pi / 6),
                cy + span * math.sin(math.pi / 6),
                hw,
            ),
            capsule_path(
                cx - span * math.cos(math.pi / 6),
                cy + span * math.sin(math.pi / 6),
                cx + span * math.cos(math.pi / 6),
                cy - span * math.sin(math.pi / 6),
                hw,
            ),
        ]
        paths = "".join(f'<path d="{d}"/>' for d in spokes)
        return wrap_svg(f'<circle cx="5.2" cy="17.8" r="{dot_r:.2f}"/>{paths}')

    # Curved exchange arrows shared by replace / replace-all.
    # Top-right curved arrow (13.2, 5.2) -> (18.8, 10.2) + head; bottom-left (10.8, 18.8) -> (5.2, 13.8) + head.
    def swap_arrows(hw: float) -> str:
        t = hw * 2.0
        # Two crisp L-curved rounded arrows implemented as connected capsules for deterministic clean fills.
        tr = "".join(
            f'<path d="{p}"/>'
            for p in (
                capsule_path(13.5, 5.0, 17.5, 5.0, hw),
                capsule_path(17.5, 5.0, 17.5, 10.2, hw),
                capsule_path(15.3, 8.2, 17.5, 10.4, hw * 0.95),
                capsule_path(19.7, 8.2, 17.5, 10.4, hw * 0.95),
            )
        )
        bl = "".join(
            f'<path d="{p}"/>'
            for p in (
                capsule_path(10.5, 19.0, 6.5, 19.0, hw),
                capsule_path(6.5, 19.0, 6.5, 13.8, hw),
                capsule_path(4.3, 15.8, 6.5, 13.6, hw * 0.95),
                capsule_path(8.7, 15.8, 6.5, 13.6, hw * 0.95),
            )
        )
        _ = t
        return f"{tr}{bl}"

    # 2. replace: two tiles (top-left & bottom-right) + curved swap arrows.
    replace_reg = wrap_svg(
        f'<path fill-rule="evenodd" d="{ring_rect_path(2.8, 2.8, 8.2, 8.2, 2.3, 1.8)}"/>'
        f'<path fill-rule="evenodd" d="{ring_rect_path(13.0, 13.0, 8.2, 8.2, 2.3, 1.8)}"/>'
        + swap_arrows(0.9)
    )
    replace_fil = wrap_svg(
        f'<path d="{rounded_rect_path(2.8, 2.8, 8.2, 8.2, 2.3)}"/>'
        f'<path d="{rounded_rect_path(13.0, 13.0, 8.2, 8.2, 2.3)}"/>'
        + swap_arrows(1.05)
    )

    # 3. replace-all: source tile (top-left), double-stacked target tiles (bottom-right), + swap arrows.
    back_card_reg = "".join(
        f'<path d="{p}"/>'
        for p in (
            capsule_path(14.5, 11.4, 19.6, 11.4, 0.85),
            capsule_path(19.6, 11.4, 19.6, 16.5, 0.85),
        )
    )
    back_card_fil = rounded_rect_path(14.8, 11.0, 6.6, 6.6, 1.9)
    replace_all_reg = wrap_svg(
        f'<path fill-rule="evenodd" d="{ring_rect_path(2.8, 2.8, 7.8, 7.8, 2.2, 1.8)}"/>'
        f'<path fill-rule="evenodd" d="{ring_rect_path(11.6, 13.6, 7.8, 7.8, 2.2, 1.8)}"/>'
        f"{back_card_reg}"
        + swap_arrows(0.9)
    )
    replace_all_fil = wrap_svg(
        f'<path d="{rounded_rect_path(2.8, 2.8, 7.8, 7.8, 2.2)}"/>'
        f'<path d="{rounded_rect_path(11.6, 13.6, 7.8, 7.8, 2.2)}"/>'
        f'<path d="{back_card_fil}"/>'
        + swap_arrows(1.05)
    )

    return {
        "regex": (make_regex(1.75, 0.95), make_regex(2.2, 1.35)),
        "replace": (replace_reg, replace_fil),
        "replace-all": (replace_all_reg, replace_all_fil),
    }


def derive_sidebar_toggle_svgs(panel_left_regular: str) -> dict[str, tuple[str, str]]:
    """Derive sidebar toggle states from MingCute `layout_left` regular SVG:
    - `sidebar-open` (sidebar collapsed): both panes hollow outline
    - `sidebar-close` (sidebar expanded): left sidebar strip filled, right pane outline
    """
    left_cutout = "M5.006 5.006v13.988L8 19V5Z"
    if left_cutout not in panel_left_regular:
        raise RuntimeError(
            "expected left pane subpath in `regular/panel-left.svg` not found"
        )
    filled_left = panel_left_regular.replace(left_cutout, "", 1)
    return {
        "sidebar-open": (panel_left_regular, panel_left_regular),
        "sidebar-close": (filled_left, filled_left),
    }


def validate_svg(name: str, text: str) -> None:
    ET.fromstring(text)
    for forbidden in ("transform=", "clip-path"):
        if forbidden in text:
            raise RuntimeError(f"{name} contains unsupported attribute `{forbidden}`")


def main() -> None:
    REGULAR_DIR.mkdir(parents=True, exist_ok=True)
    FILLED_DIR.mkdir(parents=True, exist_ok=True)
    opener = build_opener()

    def fetch_with_retry(url: str) -> str:
        last_err: Exception | None = None
        for _ in range(4):
            try:
                req = urllib.request.Request(url, headers={"User-Agent": "plinth-icon-sync"})
                with opener.open(req, timeout=30) as resp:
                    return resp.read().decode("utf-8")
            except Exception as err:
                last_err = err
        assert last_err is not None
        raise last_err

    def sync_one(item: tuple[str, str]) -> str:
        stem, rel = item
        for variant, out_dir in (("regular", REGULAR_DIR), ("filled", FILLED_DIR)):
            out_path = out_dir / f"{stem}.svg"
            url = f"{MINGCUTE_BASE}/core/{variant}/{rel}"
            svg = fetch_with_retry(url)
            validate_svg(f"{variant}/{stem}.svg", svg)
            out_path.write_text(svg, encoding="utf-8")
        return stem

    with ThreadPoolExecutor(max_workers=6) as pool:
        synced = list(pool.map(sync_one, sorted(MINGCUTE_ICONS.items())))

    custom = custom_search_svgs()
    panel_left_regular = (REGULAR_DIR / "panel-left.svg").read_text(encoding="utf-8")
    custom.update(derive_sidebar_toggle_svgs(panel_left_regular))
    for stem, (reg_svg, fil_svg) in sorted(custom.items()):
        validate_svg(f"regular/{stem}.svg", reg_svg)
        validate_svg(f"filled/{stem}.svg", fil_svg)
        (REGULAR_DIR / f"{stem}.svg").write_text(reg_svg, encoding="utf-8")
        (FILLED_DIR / f"{stem}.svg").write_text(fil_svg, encoding="utf-8")

    print(
        f"Synced {len(synced)} MingCute {MINGCUTE_VERSION} icons + "
        f"{len(custom)} custom/derived glyphs into regular/ and filled/ "
        f"({len(synced) + len(custom)} total pairs)."
    )


if __name__ == "__main__":
    main()
