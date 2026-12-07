# rust-args-parser

A lightweight, declarative command-line parser for Rust. Describe the CLI with
Rust types and receive those types back after parsing and validation. The core
parser has no dependencies. Rust 1.74 or later is required.

## Typed parsing

```toml
rust-args-parser = { version = "4", features = ["derive"] }
```

```rust,no_run
# fn main() {
# #[cfg(feature = "derive")]
# demo::run();
# }
# #[cfg(feature = "derive")]
# mod demo {
use rust_args_parser::{Parser, Subcommand};

#[derive(Parser)]
#[command(name, version, description, author)]
struct Cli {
    #[arg(short, long)]
    verbose: bool,

    #[command(subcommand)]
    command: Operation,
}

#[derive(Subcommand)]
enum Operation {
    /// Build the project.
    #[command(alias = "b")]
    Build {
        #[arg(short, long, default_value = "4")]
        jobs: u32,
    },
    /// Remove build artifacts.
    Clean,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Operation::Build { jobs } => println!("Building with {jobs} jobs (verbose: {})", cli.verbose),
        Operation::Clean => println!("Cleaning"),
    }
}
# pub fn run() { main(); }
# }
```

`Parser::parse()` reads process arguments and returns the typed value. It prints
informational output to stdout and exits with status 0, or prints a diagnostic
to stderr and exits with status 2. `parse_with_color` selects an explicit color
policy. `try_parse()` and `try_parse_from(args)` return
`Result<Outcome<Self>, Diagnostic>` and leave output and termination to the caller.
**Every argument iterator excludes the executable name.**

```rust
# fn main() -> Result<(), rust_args_parser::Diagnostic> {
# #[cfg(feature = "derive")]
# demo::run()?;
# Ok(())
# }
# #[cfg(feature = "derive")]
# mod demo {
use rust_args_parser::{Outcome, Parser};

#[derive(Parser)]
struct Cli {
    #[arg(long)]
    verbose: bool,
}

fn main() -> Result<(), rust_args_parser::Diagnostic> {
    match Cli::try_parse_from(["--verbose"])? {
        Outcome::Parsed(cli) => assert!(cli.verbose),
        Outcome::Information(info) => println!("{}", info.text()),
    }
    Ok(())
}
# pub fn run() -> Result<(), rust_args_parser::Diagnostic> { main() }
# }
```

### Metadata and names

Each bare `#[command(name, version, description, author)]` property independently
reads `CARGO_PKG_NAME`, `CARGO_PKG_VERSION`, `CARGO_PKG_DESCRIPTION`, or
`CARGO_PKG_AUTHORS` at compile time in the consuming crate. The default command
name is the kebab-case Rust type or variant name. An unavailable or blank
automatic name uses that same fallback. Blank or unavailable versions and authors
disable their switches. A blank description leaves the help description empty.
When no description property is supplied, Rust doc comments supply the description.
An explicit expression such as `name = "my-binary"` or
`version = env!("CARGO_PKG_VERSION")` sets that property directly. Use explicit names
to distinguish binaries that share one Cargo package. Metadata and aliases are
scoped to their command.

`#[arg(long)]` derives the spelling from the field name. Normalization strips
the raw identifier prefix, collapses underscores into hyphens, drops leading and
trailing underscores, separates case transitions (including acronyms), and
lowercases letters. For example, `output_file` becomes `--output-file` and
`r#type` becomes `--type`. A bare `short` takes the first character of that
normalized name, which must be an ASCII letter. Use `long = "output"` or
`short = 'O'` to override individual spellings. Only the declared switches are
registered. A field without switches is positional. `#[arg(positional)]` can
make that intent explicit. Argument IDs use the same normalized field names.

### Types, conversion, and validation

| Field | Interpretation |
| --- | --- |
| `bool` with a switch | Presence flag |
| `T: TryFrom<usize>` with a switch and `#[arg(action = "count")]` | Flag occurrence count, with a diagnostic if conversion fails |
| `T` | One required value |
| `Option<T>` | Optional single value |
| `Vec<T>` | Repeated values, possibly empty |

