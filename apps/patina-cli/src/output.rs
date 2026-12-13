use patina_cli_protocol::{Error, Reply};
use serde_json::Value;
use std::{
    io::{self, Write},
    process::ExitCode,
};

fn hint(error: Error) -> &'static str {
    match error {
        Error::InvalidInput => {
            "Invalid arguments or plan. Check the command's --help and preview the exact input."
        }
        Error::Unavailable => {
            "Open Patina, enable the command line interface in Settings > Services, and check --profile-parent."
        }
        Error::Incompatible => {
            "Update the CLI and desktop app together, then reopen your terminal."
        }
        Error::Busy => "Patina is busy. Retry after the current request completes.",
        Error::Conflict => {
            "Review conflicting items and reload their current values before retrying."
        }
        Error::UnknownOutcome => "Connection lost. Check the saved result before retrying.",
        Error::Failed => {
            "Patina could not complete the operation. Check the selected range, destination and permissions."
        }
        Error::TooLarge => "Reduce the request size, date range or page limit.",
    }
}

fn display(value: &Value, out: &mut impl Write) -> io::Result<()> {
    if let Value::Object(fields) = value {
        for (name, value) in fields {
            if let Some(rows) = value.as_array() {
                writeln!(out, "{name} ({})", rows.len())?;
                for row in rows {
                    if let Value::Object(columns) = row {
                        for (key, cell) in columns {
                            write!(out, "{key}={cell}\t")?;
                        }
                        writeln!(out)?;
                    } else {
                        writeln!(out, "{row}")?;
                    }
                }
            } else {
                writeln!(out, "{name}: {value}")?;
            }
        }
    }
    Ok(())
}

pub fn print(reply: Reply, json: bool) -> ExitCode {
    let mut out = io::stdout().lock();
    let result = if json {
        writeln!(
            out,
            "{}",
            serde_json::to_string(&reply).expect("serializable CLI response")
        )
    } else {
        display(&reply.data, &mut out)
    };
    if let Some(error) = reply.error {
        eprintln!("{}", hint(error));
        return ExitCode::from(error.exit_code());
    }
    if result.is_err() {
        return ExitCode::from(Error::Failed.exit_code());
    }
    ExitCode::SUCCESS
}
