use rust_args_parser::{Parser, Subcommand};

/// Build or clean a project.
#[derive(Parser)]
#[command(name, version)]
struct Cli {
    #[arg(short, long)]
    verbose: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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
    if cli.verbose {
        println!("Verbose output enabled");
    }
    match cli.command {
        Command::Build { jobs } => println!("Build with {jobs} jobs"),
        Command::Clean => println!("Clean"),
    }
}
