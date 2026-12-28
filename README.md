# Sprite

A modern pixel-art editor for Windows, macOS and Linux, written in Rust.

Early days: several sprites in tabs, an interface you can rearrange, layers with groups and blend modes, tilemaps, animation frames with
tags and playback, slices, RGB and indexed color, pencil, eraser, fill,
eyedropper and undo/redo.

## Files

Sprites are saved as `.aseprite`, so they open in Aseprite too. PNG files can be
opened, and saved as long as they have one layer and one frame. Any frame, or all
of them as a sprite sheet, can be exported as PNG.

Files using features Sprite does not have yet (background layers, linked cels,
grayscale color, custom properties and so on) open as a copy, which protects the
original.

## Working with it

- **Tabs**: every sprite opens in its own tab, with its own undo history. Drag
  tabs to reorder them; the middle mouse button closes them. A dot marks unsaved
  changes.
- **Sections**: drag a section by its title. The highlight shows where it will
  go: the middle of another section or its titles to stack them as tabs, near an
  edge to put it next to that one, or the edge of the window to span all of it.
  Escape cancels. Drag the gutters to resize. The ⋮ menu moves or hides a
  section too, and the View menu brings it back. The layout is remembered;
  View → Reset Layout brings back the original one.
- **Light mode**: View → Light Mode switches between dark and light. The choice
  is remembered.
- **Groups**: Cmd G puts the active layer into a new group. Drag layers in and
  out; moving sideways while dragging chooses the group where there is a choice.
- **Tilemaps**: a tilemap layer is drawn on in two ways. "Pixels" changes the
  tiles themselves, everywhere they are used, and makes new ones on empty cells.
  "Tiles" places tiles from the list; the right mouse button clears them.
- **Tags** name a run of frames. Playing starts with the shortest tag around the
  current frame and loops it. Click a tag above the frames to change it.
- **Slices** are drawn, moved and resized with the slice tool. They can have a
  9-slice center and a pivot, and can change during the animation.
- **Indexed color** (Sprite menu) makes pixels refer to palette entries, so with
  the palette's pencil button on, changing a color changes the artwork. Converting
  adds missing colors to the palette, up to 256 in total. Beyond that, pixels
  take the closest color.

## Build and run

Needs [Rust](https://rustup.rs) 1.95 or newer.

```sh
cargo xtask dist   # release build into dist/
cargo run          # quick development run
cargo test --workspace
```

`cargo xtask dist` builds for the system it runs on:

| System  | Output            |
| ------- | ----------------- |
| macOS   | `dist/Sprite.app` |
| Windows | `dist/sprite.exe` |
| Linux   | `dist/sprite`     |

## Controls

On Windows and Linux, use Ctrl for Cmd.

| Action                     | Input                                  |
| -------------------------- | -------------------------------------- |
| Pencil, Eraser, Fill, Pick | B, E, G, I (hold Alt to pick anytime)  |
| Slice                      | S                                      |
| Primary / secondary color  | Left / right mouse button, X swaps     |
| Brush size                 | `[` and `]`                            |
| Zoom                       | Mouse wheel, pinch, Cmd + / −, Cmd 0 fits |
| Pan                        | Trackpad scroll, middle-drag, Space-drag |
| Close tab                  | Cmd W, middle-click                    |
| Next / previous tab        | Ctrl Tab / Ctrl Shift Tab              |
| Undo / Redo                | Cmd Z / Cmd Shift Z                    |
| New layer                  | Shift N                                |
| Group layer / ungroup      | Cmd G / Cmd Shift G                    |
| Select layer               | Up / Down                              |
| Rename, reorder layers     | Double-click, drag                     |
| New frame, new empty frame | Alt N, Alt B                           |
| Delete frame               | Alt C                                  |
| Previous / next frame      | Left / Right                           |
| Play / pause               | Enter                                  |
| Show / hide timeline       | Cmd T                                  |
| Export sprite sheet        | Cmd E                                  |

## Layout

- `crates/sprite-core`: sprite model, undo history, file formats. No UI
  dependencies.
- `crates/sprite-app`: the desktop app, built on egui.
  Colors, fonts and sizes are in `src/theme.rs`.
- `xtask`: build tasks.

Third-party assets: the [Inter](https://rsms.me/inter/) font (OFL, license next to
the file) and [Phosphor](https://phosphoricons.com) icons (MIT).

The app name lives in `crates/sprite-core/src/brand.rs`.
