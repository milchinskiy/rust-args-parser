use crate::{Diagnostic, ErrorKind, InformationKind, Matches, Outcome};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt::Write;

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Flag,
    Option { repeat: bool },
    Positional { max: Option<usize> },
}

/// A flag, value-taking switch, or positional argument.
#[derive(Debug)]
#[must_use]
pub struct Argument {
    pub(crate) id: String,
    pub(crate) kind: Kind,
    pub(crate) short: Option<char>,
    pub(crate) long: Option<String>,
    pub(crate) min: usize,
    pub(crate) help: String,
    pub(crate) value_name: Option<String>,
    pub(crate) env: Option<String>,
    pub(crate) default: Option<OsString>,
    pub(crate) group: Option<String>,
}

impl Argument {
    fn new(id: impl Into<String>, kind: Kind, min: usize) -> Self {
        Self {
            id: id.into(),
            kind,
            short: None,
            long: None,
            min,
            help: String::new(),
            value_name: None,
            env: None,
            default: None,
            group: None,
        }
    }

    /// A switch that records presence and occurrence count.
    pub fn flag(id: impl Into<String>) -> Self {
        Self::new(id, Kind::Flag, 0)
    }

    /// A switch taking one value per occurrence. The last occurrence wins.
    pub fn option(id: impl Into<String>) -> Self {
        Self::new(id, Kind::Option { repeat: false }, 0)
    }

    /// A switch collecting one value per occurrence, in input order.
    pub fn repeated(id: impl Into<String>) -> Self {
        Self::new(id, Kind::Option { repeat: true }, 0)
    }

    /// A positional with an inclusive minimum and optional maximum.
    pub fn positional(id: impl Into<String>, min: usize, max: Option<usize>) -> Self {
        Self::new(id, Kind::Positional { max }, min)
    }

    /// Set the short switch name, without the hyphen.
    pub fn short(mut self, short: char) -> Self {
        self.short = Some(short);
        self
    }

    /// Set the long switch name, without the hyphens.
    pub fn long(mut self, long: impl Into<String>) -> Self {
        self.long = Some(long.into());
        self
    }

    /// Require at least one occurrence or effective value.
    pub fn required(mut self) -> Self {
        self.min = self.min.max(1);
        self
    }

    /// Set the environment fallback. Presence of the variable enables a flag.
    pub fn env(mut self, name: impl Into<String>) -> Self {
        self.env = Some(name.into());
        self
    }

    /// Set a fallback value for a value-taking switch.
    pub fn default_value(mut self, value: impl Into<OsString>) -> Self {
        self.default = Some(value.into());
        self
    }

    /// Add this argument to a named group in the same command.
    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Describe this argument in help.
    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = help.into();
        self
    }

    /// Set the value label used in help.
    pub fn value_name(mut self, name: impl Into<String>) -> Self {
        self.value_name = Some(name.into());
        self
    }

    pub(crate) fn spelling(&self) -> String {
        match (self.long.as_deref(), self.short) {
            (Some(long), _) => format!("--{long}"),
            (None, Some(short)) => format!("-{short}"),
            (None, None) => self.id.clone(),
        }
    }
}

/// The number of distinct effective group members allowed.
#[derive(Clone, Copy, Debug)]
pub enum GroupMode {
    /// At most one member.
    Exclusive,
    /// At least one member.
    Required,
    /// Exactly one member.
    ExactlyOne,
}

/// A command specification. Building the specification has no parsing side effects.
#[derive(Debug)]
#[must_use]
pub struct Command {
    pub(crate) name: String,
    pub(crate) aliases: Vec<String>,
    pub(crate) arguments: Vec<Argument>,
    pub(crate) children: Vec<Self>,
    pub(crate) require_child: bool,
    pub(crate) groups: Vec<(String, GroupMode)>,
    pub(crate) description: String,
    version: Option<String>,
    author: Option<String>,
}

pub struct Builtin<'a> {
    pub short: char,
    pub long: &'static str,
    pub kind: InformationKind,
    pub text: &'a str,
}