`required` requires at least one effective value or occurrence, including on a
flag, `Option<T>`, or `Vec<T>`. Positional `Vec<T>` fields can declare
`min = N` and `max = N`. Unbounded positionals must be last. The `help`
attribute overrides a field's doc comments, and `value_name` sets its value label.
`env` and `default_value` set switch fallbacks. Flag environment variables
enable the flag by their presence, even if their value is empty.

The default conversion uses strict UTF-8 and `FromStr`. Standard `OsString` and
`PathBuf` fields consume the original native value. A custom converter receives
`&OsStr` and returns `Result<T, E>`, where `T` is the field's scalar or element
type and `E: Display`. It produces the stored value. Every effective value is
converted once, in field declaration order, with repeated values in input order.
`#[command(validate = ...)]` accepts a function taking `&Self` and returning
`Result<(), E>` after the type has been decoded. This works on `Parser`, `Args`,
and `Subcommand`. A validator on a variant receives the decoded enum and runs
before any enum-wide validator. Composed values validate as their fields are
decoded. Errors can borrow from the converter or validator input and are
formatted into owned diagnostics.

```rust
# fn main() -> Result<(), rust_args_parser::Diagnostic> {
# #[cfg(feature = "derive")]
# demo::run()?;
# Ok(())
# }
# #[cfg(feature = "derive")]
# mod demo {
use rust_args_parser::{Outcome, Parser};
use std::ffi::OsStr;
use std::num::NonZeroU16;

fn port(raw: &OsStr) -> Result<NonZeroU16, String> {
    raw.to_str()
        .ok_or("expected a UTF-8 port number")?
        .parse::<NonZeroU16>()
        .map_err(|error| error.to_string())
}

#[derive(Parser)]
#[command(validate = Service::validate)]
struct Service {
    #[arg(long, env = "SERVICE_PORT", default_value = "8080", value_parser = port)]
    port: NonZeroU16,
    #[arg(long, value_parser = port)]
    admin_port: Option<NonZeroU16>,
}

impl Service {
    fn validate(&self) -> Result<(), &'static str> {
        if self.admin_port == Some(self.port) {
            return Err("ports must be distinct");
        }
        Ok(())
    }
}

fn main() -> Result<(), rust_args_parser::Diagnostic> {
    let Outcome::Parsed(service) = Service::try_parse_from(["--port", "3000"])? else {
        unreachable!();
    };
    assert_eq!(service.port.get(), 3000);
    Ok(())
}
# pub fn run() -> Result<(), rust_args_parser::Diagnostic> { main() }
# }
```

`#[command(flatten)]` incorporates an `Args` struct into the current scope at
the field's declaration position. `#[command(subcommand)]` takes a `Subcommand`
enum, or `Option<Enum>` for optional selection. Enums can contain unit variants,
named fields, or a single tuple field implementing `Args`. Named variants can
declare their own nested subcommand. An `Args` struct declares arguments and
groups for its containing scope. Derives support owned, nongeneric command
types and recognize standard wrapper and native types by their usual Rust
paths. Type aliases are treated as scalar types. When the dependency is renamed,
use `#[command(crate = ::your_alias)]` on each derived type.

## Parsing rules

- The parser checks the entire specification first. Switch spellings, argument
  IDs, group names, and child names or aliases must be unique within their
  respective namespaces in a scope. Short names are ASCII letters. Other names
  begin with an alphanumeric character and may contain alphanumeric characters,
  hyphens, and underscores.
- A value-taking switch accepts `--jobs=4`, `--jobs 4`, `-j4`, `-j=4`, and
  `-j 4`. The first value-taking switch in a short cluster consumes its suffix,
  or the next token when the suffix is empty. An attached empty value is a
  supplied value. An equals value on a flag is an input error.
- A separate switch value can be any token that does not look like a switch.
  A single `-` and negative decimal numbers are values or positionals.
  A negative decimal may have a leading or trailing decimal point and may have
  an `e` or `E` exponent with an optional sign and at least one digit. A
  dash-prefixed string can be supplied as an attached switch value. A standalone
  `--` ends both switch parsing and subcommand recognition for the current scope.
