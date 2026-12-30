//! Finding the fonts to type with: the one that comes with the app, and those
//! that are installed.

use std::sync::Arc;

use eframe::egui::{FontData, FontTweak, epaint::text::VariationCoords};
use fontique::{
    Attributes, Blob, Collection, CollectionOptions, FallbackKey, FontStyle, FontWeight, FontWidth, QueryFont,
    QueryStatus, Script, SourceCache, Synthesis,
};

use crate::theme;

/// The family that is always there.
pub(in crate::app) const BUILT_IN: &str = "Inter";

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

/// How much wider than in the built-in font texts may get, and how high a line can
/// be.
const WIDEST: f32 = 1.08;
const HIGHEST_LINE: f32 = 1.5;
/// Smaller than this, nobody could read it.
const SMALLEST: f32 = 0.6;

/// As parts of the font size.
struct Measures {
    small_letters: f32,
    /// Of the letters and digits altogether.
    width: f32,
    line: f32,
}

impl Face {
    /// `None` if it has not all of the usual letters.
    fn measures(&self) -> Option<Measures> {
        use skrifa::MetadataProvider as _;
        let font = self.font()?;
        let place = font.axes().location(self.variations());
        let size = skrifa::instance::Size::new(1.0);
        let (metrics, widths) = (font.metrics(size, &place), font.glyph_metrics(size, &place));
        let (letters, outlines) = (font.charmap(), font.outline_glyphs());
        let mut width = 0.0;
        for letter in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
            let glyph = letters.map(letter).filter(|glyph| glyph.to_u32() != 0)?;
            // Some only have pictures, or are damaged.
            let drawn = skrifa::outline::DrawSettings::unhinted(size, &place);
            outlines.get(glyph)?.draw(drawn, &mut skrifa::outline::pen::NullPen).ok()?;
            width += widths.advance_width(glyph)?;
        }
        let line = metrics.ascent - metrics.descent + metrics.leading;
        Some(Measures { small_letters: metrics.x_height.unwrap_or(0.5), width, line })
    }

    /// How many times as large the font has to be to look like the usual one, and to
    /// fit where that does.
    fn scale_like(&self, usual: &Measures) -> Option<f32> {
        let Measures { small_letters, width, line } = self.measures()?;
        let alike = (usual.small_letters / small_letters).clamp(0.8, 1.25);
        let scale = alike.min(WIDEST * usual.width / width).min(HIGHEST_LINE / line);
        (scale.is_finite() && scale >= SMALLEST).then_some(scale)
    }

    fn data_for_interface(&self, scale: f32) -> FontData {
        let mut coords = VariationCoords::default();
        for (tag, value) in self.variations() {
            coords.push(tag.to_be_bytes(), value);
        }
        FontData::from_blob(self.data.clone().into_raw_parts().0, self.index).tweak(FontTweak { scale, coords, ..Default::default() })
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

    /// The regular and the bold font of a family for the interface, or why that is
    /// not possible.
    pub(super) fn for_interface(&mut self, family: &str) -> Result<[FontData; 2], &'static str> {
        if self.collection.family_id(family).is_none() {
            self.find_installed();
        }
        let usual = self.face(BUILT_IN, false, false).and_then(|face| face.measures());
        let usual = usual.ok_or(t!("text.fonts.this_font_cant_be_measured"))?;
        let mut found = |bold| self.find(Some(family), None, (bold, false), |_| true);
        let regular = found(false).ok_or(t!("text.fonts.this_font_cant_be_found"))?;
        let bold = found(true).unwrap_or_else(|| regular.clone());
        let suits = |face: &Face| face.scale_like(&usual).map(|scale| face.data_for_interface(scale));
        let regular = suits(&regular).ok_or(t!("text.fonts.this_font_does_not_suit_the_interface"))?;
        let bold = suits(&bold).unwrap_or_else(|| regular.clone());
        Ok([regular, bold])
    }

    #[cfg(test)]
    pub(super) fn add(&mut self, family: &str, bytes: Vec<u8>) {
        let family = fontique::FontInfoOverride { family_name: Some(family), ..Default::default() };
        self.collection.register_fonts(Blob::new(Arc::new(bytes)), Some(family));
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
