# Sprite

A modern pixel-art editor for Windows, macOS, Linux and browsers, written in Rust.

Early days: several sprites in tabs, an interface you can rearrange, layers with groups and blend modes, tilemaps, animation frames with
tags and playback, slices, RGB, grayscale and indexed color, pencil, spray, eraser, fill,
lines, curves, rectangles, ellipses, contours, polygons, gradients, blur, jumble, text, symmetry, tiled mode, eyedropper, marquees, lassos, magic wand and undo/redo.

## Files

Sprites are saved as `.aseprite`, so they open in Aseprite too. PNG, BMP, TGA
and QOI files can be opened, and saved as long as they have one layer and one frame.
GIF, JPEG, WebP, ICO, PCX, FLI, FLC and PSD files can only be opened, so saving asks for a new file.
Animated GIF, WebP, FLI and FLC files keep their frames and durations. All pictures of an ICO file
become frames, the largest first. Photoshop files, PSD and the larger PSB, open with their
layers, groups, opacity, blend modes, hidden layers and slices, in RGB, grayscale or with a
palette. Masks are applied. If there is something else in them, such as layer effects or
adjustment layers, Sprite says what is missing. CMYK and Lab files can't be opened.
Any frame can be exported
as an image, and all of them as a sprite sheet or an animated GIF, WebP or FLC.

Images with a palette, such as indexed PNG files, open as indexed sprites. Indexed sprites
are saved with their palette as PNG, or as BMP and TGA. BMP can't have transparent
pixels then, and QOI has no palette, so saving asks for another file in those cases. PNG files
with nothing but grays open as grayscale sprites, and those are saved the same way.

Files using features Sprite does not have yet (tilemaps off the tile grid, animation in PNG files, and so on) open as a copy, which protects the original.
Artwork very far outside of the canvas is kept, as long as that does not take too much memory.

Sprites keep their color profile, which says what the numbers of the colors stand for: none,
sRGB, or a profile from the file, which stays as it is. It is read from `.aseprite`, PNG, JPEG,
WebP, PSD and QOI files, and written to `.aseprite`, PNG, JPEG and WebP files. GIF and all others
have no room for one, so the colors are converted to sRGB for them. Copying artwork between
sprites with different profiles converts it too.

Images with numbers in their names, such as `walk_01.png` and `walk_02.png`, can be opened as
one animation. When you open one of them, Sprite asks, and you can also open just that one.
They can have different sizes, and any format that opens will do. Indexed ones keep their palettes.

Files can also be dropped on the window, several at once: sprites and images open in tabs,
folders in the Files section, and a palette gives its colors to the sprite you see.

While nothing is open, a start page has buttons for a new sprite, a file or a folder, and the
last files and folders, with small pictures of the files. After a crash it also has the
unsaved work that you put off. The check box at its bottom turns it off
once you open something, and Settings → General right away or on again. Without it there is an
empty sprite to draw on.

File → Open Recent has the last files and folders. File → Reopen Closed Tab (Cmd Shift T)
brings back the tab closed last, with its undo history, and then those before it.

File → Open With opens the file of the sprite in another program: the one that the system has
for it, or another of your choice. On macOS the menu lists the apps that can open it. The same
is in the right-click menus of tabs and of files in the Files section. The other program gets
what was last saved.

When another program changes the file of an open sprite, Sprite asks whether to reload it
once you return to the window or go to its tab, and before saving over such changes.
Reloading is an undo step, so nothing that was drawn is lost.

Sprites with unsaved changes are backed up every two minutes. After a crash, the next start
offers to open or discard them, and those you put off are under File → Recover Unsaved Work.
Your own files stay as they are until you save. Backups are Aseprite files, so they have
everything in the sprite, but not the steps to undo, what was selected, or the colors that
Remap Artwork goes by. They are deleted once you save or close a sprite. Settings → Files has how
often they are made, and turns them off.

## Working with it

- **Tabs**: every sprite opens in its own tab, with its own undo history. Drag
  tabs to reorder them; the middle mouse button closes them. A dot marks unsaved
  changes.
- **New sprites** (Cmd N) are RGB, grayscale or indexed, and transparent or with a background in white,
  black or the color you draw with. Sprite suggests what you took the last time. The dialog
  shows the canvas as it will be, with a slime of 16 pixels on it to see how large that is.
- **Folders**: File → Open Folder (Cmd Shift O) lists the sprites, images and palettes
  of a project in the Files section, with small pictures. Any folder will do, and nothing
  is added to it. Click a sprite to look at it, or a palette to use its colors in the open
  sprite. A sprite you only look at has its name in italics, and the next one takes its
  place. It stays once you change it, double-click it or its tab, or drag the tab.
  Right-click for new sprites and folders, to rename, or to move something to the trash;
  open tabs follow. The filter also finds what is in closed folders, and
  the button at the end of that row closes all folders at once. The menu of a folder opens
  or closes it with everything in it, and Folder Color gives it a color, which goes for
  everything inside that has none of its own. The folder and its
  tabs come back in the next run. Changes made by other programs show up in the list when
  you return to the window. Going to a tab opens the folders around its file and scrolls
  to it.
- **Several files**: Cmd-click files and folders to select more than one, or Shift-click for
  all in between. Right-click them to open, copy, duplicate, rename or discard them together,
  or to put them into a new folder. Renaming gives them numbers: "tree" makes tree_1 and
  tree_2, each with its own extension. Drag them to a folder to move them. That asks first,
  until you choose not to be asked; the menu of the open folder, at the top of the list, turns
  it back on. Drag them to the tabs to open them there. While the selection is blue, Cmd C, Cmd V, Cmd A, F2, Delete and Cmd Z are for the
  files instead of the sprite. Nothing is ever replaced, and all of it can be undone until the
  folder is closed. On Windows and Linux, discarded files have to be put back from the trash
  by hand.
- **Where things are**: the tools are at the bottom of the canvas, and the
  settings of the current one in the bar above the canvas and the sections. The
  palette is on the left, with the color chosen from it, or the tiles, below. What the
  sprite consists of is on the right (layers or slices, and the preview). Time runs below the canvas. The line at the bottom has the
  size, the frame, and buttons for the zoom. It also tells what is under the pointer: the
  position, the color or the tile, and the names of slices. While something is dragged it
  measures it, like how far artwork has moved, or the length and the angle of a line.
- **Long work**: exports that take long and large files that are opened go on in the
  background. The line at the bottom shows how far they are, with a button to stop them;
  what comes after waits its turn. Exported and saved files only take the place of the old
  ones once they are complete. Of a series, the images that were done stay. Quitting waits
  until all is done, unless you stop it.
- **Sections**: drag a section by its title. The highlight shows where it will
  go: the middle of another section or its titles to stack them as tabs, near an
  edge to put it next to that one, or the edge of the window to span all of it.
  Escape cancels. Drag the gutters to resize. The ⋮ menu has a
  small map of the window to choose a place on, arrows to reorder tabs, and a
  button to hide the section; the View menu brings it back, and File → Undo History the
  History section. The layout is
  remembered. View → Layouts keeps others under a name to switch between, turns the left and
  right side around, and has Reset Layout for the original one.
- **Settings**: on macOS they are in the menu with the name of the app, elsewhere in the File
  menu, and Cmd , opens them anywhere. There is a page for each subject and a field that finds
  settings by name; Enter goes to the first one. Changes show right away and are kept. What
  belongs to a tool is in its bar instead. The last page goes back to how things were at first:
  all settings, the tools, shortcuts, the layout, recent files, saved brushes and palettes, or
  extensions, whichever you choose. Among what is found nowhere else:
  - how long the pointer has to stay for a tip, and the folder that all of this is kept in,
  - how many recent files and folders there are, up to 50, or none,
  - whether images with numbers open as an animation, on their own, or after a question,
  - whether exports ask before they replace files,
  - whether the wheel and the keys zoom around the pointer or the middle of the canvas,
  - whether picking a color puts a custom brush away,
  - whether deleting also deselects, and whether a double click selects a cell of the grid,
  - whether the timeline shows up for animations,
  - the colors of guides and of new slices.
- **Interface font**: Settings → General has all installed fonts for the interface, and a size for
  the letters alone, from 90% to 120%. Fonts are made as large as the usual one looks, so that
  everything still fits. If a font is gone, damaged or without the usual letters, the
  built-in one is used. Reset Font goes back to that.
- **Interface size**: Settings → General makes everything smaller or larger, from 75% to 300%,
  as far as the screen has room for it. Dialogs that are too high for the window scroll.
- **Menus**: on macOS they are those of the system, at the top of the screen.
  Everywhere, right-click layers, frames, tags, slices, tiles, colors, tabs or the
  canvas for what can be done with them. On the canvas, dragging with the right
  button still paints with the right color. To do that with single clicks too,
  turn off Edit → Right-Click Opens Menus.
