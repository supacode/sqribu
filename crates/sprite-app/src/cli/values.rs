//! Reads the values of options.

use std::{fmt::Display, str::FromStr};

use super::{Failure, job::Done, options::Flag};

/// A whole number that is not less than `least`.
pub(super) fn number<T: FromStr + PartialOrd + Display>(flag: Flag, value: &str, least: T) -> Done<T> {
    let number = value.trim().parse::<T>().ok().filter(|number| *number >= least);
    number.ok_or_else(|| Failure::Usage(format!("--{} needs a whole number from {least}, not “{value}”.", flag.name())))
}

/// One of the names that go with an option.
pub(super) fn choice<T: Copy>(flag: Flag, value: &str, names: &[(&str, T)]) -> Done<T> {
    let found = names.iter().find(|(name, _)| *name == value).map(|(_, choice)| *choice);
    found.ok_or_else(|| {
        let names: Vec<&str> = names.iter().map(|(name, _)| *name).collect();
        Failure::Usage(format!("--{} can be {}, but not “{value}”.", flag.name(), names.join(", ")))
    })
}

/// A number of them, separated by commas.
pub(super) fn numbers<T: FromStr + Copy, const N: usize>(flag: Flag, value: &str) -> Done<[T; N]> {
    let found: Option<Vec<T>> = value.split(',').map(|part| part.trim().parse().ok()).collect();
    found.and_then(|found| found.try_into().ok()).ok_or_else(|| {
        Failure::Usage(format!("--{} needs {N} numbers with commas between them, not “{value}”.", flag.name()))
    })
}
