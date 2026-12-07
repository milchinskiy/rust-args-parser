use rust_args_parser::{
    Argument as Arg, ColorChoice, Command, Diagnostic, ErrorKind, GroupMode, InformationKind, Outcome, Source,
};
use std::ffi::{OsStr, OsString};

fn text(values: &[OsString]) -> Vec<&str> {
    values.iter().map(|value| value.to_str().unwrap()).collect()
}

#[test]
fn switches_clusters_empty_values_and_cardinality() {
    let spec = Command::new("app")
        .arg(Arg::flag("verbose").short('v').long("verbose"))
        .arg(Arg::option("jobs").short('j').long("jobs").required())
        .arg(Arg::repeated("tags").long("tag"))
        .arg(Arg::positional("parts", 2, Some(2)))
        .arg(Arg::positional("tail", 0, None));
    let Outcome::Parsed(data) = spec
        .try_parse_from(["-vvj-4", "--jobs", "-3e+1", "--tag=", "--tag", "-", "-.5", "--", "--verbose", "finish"])
        .unwrap()
    else {
        panic!("expected parsed arguments")
    };
    assert_eq!(data.count("verbose"), 2);
    assert_eq!(text(data.values("jobs")), ["-3e+1"]);
    assert_eq!(text(data.values("tags")), ["", "-"]);
    assert_eq!(text(data.values("parts")), ["-.5", "--verbose"]);
    assert_eq!(text(data.values("tail")), ["finish"]);
    assert_eq!(data.source("verbose"), Some(Source::CommandLine));
    assert_eq!(data.source("missing"), None);
}

#[test]
fn malformed_switches_and_negative_number_boundaries() {
    let spec = Command::new("app")
        .arg(Arg::flag("verbose").short('v').long("verbose"))
        .arg(Arg::option("jobs").short('j').long("jobs"))
        .arg(Arg::positional("input", 0, Some(1)));
    for (args, kind) in [
        (&["-j"][..], ErrorKind::MissingValue),
        (&["--jobs", "--"][..], ErrorKind::MissingValue),
        (&["--jobs", "-v"][..], ErrorKind::MissingValue),
        (&["-j", "-1e"][..], ErrorKind::MissingValue),
        (&["--verbose=false"][..], ErrorKind::InvalidValue),
        (&["-vv=false"][..], ErrorKind::InvalidValue),
        (&["-1e"][..], ErrorKind::UnknownArgument),
        (&["one", "two"][..], ErrorKind::UnexpectedPositional),
    ] {
        assert_eq!(spec.try_parse_from(args.iter().copied()).unwrap_err().kind(), kind, "{args:?}");
    }
    let Outcome::Parsed(matches) = spec.try_parse_from(["-j=-literal", "-1."]).unwrap() else { panic!() };
    assert_eq!(text(matches.values("jobs")), ["-literal"]);
    assert_eq!(text(matches.values("input")), ["-1."]);
}

