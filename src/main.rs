use std::process::ExitCode;
use std::path::PathBuf;
use clap::{Parser, Subcommand, ValueEnum};

mod sync;
mod check;
mod common;
mod management;

#[derive(Parser)]
#[command(version, author, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,

    /// Output format
    #[arg(long, value_enum, default_value = "text", global = true)]
    format: OutputFormat,

    /// Disable colored output
    #[arg(long, global = true)]
    no_color: bool,

    /// Execute the command with single thread
    /// (slow, easy-to-read output, low resource consumption)
    #[arg(global=true, short, long)]
    singlethread: bool,

    #[command(flatten)]
    config: ConfigOptions,
}

#[derive(clap::Args)]
struct ConfigOptions {
    /// Select targets by exact name (repeat to select multiple targets)
    #[arg(short, long)]
    name: Vec<String>,

    /// Narrow down the scope of commands targets by its name (same as `-n` and `--name`)
    #[arg(short, long)]
    target: Vec<String>,

    /// Use .gitwire_local in the current directory instead of .gitwire
    #[arg(short, long)]
    local: bool,

    /// Read a config file; destination paths are relative to its parent directory
    #[arg(short, long, conflicts_with = "local")]
    file: Option<PathBuf>,
}

#[derive(Clone, Copy, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
}

#[derive(Subcommand)]
enum Command {
    /// Synchronizes code depending on a file '.gitwire' definition.
    Sync {
        #[command(flatten)] config: ConfigOptions,
        /// Preview destination changes without writing them
        #[arg(long)] dry_run: bool,
    },

    /// Checks if the synchronized code identical to the original.
    Check {
        #[command(flatten)] config: ConfigOptions,
        /// Show unified diffs from destination to source
        #[arg(long)] diff: bool,
    },

    /// Directly synchronizes code depending on given arguments
    DirectSync {
        /// Preview destination changes without writing them
        #[arg(long)] dry_run: bool,
        #[arg(long)] url: String,
        #[arg(long)] rev: String,
        #[arg(long)] src: String,
        #[arg(long)] dst: String,
        /// Git retrieval method (same values as configuration mtd)
        #[arg(long, value_enum)] mtd: Option<common::Method>,
    },

    /// Directly checks if the code is identical to the code led by given arguments.
    DirectCheck {
        /// Show unified diffs from destination to source
        #[arg(long)] diff: bool,
        #[arg(long)] url: String,
        #[arg(long)] rev: String,
        #[arg(long)] src: String,
        #[arg(long)] dst: String,
        /// Git retrieval method (same values as configuration mtd)
        #[arg(long, value_enum)] mtd: Option<common::Method>,
    },

    /// Display configured targets
    List(ConfigOptions),
    /// Validate configuration without network access
    Validate(ConfigOptions),
    /// Resolve branch and tag revisions to commit hashes
    Lock(ConfigOptions),
    /// Refresh pinned revisions from their configured branch or tag
    Update(ConfigOptions),
}

use common::{ConfigSelection, ConfigSource, Target, Parsed};

fn main() -> ExitCode {
    let cli = Cli::parse();

    let selection = match &cli.command {
        Command::Sync { config: options, .. } | Command::Check { config: options, .. } | Command::List(options)
        | Command::Validate(options) | Command::Lock(options) | Command::Update(options) => {
            let local = cli.config.local || options.local;
            if cli.config.file.is_some() && options.file.is_some() {
                argument_conflict("--file (-f) cannot be used both before and after the subcommand");
            }
            let file = options.file.as_ref().or(cli.config.file.as_ref());
            if local && file.is_some() {
                argument_conflict("--local (-l) cannot be used with --file (-f)");
            }
            ConfigSelection {
                source: match file {
                    Some(file) => ConfigSource::File(file.clone()),
                    None if local => ConfigSource::Local,
                    None => ConfigSource::Repository,
                },
                names: cli.config.name.iter().chain(&cli.config.target)
                    .chain(&options.name).chain(&options.target).cloned().collect(),
            }
        }
        Command::DirectSync { .. } | Command::DirectCheck { .. } => {
            if cli.config.local || !cli.config.name.is_empty() || !cli.config.target.is_empty() || cli.config.file.is_some() {
                argument_conflict("--local (-l), --name (-n), --target (-t), and --file (-f) cannot be used with direct-sync or direct-check");
            }
            ConfigSelection { source: ConfigSource::Repository, names: Vec::new() }
        }
    };

    let json_mode = matches!(cli.format, OutputFormat::Json);
    common::output::set_json_mode(json_mode);

    let no_color = cli.no_color
        || std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    if no_color {
        colored::control::set_override(false);
    }

    let mode = if cli.singlethread {
        common::sequence::Mode::Single
    } else {
        common::sequence::Mode::Parallel
    };

    let target = || Target::Configured(selection.clone());

    let preview_enabled = matches!(&cli.command,
        Command::Sync { dry_run: true, .. } | Command::DirectSync { dry_run: true, .. }
        | Command::Check { diff: true, .. } | Command::DirectCheck { diff: true, .. });
    let reports = common::preview::Reports::default();
    let result = match cli.command {
        Command::Sync { dry_run, .. } => sync::sync(target(), mode, dry_run, reports.clone()),
        Command::Check { diff, .. } => check::check(target(), mode, diff, reports.clone()),
        Command::DirectSync { url, rev, src, dst, mtd, dry_run } =>
            sync::sync(Target::Direct(Parsed { name: None, dsc: None, mtd, track: None, exclude: Vec::new(), url, rev, src, dst }), mode, dry_run, reports.clone()),
        Command::DirectCheck { url, rev, src, dst, mtd, diff } =>
            check::check(Target::Direct(Parsed { name: None, dsc: None, mtd, track: None, exclude: Vec::new(), url, rev, src, dst }), mode, diff, reports.clone()),
        Command::List(_) => return management::list(&selection, json_mode),
        Command::Validate(_) => return management::validate(&selection, json_mode),
        Command::Lock(_) => return management::revise(&selection, false, json_mode),
        Command::Update(_) => return management::revise(&selection, true, json_mode),
    };

    let mut reports = reports.lock().unwrap();
    reports.sort_by(|a, b| (&a.dst, &a.src, &a.name).cmp(&(&b.dst, &b.src, &b.name)));
    if !json_mode {
        for report in reports.iter() { report.print(); }
    }
    if json_mode {
        let (value, code) = json_result(result, preview_enabled.then_some(&reports));
        println!("{value}");
        return code;
    }

    use colored::*;
    match result {
        Ok(true) => {
            println!("{}", "Success".green().bold());
            ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("{}", "Failure".red().bold());
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("{}", e.to_string().red().bold());
            ExitCode::from(2)
        }
    }
}

