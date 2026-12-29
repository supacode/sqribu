//! Which options there are, and taking the arguments apart.

use std::{ffi::OsString, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flag {
    Help,
    Version,
    Batch,
    Verbose,
    SaveAs,
    FilenameFormat,
    IgnoreEmpty,
    OneFrame,
    Overwrite,
    Scale,
}

/// What there is to say about an option.
pub(super) struct Description {
    flag: Flag,
    pub(super) name: &'static str,
    pub(super) short: Option<char>,
    /// What its value is called. Empty if it has none.
    pub(super) value: &'static str,
    pub(super) help: &'static str,
    /// The title above it, if it is the first of its kind.
    pub(super) section: &'static str,
}

const fn option(flag: Flag, name: &'static str, value: &'static str, help: &'static str) -> Description {
    Description { flag, name, short: None, value, help, section: "" }
}

const fn short(letter: char, option: Description) -> Description {
    Description { short: Some(letter), ..option }
}

const fn section(section: &'static str, option: Description) -> Description {
    Description { section, ..option }
}

pub(super) const OPTIONS: &[Description] = &[
    section("General", short('?', option(Flag::Help, "help", "", "Show this and exit"))),
    option(Flag::Version, "version", "", "Show the version and exit"),
    short('b', option(Flag::Batch, "batch", "", "Do what the other options say, without a window")),
    short('v', option(Flag::Verbose, "verbose", "", "Say what is being done")),
    section("Opening, before the files it is for", option(Flag::OneFrame, "oneframe", "", "Read only the first frame")),
    section("Saving, after the files", option(Flag::SaveAs, "save-as", "<file>",
        "Save the last file, or all with a pattern such as\n{title}_{frame1}.png")),
    option(Flag::FilenameFormat, "filename-format", "<pattern>",
        "Names of images. Can have {path}, {title}, {name},\n{extension}, {frame}, {tagframe} and {duration}.\n{frame001} counts from 1 with three digits"),
    option(Flag::IgnoreEmpty, "ignore-empty", "", "Leave out empty frames"),
    option(Flag::Overwrite, "overwrite", "", "Allow patterns to replace the opened files"),
    section("Changing the opened sprites", option(Flag::Scale, "scale", "<factor>", "Resize them, such as 2 or 0.5")),
];

/// Other names of options.
const ALIASES: [(&str, &str); 1] = [("h", "help")];

/// Those that scripts may have, but do not work here, and why.
const UNSUPPORTED: [(&[&str], &str); 3] = [
    (&["script", "script-param", "shell"], "There are no scripts."),
    (&["debug"], "Use --verbose to see what is being done."),
    (&["noinapp", "disable-wintab"], "Leave it out."),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Argument {
    File(PathBuf),
    /// The value is empty for those without one.
    Option(Flag, String),
}

impl Flag {
    pub(super) fn name(self) -> &'static str {
        OPTIONS.iter().find(|option| option.flag == self).map_or("", |option| option.name)
    }
}

impl Argument {
    pub(super) fn flag(&self) -> Option<Flag> {
        match self {
            Self::File(_) => None,
            Self::Option(flag, _) => Some(*flag),
        }
    }
}

/// Everything in the order it was given, as that matters. Options can start with
/// one or two dashes, and have their value behind a space or a `=`.
pub(super) fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Vec<Argument>, String> {
    let mut arguments = arguments.into_iter();
    let mut found = Vec::new();
    let mut only_files = false;
    while let Some(argument) = arguments.next() {
        let text = argument.to_str().unwrap_or_default();
        // macOS may add a number for the process of its own accord.
        if text.starts_with("-psn_") {
            continue;
        }
        let Some(rest) = text.strip_prefix('-').filter(|rest| !only_files && !rest.is_empty()) else {
            found.push(Argument::File(argument.into()));
            continue;
        };
        if rest == "-" {
            only_files = true;
            continue;
        }
        let name = rest.strip_prefix('-').unwrap_or(rest);
        let (name, value) = name.split_once('=').map_or((name, None), |(name, value)| (name, Some(value.to_owned())));
        let name = ALIASES.iter().find(|(alias, _)| *alias == name).map_or(name, |(_, name)| name);
        let is_short = |option: &&Description| option.short.is_some_and(|short| name.chars().eq([short]));
        let known = OPTIONS.iter().find(|option| option.name == name).or_else(|| OPTIONS.iter().find(is_short));
        let Some(option) = known else {
            return Err(match UNSUPPORTED.iter().find(|(names, _)| names.contains(&name)) {
                Some((_, reason)) => format!("--{name} is not supported. {reason}"),
                None => format!("There is no option --{name}."),
            });
        };
        let value = match (value, option.value.is_empty()) {
            (Some(_), true) => return Err(format!("--{} takes no value.", option.name)),
            (Some(value), false) => value,
            (None, true) => String::new(),
            (None, false) => {
                let next = arguments.next().ok_or_else(|| format!("--{} needs a value: {}", option.name, option.value))?;
                next.into_string().map_err(|_| format!("The value of --{} is not readable text.", option.name))?
            }
        };
        found.push(Argument::Option(option.flag, value));
    }
    Ok(found)
}
