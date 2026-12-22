use crate::diff::{DiffReport, Severity};
use crate::errors::Result;
use serde_json::json;

pub fn render(report: &DiffReport) -> Result<String> {
    let results: Vec<_> = report
        .changes
        .iter()
        .filter(|c| {
            matches!(
                c.severity,
                Severity::Breaking | Severity::LikelyBreaking | Severity::Warning
            )
        })
        .map(|change| {
            json!({
                "ruleId": format!("API{:?}", change.category).to_uppercase(),
                "level": match change.severity {
                    Severity::Breaking => "error",
                    Severity::LikelyBreaking => "error",
                    Severity::Warning => "warning",
                    _ => "note",
                },
                "message": {
                    "text": format!("{}: {}", change.title, change.reason)
                },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": {
                            "uri": change.path.clone()
                        }
                    }
                }],
                "properties": {
                    "severity": change.severity.label(),
                    "impact": change.impact,
                    "recommendation": change.recommendation,
                    "oldValue": change.old_value,
                    "newValue": change.new_value,
                }
            })
        })
        .collect();

    let sarif = json!({
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "api_diff",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/dehghandehnaviamin/api_diff",
                    "rules": [{
                        "id": "API-BREAKING",
                        "name": "API Breaking Change",
                        "shortDescription": { "text": "Detects breaking API contract changes" }
                    }]
                }
            },
            "results": results
        }]
    });

    serde_json::to_string_pretty(&sarif)
        .map_err(|e| crate::errors::ApiDiffError::Report(e.to_string()))
}
