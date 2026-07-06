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
    assert!(html.contains("api_diff"));
    assert!(html.contains("Compatibility Score"));
}

#[test]
fn sarif_report_has_results() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let old = cache::get_or_parse(&root.join("examples/specs/petstore-v1.yaml")).expect("old");
    let new = cache::get_or_parse(&root.join("examples/specs/petstore-v2.yaml")).expect("new");
    let report = diff::compare(&old, &new).expect("compare");

    let sarif = api_diff::report::sarif::render(&report).expect("sarif");
    assert!(sarif.contains("\"version\": \"2.1.0\""));
    assert!(sarif.contains("\"results\""));
}
