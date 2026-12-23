use crate::diff::{DiffReport, Severity};
use crate::errors::{Result, SpecquakeError};
use crate::parser::ParsedSpec;
use crate::report::finding::{file_name, message, reported, rule_id};
use serde_json::json;
use std::collections::HashMap;

/// Renders the changes in the Code Quality format of GitLab, with every change placed in `new`,
/// the new specification.
pub fn render(report: &DiffReport, new: &ParsedSpec) -> Result<String> {
    let locator = new.locator();
    // GitLab shows findings with the same fingerprint as one.
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut findings = Vec::new();
    for change in reported(report) {
        let Some(place) = locator.locate(change) else {
            continue;
        };
        let file = file_name(place.file);
        let rule = rule_id(change);
        // Lines move when a file is edited, so findings are recognized by what changed. The file
        // tells the reports of several specifications in one pipeline apart.
        let identity =
            json!([file, rule, change.path, change.old_value, change.new_value]).to_string();
        let repeated = seen.entry(identity.clone()).or_default();
        let fingerprint = fingerprint(&format!("{identity}{repeated}"));
        *repeated += 1;
        findings.push(json!({
            "description": message(change),
            "check_name": rule,
            "fingerprint": fingerprint,
            "severity": severity(change.severity),
            "location": { "path": file, "lines": { "begin": place.line } },
        }));
    }
    serde_json::to_string_pretty(&findings).map_err(|e| SpecquakeError::Report(e.to_string()))
}

fn severity(severity: Severity) -> &'static str {
    match severity {
        Severity::Breaking => "critical",
        Severity::LikelyBreaking => "major",
        Severity::Warning => "minor",
        Severity::Safe | Severity::Information => "info",
    }
}

/// FNV-1a with 128 bits. GitLab compares fingerprints between pipelines, so they have to stay the
/// same in every version, which the hashers of the standard library do not promise.
fn fingerprint(text: &str) -> String {
    let hash = text
        .bytes()
        .fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128, |hash, b| {
            (hash ^ u128::from(b)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        });
    format!("{hash:032x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprints_are_fnv_1a() {
        assert_eq!(fingerprint(""), "6c62272e07bb014262b821756295c58d");
        assert_eq!(fingerprint("a"), "d228cb696f1a8caf78912b704e4a8964");
    }
}
