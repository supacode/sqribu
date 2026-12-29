//! Exports of scripts in the window. They are the same as those of the command line,
//! and so are the options for them.

use std::path::{Path, PathBuf};

use sprite_core::{Document, Sprite};

use super::{
    job::{Job, Opened},
    options::{Argument, parse},
};

/// Writes a sprite as `--save-as` would, or as a sheet. The options of `before` come
/// before the file, and those of `after` after it. Returns the files, which are not
/// written if it is a `preview`.
pub(crate) fn export(sprite: Sprite, path: &Path, before: &[String], after: &[String], preview: bool) -> Result<Vec<PathBuf>, String> {
    let parsed = |options: &[String]| parse(options.iter().map(Into::into));
    let (before, after) = (parsed(before)?, parsed(after)?);
    // The data may be printed, and options that do nothing noted.
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut job = Job::new(&before, &mut out, &mut err);
    job.preview = preview;
    let follow = |job: &mut Job, arguments: Vec<Argument>| {
        arguments.into_iter().try_for_each(|argument| match argument {
            Argument::Option(flag, value) => job.follow(flag, &value),
            Argument::File(_) => Ok(()),
        })
    };
    let run = || {
        follow(&mut job, before)?;
        let doc = Document::from_sprite(sprite);
        job.opened.push(Opened { path: path.to_owned(), doc, has_palette: true, id: None });
        if job.exporting {
            job.add_to_sheet()?;
        }
        follow(&mut job, after)?;
        job.finish_sheet()
    };
    run().map_err(|failure| failure.to_string())?;
    Ok(job.written)
}
