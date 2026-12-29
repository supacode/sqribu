//! Color profiles: what the numbers of colors stand for. The same numbers can be
//! a stronger red with one than with another.

use std::{fmt, sync::Arc};

use crate::{Sprite, memory::Parts};

/// Longer names are cut off.
const LONGEST_NAME: usize = 100;

/// A gamma of 1, the way files have it.
const ONE: f64 = 65536.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ColorProfile {
    /// Nobody knows. Such colors are shown as they are, and never converted.
    None,
    /// What images have unless they say otherwise.
    #[default]
    Srgb,
    /// The same colors, but with a simple gamma, in 1/65536. With a gamma of 1 that
    /// is linear sRGB.
    Gamma(i32),
    Icc(IccProfile),
}

/// A profile as files have it. It may be one that is damaged, or for something
/// else than colors on a screen, and is kept all the same.
#[derive(Clone)]
pub struct IccProfile(Arc<Contents>);

struct Contents {
    name: String,
    bytes: Vec<u8>,
}

/// What the colors of a profile are made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Rgb,
    Gray,
    /// Inks, for example.
    Other,
}

/// Why colors can't be converted. Each has the name of the profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileError {
    /// It is damaged, or of a rare kind.
    Unusable(String),
    /// Only for sprites that are grayscale.
    OnlyGrays(String),
    /// For something like the inks of a printer.
    OtherColors(String),
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unusable(name) => write!(f, "The color profile “{name}” is damaged or of an unknown kind."),
            Self::OnlyGrays(name) => write!(f, "The color profile “{name}” is only for grayscale sprites."),
            Self::OtherColors(name) => write!(f, "The color profile “{name}” is not for red, green and blue."),
        }
    }
}

impl std::error::Error for ProfileError {}

impl PartialEq for IccProfile {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.bytes == other.0.bytes
    }
}

impl Eq for IccProfile {}

impl fmt::Debug for IccProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({} bytes)", self.0.name, self.0.bytes.len())
    }
}

fn number(bytes: &[u8], at: usize) -> Option<usize> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
}

/// What a profile calls itself.
fn read_name(bytes: &[u8]) -> Option<String> {
    // After the header comes a list of the parts.
    let count = number(bytes, 128)?.min(1000);
    let place = (0..count).map(|index| 132 + 12 * index).find(|place| bytes.get(*place..place + 4) == Some(b"desc"))?;
    let (start, length) = (number(bytes, place + 4)?, number(bytes, place + 8)?);
    let part = bytes.get(start..start.checked_add(length)?)?;
    let name: String = match part.get(..4)? {
        b"desc" => {
            let text = part.get(12..12_usize.checked_add(number(part, 8)?)?)?;
            String::from_utf8_lossy(text).into_owned()
        }
        // In several languages.
        b"mluc" => {
            let entries = (0..number(part, 8)?.min(1000)).map(|index| 16 + 12 * index);
            let mut entries = entries.take_while(|entry| *entry + 12 <= part.len());
            let first = entries.clone().next()?;
            let entry = entries.find(|entry| part.get(*entry..entry + 2) == Some(b"en")).unwrap_or(first);
            let (length, start) = (number(part, entry + 4)?, number(part, entry + 8)?);
            let units = part.get(start..start.checked_add(length)?)?.as_chunks().0.iter();
            let units: Vec<u16> = units.take(LONGEST_NAME).map(|pair| u16::from_be_bytes(*pair)).collect();
            String::from_utf16_lossy(&units)
        }
        _ => return None,
    };
    let name = name.split('\0').next().unwrap_or_default();
    let name: String = name.chars().filter(|c| !c.is_control()).take(LONGEST_NAME).collect();
    Some(name.trim().to_owned()).filter(|name| !name.is_empty())
}

