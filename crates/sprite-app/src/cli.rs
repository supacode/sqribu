//! The command line. Everything is done in here without a window, except for
//! showing one, which is left to `main`.

mod changing;
mod choosing;
mod job;
mod listing;
mod naming;
mod options;
mod saving;
mod sheets;
mod values;
mod writing;

use std::{ffi::OsString, fmt, io::Write, path::PathBuf};

pub(crate) use writing::Target;

use options::{Argument, Flag, OPTIONS};
use sprite_core::brand::{APP_NAME, APP_SLUG};

/// What is left to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Show the window with these files open.
    Window(Vec<PathBuf>),
    /// End, with 0 if all went well.
    Exit(u8),
}

/// Why something could not be done.
#[derive(Debug)]
enum Failure {
    /// The options make no sense. Nothing has been done then.
    Usage(String),
    Other(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(text) => write!(f, "{text}\nTry {APP_SLUG} --help for all options."),
            Self::Other(text) => f.write_str(text),
        }
    }
}

impl Failure {
    fn code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Other(_) => 1,
        }
    }
}

/// Does what the arguments say, which come without the name of the program.
pub fn run(arguments: impl IntoIterator<Item = OsString>, out: &mut dyn Write, err: &mut dyn Write) -> Next {
    follow(arguments, out, err).unwrap_or_else(|failure| {
        // There is no one to tell if that does not work.
        let _ = writeln!(err, "{APP_SLUG}: {failure}");
        Next::Exit(failure.code())
    })
}

fn follow(arguments: impl IntoIterator<Item = OsString>, out: &mut dyn Write, err: &mut dyn Write) -> Result<Next, Failure> {
    let arguments = options::parse(arguments).map_err(Failure::Usage)?;
    let has = |flag: Flag| arguments.iter().any(|argument| argument.flag() == Some(flag));
    if has(Flag::Help) {
        let _ = write!(out, "{}", help());
        return Ok(Next::Exit(0));
    }
    if has(Flag::Version) {
        let _ = writeln!(out, "{APP_NAME} {}", env!("CARGO_PKG_VERSION"));
        return Ok(Next::Exit(0));
    }
    if has(Flag::Batch) || has(Flag::Preview) {
        job::Job::new(&arguments, out, err).run(arguments)?;
        return Ok(Next::Exit(0));
    }
    // The window is not for scripts, and nothing should be written by surprise.
    if let Some(flag) = arguments.iter().find_map(Argument::flag) {
        return Err(Failure::Usage(format!("--{} works only together with --batch.", flag.name())));
    }
    let files = arguments.into_iter().filter_map(|argument| match argument {
        Argument::File(path) => Some(path),
        Argument::Option(..) => None,
    });
    Ok(Next::Window(files.collect()))
}

fn help() -> String {
    let mut text = format!("{APP_NAME} {}\n\nUsage: {APP_SLUG} [OPTIONS] [FILES]\n", env!("CARGO_PKG_VERSION"));
    for option in OPTIONS {
        if !option.section.is_empty() {
            text += &format!("\n{}\n", option.section);
        }
        let short = option.short.map_or("    ".to_owned(), |short| format!("-{short}, "));
        let name = format!("{short}--{} {}", option.name, option.value);
        let mut lines = option.help.lines();
        text += &format!("  {:<36}{}\n", name.trim_end(), lines.next().unwrap_or_default());
        lines.for_each(|line| text += &format!("  {:<36}{line}\n", ""));
    }
    text
}

#[cfg(test)]
mod testing;

#[cfg(test)]
mod tests {
    use super::{testing::told, *};

    #[test]
    fn help_and_version() {
        let (next, out, err) = told(&["a.png", "--help"]);
        assert_eq!((next, err.as_str()), (Next::Exit(0), ""));
        for option in OPTIONS {
            assert!(out.contains(&format!("--{}", option.name)));
        }
        assert!(out.lines().all(|line| line.chars().count() <= 100), "{out}");
        let (next, out, _) = told(&["-version"]);
        assert_eq!((next, out), (Next::Exit(0), format!("Sprite {}\n", env!("CARGO_PKG_VERSION"))));
    }

    #[test]
    fn files_go_to_the_window() {
        assert_eq!(told(&[]).0, Next::Window(Vec::new()));
        // Everything after two dashes is a file.
        let files = ["a.png", "--help", "-"].map(PathBuf::from).to_vec();
        assert_eq!(told(&["a.png", "--", "--help", "-"]), (Next::Window(files), String::new(), String::new()));
    }

    #[test]
    fn unknown_options() {
        let (next, out, err) = told(&["a.png", "--nonsense"]);
        assert_eq!((next, out.as_str()), (Next::Exit(2), ""));
        assert_eq!(err, "sprite: There is no option --nonsense.\nTry sprite --help for all options.\n");
        for (arguments, error) in [
            (&["--help=3"][..], "--help takes no value"),
            (&["-b", "--save-as"], "--save-as needs a value: <file>"),
            (&["-b", "a.png", "--script", "x.lua"], "--script is not supported. There are no scripts."),
            // The window is not for this.
            (&["a.png", "--save-as", "b.png"], "--save-as works only together with --batch."),
            (&["-b", "--scale", "no"], "--scale needs a number above 0"),
        ] {
            let (next, _, err) = told(arguments);
            assert!(next == Next::Exit(2) && err.contains(error), "{err}");
        }
    }
}
