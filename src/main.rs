use std::process::ExitCode;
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
    /// Narrow down the scope of commands targets by its name
    #[arg(short, long)]
    name: Option<String>,

    /// Narrow down the scope of commands targets by its name (same as `-n` and `--name`)
    #[arg(short, long)]
    target: Option<String>,

    /// Use .gitwire_local in the current directory instead of .gitwire
    #[arg(short, long)]
    local: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
}

#[derive(Subcommand)]
enum Command {
    /// Synchronizes code depending on a file '.gitwire' definition.
    Sync(ConfigOptions),

    /// Checks if the synchronized code identical to the original.
    Check(ConfigOptions),

    /// Directly synchronizes code depending on given arguments
    DirectSync {
        #[arg(long)] url: String,
        #[arg(long)] rev: String,
        #[arg(long)] src: String,
        #[arg(long)] dst: String,
        /// Git retrieval method (same values as configuration mtd)
        #[arg(long, value_enum)] mtd: Option<common::Method>,
    },

    /// Directly checks if the code is identical to the code led by given arguments.
    DirectCheck {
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

use common::{Target, Parsed};

fn main() -> ExitCode {
    let cli = Cli::parse();

    let (local, name) = match &cli.command {
        Command::Sync(options) | Command::Check(options) | Command::List(options)
        | Command::Validate(options) | Command::Lock(options) | Command::Update(options) => {
            (cli.config.local || options.local,
             options.target.clone().or(options.name.clone())
                 .or(cli.config.target.clone()).or(cli.config.name.clone()))
        }
        Command::DirectSync { .. } | Command::DirectCheck { .. } => {
            if cli.config.local || cli.config.name.is_some() || cli.config.target.is_some() {
                use clap::CommandFactory;
                Cli::command().error(clap::error::ErrorKind::ArgumentConflict,
                    "--local (-l), --name (-n), and --target (-t) cannot be used with direct-sync or direct-check").exit();
            }
            (false, None)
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

    let target = || if local { Target::Local(name.clone()) } else { Target::Declared(name.clone()) };

    let result = match cli.command {
        Command::Sync(_) => sync::sync(target(), mode),
        Command::Check(_) => check::check(target(), mode),
        Command::DirectSync { url, rev, src, dst, mtd } =>
            sync::sync(Target::Direct(Parsed { name: None, dsc: None, mtd, track: None, url, rev, src, dst }), mode),
        Command::DirectCheck { url, rev, src, dst, mtd } =>
            check::check(Target::Direct(Parsed { name: None, dsc: None, mtd, track: None, url, rev, src, dst }), mode),
        Command::List(_) => return management::list(local, name.as_deref(), json_mode),
        Command::Validate(_) => return management::validate(local, name.as_deref(), json_mode),
        Command::Lock(_) => return management::revise(local, name.as_deref(), false, json_mode),
        Command::Update(_) => return management::revise(local, name.as_deref(), true, json_mode),
    };

    match result {
        Ok(true) => {
            if json_mode {
                println!("{}", serde_json::json!({ "status": "success" }));
            } else {
                use colored::*;
                println!("{}", "Success".green().bold());
            }
            ExitCode::SUCCESS
        }
        Ok(false) => {
            if json_mode {
                println!("{}", serde_json::json!({ "status": "difference" }));
            } else {
                use colored::*;
                println!("{}", "Failure".red().bold());
            }
            ExitCode::from(1)
        }
        Err(e) => {
            if json_mode {
                println!("{}", serde_json::json!({
                    "status": "error",
                    "message": e.to_string()
                }));
            } else {
                use colored::*;
                eprintln!("{}", e.to_string().red().bold());
            }
            ExitCode::from(2)
        }
    }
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
                    Command::Sync(o) | Command::Check(o) | Command::List(o)
                    | Command::Validate(o) | Command::Lock(o) | Command::Update(o) => o,
                    _ => unreachable!(),
                };
                assert!(cli.config.local || options.local);
                assert_eq!(options.target.as_ref().or(options.name.as_ref())
                    .or(cli.config.target.as_ref()).or(cli.config.name.as_ref())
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
