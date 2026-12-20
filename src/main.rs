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

    /// Narrow down the scope of commands targets by its name
    #[arg(global=true, short, long)]
    name: Option<String>,

    /// Narrow down the scope of commands targets by its name (same as `-n` and `--name`)
    #[arg(global=true, short, long)]
    target: Option<String>,

    /// Execute the command with single thread
    /// (slow, easy-to-read output, low resource consumption)
    #[arg(global=true, short, long)]
    singlethread: bool,

    /// Use .gitwire_local in the current directory instead of .gitwire
    #[arg(global=true, short, long)]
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
    Sync,

    /// Checks if the synchronized code identical to the original.
    Check,

    /// Directly synchronizes code depending on given arguments
    DirectSync {
        #[arg(long)] url: String,
        #[arg(long)] rev: String,
        #[arg(long)] src: String,
        #[arg(long)] dst: String,
    },

    /// Directly checks if the code is identical to the code led by given arguments.
    DirectCheck {
        #[arg(long)] url: String,
        #[arg(long)] rev: String,
        #[arg(long)] src: String,
        #[arg(long)] dst: String,
    },

    /// Display configured targets
    List,
    /// Validate configuration without network access
    Validate,
    /// Resolve branch and tag revisions to commit hashes
    Lock,
    /// Refresh pinned revisions from their configured branch or tag
    Update,
}

use common::{Target, Parsed};

fn main() -> ExitCode {
    let cli = Cli::parse();

    let json_mode = matches!(cli.format, OutputFormat::Json);
    common::output::set_json_mode(json_mode);

    let no_color = cli.no_color
        || std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    if no_color {
        colored::control::set_override(false);
    }

    let target = cli.target.or(cli.name);

    let mode = if cli.singlethread {
        common::sequence::Mode::Single
    } else {
        common::sequence::Mode::Parallel
    };

    let target = if cli.local { Target::Local(target) } else { Target::Declared(target) };

    let result = match cli.command {
        Command::Sync => sync::sync(target, mode),
        Command::Check => check::check(target, mode),
        Command::DirectSync { url, rev, src, dst } =>
            sync::sync(Target::Direct(Parsed { name: None, dsc: None, mtd: None, track: None, url, rev, src, dst }), mode),
        Command::DirectCheck { url, rev, src, dst } =>
            check::check(Target::Direct(Parsed { name: None, dsc: None, mtd: None, track: None, url, rev, src, dst }), mode),
        Command::List => return management::list(cli.local, json_mode),
        Command::Validate => return management::validate(cli.local, json_mode),
        Command::Lock => return management::revise(cli.local, false, json_mode),
        Command::Update => return management::revise(cli.local, true, json_mode),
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
