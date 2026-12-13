mod client;
mod commands;
mod output;

use clap::{Parser, error::ErrorKind};
use patina_cli_protocol::{Error, Reply};
use std::{env, process::ExitCode};

fn main() -> ExitCode {
    let json = env::args_os().any(|arg| arg == "--json");
    let args = match commands::Cli::try_parse() {
        Ok(args) => args,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            let _ = error.print();
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            if !json {
                let _ = error.print();
            }
            return output::print(Reply::fail(Error::InvalidInput), json);
        }
    };
    if matches!(args.command, commands::Command::Version) {
        return output::print(
            Reply::ok(serde_json::json!({"version":env!("CARGO_PKG_VERSION")})),
            json,
        );
    }
    let result = args
        .command
        .request()
        .and_then(|request| client::execute(request, args.profile_parent));
    output::print(result.unwrap_or_else(Reply::fail), json)
}
