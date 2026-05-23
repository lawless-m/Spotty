use std::process::ExitCode;

use clap::Parser;

mod blogger;
mod cli;
mod commands;
mod config;
mod error;
mod frontmatter;
mod markdown;
mod oauth;
mod output;

fn main() -> ExitCode {
    let cli = cli::Cli::parse();
    let ctx = cli::GlobalCtx {
        json: cli.json,
        verbose: cli.verbose,
    };

    let result = match cli.command {
        cli::Command::Init(args) => commands::init::run(args, &ctx),
        cli::Command::Publish(args) => commands::publish::run(args, &ctx),
        cli::Command::List(args) => commands::list::run(args, &ctx),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            output::report_error(&err, ctx.json);
            ExitCode::from(err.exit_code())
        }
    }
}
