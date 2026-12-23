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
    write_reply(
        reply,
        json,
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    )
}

pub fn json_line(reply: &Reply) -> String {
    serde_json::to_string(reply).expect("serializable CLI response")
}

fn write_reply(reply: Reply, json: bool, out: &mut impl Write, err: &mut impl Write) -> ExitCode {
    let result = if json {
        writeln!(out, "{}", json_line(&reply))
    } else {
        display(&reply.data, out)
    };
    if result.is_err() {
        let _ = writeln!(
            err,
            "Incomplete output. Check the result of any write before retrying."
        );
    }
    if let Some(error) = reply.error {
        let _ = writeln!(err, "{}", hint(error));
        return ExitCode::from(error.exit_code());
    }
    if result.is_err() {
        return ExitCode::from(Error::Failed.exit_code());
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn broken_output_never_masks_conflict_or_a_lost_reply() {
        for (reply, code) in [
            (Reply::ok(json!({"paused":true})), 8),
            (Reply::ok(json!({"rows":2})), 8),
            (Reply::fail(Error::Conflict), 5),
            (Reply::fail(Error::UnknownOutcome), 6),
        ] {
            let mut err = Vec::new();
            let mut truncated = [0; 2];
            assert_eq!(
                write_reply(reply, true, &mut &mut truncated[..], &mut err),
                ExitCode::from(code)
            );
            assert!(
                String::from_utf8(err)
                    .unwrap()
                    .contains("Incomplete output")
            );
        }
    }

    #[test]
    fn json_preserves_partial_writes_and_distinguishes_unknown_outcomes() {
        let data = json!({"conflicts": 3, "items": [
            {"id":"app:a", "status":"applied"},
            {"id":"app:b", "status":"already"},
            {"id":"app:c", "status":"missing", "from":null},
            {"id":"app:d", "status":"changed"},
            {"id":"app:e", "status":"category_conflict", "target_name":null}
        ]});
        for (error, code, result) in [
            (Error::Conflict, 5, data),
            (Error::Conflict, 5, Value::Null),
            (Error::UnknownOutcome, 6, Value::Null),
        ] {
            let mut reply = Reply::fail(error);
            reply.data = result;
            let expected = serde_json::to_value(&reply).unwrap();
            let (mut out, mut err) = (Vec::new(), Vec::new());
            assert_eq!(
                write_reply(reply, true, &mut out, &mut err),
                ExitCode::from(code)
            );
            assert_eq!(serde_json::from_slice::<Value>(&out).unwrap(), expected);
            assert!(!err.is_empty());
        }
    }
}