impl IccProfile {
    /// Takes any bytes. [`crate::ProfileConversion`] tells if they are of use.
    pub fn new(bytes: Vec<u8>) -> Self {
        let name = read_name(&bytes).unwrap_or_else(|| "Unnamed profile".into());
        Self(Arc::new(Contents { name, bytes }))
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// Just as they were in the file.
    pub fn bytes(&self) -> &[u8] {
        &self.0.bytes
    }

    pub(crate) fn kind(&self) -> Kind {
        match self.0.bytes.get(16..20) {
            Some(b"RGB ") => Kind::Rgb,
            Some(b"GRAY") => Kind::Gray,
            _ => Kind::Other,
        }
    }
}

impl ColorProfile {
    /// A profile from a file, unless there is nothing in it.
    pub(crate) fn embedded(bytes: Vec<u8>) -> Self {
        if bytes.is_empty() { Self::None } else { Self::Icc(IccProfile::new(bytes)) }
    }

    pub fn name(&self) -> String {
        match self {
            Self::None => "None".into(),
            Self::Srgb => "sRGB".into(),
            Self::Gamma(65536) => "Linear sRGB".into(),
            Self::Gamma(gamma) => format!("sRGB with gamma {}", (f64::from(*gamma) / ONE * 100.0).round() / 100.0),
            Self::Icc(profile) => profile.name().into(),
        }
    }

    /// Whether colors are just what files without a profile have.
    pub fn is_plain(&self) -> bool {
        matches!(self, Self::None | Self::Srgb)
    }

    pub(crate) fn is_for_grays(&self) -> bool {
        matches!(self, Self::Icc(profile) if profile.kind() == Kind::Gray)
    }

    pub(crate) fn count(&self, parts: &mut Parts) {
        if let Self::Icc(profile) = self {
            parts.share(&profile.0, profile.0.name.len() + profile.0.bytes.len());
        }
    }
}

impl Sprite {
    pub fn color_profile(&self) -> &ColorProfile {
        &self.color_profile
    }

    /// Says what the colors stand for, without changing any.
    pub fn set_color_profile(&mut self, profile: ColorProfile) {
        self.color_profile = profile;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A part that starts with its kind, after a header and the list of parts.
    fn with_name(part: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; 128];
        bytes[16..20].copy_from_slice(b"RGB ");
        bytes.extend([0, 0, 0, 1]);
        bytes.extend(b"desc");
        bytes.extend(144_u32.to_be_bytes());
        bytes.extend((part.len() as u32).to_be_bytes());
        bytes.extend(part);
        bytes
    }

    #[test]
    fn profiles_have_names() {
        let old = with_name(b"desc\0\0\0\0\0\0\0\x08Monitor\0and more");
        assert_eq!(IccProfile::new(old.clone()).name(), "Monitor");
        let mut texts = b"mluc\0\0\0\0\0\0\0\x02\0\0\0\x0C".to_vec();
        texts.extend(b"deDE\0\0\0\x04\0\0\0\x28enUS\0\0\0\x06\0\0\0\x2C");
        texts.extend([0, b'J', 0, b'a', 0, b'Y', 0, b'e', 0, b's']);
        assert_eq!(IccProfile::new(with_name(&texts)).name(), "Yes");
        // Any part can be missing.
        for length in 0..old.len() {
            IccProfile::new(old[..length].to_vec());
            IccProfile::new(with_name(&texts[..length.min(texts.len())]));
        }
        assert_eq!(IccProfile::new(vec![255; 400]).name(), "Unnamed profile");
        assert_eq!(IccProfile::new(b"nothing".to_vec()).kind(), Kind::Other);
        assert_eq!(ColorProfile::embedded(old).name(), "Monitor");
        assert_eq!(ColorProfile::embedded(Vec::new()), ColorProfile::None);
    }

    #[test]
    fn gamma_has_a_name() {
        assert_eq!(ColorProfile::Gamma(65536).name(), "Linear sRGB");
        assert_eq!(ColorProfile::Gamma(144_179).name(), "sRGB with gamma 2.2");
    }
}
