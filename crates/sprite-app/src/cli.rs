//! The command line. Everything is done in here without a window, except for
//! showing one, which is left to `main`.

mod changing;
mod choosing;
pub(crate) mod from_scripts;
mod job;
mod listing;
mod naming;
mod options;
mod saving;
mod scripts;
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
    /// A script has said why, or only wants another exit code.
    Ended(u8),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(text) => write!(f, "{}", t!("cli.text_try_app_slug_help_for_all", text = text, app_slug = APP_SLUG)),
            Self::Other(text) => f.write_str(text),
            Self::Ended(_) => Ok(()),
        }
    }
}

impl Failure {
    fn code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Other(_) => 1,
            Self::Ended(code) => *code,
        }
    }
}

/// Does what the arguments say, which come without the name of the program.
pub fn run(arguments: impl IntoIterator<Item = OsString>, out: &mut dyn Write, err: &mut dyn Write) -> Next {
    follow(arguments, out, err).unwrap_or_else(|failure| {
        if !matches!(failure, Failure::Ended(_)) {
            // There is no one to tell if that does not work.
            let _ = writeln!(err, "{APP_SLUG}: {failure}");
        }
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
    if let Some(flag) = [Flag::Script, Flag::Shell].into_iter().find(|flag| has(Flag::Preview) && has(*flag)) {
        let why = t!("cli.does_not_work_with_preview_as_scripts");
        return Err(Failure::Usage(format!("--{} {why}.", flag.name())));
    }
    if has(Flag::Batch) || has(Flag::Preview) {
        job::Job::new(&arguments, out, err).run(arguments)?;
        return Ok(Next::Exit(0));
    }
    // The window is not for what others start, and nothing should be written by surprise.
    if let Some(flag) = arguments.iter().find_map(Argument::flag) {
        return Err(Failure::Usage(t!("cli.name_works_only_together_with_batch", name = flag.name())));
    }
    let files = arguments.into_iter().filter_map(|argument| match argument {
        Argument::File(path) => Some(path),
        Argument::Option(..) => None,
    });
    Ok(Next::Window(files.collect()))
}

fn help() -> String {
    let mut text = t!("cli.app_name_version_usage_app_slug_options", app_name = APP_NAME, version = env!("CARGO_PKG_VERSION"), app_slug = APP_SLUG);
    for option in OPTIONS {
        if !option.section.is_empty() {
            text += &format!("\n{}\n", t!(option.section));
        }
        let short = option.short.map_or("    ".to_owned(), |short| format!("-{short}, "));
        let name = format!("{short}--{} {}", option.name, option.value);
        let mut lines = t!(option.help).lines();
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
            (&["-b", "a.png", "--script"], "--script needs a value: <file>"),
            (&["--script", "x.lua"], "--script works only together with --batch."),
            (&["-b", "--debug"], "--debug is not supported. Use --verbose to see what is being done."),
            // The window is not for this.
            (&["a.png", "--save-as", "b.png"], "--save-as works only together with --batch."),
            (&["-b", "--scale", "no"], "--scale needs a number above 0"),
        ] {
            let (next, _, err) = told(arguments);
            assert!(next == Next::Exit(2) && err.contains(error), "{err}");
        }
    }
}
