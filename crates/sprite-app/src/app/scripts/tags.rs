//! Tags for scripts.

use mlua::{MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Direction, Document, Tag};

use super::{
    frames::FrameRef,
    geometry::{text, whole},
    values::{List, Listed, frame_place},
    parts::{SpriteRef, gone, is_same},
};

/// A tag, by its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TagRef {
    pub(super) sprite: SpriteRef,
    pub(super) key: u64,
}

impl Listed for TagRef {
    const LIST: &'static str = "Tags";
}

impl TagRef {
    fn new(sprite: SpriteRef, tag: &Tag) -> Self {
        Self { sprite, key: tag.key.number() }
    }

    fn find(self, doc: &Document) -> mlua::Result<usize> {
        doc.sprite().tags().iter().position(|tag| tag.key.number() == self.key).ok_or_else(|| gone("tag"))
    }

    fn read<R>(self, read: impl FnOnce(&Tag) -> R) -> mlua::Result<R> {
        self.sprite.doc(|doc| Ok(read(&doc.sprite().tags()[self.find(doc)?])))
    }

    fn change(self, change: impl FnOnce(&mut Tag)) -> mlua::Result<()> {
        self.sprite.change(|doc| {
            let index = self.find(doc)?;
            let mut tag = doc.sprite().tags()[index].clone();
            change(&mut tag);
            doc.set_tag(index, tag);
            Ok(())
        })
    }
}

/// The innermost tag around the active frame.
pub(super) fn active(sprite: SpriteRef, doc: &Document) -> Option<TagRef> {
    let around = doc.sprite().tags().iter().filter(|tag| tag.contains(doc.active_frame()));
    around.min_by_key(|tag| tag.to - tag.from).map(|tag| TagRef::new(sprite, tag))
}

/// A frame as a script gives it. What is out of range is moved into it later.
fn given(value: &Value) -> usize {
    usize::try_from(frame_place(value)).unwrap_or(0)
}

