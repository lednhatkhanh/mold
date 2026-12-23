//! Mold CLI entrypoint.

use clap::Parser;
use mold::cli::{Cli, Command};
use mold::commands;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mold_root = mold::paths::resolve_mold_root(cli.mold_root.as_deref())?;

    match cli.command {
        Command::Scaffold(args) | Command::Init(args) => commands::scaffold::run(&mold_root, &args),
        Command::Add(args) => commands::add::run(&mold_root, &args),
        Command::Upgrade(args) => commands::upgrade::run(&mold_root, &args),
        Command::Audit(args) => commands::audit::run(&args),
        Command::CheckSkills(args) => commands::check_skills::run(&args),
        Command::CheckUpstream(args) => commands::check_upstream::run(&mold_root, &args).await,
        Command::Hook(args) => commands::hook::run(&args),
        Command::SmokeTest(args) => commands::smoke_test::run(&mold_root, &args),
    }
}