fn argument_conflict(message: &str) -> ! {
    use clap::CommandFactory;
    Cli::command().error(clap::error::ErrorKind::ArgumentConflict, message).exit()
}

fn json_result(
    result: Result<bool, cause::Cause<common::ErrorType>>,
    reports: Option<&[common::preview::Preview]>,
) -> (serde_json::Value, ExitCode) {
    use serde_json::json;
    let (mut value, code) = match result {
        Ok(true) => (json!({ "status": "success" }), ExitCode::SUCCESS),
        Ok(false) => (json!({ "status": "difference" }), ExitCode::from(1)),
        Err(e) => (json!({ "status": "error", "message": e.to_string() }), ExitCode::from(2)),
    };
    if let Some(reports) = reports {
        match serde_json::to_value(reports) {
            Ok(previews) => value["previews"] = previews,
            Err(e) => {
                return (json!({
                    "status": "error",
                    "message": format!("Cannot serialize previews: {e}"),
                    "previews": []
                }), ExitCode::from(2));
            }
        }
    }
    (value, code)
}

#[test]
fn verify_cli() {
    use clap::CommandFactory;
    Cli::command().debug_assert()
}

#[test]
fn direct_commands_require_each_source_and_destination_argument() {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    let options = ["--url", "--rev", "--src", "--dst"];
    for command in ["direct-sync", "direct-check"] {
        for missing in options {
            let mut args = vec!["git-wire", command];
            for option in options {
                if option != missing {
                    args.extend([option, "value"]);
                }
            }
            let err = Cli::try_parse_from(args).err().expect("expected a missing argument");
            assert_eq!(err.kind(), ErrorKind::MissingRequiredArgument);
            let Some(ContextValue::Strings(arguments)) = err.get(ContextKind::InvalidArg) else {
                panic!("missing argument context for {command} {missing}");
            };
            assert_eq!(arguments.len(), 1);
            assert_eq!(arguments[0].split_whitespace().next(), Some(missing));
        }
    }
}

#[test]
fn configuration_options_work_before_and_after_each_config_command() {
    for command in ["sync", "check", "list", "validate", "lock", "update"] {
        for flag in ["--name", "-n", "--target", "-t"] {
            for args in [
                vec!["git-wire", command, "--local", flag, "app"],
                vec!["git-wire", "--local", flag, "app", command],
            ] {
                let cli = Cli::try_parse_from(&args).unwrap();
                let options = match &cli.command {
                    Command::Sync { config: o, .. } | Command::Check { config: o, .. } | Command::List(o)
                    | Command::Validate(o) | Command::Lock(o) | Command::Update(o) => o,
                    _ => unreachable!(),
                };
                assert!(cli.config.local || options.local);
                assert_eq!(options.target.first().or(options.name.first())
                    .or(cli.config.target.first()).or(cli.config.name.first())
                    .map(String::as_str), Some("app"));
            }
        }
    }
}

#[test]
fn direct_commands_reject_invalid_methods() {
    for command in ["direct-sync", "direct-check"] {
        let error = Cli::try_parse_from([
            "git-wire", command, "--url", "unused", "--rev", "main",
            "--src", "src", "--dst", "dst", "--mtd", "invalid",
        ]).err().unwrap();
        assert_eq!(error.kind(), clap::error::ErrorKind::InvalidValue);
    }
}

#[cfg(unix)]
#[test]
fn json_preview_with_non_utf8_path_returns_structured_error() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use common::preview::{Action, Preview};

    let report = Preview {
        name: None,
        src: "src".into(),
        dst: "dst".into(),
        diff: None,
        actions: Some(vec![Action {
            action: "remove",
            path: OsString::from_vec(vec![0xff]).into(),
        }]),
    };
    let (value, code) = json_result(Ok(true), Some(&[report]));
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(value["status"], "error");
    assert!(value["message"].as_str().unwrap().contains("UTF-8"));
    assert_eq!(value["previews"], serde_json::json!([]));
}
