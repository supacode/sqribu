//! Names of files that are written, by patterns with marks.

use std::path::Path;

use sprite_core::{Sprite, fill_in};

/// Marks that make a file name a pattern for all open files.
const FOR_ALL: [&str; 12] = [
    "{fullname}", "{path}", "{name}", "{title}", "{extension}", "{layer}", "{group}", "{slice}", "{tag}", "{outertag}", "{frame}", "{tagframe}",
];

pub(super) fn is_pattern(name: &str) -> bool {
    FOR_ALL.iter().any(|mark| name.contains(mark))
}

pub(super) fn has_frame(pattern: &str) -> bool {
    pattern.contains("{frame") || pattern.contains("{tagframe")
}

/// Splits off the extension, with its dot.
fn split(pattern: &str) -> (&str, &str) {
    let name = pattern.rfind(['/', std::path::MAIN_SEPARATOR]).map_or(0, |slash| slash + 1);
    match pattern[name..].rfind('.') {
        // Names can start with a dot.
        Some(dot) if dot > 0 => pattern.split_at(name + dot),
        _ => (pattern, ""),
    }
}

/// Adds something at the end of the name, before the extension.
pub(super) fn with_suffix(name: &str, suffix: &str) -> String {
    let (stem, extension) = split(name);
    format!("{stem}{suffix}{extension}")
}

/// Numbers the frames. They go on from a number that is at the end already.
pub(super) fn with_frame(name: &str) -> String {
    let (stem, extension) = split(name);
    let start = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &stem[start.len()..];
    let digits = if digits.is_empty() { "1" } else { digits };
    format!("{start}{{frame{digits}}}{extension}")
}

/// What an image is of.
#[derive(Clone, Copy, Default)]
pub(super) struct About {
    pub(super) layer: Option<usize>,
    pub(super) slice: Option<usize>,
    pub(super) tag: Option<usize>,
    /// Which one it is in the sprite, and its number among those written. `None`
    /// for animations.
    pub(super) frame: Option<(usize, usize)>,
}

/// Replaces the marks. Those for the file go by `file`. The names of layers and
/// others can't lead to other folders.
pub(super) fn fill(pattern: &str, file: &Path, sprite: &Sprite, about: About) -> String {
    let text = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let tags = || sprite.tags().iter().filter(|tag| about.frame.is_some_and(|(frame, _)| tag.contains(frame)));
    let own = about.tag.map(|tag| &sprite.tags()[tag]);
    let inner = own.or_else(|| tags().min_by_key(|tag| tag.to - tag.from));
    let outer = own.or_else(|| tags().max_by_key(|tag| tag.to - tag.from));
    fill_in(pattern, |mark| {
        Some(match mark {
            "fullname" => file.to_string_lossy().into_owned(),
            "path" => match file.parent().filter(|folder| !folder.as_os_str().is_empty()) {
                Some(folder) => folder.to_string_lossy().into_owned(),
                None => ".".to_owned(),
            },
            "name" => text(file.file_name()),
            "title" => text(file.file_stem()),
            "extension" => text(file.extension()),
            "tag" | "innertag" => safe(inner.map(|tag| tag.name.as_str())),
            "outertag" => safe(outer.map(|tag| tag.name.as_str())),
            "layer" => safe(about.layer.map(|layer| sprite.layers()[layer].name.as_str())),
            "group" => {
                // A group stands for itself.
                let group = about.layer.and_then(|layer| {
                    if sprite.layers()[layer].is_group() { Some(layer) } else { sprite.parents(layer).next() }
                });
                safe(group.map(|group| sprite.layers()[group].name.as_str()))
            }
            "slice" => safe(about.slice.map(|slice| sprite.slices()[slice].name.as_str())),
            "duration" => about.frame.map_or(String::new(), |(frame, _)| sprite.frames()[frame].duration_ms.to_string()),
            _ => {
                let (digits, in_tag) = match mark.strip_prefix("tagframe") {
                    Some(digits) => (digits, true),
                    None => (mark.strip_prefix("frame")?, false),
                };
                let number = |(frame, number): (usize, usize)| match inner.filter(|_| in_tag) {
                    Some(tag) => frame.saturating_sub(tag.from),
                    None => number,
                };
                numbered(digits, about.frame.map(number))?
            }
        })
    })
}

/// The first number, with as many digits, and then on from there.
fn numbered(digits: &str, number: Option<usize>) -> Option<String> {
    let first: usize = if digits.is_empty() { 0 } else { digits.parse().ok()? };
    let Some(number) = number else {
        return Some(String::new());
    };
    let (number, length) = (first.checked_add(number)?, digits.len().min(20));
    Some(format!("{number:0length$}"))
}

fn safe(name: Option<&str>) -> String {
    name.unwrap_or_default().replace(|c: char| c.is_control() || "/\\:*?\"<>|".contains(c), "-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sprite_core::{Document, Tag};

    #[test]
    fn numbers_at_the_end_go_on() {
        assert_eq!(with_frame("a/walk.png"), "a/walk{frame1}.png");
        assert_eq!(with_frame("a.b/walk-032.png"), "a.b/walk-{frame032}.png");
        assert_eq!(with_frame("a.b/walk"), "a.b/walk{frame1}");
        assert_eq!(with_frame("x/.hidden"), "x/.hidden{frame1}");
    }

    #[test]
    fn marks_are_filled_in() {
        let mut doc = Document::new(4, 4);
        doc.add_frame(false);
        doc.add_frame(false);
        doc.add_tag(Tag { name: "a/../b".into(), from: 1, to: 2, ..doc.suggest_tag() });
        let file = Path::new("art/hero.aseprite");
        let about = About { frame: Some((2, 5)), ..About::default() };
        let name = |pattern: &str, about| fill(pattern, file, doc.sprite(), about);
        assert_eq!(name("{path}|{name}|{title}|{extension}|{fullname}", about), "art|hero.aseprite|hero|aseprite|art/hero.aseprite");
        assert_eq!(name("{tag}|{frame}|{frame01}|{tagframe1}|{duration}|{what}|{framed}", about), "a-..-b|5|06|2|100|{what}|{framed}");
        assert_eq!(name("{tag}{frame1}{duration}.gif", About::default()), ".gif");
        assert_eq!(fill("{path}/x.png", Path::new("hero.png"), doc.sprite(), about), "./x.png");
    }
}