- **Right mouse button**: Settings → Mouse chooses what dragging with it does on the
  canvas: painting with the right color, picking a color, erasing, panning, selecting, also
  with a lasso, or moving the layer that is there. The tool is the same as before afterwards.
  Selection tools, the eraser and others with their own use for the button keep that,
  except that panning works with all of them.
- **Light mode**: View → Light Mode switches between dark and light. The choice
  is remembered. With an extension that has themes, there is View → Theme instead.
- **Groups**: Cmd G puts the active layer into a new group. Drag layers in and
  out; moving sideways while dragging chooses the group where there is a choice.
- **Several layers**: Shift-click or Cmd-click layers to select more than one. They
  move, copy, group, merge, hide, lock and delete together, and share changes to
  opacity and blend mode. The move tool and effects also act on all of them, unless
  other layers are in between.
- **Merging**: Alt E merges a layer with the one below, or all selected layers, or
  what is in a group. The result keeps the blend mode of the lowest one. Flattening,
  in the Layer menu, makes one layer out of everything; hidden layers can stay as they
  are. Cmd J copies what is selected to a new layer, and Cmd Shift J cuts it out.
- **One layer at a time**: Alt-click an eye, or press Alt X, to hide all other layers.
  The same again shows those that were visible before. Or press Shift F7 to dim the
  others instead: the flashlight above the layers does the same, and the arrow next to it
  has how faint they are. That is only on the canvas, never in the preview or in files.
- **Layer properties** (Shift F2) are a color, which marks the layer in the list and the
  timeline, a text, which shows when you point at the layer, and custom properties:
  named values for games and scripts that read the file. Layers without a color show that
  of their group. With several layers selected, only what you change goes to all of them.
- **Cels, tags and slices** can have a color, a text and custom properties as well: "Cel
  Properties…" and "Slice Properties…" are in their right-click menus, and for tags it is all
  in the dialog that a click on one opens. Linked cels share theirs. The data of exported
  sprite sheets has all of that, too.
- **Properties of extensions** that other programs have put into an `.aseprite` file are kept.
  They stay with their layer, cel, tag, slice, tileset, tile or sprite, also in copies, and
  are in the data of sprite sheets, but there is nothing here to change them.
- **Tilesets and tiles** can have them as well, for example to tell a game which tiles are
  solid. "Tile Properties…" is for all selected tiles, and in the right-click menu of the
  Tileset section. "Tileset Properties…" is in the menu of that section.
- **Sprite properties** (Cmd P) has the size and color mode, and a color, a text and custom
  properties for the sprite as a whole. In an indexed sprite, it is also where to choose the
  palette entry that means transparent. The artwork keeps its look: what was drawn with that
  entry goes to another one. Pixels can be double-wide or double-high, as on old computers,
  or have any other ratio of width and height. For a new sprite, that is under "Pixel shape".
  The canvas and all previews show them that way; exported images have square ones.
- **Color profiles**: Sprite Properties (Cmd P) shows what the numbers of the colors stand for:
  nothing in particular, sRGB, Display P3, Adobe RGB, ProPhoto RGB, or any profile from an
  `.icc` or `.icm` file. "Assign" keeps the numbers, so the colors may look different, and
  "Convert" changes them so that all layers, tiles, references and palettes look the same.
  The canvas, the palette, the color picker and all previews show colors the way their profile
  says. Settings → Colors has the profile for new sprites and what to do with files that
  have one or none: keep it, convert, assign, go without, or ask. It also has the profile of the
  window. That is sRGB unless you choose that of your screen, as Sprite can't find it out itself.
- **Layer IDs**: "Unique Layer IDs" in the Sprite menu gives every layer an ID that stays
  the same when it is renamed or moved, for programs that read the file. The layer
  properties show it. Copies of layers get their own.
- **Background**: "Convert to Background" in the Layer menu turns a layer into one
  without holes, below all others. Whatever is erased, moved away or added to the canvas
  gets the right color there. It cannot be moved or blended, until it is converted back.
  In indexed files, it can have the entry that means transparent on other layers as a color.
- **References**: "New Reference Layer…" adds a picture (any file that opens) to go by while
  drawing, on all frames. It keeps its own resolution and is not part of the artwork, so
  it is not exported. With the move tool, drag it to move it and its corners to scale it.
- **Tilemaps**: a tilemap layer is drawn on in two ways. "Pixels" changes the
  tiles themselves. The arrow next to it, or "Tileset" in the Layer menu, has what that
  means: "Edit and Add Tiles" changes them everywhere they are used, and makes new ones on
  empty cells. "Only Edit Tiles" leaves those empty. "Automatic Tiles" changes only the
  place that you draw on, and adds and removes tiles as needed. "Always Add Tiles" does so
  too, but never changes or removes one. "Tiles" places tiles from the list; the right
  mouse button clears them. "Convert to Tilemap…" in the Layer menu cuts a layer you have
  drawn into tiles, on all frames, with a new tileset or one you already have. "Convert to
  Normal Layer" does the opposite.
- **Tilesets**: "Tileset Properties…" has the name of the tileset and the number of its
  first tile. A tileset can also reuse its tiles flipped, so that drawing and converting
  add none that are only the mirror image of another one. Several layers can share a
  tileset. "Duplicate Tileset for This Layer" gives one of them its own. "Tilesets…" in the
  Sprite menu lists all of them, to change, copy and delete. When a tileset is deleted, its
  layers become normal ones that look the same.
- **Tilesets from other files**: a tileset in an `.aseprite` file can be a link to one in
  another file. The link is kept, and the tileset properties show it. The other file is never
  opened, so its tiles look empty, which a message says. Drawing on them saves them in the
  file as well.
- **Tiles** in the Tileset section are selected like the colors of the palette: by dragging
  over them, or with Cmd or Shift when clicking. Cmd X, C and V work with them, also between
  tilesets and sprites, and Delete removes them. A picture from elsewhere is cut into tiles.
  "Select Unused Tiles" in the menu of the section finds those that no tilemap has.
  Drag selected tiles to put them somewhere else, or with Alt to copy them. The artwork
  looks the same after that. View → Show on Canvas → Tile Numbers has the tiles of the
  active layer say which ones they are, and how they are flipped: X, Y or D for diagonally.
- **Drawing**: Shift-click with the pencil or eraser draws a line from where the
  last stroke ended; with Cmd too it has even steps. Three buttons in the bar above say
  how strokes go on: connected, pixel-perfect, which leaves out the corners of steps, or
  as dots, with gaps where the pointer is fast. Brushes are square, round
  or a thin line, up to 64 pixels wide. Lines and squares can be turned by an angle.
- **Brush preview**: before you click, the canvas shows what a click would do, with the ink,
  the symmetry and everything else that matters. Settings → Cursor chooses between
  that, only the edges of the brush, both, or nothing. With only the result, tools that take
  something away still have edges.
- **Crosshair**: on the same page, the pointer for drawing can be the crosshair of the system,
  a small or a large one, or one made of pixels as large as those of the sprite. It and
  the edges of the brush are black and white, or have a color of your choice.
- **Symmetry**: the butterfly at the bottom right, or the View menu, mirrors
  everything you draw, erase and fill: left and right, top and bottom, and at both
  diagonals. Drag the lines by their round handles, or type in where they meet. A
  straight line together with a diagonal gives all four. Placed tiles are turned
  over to match. The symmetry is not saved with the sprite.
- **Filling**: the bar above has how different colors may be, and whether to fill
  only what is connected. Behind the button next to that: going through corners,
  and looking at all visible layers, for coloring below or above line art. Filling
  stays inside the selection.
- **Run a command**: Ctrl Space, or Help → Run Command, finds any command by a part of its
  name or of the menu it is in, also what only has a shortcut or is in a context menu. The arrow keys and Enter
  choose. macOS may use Ctrl Space for changing the keyboard layout.
- **Formulas**: type something like `12*(3+4)` there to see the result, and press Enter to
  copy it. There are `+ - * / % ^`, `pi`, `e`, and functions such as `sqrt`, `round`, `min`, `max`
  and `sin`, in radians. A `=` in front makes sure that it is taken for a formula. The number
  fields of dialogs, and those for the place and size of what is selected, take formulas too.
- **Your own shortcuts**: Help → Keyboard Shortcuts lists them all. Click a command there to
  add keys to it, or to remove some. If another command has them, it says so and asks
  first. "All commands" also lists those without a shortcut, and the search finds keys as
  well as names. Changed commands have a dot, and can be reset one by one or together.
  Import and Export use a text file with a line such as `Undo = Cmd+Z` for each command,
  where Cmd is Ctrl on Windows and Linux. Lines that make no sense are left out and shown.
  Keys to hold, such as Space and Alt, stay as they are.
