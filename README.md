# Sprite

A modern pixel-art editor for Windows, macOS and Linux, written in Rust.

Early days: a single-layer canvas with pencil, eraser, fill, eyedropper,
undo/redo, and PNG open/save.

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

## Layout

- `crates/sprite-core`: image, undo history, PNG. No UI dependencies.
- `crates/sprite-app`: the desktop app, built on egui.
  Colors, fonts and sizes are in `src/theme.rs`.
- `xtask`: build tasks.

Third-party assets: the [Inter](https://rsms.me/inter/) font (OFL, license next to
the file) and [Phosphor](https://phosphoricons.com) icons (MIT).

The app name lives in `crates/sprite-core/src/brand.rs`.