#[test]
fn fallbacks_and_effective_group_membership() {
    let absent = "RUST_ARGS_PARSER_UNSET_TEST_VARIABLE";
    assert!(std::env::var_os(absent).is_none());
    let spec = Command::new("app")
        .group("output", GroupMode::ExactlyOne)
        .group("one-or-more", GroupMode::Required)
        .arg(Arg::option("direct").long("direct").group("output").env("PATH").default_value("default"))
        .arg(Arg::flag("other").long("other").group("output"))
        .arg(Arg::repeated("items").long("item").env(absent).default_value("single"))
        .arg(Arg::flag("present").long("present").env("PATH").group("one-or-more"))
        .arg(Arg::flag("second").long("second").group("one-or-more"));
    let Outcome::Parsed(matches) = spec.try_parse_from(["--second"]).unwrap() else { panic!() };
    assert_eq!(matches.source("direct"), Some(Source::Environment));
    assert_eq!(matches.values("direct")[0], std::env::var_os("PATH").unwrap());
    assert_eq!(matches.count("present"), 1);
    assert_eq!(matches.source("items"), Some(Source::Default));
    assert_eq!(text(matches.values("items")), ["single"]);

    let Outcome::Parsed(matches) = spec.try_parse_from(["--direct=", "--item", "a", "--item", "b"]).unwrap() else {
        panic!()
    };
    assert_eq!(matches.source("direct"), Some(Source::CommandLine));
    assert_eq!(text(matches.values("direct")), [""]);
    assert_eq!(text(matches.values("items")), ["a", "b"]);
    let diagnostic = spec.try_parse_from(["--other"]).unwrap_err();
    assert_eq!(diagnostic.kind(), ErrorKind::Conflict);
    assert_eq!(diagnostic.subject(), Some(OsStr::new("output")));
    assert!(diagnostic.to_string().contains("--direct conflicts with --other"));

    let required = Command::new("app")
        .group("selection", GroupMode::Required)
        .arg(Arg::positional("target", 0, Some(1)).group("selection"));
    assert_eq!(required.try_parse_from(std::iter::empty::<&str>()).unwrap_err().kind(), ErrorKind::MissingRequired);
    assert!(required.try_parse_from(["target"]).is_ok());

    let exclusive = Command::new("app")
        .group("write", GroupMode::Exclusive)
        .arg(Arg::flag("force").short('f').group("write"))
        .arg(Arg::flag("safe").short('s').group("write"));
    assert!(exclusive.try_parse_from(std::iter::empty::<&str>()).is_ok());
    assert!(exclusive.try_parse_from(["-ff"]).is_ok());
    assert_eq!(exclusive.try_parse_from(["-fs"]).unwrap_err().kind(), ErrorKind::Conflict);
}

#[test]
fn scopes_aliases_and_delimiter() {
    let spec = Command::new("app")
        .arg(Arg::flag("parent").long("parent"))
        .arg(Arg::option("shared").long("shared"))
        .arg(Arg::positional("root-input", 0, Some(1)))
        .subcommand(Command::new("remote").alias("r").require_subcommand().subcommand(
            Command::new("add").alias("a").arg(Arg::option("shared").long("shared")).arg(Arg::positional(
                "target",
                1,
                Some(1),
            )),
        ));
    let Outcome::Parsed(root) = spec.try_parse_from(["--shared=root", "r", "a", "--shared=child", "target"]).unwrap()
    else {
        panic!()
    };
    assert_eq!(text(root.values("shared")), ["root"]);
    let remote = root.subcommand().unwrap();
    assert_eq!(remote.name(), "remote");
    assert_eq!(remote.values("shared"), &[] as &[OsString]);
    let add = remote.subcommand().unwrap();
    assert_eq!(add.name(), "add");
    assert_eq!(text(add.values("shared")), ["child"]);
    assert_eq!(text(add.values("target")), ["target"]);

    let error = spec.try_parse_from(["remote", "add", "--parent"]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::UnknownArgument);
    assert_eq!(error.command(), "app remote add");
    assert_eq!(error.suggestions(), &[] as &[String]);
    assert_eq!(spec.try_parse_from(["r"]).unwrap_err().command(), "app remote");
    let Outcome::Parsed(data) = spec.try_parse_from(["--", "remote"]).unwrap() else { panic!() };
    assert!(data.subcommand().is_none());
    assert_eq!(text(data.values("root-input")), ["remote"]);
}