- **Mouse wheel**: it zooms the canvas, pans to the sides with Shift, and changes the size of
  the brush with Cmd, the frame with Shift Cmd, and the left or right color with Alt or
  Shift Alt. Settings → Mouse has other things for each of these, such as the layer,
  its opacity, the angle of the brush, the tool, the ink and how strong it is, or the
  hue, saturation, brightness and opacity of the left color. Two fingers on a trackpad pan
  as long as no key is held.
- **Change values by dragging**: hold Alt and Cmd and drag sideways on the canvas to change
  the size of the brush. It shows the new size, and the brush where the drag began.
  Settings → Dragging has all that the wheel can change, for any of the keys, and another
  value for dragging up or down.
- **Undo history**: the clock next to the undo buttons, or File → Undo History, shows the
  steps by name. Click one to go back or forward to it; those that are undone stay in
  the list until something else is changed. A disk marks what the file has. All steps are kept,
  unless Settings → Undo limits the memory they take; then the oldest ones go first.
- **Undo history with branches**: with "Keep steps that were undone" in Settings → Undo, they
  also stay when something new is done, so every state that there was can be reached again.
  The undo history lists them in the order they were made. The line at the left has the steps
  that led to what there is now, and those that Redo leads to in gray. Other branches leave it
  where they were made. Click any step to go there; what differs is undone and redone on the way.
  Redo takes the way that was used last. If there is a limit for the memory, steps on other
  branches go first, from the end of the branch that was not used for longest. Turning the
  setting off removes nothing until the next change.
- **Choosing colors**: the button at the bottom of the Color section switches between a
  square, a spectrum, two wheels and sliders. The square has all tints, shades and tones of
  a hue; the hues below it can be as pale and dark as the color. The spectrum has all hues
  from light to dark. The wheel for normal maps has a color for each direction that a surface
  can face, if wanted in steps. The sliders are for RGB, HSV, HSL or gray, with numbers to
  type. The other wheel can be that of light or of paint, where red is across from green, and
  can have steps. It also shows colors that go together, such as complementary or triadic
  ones, as swatches. Click them like those of the palette; they stay as they are until you
  choose another color. All of this is remembered.
- **Picking colors**: with the eyedropper, the bar above has what a click takes: the
  color with or without its opacity, only the opacity, a gray as light as the color, or the
  closest color in the palette. The rest stays as it was. Next to it is where to look: at all
  visible layers together, at the current layer as it is without the others, or at the
  topmost reference. Both go for Alt with other tools and for the menu of the canvas, too.
- **Gradients** (Shift G): drag from where the left color should be to where the
  right one should be; with the right button it is the other way around. They are
  linear, or radial within an ellipse; Shift gives even angles and circles. They
  cover what the paint bucket would fill. Dithering mixes just the two colors in a
  pattern. In an indexed sprite, the colors in between are the closest ones in the
  palette.
- **Tiled mode**: the dots at the bottom right, or the View menu, repeat the sprite
  left and right, up and down, or both, for seamless patterns. Draw on any
  repetition; what goes over an edge comes in at the opposite one.
- **Grid**: Cmd ' shows lines between cells of any size. The button at the bottom right has
  their size, where they start, their color, and the same for the lines between pixels, or
  takes the size from the selection. The size is saved with the sprite; tilemap layers go
  by their tiles instead. Shift S snaps to the grid: rectangles, ellipses, marquees and
  slices cover whole cells, lines go from crossing to crossing, brushes have their corner
  on one, and what is moved snaps into place. Spray, fills and the lasso stay free. Double-click with a marquee or
  the lasso to select a cell. While the grid shows, the paint bucket and gradients can stop
  at it, and the Sprite menu trims the canvas to whole cells.
- **Edges**: View → Show on Canvas has a line around the artwork of the current layer, for
  seeing how far it goes, also past the canvas. The moving line around what is selected can
  be hidden there, if it is in the way. It comes back while you select something.
- **Guides**: while you move artwork, what is selected or a slice, lines tell how many pixels it
  is from the edges of the canvas, and show what it lines up with: the edges or the
  middle of other layers, slices or the canvas. Hold Cmd and point at another layer for the
  distances between that and the active one. View → Show on Canvas → Guides While Moving turns
  them off.
- **Finding layers**: turn on View → Show on Canvas → Flash Selected Layer to have the artwork of a
  layer flash whenever you go to it, in a list, with the keys or by clicking on it.
- **Zooming out** mixes the pixels that no longer fit on the screen, so that thin lines get
  fainter instead of vanishing. To leave some of them out instead, turn off View → Show on
  Canvas → Smooth When Zoomed Out.
- **Scrolling**: when the sprite is larger than what can be seen of it, there are scroll bars
  at the edges of the canvas. Draw, select or move something past an edge and the view
  comes along. Settings → Canvas turns either of them off.
- **Zoom and hand** are tools as well (Z and H). Click with the first one to zoom in, with Alt
  or the right button to zoom out, or drag to the sides to go through the levels around
  that place. Drag with the hand to move the view; Space does that with any tool.
- **Screenshots**: File → Screenshot takes a picture of the whole window, without the menu.
  It can be saved as PNG, copied, or opened as a new sprite.
- **Full screen** and showing **only the canvas** are in View → Full Screen. The second hides
  all sections, bars and tools, and the shortcuts still work. Escape or Cmd F brings
  everything back.
- **Second view**: View → Show on Canvas has two entries for a second view of the same
  sprite, beside the first one or below it. Each has its own position and zoom, so you can
  draw on a detail and see all of it. Everything works in both, and what you do in one shows in
  the other. The blue line on top marks the one that the zoom buttons are about. Drag the
  line between them, or double-click it for equal halves. Choose the entry again to close it.
- **Several views**: Duplicate View, in the same place and in the menu of a tab, opens another
  tab for the same sprite, with the same zoom at first. Each goes on with its own zoom, position
  and frame. Drag such a tab to an edge of the canvas to see it next to the one before.
  Closing one leaves the sprite open and asks nothing, until it is the last. If the tabs of
  a folder are kept for the next time, so are the views of its saved sprites.
- **Only the preview**: F8 fills the window with the sprite and nothing else, or the screen
  together with full screen. Enter plays it, the arrow keys go through the frames, and it
  zooms and pans like the canvas. A click or Escape goes back.
- **Checkerboard**: View → Show on Canvas → Checkerboard sets the size and the two colors of
  what shows behind holes, for the canvas and for the preview. Dark and light mode have
  their own colors. The size stays the same, or zooms with the sprite.
- **Numbers of frames** start at 1, or at 0 or any other number if you set that in the
  timeline: the gear button has its settings.
- **Cels**: below the frames, the timeline shows what each layer has on them. A
  dot is artwork, a small ring is empty. Click one to go there; drag or Shift-click
  to select several, and right-click for what can be done with them.
  They can also show the artwork itself, in any size, and the one you point at can be
  enlarged: the gear button in the timeline has both, and whether empty space around the
  artwork shows.
- **Linked cels** are the same artwork on several frames, so drawing on one changes
  all of them. A bar in the timeline connects them. Link the selected ones, or
  duplicate a cel as a linked one with Alt M. The link button next to the name of a
  layer links its new frames right away.
- **Cel opacity** is below the opacity of the layer, and both apply together. It
  changes all selected cels, and those linked to them.
- **Moving cels**: drag selected cels to other frames or layers, over what is
  there; hold Alt to copy them. Several can be grabbed anywhere, a single one by its
  outline. Escape cancels. Frames are added if you go past the last one. Links stay.
  Between plain layers and tilemaps, pixels are cut into tiles and the other way
  around.
- **Cel order**: Alt Up brings a cel further in front of the other layers, and Alt
  Down sends it back, on just that frame. A number in the timeline tells how far.
- **Onion skin** (F3) shows the frames around the current one, the earlier ones
  in red and the later ones in blue. The arrow next to its button in the timeline
  has the settings, such as how many frames there are and how fast they fade from one to
  the next. At the ends of a tag that loops, it shows the frames at the other end, unless
  the tag plays back and forth.
- **Shapes**: drag with the line, rectangle or ellipse tool. Rectangles and
  ellipses also come filled, each next to its outlined tool. Hold Shift for squares,
  circles, and lines with even steps. More keys work once you have started to drag: Cmd
  draws from the middle, Space moves the shape, and Alt turns rectangles and ellipses,
  with Shift by angles that suit pixels. Rectangles can have round corners: set how round
  in the bar above, or hold C while dragging.
- **Replacing a color by hand**: drag with the right button of the eraser. It turns the
  left color into the right one and leaves all others alone.
- **Tools** that are alike share a button in the bar below the canvas, marked with a
  small corner. Click it for the others, or press it and let go on one of them.
- **Inks** decide what drawing does to the pixels that are there. The button is in the
  bar above, and all tools but the eraser share its settings. The simple one blends
  see-through colors with what is below. Alpha compositing also has an opacity. Copying
  replaces the pixels, and lock alpha leaves what is transparent alone. Shading moves
  colors one step along the palette, or a list of your own: to the left with the left
  color, to the right with the right one. A stroke does all of that only once, even
  where it crosses itself.
