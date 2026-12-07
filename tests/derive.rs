#![cfg(feature = "derive")]

use rust_args_parser::{Args, ErrorKind, InformationKind, Outcome, Parser, Subcommand};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn parsed<T>(outcome: Outcome<T>) -> T {
    match outcome {
        Outcome::Parsed(value) => value,
        Outcome::Information(info) => panic!("unexpected information: {info:?}"),
    }
}

#[derive(Debug, Parser)]
#[command(name, description = "An explicit description", version = concat!("v", env!("CARGO_PKG_VERSION")), author = "Example")]
struct MetadataCli {
    #[arg(short, long)]
    output_file: Option<PathBuf>,
    #[arg(long)]
    r#type: bool,
    #[arg(short = 'q')]
    quiet_mode: bool,
}

#[test]
fn metadata_opt_in_and_automatic_switches() {
    #[derive(Debug, Parser)]
    struct HTTPServer {}
    let cli = parsed(MetadataCli::try_parse_from(["-o", "out", "--type", "-q"]).unwrap());
    assert_eq!(cli.output_file.as_deref(), Some(std::path::Path::new("out")));
    assert!(cli.r#type && cli.quiet_mode);
    let error = MetadataCli::try_parse_from(["--quiet-mode"]).unwrap_err();
    assert_eq!(error.command(), env!("CARGO_PKG_NAME"));
    assert_eq!(error.kind(), ErrorKind::UnknownArgument);
    let Outcome::Information(version) = MetadataCli::try_parse_from(["-V"]).unwrap() else { panic!() };
    assert_eq!(version.kind(), InformationKind::Version);
    assert_eq!(version.text(), concat!("v", env!("CARGO_PKG_VERSION")));
    let Outcome::Information(author) = MetadataCli::try_parse_from(["--author"]).unwrap() else { panic!() };
    assert_eq!(author.text(), "Example");
    if cfg!(feature = "help") {
        let Outcome::Information(help) = MetadataCli::try_parse_from(["--help"]).unwrap() else { panic!() };
        assert!(help.text().contains("An explicit description"));
    }

    let error = HTTPServer::try_parse_from(["--version"]).unwrap_err();
    assert_eq!(error.command(), "http-server");
    assert_eq!(error.kind(), ErrorKind::UnknownArgument);
    assert_eq!(HTTPServer::try_parse_from(["--author"]).unwrap_err().kind(), ErrorKind::UnknownArgument);
}

static CONVERSIONS: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
struct PortError<'a>(&'a str, Rc<u16>);
impl fmt::Display for PortError<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (minimum {})", self.0, self.1)
    }
}

fn port(raw: &OsStr) -> Result<u16, PortError<'_>> {
    CONVERSIONS.fetch_add(1, Ordering::Relaxed);
    let text = raw.to_str().ok_or_else(|| PortError("invalid UTF-8", Rc::new(1)))?;
    text.parse::<u16>()
        .ok()
        .filter(|&port| port > 0)
        .and_then(|port| port.checked_add(1))
        .ok_or_else(|| PortError(text, Rc::new(1)))
}

#[derive(Debug, Parser)]
#[command(validate = Self::validate)]
struct Server {
    #[arg(long, default_value = "100", value_parser = port)]
    port: u16,
    #[arg(long, value_parser = port)]
    backup: std::option::Option<u16>,
    #[arg(long, value_parser = port)]
    redirects: std::vec::Vec<u16>,
}

impl Server {
    fn validate(&self) -> Result<(), PortError<'_>> {
        if self.backup == Some(self.port) {
            Err(PortError("backup equals port", Rc::new(1)))
        } else {
            Ok(())
        }
    }
}

#[test]
fn converters_produce_values_once_and_errors_only_need_display() {
    let start = CONVERSIONS.load(Ordering::Relaxed);
    let cli = parsed(
        Server::try_parse_from(["--port=invalid", "--port", "200", "--redirects", "1", "--redirects", "2"]).unwrap(),
    );
    assert_eq!(cli.port, 201);
    assert_eq!(cli.backup, None);
    assert_eq!(cli.redirects, [2, 3]);
    assert_eq!(CONVERSIONS.load(Ordering::Relaxed) - start, 3);

    let defaulted = parsed(Server::try_parse_from(std::iter::empty::<&str>()).unwrap());
    assert_eq!(defaulted.port, 101);
    assert_eq!(CONVERSIONS.load(Ordering::Relaxed) - start, 4);

    let raw = String::from("--port=65535");
    let error = Server::try_parse_from([raw.as_str()]).unwrap_err();
    drop(raw);
    assert_eq!(error.kind(), ErrorKind::InvalidValue);
    assert_eq!(error.subject(), Some(OsStr::new("--port")));
    assert!(error.to_string().contains("65535 (minimum 1)"));
    let error = Server::try_parse_from(["--backup=100"]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidValue);
    assert_eq!(error.command(), "server");
    assert!(error.to_string().contains("backup equals port"));
}

#[derive(Debug, Args)]
#[command(group(name = "output", mode = "exclusive"))]
struct Options {
    #[arg(long, group = "output")]
    quiet: bool,
    #[arg(long, group = "output")]
    verbose: bool,
}

#[derive(Debug, Parser)]
#[command(name = String::from("binary"))]
struct Cli {
    #[command(flatten)]
    options: Options,
    #[arg(short = 'v', action = "count")]
    level: u8,
    #[command(subcommand)]
    child: Child,
}

