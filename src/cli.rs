use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(name = "spotty", version, about = "Publish markdown files to Blogger")]
pub struct Cli {
    /// Emit structured JSON on stdout instead of human text.
    #[arg(long, global = true)]
    pub json: bool,

    /// Log each significant step to stderr. Does not affect stdout.
    #[arg(long, global = true)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, Copy)]
pub struct GlobalCtx {
    pub json: bool,
    pub verbose: bool,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// One-time setup: OAuth2 against Google, write config + credentials.
    Init(InitArgs),
    /// Publish or update a post from a markdown file.
    Publish(PublishArgs),
    /// List posts on the configured blog.
    List(ListArgs),
}

#[derive(Args, Debug)]
pub struct InitArgs {
    /// Numeric Blogger blog ID.
    #[arg(long)]
    pub blog_id: String,

    /// OAuth2 client ID from your Google Cloud project.
    #[arg(long)]
    pub client_id: String,

    /// OAuth2 client secret from the same project.
    #[arg(long)]
    pub client_secret: String,
}

#[derive(Args, Debug)]
pub struct PublishArgs {
    /// Path to a markdown file with YAML front matter.
    pub file: PathBuf,

    /// Save as draft instead of publishing live.
    #[arg(long)]
    pub draft: bool,

    /// Override the configured blog ID for this invocation.
    #[arg(long)]
    pub blog_id: Option<String>,
}

#[derive(Args, Debug)]
pub struct ListArgs {
    /// Maximum posts to return. Default 50, maximum 500.
    #[arg(long, default_value_t = 50)]
    pub limit: u32,

    /// Filter by status: live, draft, or all.
    #[arg(long, default_value = "all")]
    pub status: String,

    /// Override the configured blog ID for this invocation.
    #[arg(long)]
    pub blog_id: Option<String>,
}