- **Your own brushes**: Edit → New Brush (Cmd B) makes one of what is selected. With
  nothing selected, drag over a part of the active layer, with the right button to cut
  it out. It draws with its own colors, or with those of the mouse buttons; the right
  button always draws its shape in the right color. The brush button in the bar above
  flips and turns it, and says whether dragging leaves the whole picture everywhere or
  repeats it as a pattern. Filled shapes and the paint bucket repeat it too.
- **Saved brushes**: the same button has places for brushes. Click a free one to keep
  the current brush, and choose what it brings back: its size, colors, ink and so on.
  New brushes are kept there right away. Alt 1 to 9 bring them back, also in the next
  run.
- **Stabilizer**: the wave in the bar of the pencil, the eraser and the contour tool
  evens out a shaky hand. The line is pulled along behind the pointer, further behind
  the stronger it is. It catches up when you hold still, and when you let go.
- **Speed**: the gauge in the bar of the pencil, the eraser, blur and jumble has the brush change
  with how fast the pointer moves: its size, its angle, and its color, from that of the
  other button to that of the one you draw with, smoothly or as a pattern of both. Set
  what the brush is like when slow, and which speeds count as slow and as fast. This is
  for plain brushes, not for your own ones or for placing tiles.
- **Curves**: drag a line, then click twice to say what its start and its end bend
  towards. Enter finishes earlier.
- **Free shapes**: draw around one with the contour tool, or click its corners with
  the polygon tool, then the first one again.
- **Spraying**: hold the button for more. The bar has the size of the drops, how far
  they spread, and how many there are.
- **Blurring**: go over hard edges with the blur tool to soften them. Every stroke mixes
  each pixel with those around it once, as much as the strength in the bar says. In
  indexed sprites, the result is the closest color of the palette.
- **Jumbling**: go over pixels with the jumble tool to mix them up, for rough edges and
  textures. They are dragged along a little too. No new colors come up. With less
  strength, fewer of them move.
- **Text**: click with the text tool and type. Choose one of the fonts on your computer, or
  the built-in one, with a size, bold (Cmd B), italic (Cmd I) and smooth edges. Letters are
  filled with the left color, outlined with it, or both, with the outline in the right color.
  All of it can be changed until you finish with Enter or a click next to the text;
  Shift-Enter starts a line and Esc cancels. Drag the text by its edge to move it. It is
  made of pixels on the layer after that, and one undo takes it back.
- **Insert text**: Edit → Paste Special → Insert Text has the same fonts and settings in a
  dialog, with colors of its own and a preview. The text floats in the middle of the view
  afterwards, selected, so that you can move, scale and turn it like something pasted. It
  uses the colors of indexed and grayscale sprites, and becomes part of the tiles on a tilemap.
- **Selecting**: drag with the rectangular or oval marquee, draw around
  something with the lasso, or click a color with the magic wand. With the polygon
  lasso, click corners one after the other, then the first one again, or press Enter.
  Everything you draw then stays inside; Cmd D or a click next to it ends that.
  Shift adds, Alt subtracts, both together keep what overlaps. Drag inside the
  selection to move it. What it covers on the way comes back until you change
  something else. When placing tiles, all of this works with whole tiles.
- **Moving only the selection**: drag the dashes around it, and the artwork stays where it
  is. The settings of these tools turn that off, or have the arrow keys and dragging
  inside of the selection do the same.
- **Changing a selection**: Edit → Modify Selection expands or contracts it, or selects only
  its border, with round or square corners. It also saves it to a `.msk` file and loads
  one, for example into another sprite. The Edit menu also selects again what was selected
  last.
- **Selecting by color or layer**: Edit → Select Color Range selects all pixels close to a
  color, on the active layer or in everything visible. Click the canvas to pick the color,
  and see what would be selected while you change the tolerance. It can replace the
  selection, add to it, take away from it, or keep what overlaps. Cmd Alt-click a layer to
  select its artwork, with Shift to add it to the selection.
- **Filling and stroking**: F fills what is selected with the left color, and Edit →
  Stroke Selection draws a line along the inside of its edge.
- **Moving and turning**: with a selection tool, the arrow keys move what is
  selected. The Edit menu flips and rotates it, or everything on the layer if
  nothing is selected. Escape puts back what you are dragging. What goes over an edge
  is still there, except on the background and for the pixels of tilemaps. Where it is
  empty you see what is below, unless you turn on "Cover with empty pixels" in the settings
  of the selection tools in the bar. On the background, the right color there can be
  see-through as well.
- **Changing several cels at once**: select them in the timeline, or several layers, and
  moving, scaling, turning, flipping and deleting what is selected goes for all of them,
  as one step. Other frames follow when you let go. Hidden and locked layers stay as they
  are, and so do tilemaps with tiles of another size while placing tiles.
- **Shifting around**: Edit → Shift Around moves what is selected, or the layer, by one
  pixel. What leaves on one side comes back on the other, which helps with seamless patterns.
- **Moving layers**: the move tool (V) drags everything on the active layer, or in all
  selected cels and groups, along with the selection. Shift keeps it straight, Escape
  puts it back, and the arrow keys work too. "Clicked layer" in the bar goes to the one you
  click on instead. With any other tool, hold Cmd and drag to do that right away, or just
  click some artwork to select its layer. With several layers selected, a click leaves
  only that one. What goes
  over an edge is still there: it comes back when you move the layer again, and is
  saved in `.aseprite` files. Tilemaps move by whole tiles.
- **Picking up a stroke or shape**: with "Element" in the bar of the move tool, click
  artwork to select everything that is connected with it, or drag it right away, without
  a layer of its own. A line shows what a click would pick up. Then it can be scaled, turned,
  nudged, copied and deleted like any other selection. Shift-click adds more or takes them
  away, and a double-click picks up only the connected pixels of one color. The artwork stays
  plain pixels, so what touches counts as one, and what it covers only comes back until you
  select something else.
- **Copying by dragging**: with a selection tool or "Element", hold Cmd and drag what is selected.
- **Scaling, turning and skewing a selection**: drag the handles around it. Shift keeps the
  proportions, Alt scales around the middle, and going past the other side flips it.
  A little outside of a corner it turns, with Shift by angles that suit pixels. A little
  outside of a handle in the middle of a side it skews, by dragging along that side. The
  position, size, angle and skew can also be typed in the bar above. Those that have no room
  there are in the settings next to it. It turns and skews around the pivot, which can be
  moved once anything is turned, or after switching it on in the bar. All of that starts
  from the pixels first selected, so nothing gets worse on the way until you deselect or
  draw. RotSprite, also in the bar, gives smoother edges.
- **Size of the sprite**: the Sprite menu stretches the sprite, or cuts and extends
  the canvas around it. It also crops to the selection, trims what is empty on
  every layer and frame, and flips or rotates everything at once. Slices come
  along. Artwork outside of the new canvas is kept and shows again when there is
  room for it, unless you choose to cut it off when resizing the canvas. Tilemaps
  stay tilemaps, but if they no longer line up with their tiles, new tiles are
  added to the tileset.
- **Effects**: the Effects menu replaces a color, with a tolerance, inverts colors, and
  changes brightness and contrast, hue and saturation, or colors along a curve. The
  canvas shows the result while you try settings. Choose which channels to change, and
  whether to do it in the selected cels or in all of them. With a selection, only what
  is selected changes. Hidden and locked layers never do. In an indexed sprite, the
  palette can change instead of the pixels. To replace a color, click it on the canvas;
  that also works for what is empty.
- **Outlines, blur and more**: also in the Effects menu. Outlines go around the artwork
  or inside of its edge, in the directions you choose. For artwork on a background, set
  the color of that. Blur, sharpen, find edges, emboss and others come as matrices whose
  values you can change. Despeckle removes stray pixels. All of them can treat the
  artwork as repeating, for seamless patterns. In tilemaps, each tile is treated on its
  own.
- **Palettes**: the Palette menu, also behind a button above the colors, has
  presets to choose from, by artists and of old hardware and systems, and keeps your own
  ones. It loads and saves GPL, HEX,
  PAL, ACT and COL files, and takes the colors out of images and other sprites. A name
  that ends in .png, .bmp, .tga or .qoi saves an image with a pixel for each color.
  Sorting never changes the artwork. In an indexed sprite, another palette can
  give the artwork the closest colors, or those at the same positions. HEX, ACT and
  COL have no transparency, so transparent colors are left out there.
- **Names of colors**: "Name Color…" in the right-click menu of a color in the palette gives it
  a name, which shows when you point at it. Sprites, your own presets and GPL files keep
  names, and the X11 and Solarized presets come with them.
- **Several colors**: Cmd-click, Shift-click or drag over the colors of the palette to
  select them. Delete, Cmd A and Cmd D are for the colors then, until you click elsewhere. A
  click alone chooses the color to draw with; Delete, cut and copy are for that one until you
  draw. When it is deleted, the next one takes its place. The Palette menu selects the colors
  that the artwork uses, or those it does not use. In an indexed sprite, artwork in
  deleted colors takes the closest ones that are left.