- Option sources are CLI, then the named environment variable, then the default.
  A present source replaces the lower-priority sources in full, even for an
  empty value. Scalar options take the last CLI value. Repeated options keep
  CLI values in input order, or one fallback value. Flags are true when present
  and count every CLI occurrence. An environment flag contributes one occurrence.
- Positionals fill greedily in declaration order up to each maximum. The parser
  never reserves tokens for later positionals. Parent and child scopes consume
  independently. A matching subcommand token wins over an available positional
  unless it is consumed as an option value or appears after `--`. Selection
  permanently switches to the child's own options. Aliases select the same
  canonical scope as the primary name.
- Groups use `#[command(group(name = "output", mode = "exclusive"))]` and
  `#[arg(group = "output")]`. Modes are `exclusive`, `required` and
  `exactly_one`. CLI, environment and default sources all count toward group
  membership. Repeated occurrences of the same argument count as one member.
  An exclusive group may contain at most one member that is required or defaulted.
- After specification checks, the first token error in input order wins. An
  informational switch encountered before a token error immediately returns
  successfully and skips required checks, fallbacks, and typed decoding.
  `-h`/`--help` (with the `help` feature), `-V`/`--version`, and
  `-A`/`--author` are reserved only where enabled and also work in short
  clusters. Long informational switches reject attached values. In a cluster,
  an informational letter rejects an immediately following `=` and otherwise
  ends the scan.
- After scanning, required arguments and group rules are checked root to leaf.
  Within a scope the parser checks arguments in declaration order, then groups
  in declaration order, then the required child. Typed decoding starts after all
  structural checks succeed.
- Native values are preserved; text conversion fails on invalid UTF-8. Unix and
  Windows also preserve non-UTF-8 suffixes in attached values. Other targets
  can supply native values as positional tokens or separate switch values.
- Suggestions are scoped to recognized long switches or child names and aliases
  in the current command. They are ranked by character edit distance (including
  adjacent swaps), then spelling. One-character misspellings and short switches produce no suggestions.

## Programmatic specifications

Use `Command` and `Argument` to construct dynamic specifications. The same
parser returns scoped `Matches`, which expose native values, flag counts and
the effective source by argument ID.

```rust
use rust_args_parser::{Argument, Command, Outcome};

fn main() -> Result<(), rust_args_parser::Diagnostic> {
    let command = Command::new("copy")
        .arg(Argument::flag("force").short('f'))
        .arg(Argument::positional("files", 1, None));

    let Outcome::Parsed(matches) = command.try_parse_from(["-f", "source.txt"])? else {
        unreachable!();
    };
    assert_eq!(matches.count("force"), 1);
    assert_eq!(matches.values("files"), &[std::ffi::OsString::from("source.txt")]);
    Ok(())
}
```

## Features and examples

| Feature | Default | Behavior |
| --- | --- | --- |
| `help` | Yes | Generates command help and recognizes `-h`/`--help` |
| `suggest` | Yes | Adds scoped spelling suggestions to diagnostics |
| `color` | Yes | Adds optional ANSI color to help and errors |
| `derive` | No | Enables the `Parser`, `Args`, and `Subcommand` derives |

Automatic color requires a terminal, no `NO_COLOR` variable, and a `TERM`
value other than `dumb`. `ColorChoice::Always` explicitly enables ANSI when the
feature is present. `Diagnostic::render` and `Information::render` accept the
destination's terminal capability. `Display` and `Information::text` are plain text.
Help usage lists switches that require an explicit CLI occurrence. Switches
with environment or default fallbacks are covered by `[options]`, and group
constraints are listed separately.

```sh
cargo run --features derive --example derive_subcommands -- -v build -j8
cargo run --features derive --example derive_basic -- --port 3000
cargo run --example basic -- -v input.txt
```

[API documentation](https://docs.rs/rust-args-parser) · [Changelog](CHANGELOG.md) · MIT / Apache-2.0
