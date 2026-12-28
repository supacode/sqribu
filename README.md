# Sprite

A modern pixel-art editor for Windows, macOS and Linux, written in Rust.

Early days: layers, animation frames with playback, pencil, eraser, fill,
eyedropper and undo/redo.

## Files

Sprites are saved as `.aseprite`, so they open in Aseprite too. PNG files can be
opened, and saved as long as they have one layer and one frame. Any frame, or all
of them as a sprite sheet, can be exported as PNG.

Files using features Sprite does not have yet (groups, tags, slices, tilemaps,
blend modes, indexed color and so on) open as a copy, which protects the original.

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
| Primary / secondary color  | Left / right mouse button, X swaps     |
| Brush size                 | `[` and `]`                            |
| Zoom                       | Mouse wheel, pinch, Cmd + / −, Cmd 0 fits |
| Pan                        | Trackpad scroll, middle-drag, Space-drag |
| Undo / Redo                | Cmd Z / Cmd Shift Z                    |
| New layer                  | Shift N                                |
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
