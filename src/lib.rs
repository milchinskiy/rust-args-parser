#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

mod error;
mod matches;
mod parse;
mod spec;

#[cfg(feature = "help")]
mod help;
#[cfg(feature = "suggest")]
mod suggest;

pub use error::{ColorChoice, Diagnostic, ErrorKind, Information, InformationKind, Outcome};
pub use matches::{Matches, Source};
pub use spec::{Argument, Command, GroupMode};

#[cfg(feature = "derive")]
#[doc(hidden)]
pub mod __derive;
#[cfg(feature = "derive")]
pub use __derive::{Args, Parser, Subcommand};
#[cfg(feature = "derive")]
pub use rust_args_parser_derive::{Args, Parser, Subcommand};
#[cfg(feature = "derive")]
extern crate self as rust_args_parser;
