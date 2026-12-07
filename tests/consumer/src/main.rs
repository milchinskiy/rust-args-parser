use cli::{Args, ColorChoice, Outcome, Parser, Subcommand};
use std::process::ExitCode;

#[derive(Parser)]
#[command(crate = ::cli, name, version, description, author)]
struct Application {
    #[command(flatten)]
    settings: Settings,
    #[command(subcommand)]
    command: Option<Operation>,
}

#[derive(Args)]
#[command(crate = ::cli)]
struct Settings {
    #[arg(short, long)]
    verbose: bool,
}

#[derive(Subcommand)]
#[command(crate = ::cli)]
enum Operation {
    #[command(alias = "s", name = "show", version = "override", description = "Explicit child description")]
    Show,
}

fn main() -> ExitCode {
    match std::env::var("RAP_CONSUMER_MODE").as_deref() {
        Ok("fallible") => match Application::try_parse() {
            Ok(Outcome::Parsed(_)) => ExitCode::from(40),
            Ok(Outcome::Information(_)) => ExitCode::from(41),
            Err(_) => ExitCode::from(42),
        },
        Ok(mode @ ("terminal" | "force-color")) => {
            let Outcome::Information(help) = Application::try_parse_from(["--help"]).unwrap() else {
                unreachable!();
            };
            let output = if mode == "terminal" {
                help.render(ColorChoice::Auto, true)
            } else {
                help.render(ColorChoice::Always, false)
            };
            print!("{output}");
            ExitCode::SUCCESS
        }
        _ => {
            let app = Application::parse();
            if let (true, Some(Operation::Show)) = (app.settings.verbose, app.command) {
                println!("application runs");
            }
            ExitCode::SUCCESS
        }
    }
}