impl UserData for TagRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Tag");
        super::notes::fields(fields);
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("fromFrame", |_, this| Ok(FrameRef::new(this.sprite, this.read(|tag| tag.from)?)));
        fields.add_field_method_set("fromFrame", |_, this, value: Value| {
            this.change(|tag| (tag.from, tag.to) = (given(&value), given(&value).max(tag.to)))
        });
        fields.add_field_method_get("toFrame", |_, this| Ok(FrameRef::new(this.sprite, this.read(|tag| tag.to)?)));
        fields.add_field_method_set("toFrame", |_, this, value: Value| {
            this.change(|tag| (tag.from, tag.to) = (given(&value).min(tag.from), given(&value)))
        });
        fields.add_field_method_get("frames", |_, this| this.read(|tag| tag.to - tag.from + 1));
        fields.add_field_method_get("name", |_, this| this.read(|tag| tag.name.clone()));
        fields.add_field_method_set("name", |_, this, name: String| this.change(|tag| tag.name = name));
        fields.add_field_method_get("aniDir", |_, this| {
            this.read(|tag| Direction::ALL.iter().position(|direction| *direction == tag.direction))
        });
        fields.add_field_method_set("aniDir", |_, this, value: Value| {
            let direction = whole(&value).and_then(|value| Direction::ALL.get(usize::try_from(value).ok()?));
            let direction = *direction.ok_or_else(|| mlua::Error::runtime("There is no such direction."))?;
            this.change(|tag| tag.direction = direction)
        });
        fields.add_field_method_get("repeats", |_, this| this.read(|tag| tag.repeat));
        fields.add_field_method_set("repeats", |_, this, value: Value| {
            this.change(|tag| tag.repeat = whole(&value).unwrap_or(0).clamp(0, u16::MAX.into()) as u16)
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        super::notes::methods(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}

pub(super) fn sprite_fields<F: UserDataFields<SpriteRef>>(fields: &mut F) {
    fields.add_field_method_get("tags", |_, this| {
        this.doc(|doc| {
            let mut tags: Vec<&Tag> = doc.sprite().tags().iter().collect();
            // Those around others come first.
            tags.sort_by_key(|tag| (tag.from, std::cmp::Reverse(tag.to)));
            Ok(List(tags.into_iter().map(|tag| TagRef::new(*this, tag)).collect()))
        })
    });
}

pub(super) fn sprite_methods<M: UserDataMethods<SpriteRef>>(methods: &mut M) {
    methods.add_method("newTag", |_, this, (from, to): (Value, Value)| {
        let (from, to) = (given(&from), given(&to));
        this.change(|doc| {
            let tag = Tag {
                name: "Tag".into(),
                from: from.min(to),
                to: from.max(to),
                direction: Direction::Forward,
                repeat: 0,
                color: [0, 0, 0, 255],
                text: String::new(),
                properties: Default::default(),
                extensions: Default::default(),
                key: Default::default(),
            };
            doc.add_tag(tag);
            let tags = doc.sprite().tags();
            Ok(TagRef::new(*this, &tags[tags.len() - 1]))
        })
    });
    methods.add_method("deleteTag", |_, this, which: Value| {
        let tag = which.as_userdata().and_then(|data| data.borrow::<TagRef>().ok().map(|tag| *tag));
        if tag.is_some_and(|tag| tag.sprite != *this) {
            return Err(mlua::Error::runtime("the tag doesn't belong to the sprite"));
        }
        this.change(|doc| {
            let index = match (tag, text(&which)) {
                (Some(tag), _) => tag.find(doc)?,
                (None, name) => {
                    let found = doc.sprite().tags().iter().position(|tag| Some(&tag.name) == name.as_ref());
                    found.ok_or_else(|| mlua::Error::runtime("tag not found"))?
                }
            };
            doc.remove_tag(index);
            Ok(())
        })
    });
}

#[cfg(test)]
mod tests {
    use super::super::tests::{run, with_frames};

    #[test]
    fn tags_are_added_changed_and_deleted() {
        let mut app = with_frames(8);
        let steps = app.project.doc.current_step();
        let text = run(&mut app, "local s = app.sprite
            local b, a, c = s:newTag(3, 4), s:newTag(1, 8), s:newTag(1, 2)
            print(#s.tags, a == s.tags[1], c == s.tags[2], b == s.tags[3], s.tags[4], app.tag == c)
            print(a.name, a.frames, a.aniDir, a.repeats, a.sprite == s, a.fromFrame.frameNumber, a.nothing)
            a.fromFrame = 5 a.toFrame = s.tags[1].fromFrame print(a.fromFrame.frameNumber, a.toFrame.frameNumber)
            a.toFrame = 99 a.name = 'Walk' a.aniDir = 3 a.repeats = -4 print(a.toFrame.frameNumber, a.name, a.aniDir, a.repeats)
            a.repeats = 1e9 print(a.repeats, pcall(function() a.aniDir = 4 end))");
        assert_eq!(
            text,
            "3\ttrue\ttrue\ttrue\tnil\ttrue\nTag\t8\t0\t0\ttrue\t1\tnil\n1\t1\n8\tWalk\t3\t0\n65535\tfalse\ttest:7: There is no such direction."
        );
        // The number of times it plays was the same once.
        assert_eq!(app.project.doc.current_step(), steps + 9);
        let text = run(&mut app, "local s = app.sprite
            for i, tag in ipairs(s.tags) do if tag.name == 'Tag' then s:deleteTag(tag) kept = tag end end
            print(#s.tags, pcall(function() return kept.name end))
            app.undo() print(#s.tags, kept.name)
            s:deleteTag('Walk') print(#s.tags, pcall(s.deleteTag, s, 'Walk'))");
        assert_eq!(text, "1\tfalse\ttest:3: This tag is gone.\n2\tTag\n1\tfalse\ttest:5: tag not found");
    }
}
