use crate::diff::DiffReport;
use crate::errors::Result;

pub fn render(report: &DiffReport) -> Result<String> {
    serde_json::to_string_pretty(report)
        .map_err(|e| crate::errors::ApiDiffError::Report(e.to_string()))
}
