//! What belongs to a sprite as a whole.

use crate::{Document, Sprite, UserData};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpriteProperties {
    /// The color, text and custom properties.
    pub user_data: UserData,
}

impl Sprite {
    pub fn properties(&self) -> SpriteProperties {
        SpriteProperties { user_data: self.user_data.clone() }
    }
}

impl Document {
    pub fn set_sprite_properties(&mut self, new: SpriteProperties) {
        if new != self.sprite().properties() {
            self.edit(None, |state| state.sprite.user_data = new.user_data);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_have_user_data() {
        let mut doc = Document::new(4, 4);
        let before = doc.sprite().properties();
        let user_data = UserData { text: "hero".into(), ..UserData::default() };
        doc.set_sprite_properties(SpriteProperties { user_data: user_data.clone() });
        assert_eq!(doc.sprite().properties().user_data, user_data);
        // Images have no room for it.
        assert!(!doc.sprite().is_flat());
        // Nothing to do is nothing to undo.
        doc.set_sprite_properties(doc.sprite().properties());
        doc.undo();
        assert_eq!(doc.sprite().properties(), before);
        assert!(doc.sprite().is_flat());
    }
}
