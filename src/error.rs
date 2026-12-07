use std::ffi::{OsStr, OsString};
use std::fmt;

/// The result of processing valid input, including informational requests.
#[derive(Debug)]
pub enum Outcome<T> {
    /// Arguments parsed successfully.
    Parsed(T),
    /// A built-in switch requested informational output.
    Information(Information),
}

/// The kind of informational switch that was selected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum InformationKind {
    /// Command help.
    Help,
    /// Configured version.
    Version,
    /// Configured author.
    Author,
}

/// Output from an informational switch, without terminal formatting.
#[derive(Debug)]
pub struct Information {
    kind: InformationKind,
    text: InformationText,
}

#[derive(Debug)]
enum InformationText {
    Plain(String),
    #[cfg(all(feature = "help", feature = "color"))]
    Help(crate::help::Text),
}

impl Information {
    pub(crate) fn new(kind: InformationKind, text: String) -> Self {
        Self { kind, text: InformationText::Plain(text) }
    }

    #[cfg(feature = "help")]
    pub(crate) fn help(help: crate::help::Text) -> Self {
        #[cfg(feature = "color")]
        {
            Self { kind: InformationKind::Help, text: InformationText::Help(help) }
        }
        #[cfg(not(feature = "color"))]
        Self::new(InformationKind::Help, help.plain)
    }

    /// The selected informational switch.
    #[must_use]
    pub fn kind(&self) -> InformationKind {
        self.kind
    }

    /// The plain output, without a guaranteed trailing newline.
    #[must_use]
    pub fn text(&self) -> &str {
        match &self.text {
            InformationText::Plain(text) => text,
            #[cfg(all(feature = "help", feature = "color"))]
            InformationText::Help(help) => &help.plain,
        }
    }

    /// Render for a destination with the given terminal capability.
    #[must_use]
    pub fn render(&self, color: ColorChoice, is_terminal: bool) -> String {
        #[cfg(all(feature = "help", feature = "color"))]
        if color.enabled(is_terminal) {
            if let InformationText::Help(help) = &self.text {
                return help.colored();
            }
        }
        #[cfg(not(all(feature = "help", feature = "color")))]
        let _ = (color, is_terminal);
        self.text().into()
    }
}

/// ANSI color policy for rendering output.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ColorChoice {
    /// Enable color on a terminal unless `NO_COLOR` is present or `TERM=dumb`.
    #[default]
    Auto,
    /// Disable ANSI color.
    Never,
    /// Force ANSI color when the color feature is enabled.
    Always,
}

impl ColorChoice {
    #[cfg(feature = "color")]
    fn enabled(self, is_terminal: bool) -> bool {
        match self {
            Self::Always => true,
            Self::Never => false,
            Self::Auto => {
                is_terminal
                    && std::env::var_os("NO_COLOR").is_none()
                    && std::env::var_os("TERM").as_deref() != Some(OsStr::new("dumb"))
            }
        }
    }

    #[cfg(not(feature = "color"))]
    fn enabled(self, _is_terminal: bool) -> bool {
        false
    }
}

/// Machine-readable category of a parsing failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// A switch does not exist in the current scope.
    UnknownArgument,
    /// A command name or alias was not recognized.
    UnknownCommand,
    /// A required argument, group, or subcommand was absent.
    MissingRequired,
    /// A value-taking switch was used without its value.
    MissingValue,
    /// No positional argument could accept this token.
    UnexpectedPositional,
    /// A value could not be decoded or validated.
    InvalidValue,
    /// Mutually exclusive arguments were supplied.
    Conflict,
    /// The specification contains an invalid or ambiguous declaration.
    InvalidSpecification,
}

/// An owned parsing diagnostic, independent of the application's error types.
#[derive(Debug)]
pub struct Diagnostic {
    kind: ErrorKind,
    command: String,
    subject: Option<OsString>,
    message: String,
    suggestions: Vec<String>,
}

impl Diagnostic {
    pub(crate) fn new(kind: ErrorKind, command: &str, message: impl Into<String>) -> Self {
        Self { kind, command: command.into(), subject: None, message: message.into(), suggestions: Vec::new() }
    }

    pub(crate) fn about(mut self, subject: impl Into<OsString>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    #[cfg(feature = "suggest")]
    pub(crate) fn suggest(mut self, suggestions: Vec<String>) -> Self {
        self.suggestions = suggestions;
        self
    }

    /// Machine-readable error category.
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Canonical command invocation for the scope that produced the error.
    #[must_use]
    pub fn command(&self) -> &str {
        &self.command
    }

    /// Relevant token, argument label, or group, when available.
    #[must_use]
    pub fn subject(&self) -> Option<&OsStr> {
        self.subject.as_deref()
    }

    /// Candidates ordered by edit distance, then spelling.
    #[must_use]
    pub fn suggestions(&self) -> &[String] {
        &self.suggestions
    }

    /// Render for a destination with the given terminal capability.
    #[must_use]
    pub fn render(&self, color: ColorChoice, is_terminal: bool) -> String {
        let prefix = if color.enabled(is_terminal) { "\x1b[1;31merror:\x1b[0m" } else { "error:" };
        format!("{prefix} {self}")
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.command, self.message)?;
        if let Some(subject) = &self.subject {
            write!(f, " ({subject:?})")?;
        }
        if !self.suggestions.is_empty() {
            write!(f, "; did you mean {}?", self.suggestions.join(", "))?;
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostic {}
