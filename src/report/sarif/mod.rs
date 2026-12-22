use crate::diff::{Change, DiffReport, Severity};
use crate::errors::Result;
use crate::parser::{locate::Locator, ParsedSpec};
use serde_json::{json, Value};
use std::path::{Component, Path};

/// Renders a report with every result placed in `new`, the new specification.
pub fn render(report: &DiffReport, new: &ParsedSpec) -> Result<String> {
    let locator = new.locator();
    let reported: Vec<_> = report
        .changes
        .iter()
        .filter(|c| c.severity <= Severity::Warning)
        .collect();

    // One rule per kind of change, described by the first result that uses it.
    let mut rules: Vec<(String, &Change)> = Vec::new();
    for change in &reported {
        let id = rule_id(change);
        if !rules.iter().any(|(known, _)| *known == id) {
            rules.push((id, change));
        }
    }

    let results: Vec<_> = reported
        .iter()
        .map(|change| {
            let id = rule_id(change);
            json!({
                "ruleIndex": rules.iter().position(|(known, _)| *known == id),
                "ruleId": id,
                "level": level(change.severity),
                "message": { "text": message(change) },
                "locations": [location(change, new, locator.as_ref())],
                // Lines move when a file is edited, so results are matched by what changed.
                "partialFingerprints": {
                    "apiDiff/v1": json!([
                        rule_id(change), change.path, change.old_value, change.new_value,
                    ]).to_string(),
                },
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

    let rules: Vec<_> = rules
        .iter()
        .map(|(id, change)| {
            json!({
                "id": id,
                "shortDescription": { "text": change.title },
                "help": { "text": change.recommendation },
                "properties": { "tags": [change.category.label()] },
            })
        })
        .collect();

    let sarif = json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "api_diff",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/dehghandehnaviamin/api_diff",
                    "rules": rules,
                }
            },
            "results": results
        }]
    });

    serde_json::to_string_pretty(&sarif)
        .map_err(|e| crate::errors::ApiDiffError::Report(e.to_string()))
}

/// `Property removed` in a schema is `schema/property-removed`. Some titles are shared by
/// several categories, which need rules of their own.
fn rule_id(change: &Change) -> String {
    let slug = |text: &str| {
        let words = text.split(|c: char| !c.is_ascii_alphanumeric());
        words
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join("-")
    };
    format!("{}/{}", slug(change.category.label()), slug(&change.title))
}

fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Breaking | Severity::LikelyBreaking => "error",
        Severity::Warning => "warning",
        Severity::Safe | Severity::Information => "note",
    }
}

fn message(change: &Change) -> String {
    let values = match (&change.old_value, &change.new_value) {
        (Some(old), Some(new)) => format!(" ({old} → {new})"),
        _ => String::new(),
    };
    format!(
        "{}: {}{values}. {}",
        change.title, change.path, change.impact
    )
}

fn location(change: &Change, new: &ParsedSpec, locator: Option<&Locator>) -> Value {
    let mut location = json!({
        "logicalLocations": [{ "fullyQualifiedName": change.path }],
    });
    location["physicalLocation"] = json!({
        "artifactLocation": { "uri": file_uri(&new.file) },
        "region": { "startLine": locator.map_or(1, |locator| locator.line(change)) },
    });
    location
}

/// Relative to the working directory where possible, because code scanning matches files
/// relative to the root of the repository.
fn file_uri(file: &Path) -> String {
    let working_dir = std::env::current_dir().ok();
    let relative = working_dir
        .as_deref()
        .and_then(|dir| file.strip_prefix(dir).ok())
        .unwrap_or(file);
    let mut uri = String::new();
    if relative.is_absolute() {
        uri.push_str("file://");
    }
    let mut first = true;
    for component in relative.components() {
        let part = match component {
            Component::CurDir | Component::RootDir => continue,
            other => other.as_os_str().to_string_lossy(),
        };
        if !first || relative.is_absolute() {
            uri.push('/');
        }
        first = false;
        for byte in part.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    uri.push(char::from(byte));
                }
                _ => uri.push_str(&format!("%{byte:02X}")),
            }
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_are_relative_and_escaped() {
        assert_eq!(
            file_uri(Path::new("./api/v1 #2.yaml")),
            "api/v1%20%232.yaml"
        );
        assert_eq!(file_uri(Path::new("../a.yaml")), "../a.yaml");
    }
}
