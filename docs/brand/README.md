# Tonarius's icon

The icon is a capital T on a parchment tile. It is drawn twice, and both
drawings are kept here as SVG:

| File                      | For                                                    |
| ------------------------- | ------------------------------------------------------ |
| `tonarius-icon.svg`       | 32 px and up, on a 512 px grid                         |
| `tonarius-icon-small.svg` | 24 px and below, on a 16 px grid, with fewer details   |

| Color     | Hex       | Where          |
| --------- | --------- | -------------- |
| Parchment | `#f0d8ad` | the tile       |
| Burgundy  | `#6e152e` | the letter     |
| Gold      | `#f7b548` | the letter's inlay |

## What the app uses

`src-tauri/icons/` holds what is rendered from them, and nothing there is made
by hand:

| File        | Drawing                                                | Used by                                    |
| ----------- | ------------------------------------------------------ | ------------------------------------------ |
| `icon.ico`  | small at 16, 20 and 24 px; the other at 32, 40, 48, 64, 96 and 256 px | the exe, its window and shortcuts, the installer |
| `32x32.png` | small, each of its pixels two wide                     | the tray, the title bar, macOS at 16 pt    |
| `icon.png`  | the other, 512 px                                      | macOS from 32 pt up                        |

`32x32.png` is the small drawing because all that show it do so at 24 px or less.
The tray's dot, "the PC stays awake", is painted over it as the app runs
(`desktop/tray.rs`), and `scripts/macos-app.sh` makes the macOS bundle's
`icon.icns` from the two PNGs.

To change the icon, replace the SVGs, render each size from its drawing in a
browser with a transparent ground, and pack the `.ico` from the PNGs. Then look at
16, 24, 32 and 48 px on a dark and a light ground, and at the tray's with its dot.
