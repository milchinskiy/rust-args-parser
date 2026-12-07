//! Implementation infrastructure shared with the procedural macros.

use crate::{ColorChoice, Command, Diagnostic, ErrorKind, Matches, Outcome};
use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::io::{IsTerminal, Write};
use std::str::FromStr;

/// A command whose arguments decode into this type.
///
/// ```
/// use rust_args_parser::{Outcome, Parser};
///
/// #[derive(Parser)]
/// struct Cli {
///     #[arg(short, long, default_value = "4")]
///     jobs: u32,
/// }
///
/// let Outcome::Parsed(cli) = Cli::try_parse_from(["-j8"])? else {
///     unreachable!();
/// };
/// assert_eq!(cli.jobs, 8);
/// # Ok::<(), rust_args_parser::Diagnostic>(())
/// ```
///
/// Duplicate declarations are rejected.
///
/// ```compile_fail
/// use rust_args_parser::Parser;
///
/// #[derive(Parser)]
/// #[command(name, name = "app")]
/// struct Cli {}
/// ```
///
/// Field and converter types must agree.
///
/// ```compile_fail
/// use rust_args_parser::Parser;
///
/// #[derive(Parser)]
/// struct Cli {
///     #[arg(long, value_parser = |_| Ok::<_, &str>("wrong type"))]
///     port: u16,
/// }
/// ```
pub trait Parser: Sized {
    /// Build the declarative command specification.
    fn command() -> Command;

    #[doc(hidden)]
    fn decode(matches: &mut Matches<'_>) -> Result<Self, Diagnostic>;

    /// Parse the process arguments, print informational output or diagnostics, and exit if needed.
    ///
    /// Informational requests exit with status 0 and invalid input exits with status 2.
    #[must_use]
    fn parse() -> Self {
        Self::parse_with_color(ColorChoice::Auto)
    }

    /// Like [`Parser::parse`], with an explicit color policy.
    #[must_use]
    fn parse_with_color(color: ColorChoice) -> Self {
        match Self::try_parse() {
            Ok(Outcome::Parsed(value)) => value,
            Ok(Outcome::Information(info)) => {
                let mut stdout = std::io::stdout().lock();
                let output = info.render(color, stdout.is_terminal());
                let _ = writeln!(stdout, "{}", output.trim_end_matches('\n'));
                drop(stdout);
                std::process::exit(0);
            }
            Err(error) => {
                let mut stderr = std::io::stderr().lock();
                let _ = writeln!(stderr, "{}", error.render(color, stderr.is_terminal()));
                drop(stderr);
                std::process::exit(2);
            }
        }
    }

    /// Parse the process arguments without writing output or exiting.
    ///
    /// # Errors
    ///
    /// Returns a diagnostic for invalid specifications or input.
    fn try_parse() -> Result<Outcome<Self>, Diagnostic> {
        Self::try_parse_from(std::env::args_os().skip(1))
    }

    /// Parse supplied arguments, excluding the executable name.
    ///
    /// # Errors
    ///
    /// Returns a diagnostic for invalid specifications or input.
    fn try_parse_from<I, S>(args: I) -> Result<Outcome<Self>, Diagnostic>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        match Self::command().try_parse_from(args)? {
            Outcome::Parsed(mut matches) => Self::decode(&mut matches).map(Outcome::Parsed),
            Outcome::Information(info) => Ok(Outcome::Information(info)),
        }
    }
}

/// A set of fields that can be flattened into another command.
pub trait Args: Sized {
    #[doc(hidden)]
    fn augment(command: Command) -> Command;

    #[doc(hidden)]
    fn decode(matches: &mut Matches<'_>) -> Result<Self, Diagnostic>;
}

/// The typed variants of a command's subcommands.
pub trait Subcommand: Sized {
    #[doc(hidden)]
    fn augment(command: Command) -> Command;

    #[doc(hidden)]
    fn decode(index: usize, matches: &mut Matches<'_>) -> Result<Self, Diagnostic>;
}

#[must_use]
pub fn cargo_name(value: Option<&'static str>, fallback: &'static str) -> &'static str {
    value.filter(|text| !text.trim().is_empty()).unwrap_or(fallback)
}

fn field_error(matches: &Matches<'_>, id: &str, kind: ErrorKind, message: impl Into<String>) -> Diagnostic {
    let label = matches.index(id).map_or_else(|| id.into(), |i| matches.spec.arguments[i].spelling());
    matches.error(kind, message).about(label)
}

pub fn optional<T>(
    matches: &mut Matches<'_>,
    id: &str,
    convert: impl FnOnce(OsString) -> Result<T, String>,
) -> Result<Option<T>, Diagnostic> {
    matches
        .index(id)
        .and_then(|i| matches.entries[i].values.pop())
        .map(|value| convert(value).map_err(|err| field_error(matches, id, ErrorKind::InvalidValue, err)))
        .transpose()
}

pub fn scalar<T>(
    matches: &mut Matches<'_>,
    id: &str,
    convert: impl FnOnce(OsString) -> Result<T, String>,
) -> Result<T, Diagnostic> {
    optional(matches, id, convert)?
        .ok_or_else(|| field_error(matches, id, ErrorKind::MissingRequired, "missing required argument"))
}

pub fn repeated<T>(
    matches: &mut Matches<'_>,
    id: &str,
    convert: impl Fn(OsString) -> Result<T, String>,
) -> Result<Vec<T>, Diagnostic> {
    let values = matches.index(id).map_or_else(Vec::new, |i| std::mem::take(&mut matches.entries[i].values));
    values
        .into_iter()
        .map(|value| convert(value).map_err(|err| field_error(matches, id, ErrorKind::InvalidValue, err)))
        .collect()
}

/// Convert a flag occurrence count into a field implementing `TryFrom<usize>`.
pub fn count<T: TryFrom<usize>>(matches: &Matches<'_>, id: &str) -> Result<T, Diagnostic> {
    T::try_from(matches.count(id)).map_err(|_| {
        field_error(matches, id, ErrorKind::InvalidValue, "flag count cannot be represented by the field type")
    })
}

pub fn text<T: FromStr>(value: &OsStr) -> Result<T, String>
where
    T::Err: Display,
{
    let text = value.to_str().ok_or("value is not valid UTF-8")?;
    text.parse::<T>().map_err(|err| err.to_string())
}

pub fn native<T: From<OsString>>(value: OsString) -> Result<T, String> {
    Ok(T::from(value))
}

pub fn custom<'a, T, E: Display>(
    value: &'a OsStr,
    convert: impl FnOnce(&'a OsStr) -> Result<T, E>,
) -> Result<T, String> {
    convert(value).map_err(|err| err.to_string())
}

pub fn validate<'a, T, E: Display>(
    matches: &Matches<'_>,
    value: &'a T,
    validate: impl FnOnce(&'a T) -> Result<(), E>,
) -> Result<(), Diagnostic> {
    validate(value).map_err(|err| matches.error(ErrorKind::InvalidValue, err.to_string()))
}

pub fn child<T: Subcommand>(matches: &mut Matches<'_>) -> Result<Option<T>, Diagnostic> {
    matches.child.as_mut().map(|(index, child)| T::decode(*index, child)).transpose()
}

pub fn required_child<T: Subcommand>(matches: &mut Matches<'_>) -> Result<T, Diagnostic> {
    child(matches)?.ok_or_else(|| matches.error(ErrorKind::MissingRequired, "missing required subcommand"))
}

#[must_use]
pub fn invalid_variant(matches: &Matches<'_>) -> Diagnostic {
    matches.error(ErrorKind::InvalidSpecification, "unknown derived subcommand index")
}
