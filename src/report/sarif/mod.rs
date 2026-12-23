use crate::diff::{Change, DiffReport, Severity};
use crate::errors::Result;
use crate::parser::{locate::Locator, ParsedSpec};
use crate::report::finding::{file_name, message, reported, rule_id};
use serde_json::{json, Value};

/// Renders a report with every result placed in `new`, the new specification.
pub fn render(report: &DiffReport, new: &ParsedSpec) -> Result<String> {
    let locator = new.locator();
    let reported: Vec<_> = reported(report).collect();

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
                "locations": [location(change, &locator)],
                // Lines move when a file is edited, so results are matched by what changed.
                "partialFingerprints": {
                    "specquake/v1": json!([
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
                    "name": "specquake",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/dehghandehnaviamin/specquake",
                    "rules": rules,
                }
            },
            "results": results
        }]
    });

    serde_json::to_string_pretty(&sarif)
        .map_err(|e| crate::errors::SpecquakeError::Report(e.to_string()))
}

fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Breaking | Severity::LikelyBreaking => "error",
        Severity::Warning => "warning",
        Severity::Safe | Severity::Information => "note",
    }
}

fn location(change: &Change, locator: &Locator<'_>) -> Value {
    let mut location = json!({
        "logicalLocations": [{ "fullyQualifiedName": change.path }],
    });
    if let Some(place) = locator.locate(change) {
        location["physicalLocation"] = json!({
            "artifactLocation": { "uri": uri(&file_name(place.file)) },
            "region": { "startLine": place.line },
        });
    }
    location
}

/// `path` as a URI reference.
fn uri(path: &str) -> String {
    let mut uri = String::new();
    if path.starts_with('/') {
        uri.push_str("file://");
    }
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(char::from(byte));
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_are_escaped() {
        assert_eq!(uri("api/v1 #2.yaml"), "api/v1%20%232.yaml");
        assert_eq!(uri("/api/a.yaml"), "file:///api/a.yaml");
    }
}
