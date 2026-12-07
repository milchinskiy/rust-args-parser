use crate::spec::Kind;
use crate::{Command, Diagnostic, ErrorKind, GroupMode};
use std::ffi::{OsStr, OsString};

/// Where an argument's effective value or flag count came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    /// Explicit command-line occurrences.
    CommandLine,
    /// The configured environment variable.
    Environment,
    /// The declared default.
    Default,
}

#[derive(Debug, Default)]
pub struct Entry {
    pub values: Vec<OsString>,
    pub flags: usize,
    pub source: Option<Source>,
}

impl Entry {
    fn count(&self) -> usize {
        self.flags + self.values.len()
    }
}

/// Parsed arguments for one command and its selected child, if any.
///
/// Intended for callers building a command specification programmatically.
#[derive(Debug)]
pub struct Matches<'a> {
    pub(crate) spec: &'a Command,
    pub(crate) path: String,
    pub(crate) entries: Vec<Entry>,
    pub(crate) child: Option<(usize, Box<Self>)>,
}

impl<'a> Matches<'a> {
    pub(crate) fn new(spec: &'a Command, path: String) -> Self {
        Self { spec, path, entries: spec.arguments.iter().map(|_| Entry::default()).collect(), child: None }
    }

    /// Canonical name of this command.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.spec.name
    }

    /// The selected child scope, if any.
    #[must_use]
    pub fn subcommand(&self) -> Option<&Self> {
        self.child.as_ref().map(|(_, child)| child.as_ref())
    }

    /// Effective values for the given argument ID in this scope.
    #[must_use]
    pub fn values(&self, id: &str) -> &[OsString] {
        self.entry(id).map_or(&[], |entry| entry.values.as_slice())
    }

    /// Effective occurrence count for the given flag ID in this scope.
    #[must_use]
    pub fn count(&self, id: &str) -> usize {
        self.entry(id).map_or(0, |entry| entry.flags)
    }

    /// Source of the effective argument, if present in this scope.
    #[must_use]
    pub fn source(&self, id: &str) -> Option<Source> {
        self.entry(id).and_then(|entry| entry.source)
    }

    pub(crate) fn index(&self, id: &str) -> Option<usize> {
        self.spec.arguments.iter().position(|arg| arg.id == id)
    }

    fn entry(&self, id: &str) -> Option<&Entry> {
        self.index(id).map(|i| &self.entries[i])
    }

    pub(crate) fn error(&self, kind: ErrorKind, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(kind, &self.path, message)
    }

    pub(crate) fn finish(&mut self) -> Result<(), Diagnostic> {
        for (arg, entry) in self.spec.arguments.iter().zip(&mut self.entries) {
            if entry.source.is_none() {
                if let Some(value) = arg.env.as_deref().and_then(std::env::var_os) {
                    if matches!(arg.kind, Kind::Flag) {
                        entry.flags = 1;
                    } else {
                        entry.values.push(value);
                    }
                    entry.source = Some(Source::Environment);
                } else if let Some(default) = &arg.default {
                    entry.values.push(default.clone());
                    entry.source = Some(Source::Default);
                }
            }
            if entry.count() < arg.min {
                return Err(self.error(ErrorKind::MissingRequired, arg.minimum_message()).about(arg.spelling()));
            }
        }
        for (group, mode) in &self.spec.groups {
            let mut members = self.spec.arguments.iter().zip(&self.entries).filter_map(|(arg, entry)| {
                (arg.group.as_ref() == Some(group) && entry.source.is_some()).then_some(arg)
            });
            match (members.next(), members.next(), mode) {
                (None, _, GroupMode::Required | GroupMode::ExactlyOne) => {
                    return Err(self.error(ErrorKind::MissingRequired, "group requires an argument").about(group));
                }
                (Some(first), Some(second), GroupMode::Exclusive | GroupMode::ExactlyOne) => {
                    return Err(self
                        .error(
                            ErrorKind::Conflict,
                            format!("{} conflicts with {}", first.spelling(), second.spelling()),
                        )
                        .about(group));
                }
                _ => {}
            }
        }
        if let Some((_, child)) = self.child.as_mut() {
            child.finish()?;
        } else if self.spec.require_child {
            return Err(self
                .error(ErrorKind::MissingRequired, "missing required subcommand")
                .about(OsStr::new("<command>")));
        }
        Ok(())
    }
}