- **Moving and copying colors**: drag selected colors to another place in the palette, or
  the color you just clicked. With Alt they are copied. Cut, copy and paste work between
  sprites, and as hex codes with other programs; pasted colors go after the selected
  ones. Artwork in an indexed sprite looks the same after that, unless you switch off
  "Keep Artwork When Moving Colors" in the Palette menu.
- **Remapping**: when the palette of an indexed sprite was changed or reordered and the
  artwork looks different, "Remap Artwork to Its Former Colors" in the Palette menu gives
  it the colors it had before, or the closest ones that are there now.
- **Palettes of frames**: frames can have different palettes, for example to have colors
  glow or fade. "Palettes of Frames" in the Palette menu gives the selected frames one of
  their own, or the one of the frame before again. The Palette section always has that of the
  frame you see, and says which frames it is for; all of those change with it. In indexed
  sprites, each frame is shown and exported with its colors. Frames keep their palette when
  they are moved or copied.
- **Default palette**: "Save as Default Palette" in the Palette menu has new sprites start
  with the current one. "Load Default Palette" gives it to the open sprite.
- **Gradients**: "Make Gradient" in the right-click menu of several selected colors changes
  those between the first and the last one in even steps, and "Make Hue Gradient" goes
  through the hues. With only two selected, it is all colors between them.
- **Swatch size**: small, medium or large, with "Swatch Size" in the Palette menu.
- **Number of colors**: drag the handle after the last color to add black ones to change, or
  to remove the last ones. "Number of Colors" in the Palette menu does the same with a number.
  The plus button adds the color you draw with, if the palette does not have it yet.
- **Frames as images** (File → Export): export the current frame as PNG, JPEG, WebP, BMP, TGA,
  QOI, ICO, PCX, SVG or CSS, with everything visible or a single layer. It can be enlarged up to 20
  times, or reduced to a half or less. Indexed sprites keep their palette where the format
  allows it, and the dialog says so where it does not. JPEG has a quality to choose. JPEG and
  PCX can't be transparent, so choose a color for that. In the palette of a PCX, it takes the
  place of the transparent entry. SVG and CSS are for web pages, with a size for the pixels. CSS
  can have variables for that and for the palette, and an HTML page that shows the image.
- **Series of images** (File → Export): all frames, a tag or a range, each as an image of its
  own, in the same formats and sizes. Their names follow a pattern such as
  `{title}_{tag}_{frame01}`. If some of the files are there already, Sprite says how many and
  asks before it replaces them.
- **Animated GIF, WebP and FLC** (File → Export): export all frames or a tag, everything visible or
  a single layer, in any direction and enlarged up to 20 times. Up to 255 colors
  are kept exactly; with more, each frame gets its own. Pixels of a GIF are either
  opaque or fully transparent, so choose a background for artwork with faint colors.
  "Interlaced" shows a coarse picture while the file is still loading.
  WebP has all colors and opacities, exactly or, if you switch "Lossless" off, in smaller files.
  FLC, for old programs, has up to 256 colors for each frame and nothing transparent.
  As an ICO, every frame is one of the pictures of the icon.
- **Sprite sheets** (File → Export): as a strip, in rows or columns, or packed tightly,
  with borders, spacing, trimming, extruded edges and merged duplicates. JSON data
  in the format of Aseprite can go next to the image, with tags, layers and slices.
  Frames and tags are named there by patterns such as `{title}_{tag}`. Trimming can go by
  whole cells of the grid.
  It replaces an existing file only if that is sheet data too. Both dialogs show
  what you get, and keep their settings while the sprite is open.
- **Tilesets** can be exported as well (File → Export): all tiles as one image, in the same
  arrangements as sprite sheets, with the empty first tile unless you skip it. JSON data can
  tell where each one is.
- **Double-wide and double-high pixels** become square ones in images and GIFs. Their dialogs
  have a box to keep the shape, which makes the image twice as wide or high. Sprite sheets,
  tilesets and slices always have a square pixel for each one.
- **Areas**: images, animations and sprite sheets can be about a part of the canvas: the
  bounds of what is selected, or a slice, which may be somewhere else on each frame. In
  the data of a sheet, all positions are those in the area.
- **Repeating an export** (Cmd Shift X): the last export of the sprite again, with the same
  settings and to the same files. If one of them was changed by something else since then,
  Sprite asks before it replaces it.
- **Importing sprite sheets**: File → Import Sprite Sheet cuts a sheet into frames, from a
  file or from the open sprite, where undo brings it back. Set the size of the tiles or
  how many columns and rows there are, where the first one starts, and the padding between
  them. What is selected gives the first tile. The picture shows where the cuts are.
- **Copy and paste** work between sprites and with other apps. Without a
  selection, everything on the layer is copied. What you paste can be dragged
  into place right away.
  Cmd Shift C copies what all visible layers show together.
  Edit → Paste Special makes a new sprite, a new layer or a reference layer of what was
  copied.
- **Copies of a sprite**: the Sprite menu opens a copy of the sprite in a new tab, with all
  its layers or with everything visible merged into one. It also makes a new sprite of
  what is selected. They are not saved until you do.
- **Tags** name a run of frames. Click a tag above the frames to change it. Playing
  loops the shortest tag around the current frame that repeats forever, or else all
  frames. Tags on the way play in their own direction and as often as they say.
- **Looping a few frames**: select them and press F2 to have only those loop for now, in the
  preview too, without making a tag. A line below their numbers marks them. Press F2 again
  or click the line to stop.
- **Playback**: the arrow next to the play button has the speed, from a quarter to
  three times, and can ignore the tags or go back to the starting frame on stop. Shift
  Enter plays once and stops at the end.
- **Preview**: the small picture of the sprite can play on its own, while you draw or while
  something else plays on the canvas. The arrow next to its play button has the same
  settings as playback, and stopping at the end. It goes along with the tag that you work
  on. Zoom it with the wheel and drag it to look at something closely, or have it fit.
- **Several frames**: Shift-click or Cmd-click them in the timeline, or drag over their
  numbers. Delete, duplicate, reverse and tag them together, or drag them to another place;
  hold Alt to copy them there. Selected cels on several frames work for most of this, too.
  A tag comes along if all of its frames move. The duration in the timeline is for all
  selected frames.
- **Copying cels, frames and layers**: Cmd X, C and V are for whatever you clicked last in the
  timeline or the layer list: cels, whole frames, or layers and groups with all that is in
  them. The menus there have the same under "Copy and Paste". This also works from one
  sprite to another with a different size, color mode or palette, and tilemaps bring their
  tileset. Cels go over what is there from the active one on, frames after the selected
  ones, and layers above the active one. Frames find their layers by name, or by order if
  the names are different, and bring those that are missing. With a selection on the canvas,
  the keys are for that artwork.
- **Reversing frames**: select several frames or cels, and "Reverse Frames" in the Frame
  menu turns all layers around with their durations. "Reverse Cels" does it for only
  the selected layers. Tags stay where they are.
- **Slices** are drawn, moved and resized with the slice tool. They can have a
  9-slice center and a pivot, and can change during the animation. Select several with
  Shift on the canvas, with Shift or Cmd in the list, or all with Cmd A. They are then moved,
  resized, copied and deleted together, and get the same settings. With "Move artwork" on,
  next to the tool, dragging a slice takes along what the selected layers have there.
  View → Show on Canvas has them show with all other tools, too.
- **Grayscale** (Sprite menu) leaves only grays: whatever you draw, paste or change comes
  out as gray as it is light. When converting, grays come from the luminance of the colors, their
  HSV value or their HSL lightness, and the canvas shows how that looks. The palette
  becomes the 256 grays. Blend modes about hue have no effect, as there are none.
- **Indexed color** (Sprite menu) makes pixels refer to palette entries, so with
  the palette's pencil button on, changing a color changes the artwork. Converting
  adds missing colors to the palette, up to 256 in total. Beyond that, or if you turn
  that off, pixels take the closest color. Dithering makes up for missing colors: with a
  pattern of 2 × 2, 4 × 4 or 8 × 8 pixels or from an image of your own, or by diffusion, as
  strong as you like. "Old Pattern" mixes fewer colors, so more areas stay plain. The
  canvas shows the result while you choose.
- **Closest colors**: what counts as close is settled in that dialog, or with "Closest Colors"
  in the Sprite menu: RGB as the eye weighs it, plain RGB, amounts of light, CIEXYZ or CIELAB.
  It counts wherever colors go to a palette: when converting, drawing, pasting, using
  effects or another palette. "Treat Similar Colors Alike" compares them with fewer bits.

## Scripts

Scripts in Lua work on the sprite and on Sprite itself.

