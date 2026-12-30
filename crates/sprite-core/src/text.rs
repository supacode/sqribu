//! Every text that the app shows, by a key such as `menus.file`. They are in
//! `locales/en.json`, sorted by their keys. A key says what its text is for, and not
//! what it says: `tools.fill` is a name, and `tools.fill.hint` explains it.
//!
//! `t!("menus.file")` is the text of a key, and `t!("status.frame", frame = 3)`
//! fills in what the text has in braces. Constants can't look texts up, so they have
//! `key!("menus.file")`, which is only the key, for a `t!` where it gets shown.
//!
//! Names in files, settings and scripts are no texts. They have to stay the same in
//! every language.

use std::{collections::HashMap, fmt::Display, sync::LazyLock};

use crate::Json;

const ENGLISH: &str = include_str!("../../../locales/en.json");

type Texts = HashMap<&'static str, &'static str>;

/// They stay for as long as the app runs, so that they can go wherever a literal can.
static TEXTS: LazyLock<Texts> = LazyLock::new(|| {
    entries().into_iter().map(|(key, text)| (&*String::leak(key), &*String::leak(text))).collect()
});

fn entries() -> Vec<(String, String)> {
    let Ok(Json::Object(entries)) = Json::parse(ENGLISH) else { panic!("the texts are not valid JSON") };
    let text = |(key, value)| match value {
        Json::Text(text) => (key, text),
        _ => panic!("{key} is not a text"),
    };
    entries.into_iter().map(text).collect()
}

/// The text of a key. See [`t!`](crate::t).
pub fn get(key: &'static str) -> &'static str {
    let text = TEXTS.get(key).copied();
    debug_assert!(text.is_some(), "there is no text {key:?}");
    text.unwrap_or(key)
}

/// Puts values where a text has their names in braces. Other braces stay, as some
/// texts are about names in braces themselves.
pub fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut filled = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        filled += &rest[..start];
        rest = &rest[start..];
        let found = rest.find('}').and_then(|end| {
            let value = values.iter().find(|(name, _)| *name == &rest[1..end]);
            value.map(|(_, value)| (end, value))
        });
        if let Some((end, value)) = found {
            filled += &value.to_string();
            rest = &rest[end + 1..];
        } else {
            filled.push('{');
            rest = &rest[1..];
        }
    }
    filled + rest
}

/// The text of a key, which is a `&'static str`. With values to fill in, it is a
/// `String`.
#[macro_export]
macro_rules! t {
    ($key:expr) => {
        $crate::text::get($key)
    };
    ($key:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::text::fill(
            $crate::text::get($key),
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+],
        )
    };
}

/// Marks the key of a text that is looked up somewhere else.
#[macro_export]
macro_rules! key {
    ($key:literal) => {
        $key
    };
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use super::*;

    fn read_all(folder: &Path, code: &mut Vec<String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                read_all(&path, code);
            } else if path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("sprite-core/src/text.rs") {
                code.push(fs::read_to_string(path).unwrap());
            }
        }
    }

    fn code() -> Vec<String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut code = Vec::new();
        for folder in ["crates/sprite-core/src", "crates/sprite-app/src", "xtask/src"] {
            read_all(&root.join(folder), &mut code);
        }
        code
    }

    /// What comes in the parentheses after `t!` or `key!`, if it starts with a key,
    /// and the key.
    fn uses<'a>(code: &'a str, call: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        code.match_indices(call).filter_map(move |(at, _)| {
            let is_name = |c: char| c.is_alphanumeric() || c == '_';
            let inside = code[at + call.len()..].trim_start().strip_prefix('"')?;
            let (key, rest) = inside.split_once('"')?;
            (!code[..at].ends_with(is_name)).then_some((key, rest))
        })
    }

    /// The names of the values that a `t!` fills in, from what follows its key.
    fn filled(rest: &str) -> BTreeSet<&str> {
        let mut names = BTreeSet::new();
        let (mut depth, mut quoted, mut start) = (0, false, 0);
        let mut letters = rest.char_indices();
        while let Some((at, letter)) = letters.next() {
            match letter {
                '\\' if quoted => {
                    letters.next();
                }
                '"' => quoted = !quoted,
                _ if quoted => {}
                '(' | '[' | '{' => depth += 1,
                ')' if depth == 0 => break,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => start = at + 1,
                '=' if depth == 0 && start > 0 => {
                    names.insert(rest[start..at].trim());
                    start = 0;
                }
                _ => {}
            }
        }
        names
    }

    #[test]
    fn values_are_filled_in() {
        let text = "{one} of {two}, {one} {three} {";
        assert_eq!(fill(text, &[("one", &1), ("two", &"{one}")]), "1 of {one}, 1 {three} {");
        assert_eq!(t!("menus.file"), "File");
        assert_eq!(get(key!("menus.file")), "File");
    }

    #[test]
    fn every_key_has_a_text_that_fits() {
        let mut problems = Vec::new();
        for code in code() {
            for (key, _) in uses(&code, "key!(").filter(|(key, _)| !TEXTS.contains_key(key)) {
                problems.push(format!("{key} is missing"));
            }
            for (key, rest) in uses(&code, "t!(") {
                let Some(text) = TEXTS.get(key) else {
                    problems.push(format!("{key} is missing"));
                    continue;
                };
                for name in filled(rest) {
                    if !text.contains(&format!("{{{name}}}")) {
                        problems.push(format!("{key} has no {{{name}}}"));
                    }
                }
            }
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }

    /// Of two texts with the same key, one would get lost.
    #[test]
    fn keys_are_sorted_and_different() {
        let keys: Vec<_> = entries().into_iter().map(|(key, _)| key).collect();
        let wrong: Vec<_> = keys.windows(2).filter(|pair| pair[0] >= pair[1]).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn every_text_is_used() {
        let code = code();
        let mut unused: Vec<_> = TEXTS.keys().filter(|key| !code.iter().any(|code| code.contains(&format!("\"{key}\"")))).collect();
        unused.sort();
        assert!(unused.is_empty(), "{unused:#?}");
    }
}