#[test]
fn deterministic_suggestions_and_structured_unknown_input() {
    fn assert_diagnostic<T: std::error::Error + Send + Sync>() {}
    let spec = Command::new("app")
        .arg(Arg::flag("word").long("word"))
        .arg(Arg::flag("work").long("work"))
        .arg(Arg::flag("coffee").long("café"))
        .subcommand(Command::new("build").alias("compile"));
    for (token, kind, suggestions) in [
        ("--worz", ErrorKind::UnknownArgument, &["--word", "--work"][..]),
        ("--wodr", ErrorKind::UnknownArgument, &["--word"][..]),
        ("--cafe", ErrorKind::UnknownArgument, &["--café"][..]),
        ("buil", ErrorKind::UnknownCommand, &["build"][..]),
        ("compil", ErrorKind::UnknownCommand, &["compile"][..]),
        ("--versio", ErrorKind::UnknownArgument, &[][..]),
        ("--z", ErrorKind::UnknownArgument, &[][..]),
        ("-z", ErrorKind::UnknownArgument, &[][..]),
    ] {
        let error = spec.try_parse_from([token]).unwrap_err();
        assert_eq!(error.kind(), kind);
        assert_eq!(error.subject(), Some(OsStr::new(token)));
        assert_eq!(error.suggestions(), if cfg!(feature = "suggest") { suggestions } else { &[] });
    }
    assert_diagnostic::<Diagnostic>();
}

#[test]
fn validates_entire_spec_and_reports_first_missing_argument() {
    let cases = [
        Command::new("app").arg(Arg::flag("no-switch")),
        Command::new("app").arg(Arg::flag("number").short('1')),
        Command::new("app").arg(Arg::flag("space").long("bad name")),
        Command::new("app").arg(Arg::flag("a").short('v')).arg(Arg::flag("b").short('v')),
        Command::new("app").arg(Arg::flag("same").short('a')).arg(Arg::positional("same", 0, Some(1))),
        Command::new("app").arg(Arg::positional("unbounded", 0, None)).arg(Arg::positional("next", 1, Some(1))),
        Command::new("app").arg(Arg::positional("range", 3, Some(2))),
        Command::new("app").arg(Arg::positional("zero", 0, Some(0))),
        Command::new("app").arg(Arg::positional("env", 1, Some(1)).env("PATH")),
        Command::new("app").arg(Arg::flag("flag").short('f').default_value("true")),
        Command::new("app").arg(Arg::flag("env").short('e').env("INVALID=ENV")),
        Command::new("app").arg(Arg::flag("group").short('g').group("missing")),
        Command::new("app").group("empty", GroupMode::Exclusive),
        Command::new("app")
            .group("impossible", GroupMode::Exclusive)
            .arg(Arg::flag("required").short('r').group("impossible").required())
            .arg(Arg::option("defaulted").short('d').group("impossible").default_value("present")),
        Command::new("app").subcommand(Command::new("child").alias("child")),
        Command::new("app").version("4").arg(Arg::flag("version").long("version")),
        Command::new("app").require_subcommand(),
        Command::new("app").subcommand(Command::new("child").arg(Arg::option("unreachable"))),
    ];
    for spec in cases {
        assert_eq!(spec.try_parse_from(["--help"]).unwrap_err().kind(), ErrorKind::InvalidSpecification, "{spec:?}");
    }
    let spec = Command::new("app")
        .arg(Arg::positional("first", 1, Some(1)))
        .arg(Arg::option("second").short('s').required())
        .subcommand(Command::new("next").arg(Arg::positional("child", 1, Some(1))));
    let error = spec.try_parse_from(["next"]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::MissingRequired);
    assert_eq!(error.subject(), Some(OsStr::new("first")));
}

