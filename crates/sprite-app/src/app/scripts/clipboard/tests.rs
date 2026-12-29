use eframe::egui::{Color32, OutputCommand, RawInput};

use super::{super::tests::ran, *};

/// An app with a window that has something on the clipboard of the system, which is
/// only a pretended one.
struct Window {
    app: App,
    there: Option<Event>,
    /// Whether it was asked for in the last frame.
    asked: bool,
}

impl Window {
    fn new() -> Self {
        Self { app: App::new(&Context::default()), there: None, asked: false }
    }

    /// A frame, with what the system says and takes.
    fn frame(&mut self) {
        let events = self.there.clone().filter(|_| std::mem::take(&mut self.asked)).into_iter().collect();
        let ctx = self.app.ctx.clone();
        let mut output = ctx.run_ui(RawInput { events, ..Default::default() }, |ui| {
            self.app.follow_scripts(ui.ctx());
            let is_paste = |event: &Event| matches!(event, Event::Paste(_) | Event::PasteImage(_));
            assert!(!ui.input(|i| i.events.iter().any(is_paste)), "Something else could paste it.");
        });
        output.textures_delta.clear();
        self.asked = output.viewport_output.values().any(|output| output.commands.contains(&ViewportCommand::RequestPaste));
        for command in output.platform_output.commands {
            self.there = match command {
                OutputCommand::CopyText(text) => Some(Event::Paste(text)).filter(|event| *event != Event::Paste(String::new())),
                OutputCommand::CopyImage(image) => Some(Event::PasteImage(Arc::new(image))),
                _ => continue,
            };
        }
    }

    /// Goes on until everything is done or asked, and says what is asked.
    fn follow(&mut self) -> String {
        for _ in 0..100 {
            self.frame();
            let scripts = &self.app.scripts;
            if scripts.needs_dialog() || !scripts.waits_for_clipboard() && scripts.ready.is_empty() {
                // What was copied last arrives with the frame.
                return match scripts.asking.last().and_then(|run| run.waits.as_ref()) {
                    Some(Request::Access(ask)) => ask.need.in_words(),
                    _ => String::new(),
                };
            }
        }
        panic!("It does not end.");
    }

    fn run(&mut self, source: &str) -> String {
        self.app.scripts.lines.clear();
        self.app.run_script("Test", source, "=test", &[]);
        self.follow()
    }

    fn allow(&mut self) -> String {
        self.app.answer_access(true);
        self.follow()
    }

    fn text(&self) -> String {
        self.app.scripts.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n")
    }
}

const SEE: &str = "see what is on the clipboard";
const CHANGE: &str = "change what is on the clipboard";

