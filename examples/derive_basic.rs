use rust_args_parser::Parser;
use std::ffi::OsStr;
use std::num::NonZeroU16;

/// Run a local service.
#[derive(Parser)]
#[command(name = "serve", version, validate = Cli::validate)]
struct Cli {
    /// Port to listen on.
    #[arg(short, long, env = "SERVICE_PORT", default_value = "8080", value_parser = parse_port)]
    port: NonZeroU16,

    /// Optional port used by the administration endpoint.
    #[arg(long, value_parser = parse_port)]
    admin_port: Option<NonZeroU16>,
}

fn parse_port(raw: &OsStr) -> Result<NonZeroU16, String> {
    raw.to_str().ok_or("expected a UTF-8 port number")?.parse::<NonZeroU16>().map_err(|err| err.to_string())
}

impl Cli {
    fn validate(&self) -> Result<(), &'static str> {
        if self.admin_port == Some(self.port) {
            Err("ports must be distinct")
        } else {
            Ok(())
        }
    }
}

fn main() {
    let cli = Cli::parse();
    println!("Service port: {}", cli.port);
    if let Some(port) = cli.admin_port {
        println!("Admin port: {port}");
    }
}