#[derive(Debug, Subcommand)]
enum Child {
    #[command(name = concat!("remote", "-cmd"), alias = "r")]
    Remote {
        #[command(subcommand)]
        child: Option<Remote>,
    },
    #[cfg(any())]
    Removed,
    #[command(validate = |value| match value {
        Self::Write(args) if args.result == "reserved" => Err("reserved result"),
        _ => Ok(()),
    })]
    Write(WriteArgs),
}

#[derive(Debug, Subcommand)]
#[command(validate = Self::validate)]
enum Remote {
    List,
    #[command(alias = "a", validate = |cmd| match cmd {
        Remote::Add { name } if name.is_empty() => Err("name cannot be empty"),
        _ => Ok(()),
    })]
    Add {
        name: String,
    },
}

impl Remote {
    fn validate(&self) -> Result<(), PortError<'_>> {
        match self {
            Self::Add { name } => {
                assert!(!name.is_empty(), "the variant validator must short-circuit the enum validator");
                if name.starts_with('-') {
                    return Err(PortError(name, Rc::new(1)));
                }
            }
            Self::List => {}
        }
        Ok(())
    }
}

#[derive(Debug, Args)]
struct WriteArgs {
    #[arg(min = 1, max = 2)]
    inputs: Vec<PathBuf>,
    result: OsString,
}

#[test]
fn nested_aliases_composition_ordinals_and_bounds() {
    let cli = parsed(Cli::try_parse_from(["-vv", "--quiet", "r", "a", "origin"]).unwrap());
    assert_eq!(cli.level, 2);
    assert!(cli.options.quiet && !cli.options.verbose);
    assert!(matches!(cli.child, Child::Remote { child: Some(Remote::Add { name }) } if name == "origin"));
    let cli = parsed(Cli::try_parse_from(["remote-cmd"]).unwrap());
    assert!(matches!(cli.child, Child::Remote { child: None }));
    let cli = parsed(Cli::try_parse_from(["r", "list"]).unwrap());
    assert!(matches!(cli.child, Child::Remote { child: Some(Remote::List) }));
    let cli = parsed(Cli::try_parse_from(["write", "one", "two", "out"]).unwrap());
    assert!(matches!(cli.child, Child::Write(WriteArgs { inputs, result }) if inputs.len() == 2 && result == "out"));

    let error = Cli::try_parse_from(["write", "one", "out"]).unwrap_err();
    assert_eq!(error.subject(), Some(OsStr::new("result")));
    assert_eq!(error.command(), "binary write");
    let error = Cli::try_parse_from(["r", "a", ""]).unwrap_err();
    assert!(error.to_string().contains("name cannot be empty"));
    assert_eq!(error.command(), "binary remote-cmd add");
    let error = Cli::try_parse_from(["r", "a", "--", "-reserved"]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidValue);
    assert_eq!(error.command(), "binary remote-cmd add");
    assert!(error.to_string().contains("-reserved (minimum 1)"));
    let error = Cli::try_parse_from(["write", "one", "two", "reserved"]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidValue);
    assert_eq!(error.command(), "binary write");
    assert!(error.to_string().contains("reserved result"));
    assert_eq!(Cli::try_parse_from(["--verbose", "--quiet", "r"]).unwrap_err().kind(), ErrorKind::Conflict);
    assert_eq!(Cli::try_parse_from(["r", "--quiet"]).unwrap_err().kind(), ErrorKind::UnknownArgument);
    assert_eq!(Cli::try_parse_from(std::iter::empty::<&str>()).unwrap_err().kind(), ErrorKind::MissingRequired);
    let many = format!("-{}", "v".repeat(256));
    assert_eq!(Cli::try_parse_from([&many, "r"]).unwrap_err().kind(), ErrorKind::InvalidValue);
}

#[test]
fn cross_fragment_and_dynamic_collisions_are_invalid_specs() {
    #[derive(Debug, Args)]
    struct Shared {
        #[arg(long = "dup")]
        _first: bool,
    }
    fn dup() -> String {
        "dup".into()
    }
    #[derive(Debug, Parser)]
    struct Ambiguous {
        #[command(flatten)]
        _shared: Shared,
        #[arg(long = dup())]
        _second: bool,
    }
    assert_eq!(Ambiguous::try_parse_from(["--dup"]).unwrap_err().kind(), ErrorKind::InvalidSpecification);
}

#[cfg(unix)]
#[test]
fn native_types_and_custom_converters_preserve_non_utf8() {
    use std::os::unix::ffi::OsStringExt;
    #[derive(Debug, Parser)]
    struct Native {
        #[arg(long)]
        path: std::path::PathBuf,
        #[arg(long, value_parser = |raw| Ok::<_, &'static str>(raw.to_os_string()))]
        custom: OsString,
        text: Option<String>,
    }
    let value = OsString::from_vec(vec![0xff, b'x']);
    let args = [OsString::from("--path"), value.clone(), OsString::from("--custom"), value.clone()];
    let cli = parsed(Native::try_parse_from(args.clone()).unwrap());
    assert_eq!(cli.path.as_os_str(), value);
    assert_eq!(cli.custom, value);
    assert_eq!(cli.text, None);
    let error = Native::try_parse_from(args.into_iter().chain([value])).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidValue);
    assert!(error.to_string().contains("not valid UTF-8"));
}
