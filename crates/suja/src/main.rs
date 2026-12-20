mod branches;
mod cli;
#[cfg(feature = "local")]
mod local;
mod output;

use anyhow::Result;
use clap::Parser;

#[tokio::main]
async fn main() -> Result<()> {
    cli::Cli::parse().run().await
}