#[test]
fn information_is_successful_and_color_is_destination_specific() {
    let spec = Command::new("app")
        .description("Process inputs")
        .version("4.0")
        .author("Example")
        .arg(Arg::option("port").long("port").required())
        .subcommand(Command::new("child").alias("c").description("Child help"));
    for (args, kind, content) in [
        (&["--version", "--unknown"][..], InformationKind::Version, "4.0"),
        (&["-A"][..], InformationKind::Author, "Example"),
    ] {
        let Outcome::Information(info) = spec.try_parse_from(args.iter().copied()).unwrap() else { panic!() };
        assert_eq!(info.kind(), kind);
        assert_eq!(info.text(), content);
        assert_eq!(info.render(ColorChoice::Always, true), content);
    }
    assert_eq!(spec.try_parse_from(["--version=4"]).unwrap_err().kind(), ErrorKind::InvalidValue);
    let error = spec.try_parse_from(["--unknown", "--version"]).unwrap_err();
    assert!(!error.render(ColorChoice::Auto, false).contains('\x1b'));
    assert!(!error.render(ColorChoice::Never, true).contains('\x1b'));
    assert_eq!(error.render(ColorChoice::Always, false).contains('\x1b'), cfg!(feature = "color"));

    if cfg!(feature = "help") {
        let Outcome::Information(help) = spec.try_parse_from(["c", "-h", "--unknown"]).unwrap() else { panic!() };
        assert_eq!(help.kind(), InformationKind::Help);
        assert!(help.text().contains("Child help\n\nUsage: app child"));
        assert!(!help.text().contains("--version"));
        assert!(!help.render(ColorChoice::Auto, false).contains('\x1b'));
        assert_eq!(help.render(ColorChoice::Always, false).contains('\x1b'), cfg!(feature = "color"));
        let Outcome::Information(root) = spec.try_parse_from(["--help"]).unwrap() else { panic!() };
        for expected in ["Process inputs", "--port <VALUE>", "--version", "--author", "child, c"] {
            assert!(root.text().contains(expected), "{expected}");
        }
    } else {
        assert_eq!(spec.try_parse_from(["--help"]).unwrap_err().kind(), ErrorKind::UnknownArgument);
        assert!(Command::new("app").arg(Arg::flag("help").short('h').long("help")).try_parse_from(["-h"]).is_ok());
    }
}

#[cfg(unix)]
#[test]
fn native_values_survive_positionals_and_attached_or_separate_switches() {
    use std::os::unix::ffi::OsStringExt;
    let invalid = OsString::from_vec(vec![0xff]);
    let long = OsString::from_vec(b"--item=\xff".to_vec());
    let short = OsString::from_vec(b"-i\xff".to_vec());
    let spec =
        Command::new("app").arg(Arg::repeated("item").short('i').long("item")).arg(Arg::positional("path", 1, Some(1)));
    let Outcome::Parsed(matches) =
        spec.try_parse_from([long, short, "-i".into(), invalid.clone(), "--".into(), invalid.clone()]).unwrap()
    else {
        panic!()
    };
    assert_eq!(matches.values("item"), &[invalid.clone(), invalid.clone(), invalid.clone()]);
    assert_eq!(matches.values("path"), &[invalid]);
}

#[cfg(windows)]
#[test]
fn native_windows_attached_value_keeps_unpaired_surrogate() {
    use std::os::windows::ffi::OsStringExt;
    let invalid = OsString::from_wide(&[0xd800]);
    let mut long = OsString::from("--café=");
    long.push(&invalid);
    let spec = Command::new("app").arg(Arg::option("item").long("café"));
    let Outcome::Parsed(matches) = spec.try_parse_from([long]).unwrap() else { panic!() };
    assert_eq!(matches.values("item"), &[invalid]);
}

#[cfg(feature = "help")]
#[test]
fn help_usage_shows_only_switches_that_require_cli_input() {
    let spec = Command::new("app")
        .arg(Arg::option("port").short('p').long("port").required().value_name("PORT"))
        .arg(Arg::repeated("tag").short('t').required().value_name("TAG"))
        .arg(Arg::flag("force").long("force").required())
        .arg(Arg::flag("env-flag").long("env-flag").required().env("APP_FLAG"))
        .arg(Arg::option("default").long("default").required().default_value("value"))
        .arg(Arg::flag("optional").short('o'))
        .arg(Arg::positional("input", 1, Some(1)))
        .arg(Arg::positional("rest", 0, None))
        .subcommand(Command::new("child"))
        .require_subcommand();
    let Outcome::Information(help) = spec.try_parse_from(["--help"]).unwrap() else { panic!() };
    assert_eq!(
        help.text().lines().next(),
        Some("Usage: app [options] --port <PORT> -t <TAG>... --force <input> [rest...] <command>"),
    );
}

