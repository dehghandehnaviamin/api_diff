pub mod cache;
pub mod cli;
pub mod compatibility;
pub mod config;
pub mod diff;
pub mod errors;
pub mod parser;
pub mod report;
pub mod rules;
pub mod theme;
pub mod utils;

use crate::cli::Cli;
use crate::config::Config;
use crate::errors::Result;
use crate::report::ReportOptions;

pub fn run(cli: Cli) -> Result<i32> {
    let config = load_config(&cli)?;

    let old = crate::cache::get_or_parse(&cli.old)?;
    let new = crate::cache::get_or_parse(&cli.new)?;

    let mut report = crate::diff::compare(&old, &new)?;
    crate::compatibility::finalize_report(&mut report, &config);

    if cli.output.sarif.is_some() {
        locate_changes(&mut report, &new);
    }

    let options = ReportOptions {
        theme: cli.output.theme.unwrap_or(config.theme.default).as_str(),
    };

    let has_output = cli.output.html.is_some()
        || cli.output.json.is_some()
        || cli.output.markdown.is_some()
        || cli.output.sarif.is_some()
        || cli.output.csv.is_some()
        || cli.output.terminal;

    if let Some(path) = &cli.output.html {
        crate::report::write_html(&report, path, options)?;
        if !cli.behavior.quiet {
            eprintln!("HTML report written to {}", path.display());
        }
    }

    if let Some(path) = &cli.output.json {
        crate::report::write_json(&report, path)?;
        if !cli.behavior.quiet {
            eprintln!("JSON report written to {}", path.display());
        }
    }

    if let Some(path) = &cli.output.markdown {
        crate::report::write_markdown(&report, path)?;
        if !cli.behavior.quiet {
            eprintln!("Markdown report written to {}", path.display());
        }
    }

    if let Some(path) = &cli.output.sarif {
        crate::report::write_sarif(&report, path)?;
        if !cli.behavior.quiet {
            eprintln!("SARIF report written to {}", path.display());
        }
    }

    if let Some(path) = &cli.output.csv {
        crate::report::write_csv(&report, path)?;
        if !cli.behavior.quiet {
            eprintln!("CSV export written to {}", path.display());
        }
    }

    if cli.output.terminal {
        crate::report::terminal::run(report.clone())?;
    } else if !has_output {
        print_console_summary(&report);
    }

    let failed = cli
        .behavior
        .fail_threshold()
        .is_some_and(|threshold| report.has_changes_at_least(threshold));
    Ok(i32::from(failed))
}

/// Points every change at a line of the new specification.
fn locate_changes(report: &mut crate::diff::DiffReport, new: &crate::parser::ParsedSpec) {
    let Some(locator) = new.locator() else {
        return;
    };
    for change in &mut report.changes {
        change.location = Some(crate::diff::SourceLocation {
            file: new.file.clone(),
            line: locator.line(&change.path),
        });
    }
}

fn load_config(cli: &Cli) -> Result<Config> {
    match &cli.config {
        Some(path) => Config::load(path),
        None => Ok(Config::discover()?.unwrap_or_default()),
    }
}

fn print_console_summary(report: &crate::diff::DiffReport) {
    println!();
    println!(
        "  ◆ api_diff — {} → {}",
        report.old_api.title, report.new_api.title
    );
    println!();
    println!(
        "  Compatibility: {}/100  │  Risk: {}  │  Version: {}",
        report.compatibility.score,
        report.compatibility.risk_level.label(),
        report.version_recommendation.bump.label(),
    );
    println!(
        "  Changes: {} total ({} breaking, {} warnings)",
        report.statistics.total_changes,
        report.compatibility.breaking_count,
        report.compatibility.warning_count + report.compatibility.likely_breaking_count,
    );
    println!();

    for change in report.changes.iter().take(20) {
        println!(
            "  {} [{}] {} — {}",
            change.severity.icon(),
            change.severity.label(),
            change.path,
            change.title,
        );
    }

    if report.changes.len() > 20 {
        println!();
        println!(
            "  … and {} more changes. Use --html or --terminal for full report.",
            report.changes.len() - 20
        );
    }
    println!();
}
