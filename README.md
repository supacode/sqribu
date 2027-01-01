<div align="center">

<img src=".github/images/icon.png" width="112" alt="logo">

# Sqribu

**A modern pixel-art editor for Windows, macOS, Linux and the browser, written in Rust.**

**[Try it in your browser](https://sqribu.netlify.app/)**

[Get started](#get-started) · [User guide](#user-guide) · [Shortcuts](#keyboard-and-mouse) · [Command line](#command-line) · [Scripting](#scripting) · [Development](#development)

<img src=".github/images/editor-light.png" alt="The Sqribu editor with an animated scene: the files of a game project, palette and color on the left, canvas and timeline in the middle, layers and preview on the right">

</div>

Sqribu draws, animates and exports pixel art. It saves `.aseprite` files, so your work also opens in
Aseprite, and the same app runs on the desktop, in a browser tab and on the command line.

> [!NOTE]
> Sqribu is at version 0.1 and still in its early days.

## Highlights

- **Draw**: pixel-perfect strokes, a brush size you change by dragging, custom brushes, inks, shading, dithered gradients, symmetry with diagonals, tiled mode and a stabilizer.
- **Animate**: a timeline with cels, linked cels, tags, onion skin and a live preview.
- **Work on whole projects**: a file explorer with thumbnails, a filter, and renaming, moving and undo for files.
- **Organize**: clipping masks, groups with their own opacity and blend mode, 19 blend modes, tilemaps with automatic tiles, slices with 9-slice centers and pivots, reference layers.
- **Control color**: RGB, grayscale and indexed sprites, 37 palette presets, palettes per frame, color profiles.
- **Bring files along**: `.aseprite`, layered Photoshop files, PNG, GIF, WebP and [more](#files-and-formats).
- **Ship**: sprite sheets with JSON data, GIF, WebP, SVG, CSS and icons, from a dialog or a build script.
- **Automate**: Lua scripts with dialogs, events and a debugger, extensions, and a full command line.
- **Make it yours**: sections you can drag anywhere, saved layouts, themes, and shortcuts for every command.
- **Lose nothing**: automatic backups, crash recovery, and an undo history that can keep its branches.

## Contents

- [Get started](#get-started)
- [User guide](#user-guide)
  - [The window](#the-window)
  - [Files and formats](#files-and-formats)
  - [Folders](#folders)
  - [Drawing](#drawing)
  - [Color and palettes](#color-and-palettes)
  - [Selecting and transforming](#selecting-and-transforming)
  - [Layers](#layers)
  - [Tilemaps](#tilemaps)
  - [Animation](#animation)
  - [Slices](#slices)
  - [Sprite size and effects](#sprite-size-and-effects)
  - [Exporting](#exporting)
  - [Views and canvas aids](#views-and-canvas-aids)
  - [Undo history and backups](#undo-history-and-backups)
  - [Settings and customization](#settings-and-customization)
- [Keyboard and mouse](#keyboard-and-mouse)
- [Command line](#command-line)
- [Scripting](#scripting)
- [Extensions](#extensions)
- [Sqribu in a browser](#sqribu-in-a-browser)
- [Development](#development)
- [Credits](#credits)

## Get started

The quickest way is the [version for browsers](https://sqribu.netlify.app/), with nothing to install.
[Sqribu in a browser](#sqribu-in-a-browser) says what is different there.

For the desktop, download it from the [releases](https://github.com/supacode/sqribu/releases):

| System | File |
| --- | --- |
| macOS with Apple silicon | `sqribu-…-macos-apple-silicon.zip` |
| macOS with Intel | `sqribu-…-macos-intel.zip` |
| Windows | `sqribu-…-windows-x64.zip` |
| Linux | `sqribu-…-linux-x64.tar.gz` |

The downloads are not signed by a known developer, so macOS and Windows warn about them. On macOS, open the app once, then allow it in
System Settings → Privacy & Security. On Windows, choose **More info** and **Run anyway**.

### Building it yourself

You need [Rust](https://rustup.rs) 1.95 or newer.

```sh
cargo run          # try it right away
cargo xtask dist   # release build for the system you are on
cargo xtask web    # version for browsers
```

| Build | Output |
| --- | --- |
| `cargo xtask dist` on macOS | `dist/Sqribu.app` |
| `cargo xtask dist` on Windows | `dist/sqribu.exe` |
| `cargo xtask dist` on Linux | `dist/sqribu` |
| `cargo xtask web` | `dist/web/`, see [Building the web version](#building-the-web-version) |

### Your first animation

1. Press `Cmd+N`, choose a size and click **Create**.
2. Draw with the pencil (`B`). The left button paints with the left color, the right button with the right one, and `X` swaps them.
3. Press `Alt+N` to add a frame. It starts as a copy of the one before. `F3` turns on onion skin, to see the frames around it.
4. Press `Enter` to play.
5. Save with `Cmd+S`, then export with `Cmd+Alt+E` for a GIF or `Cmd+E` for a sprite sheet.

Whenever you can't find something, press `Ctrl+Space` and type a part of its name.

> [!TIP]
> This document writes shortcuts the way they are on macOS. **On Windows and Linux, use `Ctrl` for `Cmd`.**

---

# User guide

## The window

| Where | What |
| --- | --- |
| Top | Menus, undo and redo, and the bar with the settings of the current tool |
| Left | The files of the open [folder](#folders), and the palette, with the color chosen from it or the tiles below |
| Middle | The canvas, with the tools at its bottom and the timeline underneath |
| Right | What the sprite consists of (layers or slices), and the preview |
| Bottom | The size, the frame, what is under the pointer, and buttons for symmetry, tiled mode, the grid and the zoom |

The line at the bottom tells the position, the color or tile, and the names of slices under the pointer.
While you drag, it measures: how far artwork has moved, or the length and angle of a line.

**Tools** that are alike share a button, marked with a small corner. Click it for the others, or press it
and let go on one of them.

**Tabs.** Every sprite opens in a tab with its own undo history. Drag tabs to reorder them, and close them
with the middle mouse button. A dot marks unsaved changes. File → Reopen Closed Tab (`Cmd+Shift+T`)
brings back the tab closed last, with its undo history, and then those before it.

**Sections.** Drag a section by its title, and a highlight shows where it will go:

- the middle of another section, or its titles, stacks them as tabs,
- near an edge puts it next to that section,
- the edge of the window has it span all of it.

`Escape` cancels, and the gutters resize. The ⋮ menu of a section has a small map of the window to choose a
place on, arrows to reorder tabs, and a button to hide the section. The View menu brings it back.
The layout is remembered. View → Layouts keeps others under a name, turns the left and right side around,
and has Reset Layout for the original one.

**Menus.** On macOS they are those of the system. Everywhere, right-click layers, frames, tags, slices,
tiles, colors, tabs or the canvas for what can be done with them.

**Run Command** (`Ctrl+Space`, or Help → Run Command) finds any command by a part of its name or of the menu
it is in, including those that are only in a context menu. The arrow keys and `Enter` choose. macOS may use
`Ctrl+Space` for changing the keyboard layout. It does two more things:

- **Calculate**: type a formula such as `12*(3+4)` and press `Enter` to copy the result. There are
  `+ - * / % ^`, `pi`, `e`, and functions such as `sqrt`, `round`, `min`, `max` and `sin`, in radians.
  A `=` in front makes sure that it is taken for a formula. The number fields of dialogs, and those for the
  place and size of a selection, take formulas too.
- **Run Lua**: type a line after a `@`, such as `@app.sprite.width`.

**Start page.** While nothing is open, it has buttons for a new sprite, a file or a folder, and the last
files and folders. After a crash it also has the unsaved work that you put off. The check box at its bottom
turns it off, and so does Settings → General. Without it there is an empty sprite to draw on.

**Long work.** Long exports and large files go on in the background. The line at the bottom shows how far they
are, with a button to stop them, and what comes after waits its turn. Quitting waits until all is done,
unless you stop it.

## Files and formats

| Format | Open | Save | Export | Notes |
| --- | :-: | :-: | :-: | --- |
| `.aseprite` | ✓ | ✓ | | Everything in the sprite |
| PNG, BMP, TGA, QOI | ✓ | ✓ ¹ | ✓ | Palettes are kept, except in QOI |
| Animated PNG, also `.apng` | ✓ | | ✓ | All colors and opacities, or a palette |
| GIF | ✓ | | ✓ | Animated, up to 256 colors for each frame |
| WebP | ✓ | | ✓ | Animated, lossless or smaller |
| FLC, FLI | ✓ | | ✓ ² | Animated, up to 256 colors for each frame, nothing transparent |
| ICO | ✓ | | ✓ | Every picture is a frame, the largest first |
| JPEG | ✓ | | ✓ | Nothing transparent |
| PCX | ✓ | | ✓ | Nothing transparent |
| PSD, PSB | ✓ | | | With layers, see below |
| SVG, CSS | | | ✓ | For web pages |

¹ With one layer and one frame. Otherwise, saving asks for another file.
² As FLC.

For palettes and `.msk` selections, see [Palettes](#palettes) and [Changing a selection](#changing-a-selection).
Sprites can be up to 4096 × 4096 pixels.

**Opening.** Use File → Open, or drop files on the window, several at once: sprites and images open in tabs,
folders in the Files section, and a palette gives its colors to the sprite you see. File → Open Recent has the
last files and folders.

**Images with numbers**, such as `walk_01.png` and `walk_02.png`, can be opened as one animation. When you open
one of them, Sqribu asks. They can have different sizes, and any format that opens will do. Indexed ones keep their palettes.

**Palettes and grays.** Images with a palette open as indexed sprites, and those are saved with their palette as
PNG, BMP or TGA. BMP can't have transparent pixels then, and QOI has no palette, so saving asks for another
file in those cases. PNG files with nothing but grays open as grayscale sprites, and are saved the same way.

**Photoshop files** open with their layers, groups, opacity, blend modes, clipping masks, hidden layers and slices,
in RGB, grayscale or with a palette. Masks are applied. If there is something else in them, such as layer effects or
adjustment layers, Sqribu says what is missing. CMYK and Lab files can't be opened.

**Files are protected.** Files with features that Sqribu does not have yet, such as tilemaps off the tile grid,
open as a copy. What extensions of other programs have put into an `.aseprite` file is
kept, also in copies, and is in the data of sprite sheets. Artwork very far outside of the canvas is kept, as long as that does not
take too much memory. Saved and exported files only take the place of the old ones once they are complete.

**Changes from outside.** When another program changes the file of an open sprite, Sqribu asks whether to reload
it once you return, and before saving over such changes. Reloading is an undo step, so nothing that was drawn is lost.

**Open With.** File → Open With opens the file in another program: the one that the system has for it, or another
of your choice. On macOS the menu lists the apps that can open it. The other program gets what was last saved.

### New sprites

`Cmd+N` makes RGB, grayscale or indexed sprites, transparent or with a background in white, black or the color you
draw with. The dialog suggests what you took the last time, and shows the canvas with a slime of 16 pixels on it to
see how large that is. "Pixel shape" has double-wide or double-high pixels, as on old computers, or any other ratio.

The Sprite menu also opens a copy of the sprite in a new tab, with all its layers or merged into one, and makes a new
sprite of what is selected (`Cmd+Alt+N`).

### Sprite properties

`Cmd+P` has the size and color mode, the shape of the pixels, the color profile, and a color, a text and custom
properties for the sprite as a whole. In an indexed sprite, it is also where to choose the palette entry that means
transparent. The artwork keeps its look: what was drawn with that entry goes to another one.

### Colors, texts and custom properties

Sprites, layers, cels, tags, slices, tilesets and tiles can all have a color, a text and custom properties: named
values for games and scripts that read the file, for example to say which tiles are solid. They are part of the data
of exported sprite sheets.

| For | Where |
| --- | --- |
| Sprite | Sprite Properties (`Cmd+P`) |
| Layer | Layer Properties (`Shift+F2`) |
| Cel, slice | The right-click menu |
| Tag | Click the tag |
| Tile, tileset | The menus of the Tileset section |

The color of a layer marks it in the list and the timeline, and layers without one show that of their group. The text
shows when you point at the layer. With several selected, only what you change goes to all of them. Linked
cels share theirs.

"Unique Layer IDs" in the Sprite menu gives every layer an ID that stays the same when it is renamed or moved. The
layer properties show it, and copies of layers get their own.

## Folders

File → Open Folder (`Cmd+Shift+O`) lists the sprites, images and palettes of a project in the Files section, with
small pictures. Any folder will do, and nothing is added to it. The folder and its tabs come back in the next run.
If you start Sqribu to open a file, the folder stays closed. **Continue in** on the start page brings it back then, and so does the next run.

- **Look at files** with a click. The name is in italics then, and the next one takes its place. It stays once you
  change it, double-click it or its tab, or drag the tab. A click on a palette uses its colors in the open sprite.
- **Find files** with the filter, which also looks into closed folders. Going to a tab opens the folders around its file.
- **Right-click** for new sprites and folders, to rename, or to move something to the trash. Open tabs follow.
  Folder Color goes for everything inside that has no color of its own.
- **Several files**: `Cmd`-click or `Shift`-click them, then open, copy, duplicate, rename or discard them together, or
  put them into a new folder. Renaming gives them numbers: "tree" makes `tree_1` and `tree_2`, each with its own extension.
- **Move files** by dragging them to a folder, or drag them to the tabs to open them there. Moving asks first, until you
  choose not to be asked. The menu of the open folder, at the top of the list, turns that back on.

While the selection is blue, `Cmd+C`, `Cmd+V`, `Cmd+A`, `F2`, `Delete` and `Cmd+Z` are for the files instead of the
sprite. Nothing is ever replaced, and all of it can be undone until the folder is closed. On Windows and Linux,
discarded files have to be put back from the trash by hand.

## Drawing

| Tool | Key | How it works |
| --- | --- | --- |
| Pencil | `B` | `Shift`-click draws a line from the last point, with `Cmd` in even steps |
| Spray | `Shift+B` | Hold the button for more. The bar has the size, spread and number of drops |
| Eraser | `E` | Dragging with the right button turns the left color into the right one, and leaves all others alone |
| Line | `L` | `Shift` for even steps |
| Curve | `K` | Drag a line, then click twice to say what its start and its end bend towards. `Enter` finishes earlier |
| Rectangle | `U`, again for filled | Round corners are in the bar, or hold `C` while dragging |
| Isometric Box | `O` | Drag from one corner of its base to the one across. `Alt` while dragging changes the height, `Shift` keeps the sides even. Filled, each side has a shade of the color |
| Ellipse | `Shift+U`, again for filled | `Shift` for circles |
| Contour | `D` | Draw around a shape |
| Polygon | `Shift+D` | Click the corners, then the first one again |
| Fill | `G` | See [Filling](#filling-and-gradients) |
| Gradient | `Shift+G` | Drag from where the left color should be to where the right one should be |
| Blur, Jumble | `R`, again for the other | Soften edges, or mix pixels up for rough ones |
| Text | `T` | Click and type |
| Eyedropper | `I` | Or hold `Alt` with any drawing tool |

While you drag a shape, `Cmd` draws it from the middle, `Space` moves it, and `Alt` turns rectangles and ellipses,
with `Shift` by angles that suit pixels.

### Brushes

Brushes are square, round or a thin line, up to 64 pixels wide (`[` and `]`). Squares and lines can be turned
(`Alt+[` and `Alt+]`). Before you click, the canvas shows what a click would do, with the ink, the symmetry and
everything else that matters. Settings → Cursor chooses between that, only the edges of the brush, both, or nothing.

**Strokes** are connected, pixel-perfect, which leaves out the corners of steps, or dots, with gaps where the pointer
is fast. Two more buttons in the bar shape them:

- **Stabilizer**, the wave: the line is pulled along behind the pointer, which evens out a shaky hand. It catches up
  when you hold still, and when you let go. It is there for the pencil, the eraser and the contour tool.
- **Speed and pressure**, the gauge: the size, the angle and the color of the brush each change with how fast the pointer
  moves, or with how hard you press a pen. Set what the brush is like when slow or light, and what counts as slow, fast,
  light and firm. Pressure works on macOS, on Windows and in browsers, but not on Linux yet. It is there for the pencil, the
  eraser, blur and jumble, with plain brushes.

**Your own brushes.** Edit → New Brush (`Cmd+B`) makes one of what is selected. With nothing selected, drag over a part
of the active layer, with the right button to cut it out. It draws with its own colors or with those of the mouse
buttons, while the right button always draws its shape in the right color. The brush button in the bar flips and turns
it, and says whether dragging leaves the whole picture everywhere or repeats it as a pattern. Filled shapes and the
paint bucket repeat it too.

**Saved brushes.** The same button has places for brushes. Click a free one to keep the current brush, and choose what
it brings back, such as its size, colors and ink. New brushes are kept there right away. `Alt+1` to `Alt+9` bring them
back, also in the next run.

### Inks

Inks decide what drawing does to the pixels that are there. All tools but the eraser share the setting. A stroke
does all of that only once, even where it crosses itself.

| Ink | What it does |
| --- | --- |
| Simple | Blends see-through colors with what is below |
| Alpha compositing | The same, with an opacity |
| Copy | Replaces the pixels |
| Lock alpha | Leaves what is transparent alone |
| Shading | Moves colors one step along the palette or a list of your own, to the left with the left button, to the right with the right one |

### Filling and gradients

The bar has how different colors may be, and whether to fill only what is connected. Behind the button next to that:
going through corners, and looking at all visible layers, for coloring below or above line art. Filling stays inside the
selection, and can stop at the grid while that shows.

**Gradients** cover what the paint bucket would fill. They are linear, or radial within an ellipse, with even angles and
circles with `Shift`. The right button turns the colors around. Dithering mixes just the two colors in a pattern. In an
indexed sprite, the colors in between are the closest ones in the palette.

**Blur** mixes each pixel with those around it once in every stroke, as much as the strength says, and takes the closest
color of the palette in indexed sprites. **Jumble** drags pixels along a little and brings no new colors. With less
strength, fewer of them move.

### Text

Choose one of the fonts on your computer or the built-in one, with a size, bold (`Cmd+B`), italic (`Cmd+I`) and smooth
edges. Letters are filled with the left color, outlined with it, or both, with the outline in the right color. All of it
can be changed until you finish with `Enter` or a click next to the text. `Shift+Enter` starts a line, `Escape` cancels, and
dragging its edge moves it. After that the text is made of pixels, and one undo takes it back.

Edit → Paste Special → Insert Text has the same in a dialog, with colors of its own and a preview. The text floats in the
middle of the view afterwards, so that you can move, scale and turn it like something pasted.

### Symmetry, tiled mode and the grid

- **Symmetry**, the butterfly at the bottom right, mirrors everything you draw, erase and fill: left and right, top and
  bottom, and at both diagonals. Drag the lines by their round handles, or type in where they meet. A straight line
  together with a diagonal gives all four. Placed tiles are turned over to match. The symmetry is not saved with the sprite.
- **Tiled mode**, the dots next to it, repeats the sprite left and right, up and down, or both, for seamless patterns.
  Draw on any repetition: what goes over an edge comes in at the opposite one.
- **The grid** (`Cmd+'`) can have cells of any size. Its button has the size, where it starts, its color, and the same for the
  lines between pixels, or takes the size from the selection. The size is saved with the sprite, and tilemap layers go by
  their tiles instead. **Isometric** makes the cells diamonds, twice as wide as high at first. Selecting a cell, fills that stop
  at the grid and snapping go by those. Other programs show such a grid with upright cells of the same size.
- **Snapping** (`Shift+S`) has rectangles, ellipses, marquees and slices cover whole cells, lines go from crossing to
  crossing, brushes put their corner on one, and moved things snap into place. Spray, fills and the lasso stay free.

## Color and palettes

### Choosing and picking colors

The button at the bottom of the Color section switches between these, and all of it is remembered:

| Picker | For |
| --- | --- |
| Square | All tints, shades and tones of a hue. The hues below it can be as pale and dark as the color |
| Spectrum | All hues from light to dark |
| Color wheel | Hues of light, or of paint, where red is across from green, if wanted in steps. Colors that go together, such as complementary or triadic ones, show as swatches |
| Normal map wheel | A color for each direction that a surface can face, if wanted in steps |
| Sliders | RGB, HSV, HSL or gray, with numbers to type |

The **eyedropper** takes the color with or without its opacity, only the opacity, a gray as light as the color, or the
closest color in the palette. It looks at all visible layers together, at the current layer alone, or at the topmost
reference. Both choices also go for `Alt` with other tools and for the menu of the canvas.

### Palettes

The Palette menu, also behind a button above the colors, has 37 presets by artists and of old hardware and systems, and
keeps your own.

| Palette files | |
| --- | --- |
| Open and save | GPL, HEX, PAL, ACT, COL. HEX, ACT and COL have no transparency, so transparent colors are left out there |
| Take colors from | Any image or sprite that opens |
| Save as an image | PNG, BMP, TGA, QOI, with a pixel for each color |

- **Select colors**: `Cmd`-click, `Shift`-click or drag over them. `Delete`, `Cmd+A` and `Cmd+D` are for the colors then,
  until you click elsewhere. The Palette menu selects the colors that the artwork uses, or those it does not use.
- **Delete one**: click it, and `Delete`, cut and copy are for that color until you draw. The next one takes its place.
- **Move and copy**: drag selected colors, or the one you just clicked, with `Alt` to copy them. Cut, copy and paste work
  between sprites, and as hex codes with other programs. Pasted colors go after the selected ones.
- **Add**: the plus button adds the color you draw with, if the palette does not have it yet. Drag the handle after the last
  color to add black ones to change or to remove the last ones, or use "Number of Colors" in the Palette menu.
- **Sort**: this never changes the artwork.
- **Name**: "Name Color…" in the right-click menu gives a color a name, which shows when you point at it. Sprites, your own
  presets and GPL files keep names, and the X11 and Solarized presets come with them.
- **Gradients**: "Make Gradient" in the right-click menu of several colors changes those between the first and the last in
  even steps, and "Make Hue Gradient" goes through the hues. With only two selected, it is all colors between them.
- **Defaults**: "Save as Default Palette" has new sprites start with the current one, and "Load Default Palette" gives it to the
  open sprite. "Swatch Size" makes the colors small, medium or large.

**Palettes of frames.** Frames can have different palettes, for example to have colors glow or fade. "Palettes of
Frames" in the Palette menu gives the selected frames one of their own, or that of the frame before again. The Palette
section always has the one of the frame you see, and says which frames it is for. All of those change with it. Frames
keep their palette when they are moved or copied.

### Color modes

The Sprite menu converts between them. The canvas shows the result while you choose.

**Indexed** pixels refer to palette entries. With the palette's pencil button on, changing a color changes the artwork.

- Converting adds missing colors to the palette, up to 256 in total. Beyond that, or if you turn that off, pixels take the
  closest color.
- Dithering makes up for missing colors, as strong as you like: with a pattern of 2 × 2, 4 × 4 or 8 × 8 pixels, one from an
  image of your own, or by diffusion. "Old Pattern" mixes fewer colors, so more areas stay plain.
- Another palette can give the artwork the closest colors, or those at the same positions. Artwork in deleted colors takes
  the closest ones that are left.
- Moving colors leaves the look of the artwork alone, unless you switch off "Keep Artwork When Moving Colors". If it looks
  different after changes to the palette, "Remap Artwork to Its Former Colors" gives it the colors it had before, or the closest ones there are.

**Grayscale** leaves only grays: whatever you draw, paste or change comes out as gray as it is light. Grays come from the
luminance of the colors, their HSV value or their HSL lightness. The palette becomes the 256 grays, and blend modes about hue
have no effect.

**Closest colors.** What counts as close is settled when converting, or with "Closest Colors" in the Sprite menu: RGB as the
eye weighs it, plain RGB, amounts of light, CIEXYZ or CIELAB. It counts wherever colors go to a palette. "Treat Similar
Colors Alike" compares them with fewer bits.

### Color profiles

A profile says what the numbers of the colors stand for: nothing in particular, sRGB, Display P3, Adobe RGB, ProPhoto RGB,
or any profile from an `.icc` or `.icm` file. In Sprite Properties (`Cmd+P`), **Assign** keeps the numbers, so the colors
may look different, and **Convert** changes them so that all layers, tiles, references and palettes look the same.

- Profiles are read from `.aseprite`, PNG, JPEG, WebP, PSD and QOI files, and written to `.aseprite`, PNG, JPEG and WebP.
  For all others, the colors are converted to sRGB.
- Copying artwork between sprites with different profiles converts it too.
- Settings → Colors has the profile for new sprites, what to do with files that have one or none (keep it, convert, assign, go without,
  or ask), and the profile of the window. That is sRGB unless you choose that of your screen, as Sqribu can't find it out itself.

## Selecting and transforming

| Tool | Key | How it works |
| --- | --- | --- |
| Marquee, Oval Marquee | `M`, `Shift+M` | Drag. `Shift` after starting makes a square or circle. Double-click selects a cell of the grid |
| Lasso | `Q` | Draw around something |
| Polygon Lasso | `Shift+Q` | Click the corners, then the first one again, or press `Enter` |
| Magic Wand | `W` | Click a color |
| Move | `V` | Drag layers, or pick up connected artwork |

`Shift` adds, `Alt` subtracts, and both together keep what overlaps. Everything you draw stays inside of the selection.
`Cmd+D` or a click next to it ends that. When placing tiles, all of this works with whole tiles.

### Changing a selection

- **Reshape**: Edit → Modify Selection expands or contracts it, or selects only its border, with round or square corners.
- **Keep**: the same menu saves it to a `.msk` file and loads one, for example into another sprite. `Cmd+Shift+D` selects again
  what was selected last.
- **By color**: Edit → Select Color Range selects all pixels close to a color, on the active layer or in everything visible.
  Click the canvas to pick the color, and see what would be selected while you change the tolerance.
- **By layer**: `Cmd+Alt`-click a layer to select its artwork, with `Shift` to add it.
- **Move only the selection**: drag the dashes around it. The settings of these tools turn that off, or have the arrow keys and
  dragging inside do the same.
- **Fill and stroke**: `F` fills it with the left color, and Edit → Stroke Selection draws a line along the inside of its edge.

### Moving and transforming artwork

Drag inside the selection to move it, with `Cmd` to copy it, or use the arrow keys. What it covers on the way comes back
until you change something else, and what goes over an edge is still there, except on the background and for the pixels
of tilemaps. Then use the handles:

| To | Drag | Keys |
| --- | --- | --- |
| Scale | A handle. Going past the other side flips it | `Shift` keeps the proportions, `Alt` scales around the middle |
| Turn | A little outside of a corner | `Shift` for angles that suit pixels |
| Skew | Along a side, a little outside of its middle handle | |

**Distort**, in the bar, drags each corner on its own, or a side with both of its corners, as if the artwork was seen at an angle.
`Shift` moves the corner next to it the other way, for a floor or a wall. **Warp** has nine points to bend it with. Switch either
off again to scale and turn the result. Both are also in the Edit menu.

The position, size, angle and skew can also be typed in the bar, or in the settings next to it where there is no room. The pivot
can be moved once anything is turned, or after switching it on in the bar. All of that starts from the pixels first
selected, so nothing gets worse on the way until you deselect or draw. RotSprite, also in the bar, gives smoother edges.

- Edit also flips (`Shift+H`, `Shift+V`) and rotates what is selected, or everything on the layer. Edit → Shift Around moves it by
  one pixel, and what leaves on one side comes back on the other.
- `Escape` puts back what you are dragging.
- Where the moved artwork is empty you see what is below, unless "Cover with empty pixels" is on. On the background,
  the right color there can be see-through as well.
- **Several cels at once**: select them in the timeline, or several layers, and moving, scaling, turning, flipping and deleting go
  for all of them, as one step. Hidden and locked layers stay as they are, and so do tilemaps with tiles of another size while placing tiles.

### The move tool

It drags everything on the active layer, or in all selected cels and groups, along with the selection. `Shift` keeps it straight,
and the arrow keys work too. Tilemaps move by whole tiles. What goes over an edge comes back when you move the layer
again, and is saved in `.aseprite` files. With any other tool, hold `Cmd` and drag to move the layer that is there, or just click
some artwork to select its layer. The bar has what a click is about:

- **Clicked layer** goes to the layer you click on instead.
- **Element** picks up a stroke or shape without a layer of its own: click artwork to select everything that is connected
  with it, or drag it right away. A line shows what a click would pick up. `Shift`-click adds more or takes them away, and a
  double-click picks up only the connected pixels of one color. The artwork stays plain pixels, so what touches counts as one.

### Copy and paste

Copying works between sprites and with other apps. Without a selection, everything on the layer is copied. What you
paste can be dragged into place right away. `Cmd+Shift+C` copies what all visible layers show together. Edit → Paste
Special makes a new sprite, a new layer or a reference layer of what was copied. In the timeline and the layer list, the same
keys are for [cels, frames and layers](#copying-cels-frames-and-layers).

## Layers

- **New layers**: `Shift+N`, or `Shift+T` for a tilemap. `Cmd+J` copies what is selected to a new layer, and `Cmd+Shift+J` cuts it out.
- **Groups**: `Cmd+G` puts the active layer into a new group. Drag layers in and out. Moving sideways while dragging chooses the
  group where there is a choice. A group has an opacity and a blend mode too, which act on everything in it together.
- **Clipping**: `Cmd+Alt+G`, or "Clip to Layer Below" in the menu of a layer, has it show only where the layer below has something,
  such as shading that never goes over the edge. Several can be clipped to the same one, which can also be a group or a tilemap. Nothing
  is erased, so the same again brings all of it back. The opacity and blend mode of the layer below act on all of them together, and
  they come along when it is moved or copied. It is saved in the file, but other programs show these layers whole.
  For those there is "Save a Copy with Clipping Applied" in the File menu: layers are cut to the shape below them, or merged into it where
  only that looks the same. The open sprite stays as it is.
- **Several layers**: `Shift`-click or `Cmd`-click them. They move, copy, group, merge, hide, lock and delete together, and share
  changes to opacity and blend mode. The move tool and effects act on all of them, unless other layers are in between.
- **Merge**: `Alt+E` merges a layer with the one below, all selected layers, or what is in a group. The result keeps the blend mode
  of the lowest one. Flattening, in the Layer menu, makes one layer out of everything. Hidden layers can stay as they are.
- **Look at one**: `Alt+X`, or `Alt`-click its eye, hides all other layers, and the same again brings them back. `Shift+F7`, the
  flashlight, dims the others instead, only on the canvas. The arrow next to it has how faint they are.
- **Find one**: View → Show on Canvas → Flash Selected Layer has the artwork of a layer flash whenever you go to it.

**Blend modes**: Normal, Multiply, Screen, Overlay, Darken, Lighten, Color Dodge, Color Burn, Hard Light, Soft Light,
Difference, Exclusion, Hue, Saturation, Color, Luminosity, Addition, Subtract and Divide. Below the opacity of the layer is that of the cel,
and both apply together.

**Background.** "Convert to Background" in the Layer menu turns a layer into one without holes, below all others. Whatever is
erased, moved away or added to the canvas gets the right color there. It cannot be moved or blended until it is converted
back. In indexed sprites, it can have the entry that means transparent on other layers as a color.

**References.** "New Reference Layer…" adds a picture to go by while drawing, on all frames. It keeps its own resolution
and is not part of the artwork, so it is not exported. With the move tool, drag it to move it and its corners to scale it.

## Tilemaps

A tilemap layer is drawn on in two ways. **Tiles** places tiles from the list, and the right mouse button clears them. **Pixels**
changes the tiles themselves. The arrow next to it, or "Tileset" in the Layer menu, has what that means:

| Mode | Drawing on a tile | Drawing on an empty cell |
| --- | --- | --- |
| Edit and Add Tiles | Changes it everywhere it is used | Makes a new tile |
| Only Edit Tiles | Changes it everywhere it is used | Does nothing |
| Automatic Tiles | Changes only that place, and adds and removes tiles as needed | Adds one as needed |
| Always Add Tiles | Changes only that place, and never changes or removes a tile | Adds one as needed |

- **Convert**: "Convert to Tilemap…" in the Layer menu cuts a layer you have drawn into tiles, on all frames, with a new tileset or
  one you already have. "Convert to Normal Layer" does the opposite.
- **Tileset properties** have the name and the number of the first tile. A tileset can also reuse its tiles flipped, so that
  drawing and converting add none that are only the mirror image of another one.
- **Shared tilesets**: several layers can share one. "Duplicate Tileset for This Layer" gives one of them its own. "Tilesets…"
  in the Sprite menu lists all of them, to change, copy and delete. When a tileset is deleted, its layers become
  normal ones that look the same.
- **Edit the list**: select tiles like the colors of the palette. `Cmd+X`, `Cmd+C` and `Cmd+V` work with them, also between
  tilesets and sprites, and `Delete` removes them. A picture from elsewhere is cut into tiles. Drag them to another place, or with
  `Alt` to copy them, and the artwork looks the same after that. "Select Unused Tiles" finds those that no tilemap has.
- **Several tiles at once**: `Cmd+B` takes the selected tiles of the artwork as a brush, or lets you drag over some. Every tool that can draw
  with a picture places them together, repeated while you drag. Empty places in it leave what is there. `Shift+H`, `Shift+V` and,
  for square tiles, `Shift+R` turn them over. The right mouse button cuts them out while dragging over them.
- **The shelf** is a place above the list to lay out tiles in any way, such as the parts of a house or a cliff. The button with four squares
  shows it. Drag tiles there from the list, click one to place it, or drag over several to place them together. Drag what is selected
  to move it, with `Alt` to copy it. Copying, pasting, deleting and turning over work there too. Scroll to move and pinch to zoom.
  The shelf is saved in `.aseprite` files, for each tileset, and follows its tiles when the list is rearranged.

<img src=".github/images/tile-shelf.png" alt="A house of six tiles that is laid out and selected on the shelf, above the list of tiles, to be placed on the canvas as a whole">

- **Tile numbers**: View → Show on Canvas → Tile Numbers has the tiles say which ones they are, and how they are flipped: X, Y, or
  D for diagonally. `Shift+H` and `Shift+V` flip the tile to place.
- **Links to other files**: a tileset can be a link to one in another `.aseprite` file. The link is kept, but the other file
  is never opened, so its tiles look empty, which a message says. Drawing on them saves them in the file as well.

## Animation

Below the frames, the timeline shows what each layer has on them, its **cels**. A dot is artwork, and a small ring is empty.
The gear button has them show the artwork itself, in any size, enlarges the one you point at, and sets the number that frames start with.

### Frames and cels

- **Frames**: `Alt+N` adds one, `Alt+B` an empty one, and `Alt+C` deletes. The field in the timeline is the duration of all
  selected frames. `Alt+G` goes to a frame by number or tag.
- **Several frames**: `Shift`-click or `Cmd`-click them, or drag over their numbers. Delete, duplicate, reverse and tag them together,
  or drag them to another place, with `Alt` to copy them. A tag comes along if all of its frames move.
- **Several cels**: drag or `Shift`-click, then drag them to other frames or layers, over what is there, with `Alt` to copy. A single
  one is grabbed by its outline. Frames are added if you go past the last one. Between plain layers and tilemaps, pixels are
  cut into tiles and the other way around.
- **Linked cels** are the same artwork on several frames, so drawing on one changes all of them. A bar connects them. Link the
  selected ones, duplicate a cel as a linked one with `Alt+M`, or use the link button next to the name of a layer to have its new
  frames linked right away.
- **Cel order**: `Alt+Up` brings a cel in front of other layers, and `Alt+Down` sends it back, on just that frame. A number in the
  timeline tells how far.
- **Reverse**: "Reverse Frames" in the Frame menu turns all layers around with their durations, and "Reverse Cels" only the
  selected layers. Tags stay where they are.

### Copying cels, frames and layers

`Cmd+X`, `Cmd+C` and `Cmd+V` are for whatever you clicked last in the timeline or the layer list: cels, whole frames, or layers and
groups with all that is in them. With a selection on the canvas, they are for that artwork.

This also works between sprites with a different size, color mode or palette, and tilemaps bring their tileset. Cels go
over what is there from the active one on, frames after the selected ones, and layers above the active one. Frames find their
layers by name, or by order if the names are different, and bring those that are missing.

### Tags, playback and onion skin

- **Tags** (`Alt+T`) name a run of frames. Click a tag to change it. They have a direction, and can repeat a number of times or forever.
- **Playing** (`Enter`) loops the shortest tag around the current frame that repeats forever, or else all frames. Tags on the way play in
  their own direction and as often as they say. `Shift+Enter` plays once.
- **Playback settings**, the arrow next to the play button: the speed, from a quarter to three times, ignoring the tags, and
  going back to the starting frame on stop.
- **Loop a few frames**: select them and press `F2`, and only those loop for now, without a tag. `F2` again stops that.
- **The preview** plays on its own (`F7`), while you draw or while something else plays on the canvas. Zoom it with the wheel and
  drag it, or have it fit. `F8` fills the window with it.
- **Onion skin** (`F3`) shows the frames around the current one, the earlier ones in red and the later ones in blue. The arrow next to
  its button has how many there are and how fast they fade. At the ends of a tag that loops, it shows the frames at the other
  end, unless the tag plays back and forth.

## Slices

Slices are named parts of the sprite, drawn, moved and resized with the slice tool (`S`). They can have a 9-slice center and a pivot,
and can change during the animation. Select several with `Shift` on the canvas, with `Shift` or `Cmd` in the list, or all with `Cmd+A`.
They are then moved, resized, copied and deleted together, and get the same settings. With "Move artwork" on, dragging a slice takes
along what the selected layers have there. View → Show on Canvas has them show with all other tools, too.

## Sprite size and effects

**Size.** The Sprite menu stretches the sprite (`Cmd+Alt+I`), or cuts and extends the canvas around it (`C`). It also crops to the
selection, trims what is empty on every layer and frame, trims to whole cells of the grid, and flips or rotates everything at once. Slices come along. Artwork
outside of the new canvas is kept, unless you choose to cut it off when resizing the canvas. Tilemaps stay tilemaps, but if they no longer
line up with their tiles, new tiles are added to the tileset.

**Effects** have a menu of their own:

| Effect | Key | |
| --- | --- | --- |
| Replace a color | `Cmd+R` | With a tolerance. Click the color on the canvas, which also works for what is empty |
| Invert | `Cmd+I` | |
| Brightness and contrast | | |
| Hue and saturation | `Cmd+U` | |
| Color curve | `F10` | |
| Outline | `Shift+O` | Around the artwork or inside of its edge, in the directions you choose. On a background, set the color of that |
| Blur, sharpen, find edges, emboss and others | `F9` | Matrices whose values you can change |
| Despeckle | | Removes stray pixels |

The canvas shows the result while you try settings. Choose which channels to change, and whether to do it in the selected cels or in
all of them. With a selection, only what is selected changes, and hidden and locked layers never do. In an indexed sprite, the
palette can change instead of the pixels. Outlines, matrices and despeckle can treat the artwork as repeating, for seamless
patterns, and in tilemaps each tile is treated on its own.

## Exporting

<img src=".github/images/export-sheet.png" alt="The dialog for exporting a sprite sheet, with a preview of the sheet and settings for its arrangement, trimming and data">

All of these are in File → Export, show what you get, and can be enlarged up to 20 times where that makes sense.

| Export | Key | Formats |
| --- | --- | --- |
| Sprite sheet | `Cmd+E` | An image, with JSON data if you like |
| Current frame | `Cmd+Shift+E` | PNG, JPEG, WebP, BMP, TGA, QOI, ICO, PCX, SVG, CSS |
| Series of images | | The same, for all frames, a tag or a range |
| Animation | `Cmd+Alt+E` | GIF, animated PNG, WebP, FLC, or ICO with every frame as one of its pictures |
| Tileset | | An image, with JSON data if you like |
| The last export again | `Cmd+Shift+X` | With the same settings, to the same files |

You can export everything visible or a single layer, and the whole canvas or a part of it: the bounds of what is selected, or
a slice, which may be somewhere else on each frame.

**Sprite sheets** are a strip, in rows or columns, or packed tightly, with borders, spacing, trimming, also by whole cells of the
grid, extruded edges and merged duplicates. JSON data in the format of Aseprite can go next to the image, with tags, layers and slices.
Layers that are clipped to the one below have `"clipped": true`.
Its names follow patterns such as `{title}_{tag}`. It replaces an existing file only if that is sheet data too.

**Series** are named by a pattern such as `{title}_{tag}_{frame01}`. If some of the files are there already, Sqribu says how many and
asks before it replaces them.

**Animations** can have all frames or a tag, in any direction.

- **GIF** keeps up to 255 colors exactly. With more, each frame gets its own. Pixels are either opaque or fully transparent, so
  choose a background for artwork with faint colors. "Interlaced" shows a coarse picture while the file is still loading.
- **APNG**, which is PNG with animation, has all colors and opacities exactly. Indexed sprites keep their palette. Programs that
  know nothing of it show the first frame.
- **WebP** has all colors and opacities, exactly or, with "Lossless" off, in smaller files.
- **FLC**, for old programs, has up to 256 colors for each frame and nothing transparent.

**Images** can also be reduced to a half or less. Indexed sprites keep their palette where the format allows it, and the dialog says so where it does
not. JPEG has a quality to choose. JPEG and PCX can't be transparent, so choose a color for that. SVG and CSS have a size for the
pixels, and CSS can have variables for that and for the palette, and an HTML page that shows the image.

**Tilesets** have the same arrangements as sprite sheets, with the empty first tile unless you skip it.

**Pixels that are not square** become square ones in images and animations. Their dialogs have a box to keep the shape. Sprite sheets,
tilesets and slices always have a square pixel for each one.

### Importing sprite sheets

File → Import Sprite Sheet cuts a sheet into frames, from a file or from the open sprite, where undo brings it back. Set the size
of the tiles or how many columns and rows there are, where the first one starts, and the padding between them. What is selected
gives the first tile. The picture shows where the cuts are.

## Views and canvas aids

| View | How |
| --- | --- |
| Zoom | The wheel, a pinch, `Cmd+Plus` and `Cmd+Minus`, or the zoom tool (`Z`): click, `Alt`-click, or drag to the sides |
| Fit the sprite | `Cmd+0` |
| Pan | Scroll on a trackpad, the middle button, or drag with `Space` or the hand tool (`H`) |
| Full screen | `F11`, or `Ctrl+Cmd+F` on macOS |
| Only the canvas | `Cmd+F`. The shortcuts still work, and `Escape` goes back |
| Only the preview | `F8`. `Enter` plays it, the arrow keys go through the frames, and a click or `Escape` goes back |

**A second view.** View → Show on Canvas shows the same sprite again, beside the first view or below it, with its own position and zoom,
so you can draw on a detail and see all of it. The blue line marks the one that the zoom buttons are about. Double-click the
line between them for equal halves, and choose the entry again to close it. **Duplicate View**, in the same place, opens another tab
for the sprite instead, with its own zoom, position and frame. Drag it to an edge of the canvas to see both.

View → Show on Canvas also has these:

- **Guides While Moving**: lines tell how many pixels something is from the edges of the canvas, and show what it lines up with.
  Hold `Cmd` and point at another layer for the distances between that and the active one.
- **Edges of the Artwork**: a line around the current layer, also past the canvas. **Edges of the Selection** hides the moving line, if it is in the way.
- **Checkerboard**: the size and the two colors of what shows behind holes. Dark and light mode have their own.
- **Smooth When Zoomed Out**: mixes the pixels that no longer fit on the screen, so that thin lines get fainter instead of vanishing.

Draw, select or move something past an edge and the view comes along. Settings → Canvas turns that and the scroll bars off.

File → Screenshot takes a picture of the whole window, to save as PNG, copy, or open as a new sprite.

## Undo history and backups

The clock next to the undo buttons, or File → Undo History, shows the steps by name. Click one to go back or forward to it. A
disk marks what the file has. All steps are kept, unless Settings → Undo limits the memory they take. Then the oldest ones go first.

**Branches.** With "Keep steps that were undone" in Settings → Undo, steps also stay when something new is done, so every state
that there was can be reached again. The history lists them in the order they were made. The line at the left has the steps that
led to what there is now, with those that Redo leads to in gray, and other branches leave it where they were made. Redo takes the way
that was used last. With a memory limit, steps on other branches go first. Turning the setting off removes nothing until the next change.

**Backups.** Sprites with unsaved changes are backed up every two minutes. After a crash, the next start offers to open or
discard them, and those you put off are under File → Recover Unsaved Work. Your own files stay as they are until you save.
Backups are Aseprite files with everything in the sprite, but not the undo steps, the selection, or the colors that Remap Artwork
goes by. They are deleted once you save or close the sprite. Settings → Files has how often they are made, and turns them off.

## Settings and customization

`Cmd+,` opens the settings, with a page for each subject and a field that finds them by name. Changes show right away and are
kept. What belongs to a tool is in its bar instead.

| Page | Some of what is there |
| --- | --- |
| General | Theme, size and font of the interface, delay of tips, start page, permissions of scripts |
| Files | Number of recent files, up to 50 or none, images with numbers, backups, questions before moving and replacing |
| Colors | Color profiles for new sprites, files and the window |
| Canvas | Scroll bars, following past an edge |
| Cursor | Brush preview, and a crosshair from the system, small, large, or as large as the pixels of the sprite |
| Mouse | What the wheel and the right button do |
| Dragging | Values to change by dragging |
| Undo | Memory limit, branches |
| Reset | Goes back to how things were at first: settings, tools, shortcuts, layout, recent files, saved brushes and palettes, or extensions |

There are also pages for Selection, Timeline, Checkerboard, Grid, Guides and Extensions.

**Interface.** View → Light Mode switches between dark and light. With an extension that has themes, there is View → Theme instead. The
interface can be sized from 75% to 300%, as far as the screen has room, and use any installed font, with letters from 90% to 120%.
If a font is gone, damaged or without the usual letters, the built-in one is used.

**Shortcuts.** Help → Keyboard Shortcuts (`Cmd+/`) lists them all. Click a command to add or remove keys. If another command has them, it
says so and asks first. "All commands" also lists those without a shortcut, and the search finds keys as well as names. Changed commands
have a dot, and can be reset. Import and Export use a text file with a line such as `Undo = Cmd+Z` for each command, where Cmd is Ctrl on
Windows and Linux. Keys to hold, such as `Space` and `Alt`, stay as they are.

**Help** also opens this guide and the release notes in the browser. About Sqribu, which is in the Sqribu menu on macOS, has the version,
to copy it when you report a problem.

**Mouse wheel.** All of these can be changed in Settings → Mouse, for example to the layer, its opacity, the tool, the ink, or the hue
of the left color. Two fingers on a trackpad pan as long as no key is held.

| Wheel with | Changes |
| --- | --- |
| Nothing | Zoom |
| `Shift` | Position, to the sides |
| `Cmd` | Size of the brush |
| `Shift+Cmd` | Frame |
| `Alt` / `Shift+Alt` | Left / right color |

**Dragging values.** Hold `Alt+Cmd` and drag sideways on the canvas to change the size of the brush. Settings → Dragging has all that the wheel
can change, for any of the keys, and another value for dragging up or down.

**Right mouse button.** Settings → Mouse chooses what dragging with it does on the canvas: painting with the right color, picking a
color, erasing, panning, selecting, also with a lasso, or moving the layer that is there. Tools with their own use for the button keep that,
except that panning works with all of them. A click opens a menu. To paint with single clicks too, turn off Edit → Right-Click Opens Menus.

---

# Keyboard and mouse

These are the shortcuts Sqribu starts with. On Windows and Linux, use `Ctrl` for `Cmd`. `Cmd+/` or `F1` shows them in the app, where you can change them.

### Tools

| Tool | Key | | Tool | Key |
| --- | --- | --- | --- | --- |
| Pencil | `B` | | Marquee | `M` |
| Spray | `Shift+B` | | Oval Marquee | `Shift+M` |
| Eraser | `E` | | Lasso | `Q` |
| Line | `L` | | Polygon Lasso | `Shift+Q` |
| Curve | `K` | | Magic Wand | `W` |
| Rectangle, filled | `U`, `U` | | Move | `V` |
| Ellipse, filled | `Shift+U`, `Shift+U` | | Slice | `S` |
| Isometric box | `O` | | | |
| Contour | `D` | | Text | `T` |
| Polygon | `Shift+D` | | Eyedropper | `I`, or hold `Alt` |
| Fill | `G` | | Zoom | `Z` |
| Gradient | `Shift+G` | | Hand | `H`, or hold `Space` |
| Blur, Jumble | `R`, `R` | | | |

### Drawing and color

| Action | Input |
| --- | --- |
| Paint with the left / right color | Left / right drag |
| Swap the colors | `X` |
| Line from the last point | `Shift`-click, with `Cmd` for even steps |
| Square, circle or even line | `Shift` while dragging |
| Shape from the middle / move it | `Cmd` / `Space` while dragging |
| Turn a shape / round its corners | `Alt` / `C` while dragging |
| Finish / give up a polygon or curve | `Enter` or double-click / `Escape` |
| Take back a corner of it | `Delete` or `Cmd+Z` |
| Replace the left with the right color | Right drag with the eraser |
| Brush size | `[` and `]`, or `Alt+Cmd` drag |
| Turn a square or line brush | `Alt+[` and `Alt+]` |
| New brush from the sprite | `Cmd+B` |
| Use a saved brush | `Alt+1` to `Alt+9` |
| Flip / turn your own brush, or tiles to place | `Shift+H`, `Shift+V` / `Shift+R` |
| Select several colors or tiles | `Shift`-click, `Cmd`-click or drag |
| Move / copy colors or tiles | Drag selected ones / with `Alt` |

### Editing and selecting

| Action | Input |
| --- | --- |
| Undo / redo | `Cmd+Z` / `Cmd+Shift+Z` or `Cmd+Y` |
| Cut, copy, paste | `Cmd+X`, `Cmd+C`, `Cmd+V` |
| Copy merged / paste as new sprite | `Cmd+Shift+C` / `Cmd+Shift+V` |
| Clear the selection, cels or frames | `Delete` |
| Select all / deselect | `Cmd+A` / `Cmd+D` |
| Reselect / invert the selection | `Cmd+Shift+D` / `Cmd+Shift+I` |
| Add to / subtract from the selection | `Shift` / `Alt` with those tools |
| Select the artwork of a layer | `Cmd+Alt`-click it, with `Shift` to add |
| Select a cell of the grid | Double-click with a marquee or lasso |
| Fill the selection | `F` |
| Move what is selected by 1 / 8 pixels | Arrow keys / `Shift` with arrow keys |
| Copy what is selected | `Cmd` and drag it |
| Move only the edges of the selection | Drag the dashes around it |
| Scale | Drag a handle (`Shift`: proportions, `Alt`: middle) |
| Turn | Drag outside a corner (`Shift`: even angles) |
| Skew | Drag along a side, just outside its handle |
| Flip the selection, layer or tile to place | `Shift+H` / `Shift+V` |

### Sprite and effects

| Action | Input |
| --- | --- |
| Sprite properties | `Cmd+P` |
| Resize the sprite / the canvas | `Cmd+Alt+I` / `C` |
| New sprite from the selection | `Cmd+Alt+N` |
| Replace a color / invert colors | `Cmd+R` / `Cmd+I` |
| Hue and saturation / color curve | `Cmd+U` / `F10` |
| Outline / blur, sharpen and more | `Shift+O` / `F9` |

### Layer shortcuts

| Action | Input |
| --- | --- |
| New layer / tilemap layer | `Shift+N` / `Shift+T` |
| Layer above / below | `Up` / `Down` |
| Select several | `Shift`-click, `Cmd`-click |
| Move a layer | `V`, or `Cmd` and drag with any tool |
| Rename | `F2` or double-click |
| Properties | `Shift+F2` |
| Duplicate, or copy the selection to a new layer | `Cmd+J` |
| Cut the selection to a new layer | `Cmd+Shift+J` |
| Merge down, or merge selected layers | `Alt+E` |
| Group / ungroup | `Cmd+G` / `Cmd+Shift+G` |
| Clip to the layer below, or release | `Cmd+Alt+G` |
| Show or hide / lock | `Shift+X` / `Shift+L` |
| Show only this layer | `Alt+X`, or `Alt`-click its eye |
| Dim the other layers | `Shift+F7` |
| Delete | `Cmd+Delete` |

### Animation shortcuts

| Action | Input |
| --- | --- |
| Play or pause / play once | `Enter` / `Shift+Enter` |
| Play or pause the preview | `F7` |
| Previous / next frame | `Left` / `Right` |
| First / last frame | `Home` / `End` |
| Go to a frame by number or tag | `Alt+G` |
| New frame / new empty frame | `Alt+N` / `Alt+B` |
| Delete frame | `Alt+C` |
| Duplicate cel / as a linked one | `Alt+D` / `Alt+M` |
| Bring cel forward / send backward | `Alt+Up` / `Alt+Down` |
| New tag | `Alt+T` |
| Select several frames | `Shift`-click, `Cmd`-click, or drag over their numbers |
| Select several cels | Drag or `Shift`-click |
| Move / copy selected frames or cels | Drag them / with `Alt` |
| Loop the selected frames, or stop | `F2` |
| Onion skin | `F3` |

### View, files and app

| Action | Input |
| --- | --- |
| Zoom in / out / fit | `Cmd+Plus` / `Cmd+Minus` / `Cmd+0`, wheel or pinch |
| Pan | Trackpad scroll, middle drag, `Space` drag |
| Full screen | `F11`, or `Ctrl+Cmd+F` on macOS |
| Only the canvas / only the preview | `Cmd+F` / `F8` |
| Show or hide the timeline | `Cmd+T` |
| Grid / lines between pixels | `Cmd+'` / `Cmd+Shift+'` |
| Snap to the grid | `Shift+S` |
| New / open / open folder | `Cmd+N` / `Cmd+O` / `Cmd+Shift+O` |
| Save / save as | `Cmd+S` / `Cmd+Shift+S` |
| Export sprite sheet / frame / animation | `Cmd+E` / `Cmd+Shift+E` / `Cmd+Alt+E` |
| Repeat the last export | `Cmd+Shift+X` |
| Close tab / all tabs | `Cmd+W` or middle-click / `Cmd+Shift+W` |
| Reopen the closed tab | `Cmd+Shift+T` |
| Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Open a menu | Right-click, also `Ctrl`-click on macOS |
| Find and run any command | `Ctrl+Space` |
| Settings / all shortcuts | `Cmd+,` / `Cmd+/` or `F1` |

With the slice tool, `F2`, `Shift+F2`, `Cmd+J` and `Delete` are for the selected slices, and `Cmd+A` and `Cmd+D` select all or none.
The arrow keys move the selection only with the tools that select.

---

# Command line

```sh
sqribu hero.aseprite walk_01.png   # opens files, folders and palettes in the window
sqribu --batch …                   # does what the other options say, without a window
sqribu --help                      # all options
```

On macOS, the program is in the app: `Sqribu.app/Contents/MacOS/sqribu`.

### Recipes

```sh
# An animated GIF, and an animated PNG
sqribu -b walk.aseprite --save-as walk.gif --save-as walk.apng

# Every frame as an image, twice as large
sqribu -b walk.aseprite --scale 2 --save-as "large/{title}_{frame01}.png"

# A GIF for each tag, without the sketch
sqribu -b hero.aseprite --ignore-layer sketch --save-as "{title}-{tag}.gif"

# One packed sheet of two sprites, with data
sqribu -b --list-tags hero.aseprite foe.aseprite --trim --sheet-pack --sheet all.png --data all.json

# Another palette, dithered
sqribu -b hero.png --palette db32.gpl --dithering-algorithm ordered --color-mode indexed --save-as hero.aseprite

# A script with a parameter
sqribu -b hero.aseprite --script-param scale=2 --script export.lua
```

### Order matters

Options are followed in order: those for opening come before the files, those for saving behind them. For a sheet, what to take of a
file also has to come before it, except for the options about slices.

| Step | Options |
| --- | --- |
| Open | `--oneframe`, `--all-layers` |
| Choose | `--layer`, `--ignore-layer`, `--tag`, `--frame-range`, `--play-subtags`, `--slice`, `--split-layers`, `--split-tags`, `--split-slices` |
| Choose, for sheets | `--split-grid`, `--export-tileset` |
| Change | `--scale`, `--shrink-to`, `--palette`, `--color-mode`, `--dithering-algorithm`, `--dithering-matrix` |
| Save | `--save-as`, `--filename-format`, `--apply-clipping`, `--crop`, `--trim`, `--trim-sprite`, `--trim-by-grid`, `--ignore-empty`, `--overwrite` |
| Sheet | `--sheet`, `--data`, `--format`, `--sheet-type`, `--sheet-pack`, `--sheet-width`, `--sheet-height`, `--sheet-columns`, `--sheet-rows`, `--border-padding`, `--shape-padding`, `--inner-padding`, `--extrude`, `--merge-duplicates`, `--power-of-two-size`, `--tagname-format` |
| List | `--list-layers`, `--list-layer-hierarchy`, `--list-tags`, `--list-slices` |
| Script | `--script`, `--script-param`, `--shell` |
| Anything | `--batch`, `--preview`, `--verbose`, `--version`, `--help` |

### Details

- **Saving**: `--save-as` goes by the extension, and knows all formats that can be exported. Those without animation get an image for
  each frame, numbered from the number at the end of the name, or from 1. Folders are made as needed.
- **Patterns**: a name with marks such as `{title}` or `{frame}` is for all open files, and other names are for the last one.
  `{layer}`, `{group}`, `{tag}` and `{slice}` save each one in a file of its own, like the `--split` options.
- **Layers** in groups have paths such as `arm/hand`, and `arm/*` is all in a group. Hidden layers are left out unless they are named, or
  `--all-layers` comes before the file.
- **Images with numbers** are opened as one animation, unless `--oneframe` comes before them.
- **Changing**: `--scale` and `--shrink-to` resize all files that are open by then, `--color-mode` converts them, and `--palette` is for the last one. `--crop` and `--trim` cut off
  what is saved, but do not change the open sprite.
- **Clipped layers**: `--apply-clipping` cuts them in saved `.aseprite` files, for programs that would show them whole. Images never need it.
- **Lists** before the files print names, one in each line. For a sheet, they are in its data. Without `--data`, that is printed.
- **Scripts** run on the files before them, the last of which is `app.sprite`. What they change is there for the options after them.
  `--script-param name=value` before one is `app.params.name` in it. The exit code is what the script returns. `--shell` runs
  lines of Lua from the standard input, after everything else.
- **Replacing**: files that are there are replaced, but those that were opened only if you give exactly their name, or `--overwrite` before that.
- **Trying**: `--preview` says what would be opened, saved and replaced, but writes nothing. It refuses `--script` and
  `--shell`, as scripts can write files themselves.
- **Syntax**: options can start with one or two dashes, and have their value behind a space or a `=`. What comes after `--` is always a file.
- **Exit codes**: 0 if all went well, 1 if something failed, and 2 for options that make no sense. Errors go to the standard error.

---

# Scripting

Scripts in Lua work on the sprite and on Sqribu itself. The names and constants are the ones that many scripts for pixel art use
already, so those often run as they are.

```lua
local sprite = Sprite(16, 16)
local image = app.image
for x = 0, 15 do
  image:drawPixel(x, x, Color{ h=x * 20, s=1, v=1 })
end
sprite:saveAs("rainbow.png")
```

Every change can be undone. All pixels that a script draws in a row are one step, and so is everything in `app.transaction`.

## Running scripts

| Way | Where |
| --- | --- |
| Your scripts | File → Scripts has all `.lua` files of the scripts folder, and folders in it become menus. Names that start with a dot are left out |
| Add one | Open Scripts Folder shows where that is. New files are found when you come back to the window, or with Rescan Scripts Folder |
| Any other file | Run Script File, and Run Last Script to run it again with what has changed |
| By name or key | Run Command (`Ctrl+Space`), or a shortcut from "All commands" in Help → Keyboard Shortcuts |
| One line | `@` in Run Command, or the field of the console |
| Without a window | [`sqribu -b --script`](#command-line) |

**The console** (File → Scripts → Console) shows what scripts print and what goes wrong, with the line of the error, and opens by
itself then. The arrow keys bring back earlier lines.

**The debugger** (File → Scripts → Debugger) goes through scripts line by line. While it is on, scripts stop at their first line, at
breakpoints, which are set beside a line, and at errors that they don't catch. Continue, Step Into, Step Over, Step Out and Stop go on from
there, and Pause stops one that is running. The window shows the functions that have called each other with their variables, and its field runs Lua at
that place, such as `count = 0`. Other scripts wait meanwhile. Breakpoints stay until Sqribu is closed. Within functions that something like
`table.sort` calls, scripts can't stop, and the console says so.

## Permissions

**Scripts ask before they reach outside of the app.** Before one reads or writes a file, runs a program, uses code from another file, opens a
connection, or reads or changes the clipboard, you see which script it is and the full path, command or address, with links followed.
Allow it once, always let this script do that, or trust it with everything; or stop it, which it can't get around.

- The answers are kept for the script's file with just what is in it. When it changes, or code that it uses, it asks again. Scripts
  without a file ask every time.
- Settings → General can take all of them back.
- Commands ask in the same way when a script gives them the file, but not when you choose it in their dialog.
- Each script file has its own global variables, so that no script can change what another one uses.

> [!WARNING]
> Without a window nobody is asked: a script on the command line can do everything that you can.

## API overview

### Sprites and what is in them

| Object | What it does |
| --- | --- |
| `app.sprite`, `app.layer`, `app.frame`, `app.cel`, `app.image`, `app.tag` | The active ones, which can be set to others. `app.tag` is the innermost tag at the active frame |
| `app.fgColor`, `app.bgColor`, `app.fgTile` | What is drawn with |
| `app.sprites`, `app.open("hero.png")`, `Sprite(32, 32)` | All open sprites, one from a file, a new one. They can be resized, cropped, flattened, saved and closed |
| `sprite.layers`, `sprite.frames`, `sprite.cels` | Can be added, moved, changed and deleted, with groups, tilemaps, blend modes and durations. `layer.clipped` is whether it only shows on the one below. A cel has a place, an opacity and an image, which may be smaller than the sprite |
| `Image`, `ImageSpec`, `ColorSpace` | Single pixels to read and set. Images can be drawn into each other, resized, flipped and saved |
| `Color`, `app.pixelColor` | Red, green and blue, hue and saturation, a gray or a palette entry, and one turned into the other. The second is for the plain numbers in images |
| `sprite.palettes`, `sprite:setPalette`, `sprite:loadPalette` | One for each frame where the palette changes. The functions exchange the first |
| `Palette(16)`, `Palette{ fromFile="sea.gpl" }`, `Palette{ fromResource="DB32" }` | A palette that no sprite has, with `getColor`, `setColor`, `resize` and `saveAs`. New sprites start with `app.defaultPalette` |
| `sprite.tags`, `sprite:newTag(1, 4)`, `sprite:deleteTag` | Deleting takes the tag or its name |
| `sprite.slices`, `sprite:newSlice(0, 0, 16, 16)`, `sprite:deleteSlice` | The same. Slices have the position of the first frame |
| `sprite.tilesets`, `newTileset`, `deleteTileset`, `newTile`, `deleteTile`, `tileset:tile(1)` | Tilesets, their tiles, and the picture of one. `sprite.gridBounds` is the grid, and `sprite.isometricGrid` is whether its cells are diamonds |
| `sprite.selection`, `Selection(0, 0, 8, 8)` | Both can `select`, `add`, `subtract` and `intersect` rectangles and each other |
| `app.range` | The layers, frames, cels, colors, tiles and slices that are selected, to read and to change |
| `color`, `data`, `properties` | On sprites, layers, cels, tags, slices, tilesets and tiles. `properties("me/my-script")` are those of an extension. Changing properties is only an undo step within `app.transaction` |

### Working with the app

**Commands** do what the menus do, with the names and parameters that scripts have for them:

```lua
app.command.SpriteSize{ ui=false, width=64, height=64 }
```

With `ui=true` the dialog opens with those settings, and the script goes on once it is closed. A command returns whether it could do
anything, and `app.command.Undo.enabled` says that before. Without a window nothing is asked: what needs a file name does nothing without one.

**Drawing** works as the tools do, with symmetry and the selection:

```lua
app.useTool{
  tool="line", color=Color(255, 0, 0), brush=Brush(3),
  points={ Point(0, 0), Point(9, 9) },
}
```

The ink, the opacity, the layer, the frame and more can be given too. The tools of the user stay as they are. Brushes are round, square,
lines or images, and `app.tool` and `app.brush` are what the user draws with.

**Events** run a function when something happens, whether you or a script did it. `off` ends that. A function never hears of what it does itself.

```lua
app.sprite.events:on("change", function(ev) print("changed") end)
app.events:on("sitechange", function(ev) print(app.frame.frameNumber) end)
```

There are events for other names and saved files, layers and new tiles, the active layer and frame, the two colors, the size of the window, and commands,
which `ev.stopPropagation()` stops before they run.

| More | What it does |
| --- | --- |
| `app.preferences` | The settings of the app, such as `.tool("pencil").brush.size`, `.document(app.sprite)`, `.document()` for all sprites, or `.color_bar.fg_color`. What the app has no setting for is kept until it ends |
| `app.editor` | `zoom`, `scroll`, and `spritePos`, the pixel under the pointer. `askPoint{ title="Center?", onclick=… }` has the user click a point |
| `app.window`, `app.theme`, `app.tip()` | The size of the window, the colors and a few sizes of the interface, and a text for a moment |
| `Timer{ interval=0.5, ontick=… }` | Calls a function again and again until `stop()` |
| `app.version`, `Version("1.3")`, `app.apiVersion`, `Uuid()` | Versions to compare, a number that goes up, and unique IDs |

### Files and connections

| Object | What it does |
| --- | --- |
| `io`, `os` | Those of Lua, without `os.exit` and `os.tmpname` |
| `require`, `dofile`, `loadfile` | Find other code beside the script. Native code can't be loaded |
| `app.fs`, `app.os` | Names of files, what is in a folder, making and removing folders, and what the app runs on |
| `app.clipboard` | `text`, `image`, and `content` for all of it, with palette and selection. `clear()` empties it. Without a window scripts have a clipboard of their own |
| `json.decode`, `json.encode` | Turn a text into something to look through and change, and back |
| `WebSocket{ url="ws://localhost:8000", onreceive=… }` | `connect`, `sendText`, `sendBinary`, `sendPing` and `close`. It connects again by itself. Encrypted ones (`wss://`) don't work |
| `debug.traceback()`, `debug.getinfo()` | Where a script is, such as `debug.getinfo(1, "S").source` for its file. The rest of `debug` is left out, as it would lead around the permissions |

### Dialogs

```lua
local dialog = Dialog("Glow")
dialog:slider{ id="size", label="Size", min=1, max=8, value=2 }
dialog:color{ id="color", label="Color", color=app.fgColor }
dialog:button{ id="ok", text="&OK", focus=true }
dialog:button{ text="Cancel" }
dialog:show()
if dialog.data.ok then print(dialog.data.size) end
```

There are labels, fields for text and numbers, sliders, lists, colors, shades, files, boxes to check, buttons, separators and tabs.
What is added in a row of the same kind shares a line.

- `show()` waits until the dialog is closed, and dialogs can open others on top of it.
- `show{ wait=false }` leaves it beside your work: go on drawing, move it by its title, resize it, and change to other sprites.
- `Enter` presses the button with `focus=true`, `Escape` closes the dialog that the script waits for, and a letter after `&` presses its button
  together with `Alt`. While you type in a field, no key is a shortcut.
- If a function of a dialog fails, that is said once.
- Without a window there are no dialogs, and `Dialog()` returns `nil`.

A `canvas` is drawn by the script itself, with rectangles, lines, curves, texts and pictures. It is only drawn when the script asks for that with
`repaint()`, and when its size or the colors of the interface change. It can follow the pointer, the wheel and the keyboard. Keys that it
does not keep for itself are shortcuts of the app as usual.

---

# Extensions

Extensions bring along scripts, palettes and more in one `.aseprite-extension` file, a zip file with a `package.json` in it. Drop one on the window,
open it like a sprite, or add it in File → Scripts → Extensions…, where they are listed with what is in them, and can be turned off and removed.

| Part | Where it goes |
| --- | --- |
| Palettes | Among the palette presets |
| Dithering patterns | In the dialog for converting to indexed color |
| Themes | In View → Theme. Only their colors are used, and changed a bit where texts could not be read otherwise |
| Shortcuts | Work until you give other ones to those commands. Those for certain moments only, and for the mouse, are left out |
| Scripts | Add commands to the menus, see below |
| File formats, languages | Can't be used yet. Languages are listed |

- **Updates**: another version takes the place of the one that is there, after a question that says which is newer. What the extension remembers
  and other files that you have put into its folder stay.
- **Safety**: a damaged file, or one that wants to put something outside of its own folder, is not installed and changes nothing. An
  extension asks for [permission](#permissions) like a script. All its scripts count as one, and it asks again when any of its code or files change.
  Nothing is asked while it ends, so what is not allowed by then is not done. If one fails, the others go on.
- **By hand**: they are in the `extensions` folder next to the app's settings. Folders with a `package.json` that you put there yourself work from the
  next start on.

## Writing an extension

A script has an `init(plugin)` that runs at the start of the app or when the extension is turned on, and an `exit(plugin)` for the end.

```lua
function init(plugin)
  plugin.preferences.count = plugin.preferences.count or 0
  plugin:newCommand{
    id="Glow", title="Glow", group="edit_fx",
    onenabled=function() return app.sprite ~= nil end,
    onclick=function() plugin.preferences.count = plugin.preferences.count + 1 end,
  }
end
```

- `plugin.name`, `.displayName`, `.version` and `.path` say what it is. What is in `plugin.preferences` is there again the next time.
- `onenabled` and `onchecked` say whether a command can be run and has a check mark. They are asked now and then, not whenever a menu
  opens, and one that takes too long is not asked again.
- `newMenuGroup`, `newMenuSeparator`, `deleteCommand` and `deleteMenuGroup` arrange the rest.
- The groups `file_scripts`, `file_export…`, `edit_fx`, `edit_transform`, `edit_insert`, `select_…`, `sprite_…`, `palette_…`, `layer_…`, `cel_…`,
  `frame_…`, `tag_…`, `slice_…`, `view_screen`, `view_extras` and `help_…` are at the end of the menus for that. Others are in File →
  Scripts → Extensions.
- All commands can be found with Run Command, and have shortcuts if the user gives them some.

---

# Sqribu in a browser

The web version has the same menus and works with your real files. They are not uploaded. The browser asks for a permission when you open a
folder or save for the first time.

| | Chrome, Edge and others based on Chromium | Firefox and Safari |
| --- | --- | --- |
| Files | Opens, saves, renames and deletes the real ones | Opens copies. Saving and exporting download the file |
| Folders | Yes. After a reload, the start page has a button to go on with the last one | No |

- **Storage**: settings, backups, extensions and scripts are kept by the browser for that address. Clearing the data of the site deletes them.
- **No trash**: deleted files can be brought back with Undo as long as the page and the folder are open.
- **No other programs**: File → Get a Copy, which shows the file in another tab or downloads it, takes the place of File → Open With.
- **Scripts**: File → Scripts → Choose Scripts Folder picks a folder with yours.
- **Large exports** are made while the page waits, so it does not react until they are done.

Browsers keep some shortcuts for themselves, so there are others. If you install the page as an app, the usual ones may work too.

| Action | In a browser |
| --- | --- |
| New sprite | `Alt+Shift+N` |
| Close tab / all tabs | `Alt+W` / `Alt+Shift+W` |
| Reopen the closed tab | `Alt+Shift+T` |
| Next / previous tab | `Alt+Page Down` / `Alt+Page Up` |
| Timeline | `Alt+L` |
| Quit | `Alt+Q` |

### Building the web version

```sh
rustup target add wasm32-unknown-unknown
cargo xtask web
python3 -m http.server --directory dist/web
```

The first time, this downloads the [WASI SDK](https://github.com/WebAssembly/wasi-sdk) to compile Lua, unless `WASI_SDK_PATH` says where there
is one. Any web server can hand out `dist/web/`. Browsers only let pages work with files on `https://` addresses and on `localhost`.

---

# Development

```sh
cargo run                # development build
cargo test --workspace   # all tests
```

**Releases** are made by [GitHub Actions](.github/workflows/release.yml). Change the version in [Cargo.toml](Cargo.toml), build once so that
`Cargo.lock` has it too, and push both to `main`. Once the app is built for all systems, the version is tagged and released.

| Path | What is there |
| --- | --- |
| [crates/sqb-core](crates/sqb-core) | The sprite model, undo history and file formats, without any user interface |
| [crates/sqb-app](crates/sqb-app) | The app, built on [egui](https://github.com/emilk/egui), with the command line and scripting. Colors, fonts and sizes are in [theme.rs](crates/sqb-app/src/theme.rs) |
| [crates/sqb-app/web](crates/sqb-app/web) | The web page around the app, in small JavaScript modules without a build of their own |
| [locales](locales) | All texts |
| [xtask](xtask) | Build tasks |

The interface tests in [ui.rs](crates/sqb-app/tests/ui.rs) drive the real interface without a window. To rename the app, change
[brand.rs](crates/sqb-core/src/brand.rs), the texts and this file.

### Texts and languages

Every text that the app shows is in [locales/en.json](locales/en.json), one key in each line and sorted. Keys say what a text is for:
`tools.fill` is the name of a tool and `tools.fill.hint` explains it, `.one` and `.many` are for counts, and `.title`, `.button` and `.menu` for the
parts of a dialog and what opens it. The code only has the keys:

```rust
t!("menus.file")                                   // a text
t!("cels.moved_in_front.many", count = count)      // with {count} filled in
const TITLE: &str = key!("console.title");         // for constants, shown with t!(TITLE)
```

`cargo test -p sqb-core text::` finds keys without a text, texts that nothing uses, and values that the text has no place for.

A translation is a copy of the file with the same keys and the same names in braces. The app only has English so far. Names in files,
settings and scripts are not in there, as they have to stay the same in every language.

# Credits

- **Font**: [Inter](https://rsms.me/inter/), under the [OFL](crates/sqb-app/assets/fonts/Inter-OFL.txt)
- **Icons**: [Phosphor](https://phosphoricons.com) (MIT)
- **Palette presets**: Joseph White (PICO-8), Richard "DawnBringer" Fhager, ENDESGA Studios, Adigun Polack, Arne Niklas Jansson, Zughy, and
  Ethan Schoonover (Solarized, MIT)
- **X11 colors and their names**: X.Org (MIT)