#[cfg(feature = "help")]
#[test]
fn help_rendering_styles_semantic_elements_and_preserves_plain_columns() {
    let spec = Command::new("app")
        .description("Process inputs")
        .version("4")
        .author("Example")
        .group("output", GroupMode::Exclusive)
        .arg(Arg::option("port").short('p').long("pört").required().value_name("PORT").help("Set port"))
        .arg(Arg::flag("quiet").short('q').long("quiet").group("output").help("Silence output"))
        .arg(Arg::positional("input", 1, Some(1)).help("Read input"))
        .subcommand(Command::new("child").alias("c").description("Child help"));
    let Outcome::Information(root) = spec.try_parse_from(["-h"]).unwrap() else { panic!() };
    let Outcome::Information(child) = spec.try_parse_from(["c", "--help"]).unwrap() else { panic!() };
    let color = ColorChoice::Always;
    let styles =
        ["\x1b[1;4;37m", "\x1b[4;37m", "\x1b[1;97m", "\x1b[94m", "\x1b[93m", "\x1b[96m", "\x1b[95m", "\x1b[0m"];
    for help in [&root, &child] {
        let plain = help.text();
        assert!(!plain.contains('\x1b'));
        assert_eq!(help.render(ColorChoice::Never, true), plain);
        assert_eq!(help.render(ColorChoice::Auto, false), plain);
        let rendered = help.render(color, false);
        let stripped = styles.iter().fold(rendered.clone(), |text, style| text.replace(style, ""));
        assert_eq!(stripped, plain);
        assert_eq!(rendered != plain, cfg!(feature = "color"));
    }

    let columns = ["Set port", "Silence output", "Show help", "Show version", "Show author"].map(|description| {
        let line = root.text().lines().find(|line| line.contains(description)).unwrap();
        line.split_once(description).unwrap().0.chars().count()
    });
    assert!(columns.iter().all(|&column| column == columns[0]));

    if cfg!(feature = "color") {
        let rendered = root.render(color, false);
        for fragment in [
            "Process inputs\n\n\x1b[1;4;37mUsage:\x1b[0m \x1b[1;97mapp\x1b[0m",
            "\x1b[94m[options]\x1b[0m \x1b[94m--pört\x1b[0m \x1b[96m<PORT>\x1b[0m \x1b[93m<input>\x1b[0m \x1b[95m[command]\x1b[0m\n",
            "\x1b[4;37mOptions:\x1b[0m\n",
            "\x1b[94m-p\x1b[0m, \x1b[94m--pört\x1b[0m \x1b[96m<PORT>\x1b[0m  Set port [required]\n",
            "\x1b[94m-q\x1b[0m, \x1b[94m--quiet\x1b[0m",
            "\x1b[94m-h\x1b[0m, \x1b[94m--help\x1b[0m",
            "\x1b[94m-V\x1b[0m, \x1b[94m--version\x1b[0m",
            "\x1b[94m-A\x1b[0m, \x1b[94m--author\x1b[0m",
            "\x1b[4;37mArguments:\x1b[0m\n  \x1b[93minput\x1b[0m  Read input [required]\n",
            "\x1b[4;37mCommands:\x1b[0m\n  \x1b[95mchild\x1b[0m, \x1b[95mc\x1b[0m  Child help\n",
            "\x1b[4;37mGroups:\x1b[0m\n  \x1b[4;37moutput\x1b[0m  At most one of --quiet\n",
        ] {
            assert!(rendered.contains(fragment), "missing {fragment:?} in {rendered:?}");
        }
        assert!(child
            .render(color, false)
            .contains("Child help\n\n\x1b[1;4;37mUsage:\x1b[0m \x1b[1;97mapp\x1b[0m \x1b[95mchild\x1b[0m"));
    }
}
