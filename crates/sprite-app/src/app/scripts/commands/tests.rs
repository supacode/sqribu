use std::path::PathBuf;

use eframe::egui::Context;
use sprite_core::{Bounds, Color, ColorMode, Combine, Document, Selection, Sprite, TRANSPARENT, Tag};

use super::{super::super::images, super::tests::{follow, ran, run}, *};

const RED: Color = [255, 0, 0, 255];
const GREEN: Color = [0, 255, 0, 255];
const BLUE: Color = [0, 0, 255, 255];

/// A folder for a test. It is gone when that ends.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sprite-commands-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// A path in it, as Lua has it.
    fn path(&self, name: &str) -> String {
        self.0.join(name).display().to_string().replace('\\', "/")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An app with a sprite of 8 × 6 that has 2 × 2 red pixels at 1, 1.
fn app() -> App {
    let mut app = App::new(&Context::default());
    app.scripts.headless = true;
    app.add_project(painted(), None, None);
    app
}

fn painted() -> Sprite {
    let mut doc = Document::new(8, 6);
    doc.select(Selection::rect(Bounds { x: 1, y: 1, width: 2, height: 2 }));
    doc.fill_selection(RED);
    doc.select(None);
    doc.sprite().clone()
}

/// Runs something that has to go well, and returns what was printed.
fn done(app: &mut App, source: &str) -> String {
    let text = run(app, source);
    assert!(!app.scripts.failed && !text.contains('!'), "{source}: {text}");
    text
}

fn color_at(app: &App, x: u32, y: u32) -> Color {
    let doc = app.document();
    let image = doc.sprite().flatten(doc.active_frame());
    image.pixels()[(y * image.width() + x) as usize]
}

fn size(app: &App) -> (u32, u32) {
    let sprite = app.document().sprite();
    (sprite.width(), sprite.height())
}

#[test]
fn commands_are_in_order() {
    assert!(COMMANDS.is_sorted_by_key(|(name, _)| name));
    assert!(WITHOUT_SPRITE.iter().all(|name| find(name).is_some()));
}

#[test]
fn unknown_commands_are_errors() {
    assert_eq!(ran("app.command.Nothing()").1, "! test:1: command 'Nothing' not found");
    assert_eq!(ran("app.command[3]()").1, "! test:1: id in app.command.id() must be a string");
    // Those that can't be done only say so.
    let text = ran("print(app.command.Launch(), app.command.Launch.enabled, app.command.Undo.enabled, app.command.Undo.id)").1;
    assert_eq!(text, "false\tfalse\tfalse\tUndo");
}

#[test]
fn nothing_works_without_a_sprite() {
    for (name, _) in COMMANDS.iter().filter(|(name, _)| !WITHOUT_SPRITE.contains(name)) {
        assert_eq!(ran(&format!("print(app.command.{name}())")).1, "false", "{name}");
    }
}

#[test]
fn every_command_can_do_without_parameters_or_with_odd_ones() {
    let odd = "{ width=-1, height=0/0, x=1e300, quantity=1/0, size=-5, frame=2^40, color={1}, bounds={}, before=-3, \
               filename='', type=99, curve={{}, 'a'}, matrix='x', scale=1/0, frameBounds={-9,-9,1e9,1e9}, id=-1 }";
    for (name, _) in COMMANDS {
        for params in ["", odd] {
            let mut app = app();
            run(&mut app, &format!("app.command.{name}({params})"));
            // What a command says is no failure of the script.
            assert!(!app.scripts.failed && app.dialog.is_none(), "{name}{params}: {:?}", app.scripts.lines);
        }
    }
}

#[test]
fn making_undoing_and_closing() {
    let (mut app, text) = ran("print(app.command.NewFile{width=9, height=4, colorMode=1}, app.sprite.width)");
    assert_eq!(text, "true\t9");
    assert!(app.document().sprite().is_gray() && size(&app) == (9, 4));
    done(&mut app, "app.command.SpriteSize{width=18, lockRatio=true}");
    assert_eq!(size(&app), (18, 8));
    done(&mut app, "app.command.SpriteSize{scale=0.5} app.command.SpriteSize{scaleX=2, height=5}");
    assert_eq!(size(&app), (18, 5));
    done(&mut app, "app.command.Undo() app.command.Undo() app.command.Redo()");
    assert_eq!(size(&app), (9, 4));
    assert_eq!(done(&mut app, "app.command.CloseFile() print(app.sprite)"), "nil");
}

#[test]
fn sizes_and_turns() {
    let mut app = app();
    done(&mut app, "app.command.AutocropSprite()");
    assert_eq!((size(&app), color_at(&app, 0, 0)), ((2, 2), RED));
    done(&mut app, "app.command.CanvasSize{left=1, right=2, bottom=1}");
    assert_eq!((size(&app), color_at(&app, 0, 0), color_at(&app, 1, 0)), ((5, 3), TRANSPARENT, RED));
    done(&mut app, "app.command.Flip{orientation='horizontal'} app.command.Rotate{angle=90}");
    assert_eq!((size(&app), color_at(&app, 2, 2)), ((3, 5), RED));
    done(&mut app, "app.command.CropSprite{x=1, y=2, width=2, height=1}");
    assert_eq!((size(&app), color_at(&app, 1, 0)), ((2, 1), RED));
    assert!(run(&mut app, "print(app.command.CanvasSize{right=5000})").starts_with("! "));
    done(&mut app, "app.command.CanvasSize{left=-9}");
    assert_eq!(size(&app), (1, 1));
    assert_eq!(done(&mut app, "print(app.command.Rotate{angle=5})"), "false");
}

#[test]
fn layers() {
    let names = |app: &App| -> Vec<String> {
        app.document().sprite().layers().iter().map(|layer| format!("{}{}", layer.level, layer.name)).collect()
    };
    let mut app = app();
    done(&mut app, "app.layer.name = 'a' app.command.NewLayer{name='b'} app.command.NewLayer{name='g', group=true}");
    assert_eq!(names(&app), ["0a", "0b", "0g"]);
    done(&mut app, "app.command.NewLayer{name='in'} app.command.NewLayer{name='top', top=true}");
    assert_eq!(names(&app), ["0a", "0b", "1in", "0g", "0top"]);
    // Each is one step, with its name.
    done(&mut app, "app.command.Undo() app.command.Undo() app.command.Undo()");
    assert_eq!(names(&app), ["0a", "0b"]);
    done(&mut app, "app.command.NewLayer{tilemap=true, gridBounds=Rectangle(0, 0, 4, 4)}");
    assert_eq!(app.document().sprite().tilesets()[0].tile_width(), 4);
    done(&mut app, "app.command.RemoveLayer() app.command.GotoPreviousLayer()");
    done(&mut app, "app.command.BackgroundFromLayer()");
    assert!(app.document().sprite().is_background(0));
    done(&mut app, "app.command.GotoNextLayer() app.command.MergeDownLayer()");
    assert_eq!(app.document().sprite().layers().len(), 1);
    done(&mut app, "app.command.LayerFromBackground() app.command.LayerOpacity{opacity=100}");
    assert_eq!((app.document().sprite().has_background(), app.document().sprite().layers()[0].opacity), (false, 100));
}

#[test]
fn frames_and_tags() {
    let mut app = app();
    done(&mut app, "app.command.NewFrame() app.command.NewFrame{content='empty'}");
    let blank = |app: &App| app.document().sprite().layers()[0].cel(app.document().active_frame()).is_blank();
    assert!(app.document().active_frame() == 2 && blank(&app));
    done(&mut app, "app.command.GotoPreviousFrame() app.command.NewFrame{content='cellinked'}");
    assert!(app.document().active_frame() == 2 && !blank(&app));
    assert!(app.document().sprite().layers()[0].are_linked(1, 2));
    let tag = Tag { from: 1, to: 2, name: "t".into(), ..app.document().suggest_tag() };
    app.project.doc.add_tag(tag);
    let frame = |app: &mut App, name: &str| {
        done(app, &format!("app.command.{name}()"));
        app.document().active_frame()
    };
    assert_eq!(["GotoFirstFrameInTag", "GotoNextFrameWithSameTag", "GotoNextFrameWithSameTag"].map(|name| frame(&mut app, name)), [1, 2, 1]);
    done(&mut app, "app.command.GotoFrame{frame=3} app.command.GotoFrame{}");
    assert_eq!(app.document().active_frame(), 2);
    done(&mut app, "app.command.RemoveFrameTag{name='t'} app.command.RemoveFrame()");
    assert_eq!((app.document().sprite().tags().len(), app.document().sprite().frames().len()), (0, 2));
}

#[test]
fn selecting_and_the_clipboard() {
    let mut app = app();
    let bounds = |app: &App| app.document().selection().map(|selection| selection.bounds());
    done(&mut app, "app.command.MaskByColor{ui=false, color=Color(255, 0, 0)}");
    assert_eq!(bounds(&app), Some(Bounds { x: 1, y: 1, width: 2, height: 2 }));
    done(&mut app, "app.command.ModifySelection{modifier='expand', quantity=1, brush='square'}");
    assert_eq!(bounds(&app), Some(Bounds { x: 0, y: 0, width: 4, height: 4 }));
    done(&mut app, "app.command.Undo() app.command.Cut()");
    assert_eq!((bounds(&app), color_at(&app, 1, 1)), (None, TRANSPARENT));
    done(&mut app, "app.command.Paste{x=5, y=4} app.command.DeselectMask()");
    assert_eq!((color_at(&app, 5, 4), color_at(&app, 6, 5), color_at(&app, 4, 4)), (RED, RED, TRANSPARENT));
    done(&mut app, "app.command.Undo() app.command.Undo()");
    assert_eq!(color_at(&app, 5, 4), TRANSPARENT);
    done(&mut app, "app.command.Undo()");
    assert_eq!((bounds(&app).is_some(), color_at(&app, 1, 1)), (true, RED));
    // Without a selection it is about the whole cel.
    let mut app = self::app();
    assert_eq!(done(&mut app, "print(app.command.Copy(), app.command.Clear(), app.command.Clear())"), "false\ttrue\tfalse");
    assert_eq!(color_at(&app, 1, 1), TRANSPARENT);
    done(&mut app, "app.command.MaskAll()");
    assert!(bounds(&app).is_some());
    done(&mut app, "app.command.InvertMask()");
    assert_eq!(bounds(&app), None);
}

#[test]
fn color_modes_and_palettes() {
    let mut app = app();
    app.project.doc.stamp(0, 0, 1, BLUE);
    app.project.doc.commit();
    done(&mut app, "app.command.ColorQuantization{ui=false}");
    assert_eq!(app.document().sprite().palette(), [TRANSPARENT, BLUE, RED]);
    done(&mut app, "app.command.AddColor{color=Color(0, 255, 0)} app.command.PaletteSize{size=6}");
    assert_eq!(app.document().sprite().palette()[3..5], [GREEN, [0, 0, 0, 255]]);
    done(&mut app, "app.command.ChangePixelFormat{format='indexed', dithering='ordered', ['dithering-matrix']='bayer4x4'}");
    assert!(matches!(app.document().sprite().color_mode(), ColorMode::Indexed { .. }) && color_at(&app, 1, 1) == RED);
    done(&mut app, "app.command.ChangePixelFormat{format='gray', toGray='hsv'}");
    assert_eq!(color_at(&app, 1, 1), [255; 4]);
    done(&mut app, "app.command.ChangePixelFormat{format='rgb'}");
    assert_eq!(app.document().sprite().color_mode(), ColorMode::Rgb);
}

#[test]
fn effects() {
    let changed = |source: &str| {
        let mut app = app();
        (app.primary.color, app.secondary.color) = (RED, BLUE);
        done(&mut app, source);
        color_at(&app, 1, 1)
    };
    assert_eq!(changed("app.command.InvertColor()"), [0, 255, 255, 255]);
    assert_eq!(changed("app.command.InvertColor{channels=FilterChannels and 1 or 1}"), [0, 0, 0, 255]);
    assert_eq!(changed("app.command.ReplaceColor{ui=false}"), BLUE);
    assert_eq!(changed("app.command.ReplaceColor{to=Color{g=255}}"), GREEN);
    assert_eq!(changed("app.command.HueSaturation{hue=120}"), GREEN);
    assert_eq!(changed("app.command.HueSaturation{mode='hsv_add', alpha=-50}"), [255, 0, 0, 127]);
    assert_eq!(changed("app.command.HueSaturation{value=100}"), [255; 4]);
    assert_eq!(changed("app.command.ColorCurve{curve='0,255,255,0'}"), [0, 255, 255, 255]);
    assert_eq!(changed("app.command.ColorCurve{channels='r', curve={{0,0},{255,10}}}"), [10, 0, 0, 255]);
    assert_eq!(changed("app.command.BrightnessContrast{brightness=-100}")[..3], [0, 0, 0]);
    assert_eq!(changed("app.command.ConvolutionMatrix{fromResource='negative'}"), [0, 255, 255, 255]);
    assert_eq!(changed("app.command.Despeckle{width=5, height=5}")[3], 255);
    let mut app = app();
    done(&mut app, "app.command.Outline{color=Color(0, 255, 0), matrix='horizontal'}");
    assert_eq!([(0, 1), (1, 0), (3, 1), (1, 1)].map(|(x, y)| color_at(&app, x, y)), [GREEN, TRANSPARENT, GREEN, RED]);
    done(&mut app, "app.command.Undo()");
    assert_eq!(color_at(&app, 0, 1), TRANSPARENT);
}

#[test]
fn files() {
    let folder = Folder::new("files");
    let mut app = app();
    let (own, png) = (folder.path("a.aseprite"), folder.path("a.png"));
    done(&mut app, &format!("print(app.command.SaveFile()) app.command.SaveFileAs{{filename='{own}'}}"));
    assert_eq!(app.project.path.as_deref(), Some(own.as_ref()));
    done(&mut app, &format!("app.command.NewFrame() app.command.SaveFileCopyAs{{filename='{png}', scale=2, tag=nil}}"));
    // Images of one frame are numbered, and the sprite stays what it was.
    assert!(app.project.path.as_deref() == Some(own.as_ref()) && app.document().is_modified());
    let read = |name: &str| images::decode(name.as_ref(), &std::fs::read(folder.path(name)).unwrap()).unwrap().0;
    assert_eq!((read("a1.png").width(), read("a2.png").height()), (16, 12));
    done(&mut app, &format!("app.command.SaveFileCopyAs{{filename='{}', bounds=Rectangle(1, 1, 2, 1), fromFrame=1, toFrame=1}}", folder.path("part.png")));
    assert_eq!((read("part.png").width(), read("part.png").height()), (2, 1));
    done(&mut app, "app.command.SaveFile() app.command.CloseFile()");
    assert_eq!(done(&mut app, &format!("app.command.OpenFile{{filename='{own}'}} print(app.sprite.width)")), "8");
    assert_eq!(app.document().sprite().frames().len(), 2);
    let text = run(&mut app, &format!("print(app.command.OpenFile{{filename='{}'}})", folder.path("none.png")));
    assert!(text.starts_with("! Could not open") && text.ends_with("false"), "{text}");
    // The images go on from the first one.
    done(&mut app, &format!("app.command.OpenFile{{filename='{}'}}", folder.path("a1.png")));
    assert_eq!((size(&app), app.document().sprite().frames().len()), ((16, 12), 2));
    done(&mut app, &format!("app.command.CloseFile() app.command.OpenFile{{filename='{}', sequence='no'}}", folder.path("a1.png")));
    assert_eq!(app.document().sprite().frames().len(), 1);
}

#[test]
fn sheets_masks_and_palettes() {
    let folder = Folder::new("sheets");
    let mut app = app();
    let [png, json, mask, palette] = ["s.png", "s.json", "m.msk", "p.gpl"].map(|name| folder.path(name));
    done(&mut app, &format!("app.command.NewFrame()
        print(app.command.ExportSpriteSheet{{ui=false, type='vertical', textureFilename='{png}', dataFilename='{json}', shapePadding=1}})"));
    let sheet = images::decode(png.as_ref(), &std::fs::read(&png).unwrap()).unwrap().0;
    assert_eq!((sheet.width(), sheet.height()), (8, 13));
    let lists = || {
        let data = std::fs::read_to_string(&json).unwrap();
        ["\"layers\"", "\"frameTags\"", "\"slices\""].map(|list| data.contains(list))
    };
    assert_eq!(lists(), [true; 3]);
    done(&mut app, &format!("app.command.ExportSpriteSheet{{ui=false, dataFilename='{json}', listLayers=false, listTags=false}}"));
    assert_eq!(lists(), [false, false, true]);
    done(&mut app, &format!("app.command.OpenFile{{filename='{png}'}}
        app.command.ImportSpriteSheet{{ui=false, type=2, frameBounds=Rectangle(0, 0, 8, 6), padding=Size(0, 1)}}"));
    assert_eq!((size(&app), app.document().sprite().frames().len(), color_at(&app, 1, 1)), ((8, 6), 2, RED));

    app.project.doc.select(Selection::combine(None, Selection::rect(Bounds { x: 2, y: 2, width: 3, height: 1 }), Combine::Replace));
    done(&mut app, &format!("app.command.SaveMask{{filename='{mask}'}} app.command.MaskAll() app.command.LoadMask{{filename='{mask}'}}"));
    assert_eq!(app.document().selection().unwrap().bounds().width, 3);
    app.project.doc.set_palette(&[RED, GREEN], false);
    done(&mut app, &format!("app.command.SavePalette{{filename='{palette}'}} app.command.LoadPalette{{preset='default'}} app.command.LoadPalette{{filename='{palette}'}}"));
    assert_eq!(app.document().sprite().palette(), [RED, GREEN]);
}

#[test]
fn scripts_wait_for_dialogs() {
    let mut app = app();
    app.scripts.headless = false;
    app.run_script("Test", "app.command.SpriteSize{width=20} print(app.sprite.width) app.command.SpriteSize{ui=false, width=9} print(app.sprite.width)", "=test", &[]);
    app.follow_scripts(&app.ctx.clone());
    app.follow_scripts(&app.ctx.clone());
    assert!(matches!(app.dialog, Some(Dialog::SpriteSize(_))) && app.scripts.lines.is_empty());
    app.dialog = None;
    follow(&mut app);
    let lines: Vec<&str> = app.scripts.lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(lines, ["8", "9"]);
}

#[test]
fn views_and_tools_follow_with_a_window() {
    let mut app = app();
    app.scripts.headless = false;
    let mut told = |source: &str| {
        app.run_script("Test", source, "=test", &[]);
        follow(&mut app);
        assert!(!app.scripts.failed);
        app.project.canvas.zoom()
    };
    assert_eq!(told("app.command.Zoom{action='set', percentage=400}"), 4.0);
    assert!(told("app.command.Zoom{action='in'}") > 4.0);
    told("app.command.ScrollCenter() app.command.SetInkType{type='shading'} app.command.SwapCheckerboardColors() app.command.SymmetryMode{orientation='vertical'} app.command.SetPlaybackSpeed{multiplier=2}");
    assert!(app.document().symmetry().top_bottom && app.playback.speed == 200);
    let center = app.project.canvas.pixel_at(app.canvas_rect.center(), app.canvas_rect);
    assert_eq!(center, (4, 3));
}

#[test]
fn canceling_ends_the_selection() {
    let mut app = app();
    app.project.doc.select_all();
    done(&mut app, "app.command.Cancel{type='noop'}");
    assert!(app.document().selection().is_some());
    done(&mut app, "app.command.Cancel()");
    assert!(app.document().selection().is_none());
}

#[test]
fn filling_stops_at_a_grid_that_shows() {
    let mut app = app();
    app.project.doc.set_grid(sprite_core::Grid { width: 2, height: 2, ..app.document().sprite().grid() });
    done(&mut app, "app.preferences.tool('paint_bucket').floodfill.stop_at_grid = 1");
    let fill = "app.useTool{ tool='paint_bucket', color=Color(0, 255, 0), points={ {5, 3} } }";
    let greens = |app: &App| app.document().sprite().flatten(0).pixels().iter().filter(|color| **color == GREEN).count();
    done(&mut app, &format!("app.command.ShowGrid() assert(app.preferences.document(app.sprite).show.grid) {fill}"));
    assert_eq!(greens(&app), 4);
    done(&mut app, &format!("app.command.Undo() app.command.ShowGrid() {fill}"));
    assert!(greens(&app) > 4);
}

#[test]
fn a_background_can_have_the_transparent_entry() {
    let mut app = app();
    done(&mut app, "app.command.ChangePixelFormat{format='indexed'}");
    app.secondary = Ink { color: TRANSPARENT, index: Some(0) };
    done(&mut app, "app.command.BackgroundFromLayer()");
    let sprite = app.document().sprite();
    assert!(sprite.is_background(0));
    assert_eq!(sprite.layers()[0].cel(0).pixels()[0], [0, 0, 0, 255]);
    done(&mut app, "app.useTool{ tool='pencil', color=Color{index=2}, points={ {0, 0} } }");
    assert_ne!(app.document().sprite().layers()[0].cel(0).pixels()[0][0], 0);
    done(&mut app, "app.useTool{ tool='pencil', color=Color{index=0}, ink=1, points={ {0, 0} } }");
    assert_eq!(app.document().sprite().layers()[0].cel(0).pixels()[0], [0, 0, 0, 255]);
}