- **Your scripts**: File → Scripts has all `.lua` files of the scripts folder, and folders in it
  become menus of their own. Open Scripts Folder shows where that is, and makes the folder
  if there is none yet. New files are found when you come back to the window, or with Rescan
  Scripts Folder. Files and folders whose names start with a dot are left out.
- **Other scripts**: Run Script File in the same menu takes one from anywhere, and Run Last
  Script runs the one before again, with what has changed in its file.
- **Shortcuts** for scripts are in Help → Keyboard Shortcuts under "All commands", and Run
  Command finds scripts by name. A shortcut goes by the name of the file, so it stays when other
  scripts come and go.
- **Console**: what scripts print and what goes wrong is in a window of its own, which opens by
  itself then, or with File → Scripts → Console. Errors say in which line they are. The field
  below runs a line of Lua and shows what it comes to, and the arrow keys bring back earlier
  ones. It can be copied, cleared, moved and resized.
- **Debugger**: File → Scripts → Debugger opens a window that goes through scripts line by line.
  While it is on, scripts stop at their first line, at breakpoints, which are set beside a line,
  and at errors that they don't catch. Continue, Step Into, Step Over, Step Out and Stop go on
  from there, and Pause stops one that is running. The window shows the functions that have
  called each other, and the variables of each, with what is in tables and objects. The field
  below runs Lua at that place, which can read and change the variables: `count = 0`. Everything
  else of Sprite can be used meanwhile, but other scripts wait. Breakpoints stay until Sprite is
  closed. Within functions that something like `table.sort` calls, scripts can't stop; the
  console says so.
- **One line of Lua**: type it after a `@` in Run Command (Ctrl Space), such as
  `@app.sprite.width`.
- **Commands**: `app.command.SpriteSize{ ui=false, width=64, height=64 }` does what the menus do,
  with the names and parameters that scripts have for it. With `ui=true` the dialog opens with
  those settings, and the script goes on once it is closed. A command returns whether it could do
  anything, and `app.command.Undo.enabled` says that before. Without a window nothing is asked:
  what needs a file name does nothing without one.
- **Drawing**: `app.useTool{ tool="line", color=Color(255, 0, 0), brush=Brush(3), points={ Point(0, 0),
  Point(9, 9) } }` draws as the tool does, with symmetry and the selection. The ink, the opacity, the
  layer and the frame and more can be given too. The tools of the user stay as they are. Brushes are
  round, square, lines or images, and `app.tool` and `app.brush` are what the user draws with.
- **Preferences**: `app.preferences.tool("pencil").brush.size`, `app.preferences.document(app.sprite)`
  for a sprite, `app.preferences.document()` for all of them, and sections such as
  `app.preferences.color_bar.fg_color` are the settings of the app, to read and to change. What the app
  has no setting for keeps what a script puts there until the app ends.
- **The view**: `app.editor.zoom` and `app.editor.scroll` are what the canvas shows, and
  `app.editor.spritePos` the pixel under the pointer. `app.editor:askPoint{ title="Center?",
  onclick=function(ev) print(ev.point) end }` has the user click a point; Esc cancels that.
  `app.window` has the size of the window.
- **Events**: `app.sprite.events:on("change", function(ev) … end)` runs a function whenever the
  sprite changes, whether you do that or a script. There are events for other names and saved
  files, layers and new tiles, for the active layer and frame and the two colors with
  `app.events:on("sitechange", …)`, for commands, which `ev.stopPropagation()` stops before they run,
  and for the size of the window. `off` ends it. A function never hears of what it does itself.
- **Where a script is**: `debug.traceback()` and `debug.getinfo()` say that, such as
  `debug.getinfo(1, "S").source` for its file. The rest of `debug` is left out, as it would lead
  around what scripts have to ask for.

The names and constants are the ones that many scripts for pixel art use already, so those
often run as they are.

- **Colors**: `Color` takes red, green and blue, hue and saturation, a gray or a palette
  entry, and turns one into the other. `app.pixelColor` does the same for the plain
  numbers in images, and `ImageSpec` and `ColorSpace` say what an image is like.
- **Sprites**: `Sprite(32, 32)` makes one, `app.open("hero.png")` opens one, and `app.sprites`
  has all that are open. They can be resized, cropped, flattened, saved and closed.
- **Layers and frames** can be added, moved, changed and deleted, with groups, tilemaps,
  blend modes and durations.
- **Cels and images**: a cel has a place, an opacity and an image, which may be smaller than
  the sprite. Images can also be made on their own. They have single pixels to read and set,
  and can be drawn into each other, resized, flipped and saved.
- `app.sprite`, `app.layer`, `app.frame`, `app.cel` and `app.image` are the active ones, and
  can be set to others. `app.fgColor` and `app.bgColor` are what is drawn with.
- **Versions**: `app.version` is what scripts compare with `Version("1.3")`, and
  `app.apiVersion` is a number that goes up. `Uuid()` makes unique IDs.
- **Palettes**: `sprite.palettes` has one for each frame where the palette changes, and
  `sprite:setPalette` and `sprite:loadPalette` exchange the first. `Palette(16)`,
  `Palette{ fromFile="sea.gpl" }` and `Palette{ fromResource="DB32" }` make one that no sprite has.
  They have `getColor`, `setColor`, `resize` and `saveAs`. New sprites start with
  `app.defaultPalette`.
- **Tags and slices**: `sprite.tags` and `sprite.slices` list them, `sprite:newTag(1, 4)` and
  `sprite:newSlice(0, 0, 16, 16)` add one, and `deleteTag` and `deleteSlice` take one or its
  name. `app.tag` is the innermost tag at the active frame. Slices have the position of the
  first frame.
- **Tilesets**: `sprite.tilesets`, `newTileset` and `deleteTileset` work the same way, and
  `sprite:newTile` and `sprite:deleteTile` are for the tiles in one. `tileset:tile(1)` has the
  picture of a tile. `app.fgTile` is the tile to place, and `sprite.gridBounds` the grid.
- **Selections**: `sprite.selection` is what is selected, and `Selection(0, 0, 8, 8)` is one on
  its own. Both can `select`, `add`, `subtract` and `intersect` rectangles and each other.
- **What is selected elsewhere**: `app.range` has the layers, frames and cels selected in the
  timeline, and the selected colors, tiles and slices. Scripts can select others there.
- **Notes**: sprites, layers, cels, tags, slices, tilesets and tiles have a `color`, a text
  in `data`, and `properties`, which take numbers, texts, tables, points and so on.
  `properties("me/my-script")` are those of an extension. Changing properties is only an undo step
  within `app.transaction`, so scripts can remember things without getting in the way.
- **Files and programs**: `io` and `os` are those of Lua, and `require`, `dofile` and `loadfile`
  find other code beside the script. `os.exit` and `os.tmpname` are left out, and native code can't
  be loaded.
- **Folders**: `app.fs` takes names of files apart and puts them together, lists what is in a
  folder, and makes and removes folders. `app.os` tells what the app runs on.
- **Clipboard**: `app.clipboard.text` and `app.clipboard.image` read and change what is on the
  clipboard, `app.clipboard.content` has all of it, with palette and selection, and
  `app.clipboard.clear()` empties it. Without a window scripts have a clipboard of their own.
- **Connections**: `WebSocket{ url="ws://localhost:8000", onreceive=... }` talks to other
  programs with `connect`, `sendText`, `sendBinary`, `sendPing` and `close`. It connects again by
  itself when the connection is lost. Encrypted ones (`wss://`) don't work.
- **JSON**: `json.decode` turns a text into something to look through and change, and
  `json.encode` turns that or a table into a text.
- Every change can be undone. All pixels that a script draws in a row are one step, and so is
  everything in `app.transaction`.

  ```lua
  local sprite = Sprite(16, 16)
  local image = app.image
  for x = 0, 15 do
    image:drawPixel(x, x, Color{ h=x * 20, s=1, v=1 })
  end
  sprite:saveAs("rainbow.png")
  ```

**Scripts ask before they reach outside of the app.** Before one reads or writes a file,
runs a program, uses code from another file, opens a connection, or reads or changes the
clipboard, you see which script it is and the full path, command or address, with links
followed. Allow it once, always let this script do that, or trust it with everything; or stop
it, which it can't get around. The answers are kept for the script's file with just what is in
it: when it changes, or code that it uses, it asks again. Settings → General can take all of them
back. Scripts without a file ask every time. While there is a window, each script file has its
own global variables, so that no script can change what another one uses. Without a window
nobody is asked: whoever starts a script there can do all of it anyway. Commands ask in the
same way when a script gives them the file, but not when you choose it in their dialog.

