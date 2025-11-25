mod collector;
mod config;
mod output;
mod runtime;
mod stats;

use anyhow::Result;
use clap::Parser;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Output directory for dump files
    output_dir: PathBuf,

    /// Disable automatic ownership fix when running as root
    #[arg(long)]
    no_fix_ownership: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let start = Instant::now();

    // Auto-enable fix_ownership when running via sudo (SUDO_UID/SUDO_GID present),
    // unless --no-fix-ownership is specified
    let fix_ownership = !args.no_fix_ownership && has_sudo_env_vars();

    runtime::run_dump(args.output_dir, fix_ownership, start)
}

fn has_sudo_env_vars() -> bool {
    std::env::var("SUDO_UID").is_ok() && std::env::var("SUDO_GID").is_ok()
}
