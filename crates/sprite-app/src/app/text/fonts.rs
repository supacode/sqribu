//! Finding the fonts to type with: the one that comes with the app, and those
//! that are installed.

use std::sync::Arc;

use fontique::{
    Attributes, Blob, Collection, CollectionOptions, FallbackKey, FontStyle, FontWeight, FontWidth, QueryFont,
    QueryStatus, Script, SourceCache, Synthesis,
};

use crate::theme;

/// The family that is always there.
pub(super) const BUILT_IN: &str = "Inter";

/// A font of a family, as bold and slanted as asked for if possible.
#[derive(Clone)]
pub(super) struct Face {
    data: Blob<u8>,
    index: u32,
    /// What the font does not have itself.
    pub(super) synthesis: Synthesis,
    pub(super) shaper: harfrust::Font,
}

impl Face {
    fn new(found: &QueryFont) -> Option<Self> {
        let (data, _) = found.blob.clone().into_raw_parts();
        let shaper = harfrust::Font::new(harfrust::font::Blob::from(data), found.index)?;
        let mut face = Self {
            data: found.blob.clone(),
            index: found.index,
            synthesis: found.synthesis,
            shaper,
        };
        if !face.variations().is_empty() {
            face.shaper = face.shaper.instance_builder().variations(face.variations()).build();
        }
        Some(face)
    }

    pub(super) fn font(&self) -> Option<skrifa::FontRef<'_>> {
        skrifa::FontRef::from_index(self.data.data(), self.index).ok()
    }

    /// Settings for fonts that can be made bolder themselves.
    pub(super) fn variations(&self) -> Vec<(skrifa::Tag, f32)> {
        let settings = self.synthesis.variation_settings().iter();
        settings.map(|(tag, value)| (skrifa::Tag::new(&tag.to_be_bytes()), *value)).collect()
    }

    pub(super) fn has(&self, letter: char) -> bool {
        use skrifa::MetadataProvider as _;
        self.font().is_some_and(|font| font.charmap().map(letter).is_some_and(|glyph| glyph.to_u32() != 0))
    }
}

pub(super) struct Fonts {
    collection: Collection,
    files: SourceCache,
    /// Looking for the installed ones takes a moment, so that waits until they
    /// are needed.
    has_installed: bool,
}

impl Default for Fonts {
    fn default() -> Self {
        let mut collection = Collection::new(CollectionOptions { system_fonts: false, shared: false });
        let family = fontique::FontInfoOverride { family_name: Some(BUILT_IN), ..Default::default() };
        collection.register_fonts(Blob::new(Arc::new(theme::INTER)), Some(family));
        Self { collection, files: SourceCache::default(), has_installed: false }
    }
}

impl Fonts {
    fn find_installed(&mut self) {
        if !std::mem::replace(&mut self.has_installed, true) {
            self.collection.load_system_fonts();
        }
    }

    /// The names of all families.
    pub(super) fn families(&mut self) -> Vec<String> {
        self.find_installed();
        // Those with a dot are for the system itself.
        let names = self.collection.family_names().filter(|name| !name.starts_with('.'));
        let mut names: Vec<_> = names.map(str::to_owned).collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        names
    }

    /// The font to type with. It is the built-in one if there is no such family.
    pub(super) fn face(&mut self, family: &str, bold: bool, italic: bool) -> Option<Face> {
        if self.collection.family_id(family).is_none() {
            self.find_installed();
        }
        [family, BUILT_IN].into_iter().find_map(|family| self.find(Some(family), None, (bold, italic), |_| true))
    }

    /// Another font for something that the chosen one does not have.
    pub(super) fn fallback(&mut self, letter: char, bold: bool, italic: bool) -> Option<Face> {
        self.find_installed();
        let script = harfrust::unicode::script(letter.into()).tag().to_be_bytes();
        self.find(None, Some(Script::from_bytes(script)), (bold, italic), |face| face.has(letter))
    }

    fn find(
        &mut self,
        family: Option<&str>,
        script: Option<Script>,
        (bold, italic): (bool, bool),
        fits: impl Fn(&Face) -> bool,
    ) -> Option<Face> {
        let mut query = self.collection.query(&mut self.files);
        query.set_families(family);
        query.set_attributes(Attributes::new(
            FontWidth::NORMAL,
            if italic { FontStyle::Italic } else { FontStyle::Normal },
            if bold { FontWeight::BOLD } else { FontWeight::NORMAL },
        ));
        if let Some(script) = script {
            query.set_fallbacks(FallbackKey::new(script, None));
        }
        let mut found = None;
        query.matches_with(|font| {
            found = Face::new(font).filter(&fits);
            if found.is_some() { QueryStatus::Stop } else { QueryStatus::Continue }
        });
        found
    }
}