impl Command {
    /// Start a command with an explicit name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
            arguments: Vec::new(),
            children: Vec::new(),
            require_child: false,
            groups: Vec::new(),
            description: String::new(),
            version: None,
            author: None,
        }
    }

    /// Set the description shown in help.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Enable `-V` and `--version` when the supplied version is nonempty.
    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.version = nonempty(version.into());
        self
    }

    /// Enable `-A` and `--author` when the supplied author is nonempty.
    pub fn author(mut self, author: impl Into<String>) -> Self {
        self.author = nonempty(author.into());
        self
    }

    /// Add an alternate spelling to a subcommand.
    pub fn alias(mut self, alias: impl Into<String>) -> Self {
        self.aliases.push(alias.into());
        self
    }

    /// Declare an argument in this scope.
    pub fn arg(mut self, argument: Argument) -> Self {
        self.arguments.push(argument);
        self
    }

    /// Declare a child command.
    pub fn subcommand(mut self, command: Self) -> Self {
        self.children.push(command);
        self
    }

    /// Require a child command to be selected.
    pub fn require_subcommand(mut self) -> Self {
        self.require_child = true;
        self
    }

    /// Declare a group in this scope.
    pub fn group(mut self, name: impl Into<String>, mode: GroupMode) -> Self {
        self.groups.push((name.into(), mode));
        self
    }

    /// Validate and parse an argument iterator excluding the executable name.
    ///
    /// # Errors
    ///
    /// Returns a diagnostic for invalid specifications or input.
    pub fn try_parse_from<I, S>(&self, args: I) -> Result<Outcome<Matches<'_>>, Diagnostic>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.validate(&self.name, true)?;
        crate::parse::parse(self, args.into_iter().map(Into::into))
    }

    pub(crate) fn builtins(&self) -> impl Iterator<Item = Builtin<'_>> {
        [
            cfg!(feature = "help").then_some(Builtin {
                short: 'h',
                long: "help",
                kind: InformationKind::Help,
                text: "",
            }),
            self.version.as_deref().map(|text| Builtin {
                short: 'V',
                long: "version",
                kind: InformationKind::Version,
                text,
            }),
            self.author.as_deref().map(|text| Builtin {
                short: 'A',
                long: "author",
                kind: InformationKind::Author,
                text,
            }),
        ]
        .into_iter()
        .flatten()
    }

    fn validate(&self, path: &str, root: bool) -> Result<(), Diagnostic> {
        let invalid = |message| Diagnostic::new(ErrorKind::InvalidSpecification, path, message);
        if !valid_name(&self.name) || (root && !self.aliases.is_empty()) {
            return Err(invalid("invalid command name or root alias"));
        }
        self.validate_arguments(path)?;
        if self.require_child && self.children.is_empty() {
            return Err(invalid("a subcommand is required but none are declared"));
        }
        let mut names = HashSet::new();
        for child in &self.children {
            for name in std::iter::once(&child.name).chain(&child.aliases) {
                if !valid_name(name) || !names.insert(name) {
                    return Err(invalid("invalid or duplicate subcommand name or alias").about(name));
                }
            }
        }
        for child in &self.children {
            child.validate(&format!("{path} {}", child.name), false)?;
        }
        Ok(())
    }

    fn validate_arguments(&self, path: &str) -> Result<(), Diagnostic> {
        let mut ids = HashSet::new();
        let mut groups = HashSet::new();
        let mut shorts = HashSet::new();
        let mut longs = HashSet::new();
        for builtin in self.builtins() {
            shorts.insert(builtin.short);
            longs.insert(builtin.long);
        }
        for (group, mode) in &self.groups {
            if !valid_name(group) || !groups.insert(group) {
                return Err(
                    Diagnostic::new(ErrorKind::InvalidSpecification, path, "invalid or duplicate group").about(group)
                );
            }
            let mut members = self.arguments.iter().filter(|arg| arg.group.as_ref() == Some(group)).peekable();
            if members.peek().is_none() {
                return Err(Diagnostic::new(ErrorKind::InvalidSpecification, path, "group has no members").about(group));
            }
            if matches!(mode, GroupMode::Exclusive | GroupMode::ExactlyOne)
                && members.filter(|arg| arg.min > 0 || arg.default.is_some()).take(2).count() == 2
            {
                return Err(Diagnostic::new(
                    ErrorKind::InvalidSpecification,
                    path,
                    "group has multiple mandatory members",
                )
                .about(group));
            }
        }

        let mut unbounded = false;
        for arg in &self.arguments {
            let invalid = |message| Diagnostic::new(ErrorKind::InvalidSpecification, path, message).about(&arg.id);
            if !valid_name(&arg.id) || !ids.insert(&arg.id) {
                return Err(invalid("invalid or duplicate argument ID"));
            }
            if arg.group.as_ref().is_some_and(|group| !groups.contains(group)) {
                return Err(invalid("argument belongs to an undeclared group"));
            }
            if arg.env.as_deref().is_some_and(|env| env.is_empty() || env.contains(['=', '\0'])) {
                return Err(invalid("invalid environment variable name"));
            }
            if let Kind::Positional { max } = arg.kind {
                if unbounded || max.is_some_and(|max| max == 0 || max < arg.min) {
                    return Err(invalid("invalid positional range or positional follows an unbounded argument"));
                }
                if arg.short.is_some() || arg.long.is_some() || arg.env.is_some() || arg.default.is_some() {
                    return Err(invalid("positionals cannot have switches, environment fallbacks, or defaults"));
                }
                unbounded = max.is_none();
                continue;
            }
            if arg.short.is_none() && arg.long.is_none() {
                return Err(invalid("switch requires a short or long name"));
            }
            if let Some(short) = arg.short {
                if !short.is_ascii_alphabetic() || !shorts.insert(short) {
                    return Err(invalid("invalid, reserved, or duplicate short switch").about(format!("-{short}")));
                }
            }
            if let Some(long) = &arg.long {
                if !valid_name(long) || !longs.insert(long) {
                    return Err(invalid("invalid, reserved, or duplicate long switch").about(format!("--{long}")));
                }
            }
            if matches!(arg.kind, Kind::Flag) && (arg.default.is_some() || arg.value_name.is_some()) {
                return Err(invalid("flags cannot have a default or value name"));
            }
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> bool {
    name.starts_with(char::is_alphanumeric) && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

fn nonempty(text: String) -> Option<String> {
    (!text.trim().is_empty()).then_some(text)
}

impl Argument {
    pub(crate) fn minimum_message(&self) -> String {
        let mut message = String::from("missing required argument");
        if self.min > 1 {
            let _ = write!(message, ", expected at least {} values", self.min);
        }
        message
    }
}
