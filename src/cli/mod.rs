use clap::{Parser, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "api_diff",
    version,
    about = "Professional API compatibility analyzer for OpenAPI specifications",
    long_about = "Compare two OpenAPI 3.0 specifications and detect breaking changes. OpenAPI 3.1 support is limited."
)]
pub struct Cli {
    /// Path to the old (baseline) OpenAPI specification
    pub old: PathBuf,

    /// Path to the new OpenAPI specification
    pub new: PathBuf,

    #[command(flatten)]
    pub output: OutputOptions,

    #[command(flatten)]
    pub behavior: BehaviorOptions,

    /// Path to configuration file (default: api_diff.toml)
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
}

#[derive(Debug, clap::Args)]
pub struct OutputOptions {
    /// Write HTML report to file
    #[arg(long, value_name = "FILE")]
    pub html: Option<PathBuf>,

    /// Write JSON report to file
    #[arg(long, value_name = "FILE")]
    pub json: Option<PathBuf>,

    /// Write Markdown report to file
    #[arg(long, value_name = "FILE")]
    pub markdown: Option<PathBuf>,

    /// Write SARIF report for CI integration
    #[arg(long, value_name = "FILE")]
    pub sarif: Option<PathBuf>,

    /// Write CSV export
    #[arg(long, value_name = "FILE")]
    pub csv: Option<PathBuf>,

    /// Launch interactive terminal UI
    #[arg(long)]
    pub terminal: bool,

    /// Report theme for HTML output
    #[arg(long, default_value = "dark")]
    pub theme: ThemeArg,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ThemeArg {
    Dark,
    Light,
}

impl ThemeArg {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

#[derive(Debug, clap::Args)]
pub struct BehaviorOptions {
    /// Exit with code 1 if breaking changes are detected
    #[arg(long)]
    pub fail_on_breaking: bool,

    /// Suppress non-error console output
    #[arg(short, long)]
    pub quiet: bool,

    /// Enable verbose logging
    #[arg(short, long)]
    pub verbose: bool,
}