Scripts can put together dialogs of their own: `Dialog("Title")` with labels, fields for text
and numbers, sliders, lists, colors, shades, files, boxes to check, buttons, separators and tabs.
What is added in a row of the same kind shares a line, and labels are at the left.
`show()` waits until the dialog is closed, and dialogs can open others on top of it.
`show{ wait=false }` leaves it beside your work: go on drawing, move it by its title, resize it
at its right and lower edge, and change to other sprites. While you type in one of its fields,
no key is a shortcut. Enter presses the button with `focus=true`, Esc closes the dialog that
the script waits for, and a letter after `&` presses its button together with Alt. Dialogs with
more in them than fits into the window scroll. If a function of a dialog fails, that is said once.

`Timer{ interval=0.5, ontick=... }` calls a function again and again until `stop()`. `app.tip()`
shows a text for a moment, and `app.theme` has the colors of the interface and a few sizes, for
dialogs that fit in.

A `canvas` in a dialog is drawn by the script itself, with rectangles, lines, curves, texts and
pictures. It is only drawn when the script asks for that with `repaint()`, and when its size or
the colors of the interface change. It can follow the pointer, the wheel and the keyboard; keys
that it does not keep for itself are shortcuts of the app as usual.

Extensions bring along scripts, palettes and more in one `.aseprite-extension` file, which is a zip
file with a `package.json` in it. Drop one on the window, open it like a sprite, or add it in
File → Scripts → Extensions…, where they are listed with what is in them. There they can also be
turned off and removed.

- Another version of an extension takes the place of the one that is there, after a question that says
  which is newer. What the extension remembers and other files that you have put into its folder stay.
- A damaged file, or one that wants to put something outside of its own folder, is not installed, and
  changes nothing.
- They are in the `extensions` folder next to the app's settings. Folders with a `package.json` that you
  put there yourself work as well, from the next start on.
- Palettes are among the palette presets, and patterns for dithering are in the dialog for converting
  to indexed color. Scripts find both by their names.
- Themes are in View → Theme, next to dark and light. Only their colors are used, and changed a bit
  where texts could not be read otherwise. Buttons, letters and sizes stay those of this app, as it
  has no pictures of them that a theme could replace.
- Shortcuts work until you give other ones to those commands in the list of shortcuts. Those for
  certain moments only, and for the mouse, are left out.
- Scripts have an `init(plugin)` that runs at the start of the app or when the extension is turned on,
  and an `exit(plugin)` for the end. `plugin.name`, `.displayName`, `.version` and `.path` say what it
  is, and what they put into the table `plugin.preferences` is there again the next time.
- `plugin:newCommand{ id="Glow", title="Glow", group="edit_fx", onclick=... }` adds a command. With
  `onenabled` and `onchecked` it says whether it can be run and has a check mark. They are asked now
  and then, not whenever a menu opens, and one that takes too long is not asked again.
  `newMenuGroup`, `newMenuSeparator`, `deleteCommand` and `deleteMenuGroup` arrange the rest.
- The groups `file_scripts`, `file_export…`, `edit_fx`, `edit_transform`, `edit_insert`, `select_…`,
  `sprite_…`, `palette_…`, `layer_…`, `cel_…`, `frame_…`, `tag_…`, `slice_…`, `view_screen`,
  `view_extras` and `help_…` are at the end of the menus for that. Others are in File → Scripts →
  Extensions. All commands can be found with Run Command, and have shortcuts if you give them some.
- An extension asks for permission like a script. All its scripts count as one, and it asks again
  when any of its code or files change. Nothing is asked while it ends, so what is not allowed by then
  is not done. If one fails, the others go on.
- File formats that an extension would add can't be used.
- Languages are listed, but not used, as the app only has one.

## Command line

```sh
sprite hero.aseprite walk_01.png   # opens files, folders and palettes in the window
sprite --help                      # all options
```

- `--batch` does what the other options say without a window, for scripts. They are followed
  in order: options for opening come before the files, those for saving behind them.

  ```sh
  sprite -b walk.aseprite --save-as walk.gif
  sprite -b walk.aseprite --scale 2 --save-as "large/{title}_{frame01}.png"
  ```

- **Saving**: `--save-as` goes by the extension, and knows all formats that can be exported.
  Those without animation get an image for each frame, numbered from the number at the end
  of the name, or from 1. A name with marks
  such as `{title}` or `{frame}` is a pattern for all open files, and other names are for the
  last one. Folders are made as needed. Images with numbers are opened as one animation,
  unless `--oneframe` comes before them.
- **Choosing**: `--layer`, `--ignore-layer`, `--tag`, `--frame-range` and `--slice` take only a
  part. Layers in groups have paths such as `arm/hand`, and `arm/*` is all in a group.
  Hidden layers are left out unless they are named, or `--all-layers` comes before the file.
  `--split-layers`, `--split-tags` and `--split-slices` save each one in a file of its own, and
  so do `{layer}`, `{group}`, `{tag}` and `{slice}` in the name. `--play-subtags` saves frames
  as often and in the order that they play.

  ```sh
  sprite -b hero.aseprite --ignore-layer sketch --save-as "{title}-{tag}.gif"
  ```

- **Lists**: `--list-layers`, `--list-layer-hierarchy`, `--list-tags` and `--list-slices` before
  the files print the names of what is in them, one in each line.
- **Sprite sheets**: `--sheet` puts the frames of all files in one image, and `--data` says
  in a JSON file where each one is. Both give the same as the export dialog, and have the
  same options: `--sheet-type`, `--trim`, `--extrude`, `--merge-duplicates` and so on. Without
  `--data`, the data is printed. It lists tags, layers and slices with `--list-tags`,
  `--list-layers` and `--list-slices`. What to take of a file has to come before it here:
  the options above, except for those about slices, and also `--split-grid` for each cell of
  the grid and `--export-tileset` for the tiles of tilemaps.

  ```sh
  sprite -b --list-tags hero.aseprite foe.aseprite --trim --sheet-pack --sheet all.png --data all.json
  ```

- **Changing**: `--scale` and `--shrink-to` resize all files that are open by then,
  `--palette` gives the last one the palette in a file, and `--color-mode` converts them to
  `rgb`, `grayscale` or `indexed`, dithered as `--dithering-algorithm` and
  `--dithering-matrix` before it say. The matrix can also be an image. `--crop` and `--trim` cut off what is saved, but do not change the open sprite.

  ```sh
  sprite -b hero.png --palette db32.gpl --dithering-algorithm ordered --color-mode indexed --save-as hero.aseprite
  ```

- **Scripts**: `--script` runs a script in Lua on the files before it, the last of which is
  `app.sprite`. What it changes is there for the options after it. `--script-param name=value`
  before it is `app.params.name` in the script. What it prints goes to the standard output, and
  errors to the standard error. The exit code is what the script returns. `--shell` runs lines
  of Lua from the standard input, after everything else.

  ```sh
  sprite -b hero.aseprite --script-param scale=2 --script export.lua
  ```

- Files that are there are replaced, but those that were opened only if you give exactly
  their name, or `--overwrite` before that.
- The exit code is 0 if all went well, 1 if something failed and 2 for options that make no
  sense. Errors go to the standard error. `--verbose` says there what is being done.
- `--preview` says what would be opened and saved, and which files that would replace, but
  writes nothing. It refuses `--script` and `--shell`, as scripts can write files themselves.
- Options can start with one or two dashes, and have their value behind a space or a `=`.
  What comes after `--` is always a file.
- On macOS, the program is in the app: `Sprite.app/Contents/MacOS/sprite`.

## Build and run

