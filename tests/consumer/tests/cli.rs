use std::process::{Command, Output};

fn cli() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_metadata-consumer"));
    command.env_remove("RAP_CONSUMER_MODE");
    command
}

fn run(args: &[&str]) -> Output {
    cli().args(args).output().unwrap()
}

#[test]
fn metadata_is_read_in_the_consumer_and_scoped() {
    let version = run(&["--version"]);
    assert!(version.status.success());
    assert_eq!(version.stdout, b"7.8.9\n");
    assert!(version.stderr.is_empty());

    let author = run(&["--author"]);
    assert!(author.status.success());
    assert_eq!(author.stdout, b"Consumer One:Consumer Two\n");

    let help = run(&["--help"]);
    assert!(help.status.success());
    assert!(help.stderr.is_empty());
    let text = std::str::from_utf8(&help.stdout).unwrap();
    assert!(text.contains("Description from the consuming package"));
    assert!(text.contains("Usage: metadata-consumer"));
    assert!(text.contains("-v, --verbose"));
    assert!(!text.contains('\x1b'));

    let child = run(&["s", "--version"]);
    assert_eq!(child.stdout, b"override\n");
    let child = run(&["s", "--help"]);
    assert!(std::str::from_utf8(&child.stdout).unwrap().contains("metadata-consumer show"));
    let child = run(&["s", "--author"]);
    assert_eq!(child.status.code(), Some(2));
    assert!(child.stdout.is_empty());

    let parsed = run(&["-v", "s"]);
    assert_eq!(parsed.stdout, b"application runs\n");
}

#[test]
fn convenience_and_fallible_entry_points_have_distinct_output_behavior() {
    let error = run(&["--unknown"]);
    assert_eq!(error.status.code(), Some(2));
    assert!(error.stdout.is_empty());
    let stderr = std::str::from_utf8(&error.stderr).unwrap();
    assert!(stderr.starts_with("error: metadata-consumer: unknown switch"));
    assert!(!stderr.contains('\x1b'));

    for (args, status) in [(&["-v", "s"][..], 40), (&["--help"][..], 41), (&["--unknown"][..], 42)] {
        let output = cli().env("RAP_CONSUMER_MODE", "fallible").args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(status));
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }
}

#[test]
fn auto_color_honors_terminal_capability_and_environment() {
    let terminal = || {
        let mut command = cli();
        command.env("RAP_CONSUMER_MODE", "terminal").env_remove("NO_COLOR").env("TERM", "xterm");
        command
    };
    let colored = terminal().output().unwrap();
    let text = std::str::from_utf8(&colored.stdout).unwrap();
    assert!(text.contains("\x1b[1;4;37mUsage:\x1b[0m \x1b[1;97mmetadata-consumer\x1b[0m"));
    let plain = run(&["--help"]);
    assert_eq!(terminal().env("TERM", "dumb").output().unwrap().stdout, plain.stdout);
    assert_eq!(terminal().env("NO_COLOR", "").output().unwrap().stdout, plain.stdout);
}

#[test]
fn forced_color_overrides_terminal_capability_and_environment() {
    let output =
        cli().env("RAP_CONSUMER_MODE", "force-color").env("NO_COLOR", "").env("TERM", "dumb").output().unwrap();
    assert!(output.status.success());
    assert!(std::str::from_utf8(&output.stdout).unwrap().contains("\x1b[94m--help\x1b[0m"));
}
