use crate::diff::Severity;
use clap::{Parser, ValueEnum};
use serde::{Deserialize, Serialize};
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

    /// Theme of the HTML report (default: `theme.default` from the configuration, or dark)
    #[arg(long)]
    pub theme: Option<ThemeArg>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeArg {
    #[default]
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
