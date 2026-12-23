use clap::{Args, Parser, Subcommand, ValueEnum};
use patina_cli_protocol::{self as wire, Dimension, Error, Kind, Reply, Request};
use std::{
    fs::File,
    io::{self, Read},
    path::PathBuf,
};

const DATE_HELP: &str = "Local dates, inclusive, up to 366 days. today, yesterday, this-week, last-week, this-month, last-month or YYYY-MM-DD[..YYYY-MM-DD].";

#[derive(Parser)]
#[command(
    name = "patina",
    bin_name = "patina",
    version,
    about = "Query and manage local Patina activity",
    after_help = "Examples:\n  patina tracking status --json\n  patina activity summary --range last-week --by category\n  patina classify list --json"
)]
pub struct Cli {
    /// Write a single UTF-8 JSON response.
    #[arg(long, global = true)]
    pub json: bool,
    /// Profile parent. Overrides PATINA_PROFILE_PARENT, then PATINA_GPUI_PROFILE_PARENT, then default lookup.
    #[arg(long, global = true)]
    pub profile_parent: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Print the CLI version without starting Patina.
    Version,
    /// Read or change recording state.
    #[command(subcommand)]
    Tracking(Tracking),
    /// Read local usage, time intervals and titles.
    #[command(subcommand)]
    Activity(Activity),
    /// Review and apply app and website classifications.
    #[command(subcommand)]
    Classify(Classify),
    /// Export activity to a new file. Sensitive columns require explicit selection.
    Export {
        #[arg(long, default_value = "today", help = DATE_HELP)]
        range: String,
        #[arg(long,value_parser=["csv","markdown","parquet","sqlite"])]
        format: String,
        /// Comma separated columns, e.g. start_time,duration_ms,app_name,category.
        #[arg(long, value_delimiter = ',')]
        fields: Vec<String>,
        #[arg(long)]
        output: PathBuf,
    },
}

#[derive(Subcommand)]
pub enum Tracking {
    /// Check whether recording is paused.
    Status,
    /// Stop counting time until resumed.
    Pause,
    /// Continue recording from now.
    Resume,
}

#[derive(Args)]
pub struct Page {
    /// Maximum rows per page (1..1000).
    #[arg(long,default_value_t=100,value_parser=clap::value_parser!(u32).range(1..=1000))]
    limit: u32,
    #[arg(long, default_value_t = 0)]
    offset: usize,
}
impl From<Page> for wire::Page {
    fn from(p: Page) -> Self {
        Self {
            offset: p.offset,
            limit: p.limit as usize,
        }
    }
}

