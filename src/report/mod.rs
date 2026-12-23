pub mod code_quality;
mod finding;
pub mod html;
pub mod json;
pub mod markdown;
pub mod sarif;
pub mod terminal;

use crate::diff::DiffReport;
use crate::errors::{Result, SpecquakeError};
use crate::parser::ParsedSpec;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, Default)]
pub struct ReportOptions {
    pub theme: &'static str,
}

pub fn write_json(report: &DiffReport, path: &Path) -> Result<()> {
    let content = json::render(report)?;
    write_file(path, content)
}

pub fn write_markdown(report: &DiffReport, path: &Path) -> Result<()> {
    let content = markdown::render(report);
    write_file(path, content)
}

pub fn write_html(report: &DiffReport, path: &Path, options: ReportOptions) -> Result<()> {
    let content = html::render(report, options);
    write_file(path, content)
}

/// `new` is the new specification, which results are placed in.
pub fn write_sarif(report: &DiffReport, new: &ParsedSpec, path: &Path) -> Result<()> {
    let content = sarif::render(report, new)?;
    write_file(path, content)
}

/// `new` is the new specification, which findings are placed in.
pub fn write_code_quality(report: &DiffReport, new: &ParsedSpec, path: &Path) -> Result<()> {
    let content = code_quality::render(report, new)?;
    write_file(path, content)
}

pub fn write_csv(report: &DiffReport, path: &Path) -> Result<()> {
    let mut lines = vec![
        "id,severity,category,kind,path,title,reason,old_value,new_value,impact,recommendation"
            .to_string(),
    ];
    for change in &report.changes {
        lines.push(format!(
            "{},{},{},{},{},{},{},{},{},{},{}",
            escape_csv(&change.id),
            escape_csv(change.severity.label()),
            escape_csv(change.category.label()),
            escape_csv(change.kind.label()),
            escape_csv(&change.path),
            escape_csv(&change.title),
            escape_csv(&change.reason),
            escape_csv(change.old_value.as_deref().unwrap_or("")),
            escape_csv(change.new_value.as_deref().unwrap_or("")),
            escape_csv(&change.impact),
            escape_csv(&change.recommendation),
        ));
    }
    write_file(path, lines.join("\n"))
}

fn escape_csv(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn write_file(path: &Path, content: String) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|source| SpecquakeError::IoWrite {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    fs::write(path, content).map_err(|source| SpecquakeError::IoWrite {
        path: path.to_path_buf(),
        source,
    })
}