#[test]
fn without_a_window_scripts_have_their_own() {
    let source = "local c = app.clipboard
        print(c.hasText, c.hasImage, c.text, c.image, next(c.content), c.other)
        c.text = 'a' print(c.hasText, c.text, c.content.text, c.image)
        c.text = 12 print(c.text)
        app.clipboard.clear() print(c.hasText)
        local image = Image(2, 1, ColorMode.INDEXED) image:putPixel(1, 0, 3)
        c.image = image print(c.hasImage, c.hasText, c.text, c.image:isEqual(image), c.image.colorMode == ColorMode.INDEXED)
        image:putPixel(0, 0, 1) print(c.image:isEqual(image))
        c.content = { image=image, palette=Palette(5), selection=Selection(3, 4, 2, 1) }
        print(#c.content.palette, c.content.selection.bounds.x, c.content.tileset)
        local set = Sprite(8, 8):newTileset()
        c.content = { image=image, tileset=set } print(c.content.tileset == set)
        app.sprite:close() print(c.content.tileset)
        c.content = {} print(c.hasImage)";
    assert_eq!(ran(source).1, "false\tfalse\tnil\tnil\tnil\tnil\ntrue\ta\ta\tnil\n12\nfalse\ntrue\tfalse\tnil\ttrue\ttrue\nfalse\n5\t3\tnil\ntrue\nnil\nfalse");
    // Commands use the same one.
    let source = "Sprite(3, 2) app.image:clear(Color(255, 0, 0)) app.command.MaskAll() app.command.Copy()
        print(app.clipboard.image.width, app.clipboard.hasText)
        app.clipboard.image = Image(1, 1) app.command.NewFile{ fromClipboard=true } print(app.sprite.width)
        app.clipboard.clear() print(app.command.NewFile{ fromClipboard=true })";
    assert_eq!(ran(source).1, "3\tfalse\n1\nfalse");
    for (source, problem) in [
        ("content = 1", "clipboard content must be a table"),
        ("content = { image=1 }", "invalid image provided"),
        ("content = { selection={} }", "invalid selection provided"),
        ("content = { palette='x' }", "invalid palette provided"),
        ("content = { tileset=1 }", "invalid tileset provided"),
        ("content = { text='' }", "invalid text provided"),
        ("content = { text='x', image=Image(1, 1) }", "can't set both image and text at the same time"),
        ("image = nil", "invalid image"),
        ("other = 1", "The clipboard has no field other that can be set."),
    ] {
        assert!(ran(&format!("app.clipboard.{source}")).1.ends_with(problem), "{source}");
    }
}

#[test]
fn the_clipboard_of_the_system_is_asked_for_and_guarded() {
    let mut window = Window::new();
    // Nothing comes from an empty one, and whether there is something is no secret.
    assert_eq!(window.run("print(app.clipboard.hasText, app.clipboard.hasImage)"), "");
    assert_eq!(window.text(), "false\tfalse");
    window.there = Some(Event::Paste("secret".into()));
    assert_eq!(window.run("print(app.clipboard.hasText, app.clipboard.hasImage)"), "");
    assert_eq!(window.text(), "true\tfalse");
    assert_eq!(window.run("print(app.clipboard.text)"), SEE);
    assert_eq!(window.text(), "");
    assert_eq!((window.allow(), window.text()), (String::new(), "secret".into()));
    // Once is once, and what was read for a script that was stopped is gone.
    assert_eq!(window.run("print(app.clipboard.content.text) print(app.clipboard.text)"), SEE);
    assert_eq!(window.allow(), SEE);
    window.app.answer_access(false);
    window.follow();
    assert!(window.app.scripts.clipboard.said.is_none());

    assert_eq!(window.run("app.clipboard.text = 'mine'"), CHANGE);
    assert_eq!(window.there, Some(Event::Paste("secret".into())));
    window.allow();
    assert_eq!(window.there, Some(Event::Paste("mine".into())));
    assert_eq!(window.run("app.clipboard.clear()"), CHANGE);
    window.allow();
    assert_eq!(window.there, None);
    // Where a script can't wait there is no answer.
    window.run("print(pcall(table.sort, { 1, 2 }, function() return app.clipboard.hasText end))");
    assert!(window.text().starts_with("false"));
}

#[test]
fn pictures_come_back_as_they_were() {
    let mut window = Window::new();
    let source = "image = Image(2, 1, ColorMode.INDEXED) image:putPixel(1, 0, 3)
        local palette = Palette(4) palette:setColor(3, Color(255, 0, 0))
        app.clipboard.content = { image=image, palette=palette, selection=Selection(1, 2, 2, 1) }";
    assert_eq!((window.run(source), window.allow()), (CHANGE.into(), String::new()));
    let Some(Event::PasteImage(shown)) = window.there.clone() else {
        panic!("There is no picture.");
    };
    assert_eq!(shown.pixels(), [Color32::TRANSPARENT, Color32::from_rgb(255, 0, 0)]);
    let read = "local c = app.clipboard.content print(c.image:isEqual(image), c.image.colorMode, #c.palette, c.selection and c.selection.bounds.y)";
    assert_eq!((window.run(read), window.allow(), window.text()), (SEE.into(), String::new(), "true\t2\t4\t2".into()));
    // The app pastes it where it was.
    let everything = sprite_core::Bounds { x: 0, y: 0, width: 32, height: 32 };
    let clip = window.app.clip.take().unwrap();
    window.app.project.doc.paste(&clip, everything);
    assert_eq!(window.app.document().sprite().color_at(0, 2, 2), Some([255, 0, 0, 255]));
    // Something from elsewhere is only colors.
    window.there = Some(Event::PasteImage(Arc::new(ColorImage::filled([3, 2], Color32::GREEN))));
    let read = "local i = app.clipboard.image print(i.width, i.height, i.colorMode, i:getPixel(2, 1) == app.pixelColor.rgba(0, 255, 0))";
    assert_eq!((window.run(read), window.allow(), window.text()), (SEE.into(), String::new(), "3\t2\t0\ttrue".into()));
    // As is what the user has copied with the app.
    window.app.project.doc.select(Selection::rect(sprite_core::Bounds { x: 2, y: 2, width: 1, height: 1 }));
    window.app.copy();
    window.frame();
    let read = "local c = app.clipboard.content print(c.image.width, c.selection.bounds.x, c.text)";
    assert_eq!((window.run(read), window.allow(), window.text()), (SEE.into(), String::new(), "1\t2\tnil".into()));
}