#[derive(Args)]
pub struct Range {
    #[arg(long, alias = "date", default_value = "today", help = DATE_HELP)]
    range: String,
    /// Local hours, end excluded. overnight 00–06, morning 06–12, afternoon 12–18, evening 18–24.
    #[arg(long,default_value="all", value_parser=["all","overnight","morning","afternoon","evening"])]
    period: String,
}
impl From<Range> for wire::Range {
    fn from(r: Range) -> Self {
        Self {
            dates: r.range,
            period: r.period,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum By {
    App,
    Website,
    Category,
}

impl From<By> for Dimension {
    fn from(by: By) -> Self {
        match by {
            By::App => Self::App,
            By::Website => Self::Website,
            By::Category => Self::Category,
        }
    }
}

#[derive(Subcommand)]
pub enum Activity {
    /// Current foreground activity, with no title or URL.
    Current,
    /// Rank usage. Website time overlaps browser time.
    Summary {
        #[command(flatten)]
        range: Range,
        #[arg(long, value_enum, default_value = "app")]
        by: By,
        #[arg(long,value_parser=["total","day"],default_value="total")]
        interval: String,
        #[command(flatten)]
        page: Page,
    },
    /// List intervals for one local date. Optional HH:MM bounds.
    Timeline {
        #[command(flatten)]
        range: Range,
        #[arg(long)]
        app: Option<String>,
        #[arg(long)]
        web: bool,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// Read visible window titles. Supply --app ID --title TEXT for exact intervals.
    Titles {
        #[command(flatten)]
        range: Range,
        #[arg(long)]
        app: Option<String>,
        #[arg(long, conflicts_with = "title")]
        query: Option<String>,
        #[arg(long, requires = "app")]
        title: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// Search visible names without reading titles or URLs.
    Search {
        #[command(flatten)]
        range: Range,
        #[arg(long)]
        query: String,
        #[arg(long, value_enum, default_value = "app")]
        by: By,
        #[command(flatten)]
        page: Page,
    },
}

#[derive(Args)]
pub struct Input {
    /// UTF-8 JSON file or - for stdin. Copy id, from and revision from list. Send 1 to 1000 changes.
    #[arg(long, default_value = "-")]
    file: PathBuf,
}

impl Input {
    fn plan(self) -> Result<serde_json::Value, Error> {
        let stream: Box<dyn Read> = if self.file.as_os_str() == "-" {
            Box::new(io::stdin())
        } else {
            Box::new(File::open(self.file).map_err(|_| Error::InvalidInput)?)
        };
        let bytes = read_limited(stream, wire::MAX_REQUEST)?;
        serde_json::from_slice(&bytes).map_err(|_| Error::InvalidInput)
    }
}

fn read_limited(stream: impl Read, limit: usize) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    stream
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::InvalidInput)?;
    if bytes.len() > limit {
        return Err(Error::TooLarge);
    }
    if bytes.starts_with(b"\xef\xbb\xbf") {
        bytes.drain(..3);
    }
    Ok(bytes)
}

#[derive(Subcommand)]
pub enum Classify {
    /// Show unclassified objects by default, including the original assignment and revision.
    List {
        #[arg(long,default_value="unclassified",value_parser=["unclassified","all"])]
        scope: String,
        #[arg(long,value_parser=["app","website"])]
        kind: Option<String>,
        #[command(flatten)]
        page: Page,
    },
    /// List existing category IDs and labels.
    Categories,
    /// Validate a plan without saving. Use either "to" (category ID) or "create" (new label).
    #[command(
        after_help = r#"Example: patina classify preview --file plan.json --json
Example: patina classify preview --file plan.json --reviewed shown.json --json
{"profile":"PROFILE","changes":[{"id":"app:editor.exe","from":"other","revision":"REV","create":"Research"}]}"#
    )]
    Preview {
        #[command(flatten)]
        input: Input,
        /// Require a fresh, conflict-free match with the reviewed --json output. Never saves.
        #[arg(long, value_name = "FILE")]
        reviewed: Option<PathBuf>,
    },
    /// Submit the reviewed plan. Re-preview any changes before saving.
    #[command(
        after_help = "Example: patina classify apply --file plan.json --preview DIGEST --json"
    )]
    Apply {
        #[command(flatten)]
        input: Input,
        /// Digest returned by preview for the same input.
        #[arg(long)]
        preview: String,
    },
}

