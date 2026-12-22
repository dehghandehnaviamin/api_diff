#![allow(clippy::expect_used)]

use api_diff::cache;
use api_diff::diff::{self, Severity};

#[test]
fn compare_petstore_detects_breaking_changes() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let old = cache::get_or_parse(&root.join("examples/specs/petstore-v1.yaml")).expect("old");
    let new = cache::get_or_parse(&root.join("examples/specs/petstore-v2.yaml")).expect("new");

    let report = diff::compare(&old, &new).expect("compare");
    assert!(report.has_breaking_changes());
    assert!(report.compatibility.breaking_count >= 2);
    assert_eq!(report.version_recommendation.bump, diff::VersionBump::Major);

    let removed_email = report
        .changes
        .iter()
        .any(|c| c.path.contains("email") && c.severity == Severity::Breaking);
    assert!(removed_email);
}

#[test]
fn identical_specs_score_perfectly() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = root.join("examples/specs/petstore-v1.yaml");
    let old = cache::get_or_parse(&path).expect("old");
    let new = cache::get_or_parse(&path).expect("new");

    let report = diff::compare(&old, &new).expect("compare");
    assert_eq!(report.compatibility.score, 100);
    assert_eq!(report.statistics.total_changes, 0);
}

#[test]
fn json_and_markdown_reports_generate() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let old = cache::get_or_parse(&root.join("examples/specs/petstore-v1.yaml")).expect("old");
    let new = cache::get_or_parse(&root.join("examples/specs/petstore-v2.yaml")).expect("new");
    let report = diff::compare(&old, &new).expect("compare");

    let json = api_diff::report::json::render(&report).expect("json");
    assert!(json.contains("\"compatibility\""));

    let md = api_diff::report::markdown::render(&report);
    assert!(md.contains("Executive Summary"));
}

#[test]
fn html_report_is_self_contained() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let old = cache::get_or_parse(&root.join("examples/specs/petstore-v1.yaml")).expect("old");
    let new = cache::get_or_parse(&root.join("examples/specs/petstore-v2.yaml")).expect("new");
    let report = diff::compare(&old, &new).expect("compare");

    let html =
        api_diff::report::html::render(&report, api_diff::report::ReportOptions { theme: "dark" });
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("API Diff"));
    assert!(html.contains("Compatibility Score"));
}

#[test]
fn sarif_report_has_results() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let old = cache::get_or_parse(&root.join("examples/specs/petstore-v1.yaml")).expect("old");
    let new = cache::get_or_parse(&root.join("examples/specs/petstore-v2.yaml")).expect("new");
    let report = diff::compare(&old, &new).expect("compare");

    let sarif = api_diff::report::sarif::render(&report, &new).expect("sarif");
    assert!(sarif.contains("\"version\": \"2.1.0\""));
    assert!(sarif.contains("\"results\""));
}

#[test]
fn html_report_does_not_execute_spec_content() {
    let payload = "</script><script>alert(1)</script><!--";
    let parse = |property: &str| {
        let spec = serde_json::json!({
            "openapi": "3.0.3",
            "info": { "title": payload, "version": "1" },
            "paths": {},
            "components": { "schemas": { "A": {
                "type": "object", "properties": { property: { "type": "string" } },
            } } },
        });
        api_diff::parser::parse_content(std::path::Path::new("spec.json"), &spec.to_string())
            .expect("parse")
    };
    let report = diff::compare(&parse(payload), &parse("safe")).expect("compare");
    let html =
        api_diff::report::html::render(&report, api_diff::report::ReportOptions { theme: "dark" });

    assert!(!html.contains("<script>alert"));
    assert_eq!(html.matches("</script>").count(), 1);
    assert!(!html.contains("<!--"));
}

#[test]
fn html_report_script_uses_serialized_severity_and_category_names() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let old = cache::get_or_parse(&root.join("examples/specs/petstore-v1.yaml")).expect("old");
    let new = cache::get_or_parse(&root.join("examples/specs/petstore-v2.yaml")).expect("new");
    let report = diff::compare(&old, &new).expect("compare");
    let html =
        api_diff::report::html::render(&report, api_diff::report::ReportOptions { theme: "dark" });

    // The page filters on the JSON names, not on the labels shown to people.
    assert!(html.contains(r#""severity":"LIKELY_BREAKING""#));
    assert!(!html.contains("LIKELY BREAKING"));
    for attribute in [
        r#"data-filter="LIKELY_BREAKING""#,
        r#"data-cat="authentication security_scheme""#,
        r#"data-cat="request_body parameter""#,
    ] {
        assert!(html.contains(attribute), "{attribute}");
    }

    // Every category belongs to exactly one chip, so no change is impossible to filter.
    let mut chips: Vec<_> = html
        .split("data-cat=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .flat_map(|names| names.split(' '))
        .filter(|name| *name != "all")
        .collect();
    chips.sort_unstable();
    assert_eq!(
        chips,
        [
            "authentication",
            "component",
            "cookie",
            "endpoint",
            "example",
            "header",
            "method",
            "other",
            "parameter",
            "request_body",
            "response",
            "schema",
            "security_scheme",
            "server",
            "tag",
        ]
    );
}

#[test]
fn sarif_points_at_the_server_that_changed() {
    let parse = |urls: [&str; 2]| {
        let spec = format!(
            "openapi: 3.0.3\ninfo: {{title: T, version: '1'}}\nservers:\n  - url: {}\n  - url: {}\npaths: {{}}\n",
            urls[0], urls[1]
        );
        api_diff::parser::parse_content(std::path::Path::new("s.yaml"), &spec).expect("parse")
    };
    let new = parse(["https://a.example", "https://c.example"]);
    let mut report =
        diff::compare(&parse(["https://b.example", "https://d.example"]), &new).expect("compare");
    for change in &mut report.changes {
        change.severity = Severity::Warning;
    }
    let sarif = api_diff::report::sarif::render(&report, &new).expect("sarif");
    let sarif: serde_json::Value = serde_json::from_str(&sarif).expect("json");
    let results = sarif["runs"][0]["results"].as_array().expect("results");
    let line = |value: &str| {
        let result = results
            .iter()
            .find(|r| r["properties"]["newValue"] == value);
        result.map(|r| r["locations"][0]["physicalLocation"]["region"]["startLine"].clone())
    };
    assert_eq!(line("https://a.example"), Some(4.into()));
    assert_eq!(line("https://c.example"), Some(5.into()));

    // Two servers were removed from the same place, and are still two results.
    let mut fingerprints: Vec<_> = results
        .iter()
        .map(|r| r["partialFingerprints"]["apiDiff/v1"].to_string())
        .collect();
    fingerprints.sort();
    fingerprints.dedup();
    assert_eq!(fingerprints.len(), 4);
}
