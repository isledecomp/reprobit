//! `rbit`: rebuild old software byte for byte with its original compiler,
//! and show why the result can be trusted.
#![expect(clippy::print_stdout, reason = "a command-line tool reports on stdout")]

mod accept;
mod addon;
mod behave;
mod binary;
mod build;
mod catalog;
mod cli;
mod decode;
mod demangle;
mod digest;
mod failure;
mod fetch;
mod flags;
mod grind;
mod home;
mod import;
mod library;
mod limits;
#[cfg(feature = "mcp")]
mod mcp;
mod onboard;
mod permute;
mod project;
mod rewrite;
mod runner;
mod scan;
mod score;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "add-ons call the Lua host once the host API lands"
    )
)]
mod script;
mod space;
mod template;
mod tidy;
mod tools;
mod ui;
mod variants;
mod verify;
mod work;

use std::process::ExitCode;

use clap::Parser;
use clap::error::ErrorKind;

/// Reports a command line clap rejected. Under `--json` the agent gets the same typed error
/// a failed command prints; help and version keep clap's own output and exit.
fn unparsed(error: &clap::Error) -> ExitCode {
    let shown = matches!(
        error.kind(),
        ErrorKind::DisplayHelp
            | ErrorKind::DisplayVersion
            | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
    );
    // Parsing failed, so the flag is read from the raw arguments.
    if !shown && std::env::args_os().any(|arg| arg == "--json") {
        let usage = anyhow::Error::new(failure::Usage(
            error.render().to_string().trim_end().to_owned(),
        ));
        println!("{}", failure::json(&usage));
    }
    // clap prints to stderr and picks the exit code: 0 for help, 2 for a usage error.
    // A stderr that cannot be written leaves nothing to report to, so the exit code stands alone.
    if error.print().is_err() {
        return ExitCode::from(2);
    }
    ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2))
}

fn main() -> ExitCode {
    let parsed = match cli::Cli::try_parse() {
        Ok(parsed) => parsed,
        Err(error) => return unparsed(&error),
    };
    ui::set_quiet(parsed.quiet);
    let json = parsed.json;
    #[cfg(feature = "mcp")]
    if let cli::Command::Mcp { tools } = &parsed.command {
        return match mcp::serve(tools) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                ui::error(&format!("{error:#}"));
                ExitCode::from(2)
            }
        };
    }
    match cli::run(parsed.command) {
        Ok(outcome) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&outcome.json).unwrap_or_default()
                );
            } else if !outcome.text.is_empty() {
                println!("{}", outcome.text.trim_end());
            }
            if outcome.ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            if json {
                println!("{}", failure::json(&error));
            }
            ui::error(&format!("{error:#}"));
            ExitCode::from(2)
        }
    }
}