impl Command {
    pub fn execute(
        self,
        send: impl FnOnce(Request) -> Result<Reply, Error>,
    ) -> Result<Reply, Error> {
        let request = match self {
            Self::Version => unreachable!(),
            Self::Tracking(cmd) => match cmd {
                Tracking::Status => Request::Status,
                Tracking::Pause => Request::Pause,
                Tracking::Resume => Request::Resume,
            },
            Self::Activity(cmd) => match cmd {
                Activity::Current => Request::Current,
                Activity::Summary {
                    range,
                    by,
                    interval,
                    page,
                } => Request::Summary {
                    range: range.into(),
                    by: by.into(),
                    daily: interval == "day",
                    page: page.into(),
                },
                Activity::Search {
                    range,
                    by,
                    query,
                    page,
                } => Request::Search {
                    range: range.into(),
                    by: by.into(),
                    query,
                    page: page.into(),
                },
                Activity::Timeline {
                    range,
                    app,
                    web,
                    from,
                    to,
                    page,
                } => Request::Timeline {
                    range: range.into(),
                    app,
                    web,
                    from,
                    to,
                    page: page.into(),
                },
                Activity::Titles {
                    range,
                    app,
                    query,
                    title,
                    page,
                } => Request::Titles {
                    range: range.into(),
                    app,
                    query,
                    title,
                    page: page.into(),
                },
            },
            Self::Classify(cmd) => match cmd {
                Classify::List { scope, kind, page } => Request::List {
                    all: scope == "all",
                    kind: kind.map(|k| if k == "app" { Kind::App } else { Kind::Website }),
                    page: page.into(),
                },
                Classify::Categories => Request::Categories,
                Classify::Preview {
                    input,
                    reviewed: None,
                } => Request::Preview {
                    plan: input.plan()?,
                },
                Classify::Preview {
                    input,
                    reviewed: Some(path),
                } => {
                    let file = File::open(path).map_err(|_| Error::InvalidInput)?;
                    // Allow a UTF-8 BOM and one CRLF around the original CLI output.
                    let shown = read_limited(file, wire::MAX_RESPONSE + 5)?;
                    let plan = input.plan()?;
                    let fresh = send(Request::Preview { plan: plan.clone() })?;
                    return crate::review::verify(&shown, &plan, fresh);
                }
                Classify::Apply { input, preview } => Request::Apply {
                    plan: input.plan()?,
                    preview,
                },
            },
            Self::Export {
                range,
                format,
                fields,
                output,
            } => Request::Export {
                range: wire::Range {
                    dates: range,
                    period: "all".into(),
                },
                format,
                fields,
                output: std::path::absolute(output).map_err(|_| Error::InvalidInput)?,
            },
        };
        send(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn help_examples_parse_without_contacting_the_desktop() {
        let cli = Cli::command();
        let classify = cli.find_subcommand("classify").unwrap();
        for cmd in [
            &cli,
            classify.find_subcommand("preview").unwrap(),
            classify.find_subcommand("apply").unwrap(),
        ] {
            let help = cmd.get_after_help().unwrap().to_string();
            let mut examples = 0;
            for line in help.lines().map(str::trim) {
                let line = line.strip_prefix("Example: ").unwrap_or(line);
                if line.starts_with("patina ") {
                    Cli::try_parse_from(line.split_whitespace()).unwrap();
                    examples += 1;
                } else if line.starts_with('{') {
                    let plan: serde_json::Value = serde_json::from_str(line).unwrap();
                    assert!(plan["profile"].is_string());
                    assert!(plan["changes"][0]["revision"].is_string());
                }
            }
            assert!(examples > 0, "{help}");
        }
    }

    #[test]
    fn classification_accepts_default_and_explicit_stdin_with_global_json() {
        for args in [
            &["classify", "preview", "--json"][..],
            &["classify", "preview", "--file", "-", "--json"],
            &["--json", "classify", "preview", "--file=-"],
            &["classify", "apply", "--preview", "digest", "--json"],
            &[
                "classify",
                "apply",
                "--file",
                "-",
                "--preview",
                "digest",
                "--json",
            ],
            &[
                "classify",
                "--json",
                "apply",
                "--preview=digest",
                "--file=-",
            ],
        ] {
            let cli =
                Cli::try_parse_from(std::iter::once("patina").chain(args.iter().copied())).unwrap();
            assert!(cli.json);
            let file = match cli.command {
                Command::Classify(Classify::Preview {
                    input,
                    reviewed: None,
                }) => input.file,
                Command::Classify(Classify::Apply { input, preview }) => {
                    assert_eq!(preview, "digest");
                    input.file
                }
                _ => panic!("unexpected command for {args:?}"),
            };
            assert_eq!(file.as_os_str(), "-");
        }
        assert!(
            Cli::try_parse_from(["patina", "classify", "apply", "--file=-", "--json"]).is_err()
        );
        assert!(
            Cli::try_parse_from(["patina", "classify", "preview", "--file=-", "--file=-"]).is_err()
        );
    }
}
