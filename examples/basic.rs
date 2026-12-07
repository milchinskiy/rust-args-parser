use rust_args_parser::{Argument, ColorChoice, Command, Outcome};
use std::io::{self, IsTerminal};
use std::process::ExitCode;

fn main() -> ExitCode {
    let command = Command::new("show")
        .description("Inspect native paths")
        .arg(Argument::flag("verbose").short('v'))
        .arg(Argument::positional("paths", 1, None));

    match command.try_parse_from(std::env::args_os().skip(1)) {
        Ok(Outcome::Parsed(matches)) => {
            if matches.count("verbose") > 0 {
                println!("{} path(s)", matches.values("paths").len());
            }
            for path in matches.values("paths") {
                println!("{path:?}");
            }
        }
        Ok(Outcome::Information(info)) => {
            println!("{}", info.render(ColorChoice::Auto, io::stdout().is_terminal()).trim_end());
        }
        Err(error) => {
            eprintln!("{}", error.render(ColorChoice::Auto, io::stderr().is_terminal()));
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
