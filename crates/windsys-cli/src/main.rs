mod cli;
mod commands;

use clap::Parser;

#[tokio::main]
async fn main() {
    let args = cli::Cli::parse();
    if let Err(e) = commands::dispatch(args).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
