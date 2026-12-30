//! What the package.json of an extension says about it.

use std::path::Path;

use sprite_core::{Json, is_plain_name, plain_path};

use crate::disk;

/// Something that an extension brings along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Part {
    pub(in crate::app) id: String,
    pub(in crate::app) name: String,
    /// Within the folder of the extension.
    pub(in crate::app) path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Kind {
    Keys,
    Languages,
    Themes,
    Palettes,
    Matrices,
    Scripts,
}

impl Kind {
    pub(super) const ALL: [Self; 6] = [Self::Scripts, Self::Palettes, Self::Matrices, Self::Keys, Self::Themes, Self::Languages];

    /// What package.json calls them.
    fn key(self) -> &'static str {
        match self {
            Self::Keys => "keys",
            Self::Languages => "languages",
            Self::Themes => "themes",
            Self::Palettes => "palettes",
            Self::Matrices => "ditheringMatrices",
            Self::Scripts => "scripts",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Keys => t!("extensions.package.shortcuts"),
            Self::Languages => t!("extensions.package.languages_which_are_not_used"),
            Self::Themes => t!("extensions.package.themes"),
            Self::Palettes => t!("extensions.package.palettes"),
            Self::Matrices => t!("extensions.package.dithering_matrices"),
            Self::Scripts => t!("extensions.package.scripts"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Package {
    /// The name of its folder too.
    pub(in crate::app) name: String,
    pub(in crate::app) title: String,
    pub(in crate::app) version: String,
    pub(super) description: String,
    pub(super) author: String,
    parts: Vec<(Kind, Part)>,
}

impl Package {
    pub(super) fn parse(text: &str) -> Result<Self, String> {
        let json = Json::parse(text).map_err(|problem| t!("extensions.package.its_package_json_is_damaged_problem", problem = problem))?;
        // Each is shown in one line.
        let text = |value: &Json| -> String {
            let text = value.text().unwrap_or_default();
            text.split(char::is_control).map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
        };
        let name = json.get("name").text().unwrap_or_default();
        if name.is_empty() {
            return Err(t!("extensions.package.its_package_json_has_no_name_for").to_owned());
        }
        if !is_plain_name(name) || name.starts_with('.') || name.len() > 100 {
            return Err(t!("extensions.package.extensions_cant_have_a_name_like_name", name = name));
        }
        let author = json.get("author");
        let mut package = Self {
            name: name.to_owned(),
            title: text(json.get("displayName")),
            version: text(json.get("version")),
            description: text(json.get("description")),
            author: text(if author.text().is_some() { author } else { author.get("name") }),
            parts: Vec::new(),
        };
        if package.title.is_empty() {
            name.clone_into(&mut package.title);
        }
        for kind in Kind::ALL {
            let list = json.get("contributes").get(kind.key());
            // A single script needs no list.
            let list = if kind == Kind::Scripts && list.text().is_some() { std::slice::from_ref(list) } else { list.list() };
            for part in list {
                let path = part.text().or_else(|| part.get("path").text()).unwrap_or_default();
                // The colors of a theme can be right in the folder of the extension.
                let is_here = kind == Kind::Themes && path.trim_end_matches('/') == ".";
                let Some(path) = plain_path(path).or_else(|| is_here.then(|| ".".to_owned())) else {
                    continue;
                };
                let id = part.get("id").text().unwrap_or_default().to_owned();
                let names = [text(part.get("name")), text(part.get("displayName")), id.clone(), path.clone()];
                let name = names.into_iter().find(|name| !name.is_empty()).unwrap_or_default();
                package.parts.push((kind, Part { id, name, path }));
            }
        }
        Ok(package)
    }

    pub(super) fn read(folder: &Path) -> Result<Self, String> {
        let text = disk::fs::read(folder.join(super::PACKAGE)).map_err(|e| e.to_string())?;
        Self::parse(&String::from_utf8_lossy(&text))
    }

    pub(in crate::app) fn parts(&self, kind: Kind) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(move |(other, _)| *other == kind).map(|(_, part)| part)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_that_can_be_in_one() {
        let package = Package::parse(
            r#"{ "name": "my-tools", "displayName": "My\nTools", "version": "1.2", "author": { "name": "Ada", "url": "x" },
            "contributes": {
                "scripts": "./main.lua",
                "palettes": [{ "id": "dusk", "path": "./dusk.gpl" }, { "id": "bad", "path": "../../secret.gpl" }, 7],
                "ditheringMatrices": [{ "id": "dots", "name": "Round Dots", "path": "dots.png" }],
                "themes": [{ "id": "night", "path": "." }],
                "languages": [{ "id": "tlh", "path": "tlh.ini", "displayName": "Klingon" }],
                "keys": { "id": "no list" }
            } }"#,
        );
        let package = package.unwrap();
        assert_eq!((package.title.as_str(), package.version.as_str(), package.author.as_str()), ("My Tools", "1.2", "Ada"));
        let parts = |kind| package.parts(kind).map(|part| [part.id.as_str(), &part.name, &part.path]).collect::<Vec<_>>();
        assert_eq!(parts(Kind::Scripts), [["", "main.lua", "main.lua"]]);
        assert_eq!(parts(Kind::Palettes), [["dusk", "dusk", "dusk.gpl"]]);
        assert_eq!(parts(Kind::Matrices), [["dots", "Round Dots", "dots.png"]]);
        assert_eq!(parts(Kind::Themes), [["night", "night", "."]]);
        assert_eq!(parts(Kind::Languages), [["tlh", "Klingon", "tlh.ini"]]);
        assert!(parts(Kind::Keys).is_empty());

        let several = Package::parse(r#"{ "name": "a", "author": "Bo", "contributes": { "scripts": [{ "path": "a.lua" }, { "path": "b/c.lua" }] } }"#).unwrap();
        assert_eq!((several.title.as_str(), several.author.as_str(), several.parts(Kind::Scripts).count()), ("a", "Bo", 2));
    }

    #[test]
    fn names_are_those_of_folders() {
        for name in ["", ".", "..", "../up", "a/b", "C:x", ".hidden", "nul", "a\\u0000b"] {
            assert!(Package::parse(&format!(r#"{{ "name": "{name}" }}"#)).is_err(), "{name}");
        }
        assert!(Package::parse("[]").unwrap_err().contains("no name"));
        assert!(Package::parse("{").unwrap_err().contains("Line 1"));
    }
}
