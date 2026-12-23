use crate::diff::Severity;
use crate::theme::Theme;
use clap::{Parser, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "specquake",
    version,
    about = "Detect breaking changes between two OpenAPI (3.0 or 3.1) specifications",
    long_about = "Compare two OpenAPI 3.0 or 3.1 specifications and detect breaking changes."
)]
pub struct Cli {
    /// Old (baseline) specification: a file, or REVISION:PATH to read it from git
    pub old: PathBuf,

    /// New specification: a file, or REVISION:PATH to read it from git
    pub new: PathBuf,

    #[command(flatten)]
    pub output: OutputOptions,

    #[command(flatten)]
    pub behavior: BehaviorOptions,

    /// Path to configuration file (default: specquake.toml)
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

    /// Write Code Quality report for GitLab merge requests
    #[arg(long, value_name = "FILE")]
    pub code_quality: Option<PathBuf>,

    /// Write CSV export
    #[arg(long, value_name = "FILE")]
    pub csv: Option<PathBuf>,

    /// Launch interactive terminal UI
    #[arg(long)]
    pub terminal: bool,

    /// Theme of the HTML report (default: `theme.default` from the configuration, or dark)
    #[arg(long)]
    pub theme: Option<Theme>,
}

/// The least severe kind of change that fails the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FailOn {
    Breaking,
    LikelyBreaking,
    Warning,
}

impl FailOn {
    pub fn severity(self) -> Severity {
        match self {
            Self::Breaking => Severity::Breaking,
            Self::LikelyBreaking => Severity::LikelyBreaking,
            Self::Warning => Severity::Warning,
        }
    }
}

#[derive(Debug, clap::Args)]
pub struct BehaviorOptions {
    /// Exit with code 1 if there are changes of this severity or worse
    #[arg(long, value_name = "SEVERITY")]
    pub fail_on: Option<FailOn>,

    /// Same as `--fail-on breaking`
    #[arg(long, conflicts_with = "fail_on")]
    pub fail_on_breaking: bool,

    /// Suppress non-error console output
    #[arg(short, long)]
    pub quiet: bool,

    /// Enable verbose logging
    #[arg(short, long)]
    pub verbose: bool,
}

impl BehaviorOptions {
    pub fn fail_threshold(&self) -> Option<Severity> {
        self.fail_on
            .or(self.fail_on_breaking.then_some(FailOn::Breaking))
            .map(FailOn::severity)
    }
}