Needs [Rust](https://rustup.rs) 1.95 or newer.

```sh
cargo xtask dist   # release build into dist/
cargo xtask web    # version for browsers, into dist/web/
cargo run          # quick development run
cargo test --workspace
```

`cargo xtask dist` builds for the system it runs on:

| System  | Output            |
| ------- | ----------------- |
| macOS   | `dist/Sprite.app` |
| Windows | `dist/sprite.exe` |
| Linux   | `dist/sprite`     |

`cargo xtask web` needs `rustup target add wasm32-unknown-unknown`. The first time, it
downloads the [WASI SDK](https://github.com/WebAssembly/wasi-sdk) to compile Lua, unless
`WASI_SDK_PATH` says where there is one. Any web server can hand out `dist/web/`, such as
`python3 -m http.server --directory dist/web`. Browsers only let pages work with files on
`https://` addresses and on `localhost`.

## Texts and languages

Every text that the app shows is in [locales/en.json](locales/en.json), one key in each line and
sorted. Keys say what a text is for: `tools.fill` is the name of a tool and `tools.fill.hint`
explains it, `.one` and `.many` are for counts, and `.title`, `.button` and `.menu` for the parts of
a dialog and what opens it. The code only has the keys:

```rust
t!("menus.file")                                   // a text
t!("cels.moved_in_front.many", count = count)      // with {count} filled in
const TITLE: &str = key!("console.title");         // for constants, shown with t!(TITLE)
```

`cargo test -p sprite-core text::` finds keys without a text, texts that nothing uses, and values
that the text has no place for. A translation is a copy of the file with the same keys and the same names
in braces. Names in files, settings and scripts are not in there, as they have to stay the same in every language.

## In a browser

The web version has the same menus and works with your real files. The browser asks for a
permission when you open a folder or save for the first time.

- **Chrome, Edge and other browsers based on Chromium** can open, save, rename and delete files,
  and work with whole folders. After a reload, the start page has a button to go on with the last folder.
- **Firefox and Safari** give pages no way to change files. There you open copies, and saving
  and exporting download the file.
- Settings, backups, extensions and scripts are kept in the storage of the browser for that address.
  Clearing the data of the site deletes them.
- Browsers have no trash. Deleted files can be brought back with Undo as long as the page and the folder are open.
- A page can't start other programs. Instead of File → Open With there is File → Get a Copy, which
  shows the file in another tab or downloads it. Showing files in the Finder or Explorer is not there.
- File → Scripts → Choose Scripts Folder picks a folder with your scripts.
- Browsers keep some shortcuts for themselves, so there are others: Alt Shift N for a new sprite, Alt W and Alt Shift W
  to close one or all tabs, Alt Shift T to reopen one, Alt Page Up and Page Down to go through them,
  Alt L for the timeline and Alt Q to quit. If you install the page as an app, the usual ones may work too.
- Large exports are made while the page waits, so it does not react until they are done.

## Controls

On Windows and Linux, use Ctrl for Cmd.

| Action                            | Input                                     |
| --------------------------------- | ----------------------------------------- |
| Pencil, Eraser, Fill, Pick        | B, E, G, I (hold Alt to pick anytime)     |
| Gradient                          | Shift G, with Shift for even angles       |
| Line from the last point          | Shift-click, with Cmd for even steps      |
| Line, Rectangle, Ellipse          | L, U, Shift U                             |
| Filled rectangle, ellipse         | The same keys again                       |
| Curve, Contour, Polygon           | K, D, Shift D                             |
| Spray                             | Shift B                                   |
| Blur, Jumble                      | R, and again for the other                |
| Text                              | T                                         |
| Square, circle or even line       | Shift with those tools                    |
| Shape from the middle / move it   | Cmd / Space while dragging                |
| Turn a shape / round its corners  | Alt / C while dragging                    |
| Replace the left with the right color | Right drag with the eraser            |
| Marquee, oval marquee             | M, Shift M                                |
| Lasso, polygon lasso              | Q, Shift Q                                |
| Magic Wand                        | W                                         |
| Finish / give up a polygon, curve | Enter or double-click / Esc               |
| Take back a corner of it          | Delete or Cmd Z                           |
| Select a square or circle         | Press Shift after starting to drag        |
| Add to / subtract from selection  | Shift / Alt with those tools              |
| Select all / deselect             | Cmd A / Cmd D                             |
| Reselect                          | Cmd Shift D                               |
| Invert the selection              | Cmd Shift I                               |
| Select the artwork of a layer     | Cmd Alt-click it, with Shift to add       |
| Fill the selection                | F                                         |
| Move a layer                      | V, or Cmd and drag with any tool          |
| Copy what is selected             | Cmd and drag it, with those tools         |
| Move the selection by 1 / 8       | Arrow keys / Shift arrow keys             |
| Move only its edges               | Drag the dashes around it                 |
| Scale the selection               | Drag a handle (Shift: proportions, Alt: middle) |
| Turn the selection                | Drag outside a corner, Shift: even angles |
| Skew the selection                | Drag along a side, just outside its handle |
| Flip the selection, or the layer  | Shift H / Shift V                         |
| Resize the sprite / the canvas    | Cmd Alt I / C                             |
| Sprite properties                 | Cmd P                                     |
| Replace a color / invert colors   | Cmd R / Cmd I                             |
| Hue and saturation / color curve  | Cmd U / F10                               |
| Outline / blur, sharpen and more  | Shift O / F9                              |
| Cut, copy, paste                  | Cmd X, Cmd C, Cmd V                       |
| Copy merged / paste as new sprite | Cmd Shift C / Cmd Shift V                 |
| New sprite from the selection     | Cmd Alt N                                 |
| Slice                             | S                                         |
| Paint with the left / right color | Left / right drag, X swaps them           |
| Open a menu                       | Right-click, also Ctrl-click on macOS     |
| Brush size                        | `[` and `]`, Alt Cmd drag                 |
| Turn a square or line brush       | Alt `[` and Alt `]`                       |
| New brush from the sprite         | Cmd B                                     |
| Use a saved brush                 | Alt 1 to 9                                |
| Flip / turn your own brush        | Shift H, Shift V / Shift R                |
| Zoom tool / hand tool             | Z / H                                     |
| Zoom                              | Mouse wheel, pinch, Cmd + / −, Cmd 0 fits |
| Full screen                       | F11, or Ctrl Cmd F on macOS               |
| Only the canvas                   | Cmd F, Escape goes back                   |
| Only the preview                  | F8, a click or Escape goes back           |
| Pan                               | Trackpad scroll, middle-drag, Space-drag  |
| Save / save as                    | Cmd S / Cmd Shift S                       |
| Close tab / all tabs              | Cmd W or middle-click / Cmd Shift W       |
| Settings                          | Cmd ,                                     |
| Reopen the closed tab             | Cmd Shift T                               |
| Next / previous tab               | Ctrl Tab / Ctrl Shift Tab                 |
| Undo / Redo                       | Cmd Z / Cmd Shift Z                       |
| Clear the selection, cels, frames | Delete                                    |
| New layer / tilemap layer         | Shift N / Shift T                         |
| Rename / duplicate layer          | F2 or double-click / Cmd J                |
| Layer color, text and properties  | Shift F2                                  |
| Selection to new layer, copy / cut | Cmd J / Cmd Shift J                      |
| Merge down, or selected layers    | Alt E                                     |
| Show only this layer              | Alt X, or Alt-click its eye               |
| Dim the other layers              | Shift F7                                  |
| Select several layers             | Shift-click, Cmd-click                    |
| Show or hide / lock layer         | Shift X / Shift L                         |
| Group layer / ungroup             | Cmd G / Cmd Shift G                       |
| Delete layer                      | Cmd Delete                                |
| Select layer                      | Up / Down                                 |
| New frame, new empty frame        | Alt N, Alt B                              |
| Delete frame                      | Alt C                                     |
| Duplicate cel, as a linked one    | Alt D, Alt M                              |
| Select several frames             | Shift-click, Cmd-click, or drag over their numbers |
| Move / copy selected frames       | Drag them / with Alt                      |
| Cut, copy, paste cels, frames, layers | Cmd X, Cmd C, Cmd V after clicking one |
| Select several cels               | Drag or Shift-click in the timeline       |
| Move / copy selected cels         | Drag them / with Alt                      |
| Bring cel forward / send backward | Alt Up / Alt Down                         |
| Select several colors or tiles    | Shift-click, Cmd-click or drag            |
| Move / copy colors or tiles       | Drag selected ones / with Alt             |
| New tag                           | Alt T                                     |
| Previous / next frame             | Left / Right                              |
| First / last frame                | Home / End                                |
| Go to a frame by number or tag    | Alt G                                     |
| Play / pause, play once           | Enter, Shift Enter                        |
| Play / pause the preview          | F7                                        |
| Loop the selected frames, or stop | F2 while several are selected             |
| Flip the tile to place            | Shift H / Shift V                         |
| Show / hide timeline              | Cmd T                                     |
| Onion skin                        | F3                                        |
| Grid / lines between pixels       | Cmd ' / Cmd Shift '                       |
| Snap to the grid                  | Shift S                                   |
| Select a cell of the grid         | Double-click with a marquee or lasso      |
| Export sprite sheet / frame       | Cmd E / Cmd Shift E                       |
| Export animated GIF or WebP       | Cmd Alt E                                 |
| Repeat the last export            | Cmd Shift X                               |
| Find and run any command          | Ctrl Space                                |
| All shortcuts                     | Cmd / or F1                               |

With the slice tool, F2, Shift F2, Cmd J and Delete are for the selected slices, and Cmd A
and Cmd D select all or none. The arrow
keys move the selection only with the tools that select, and Shift H and
Shift V flip the tile to place while placing tiles with another tool.

## Layout

- `crates/sprite-core`: sprite model, undo history, file formats. No UI
  dependencies.
- `crates/sprite-app`: the desktop app, built on egui.
  Colors, fonts and sizes are in `src/theme.rs`.
- `xtask`: build tasks.

Third-party assets: the [Inter](https://rsms.me/inter/) font (OFL, license next to
the file) and [Phosphor](https://phosphoricons.com) icons (MIT). Palette presets
by Joseph White (PICO-8), Richard "DawnBringer" Fhager, ENDESGA Studios, Adigun
Polack, Arne Niklas Jansson, Zughy and Ethan Schoonover (Solarized, MIT). The X11 colors
and their names are from X.Org (MIT).

The app name lives in `crates/sprite-core/src/brand.rs`.
