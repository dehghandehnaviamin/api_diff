//! Direction-aware detection rules: every case here once produced a wrong verdict,
//! was silently missed, or crashed the process.
#![allow(clippy::expect_used)]

use serde_json::{json, Value};
use specquake::compatibility::{finalize_report, score};
use specquake::config::Config;
use specquake::diff::{self, Change, ChangeKind, DiffReport, Severity, VersionBump};
use specquake::parser::{parse_content, ParsedSpec};
use std::path::Path;

fn parse(spec: &Value) -> ParsedSpec {
    parse_content(Path::new("spec.json"), &spec.to_string()).expect("parse")
}

fn compare(old: &Value, new: &Value) -> DiffReport {
    diff::compare(&parse(old), &parse(new)).expect("compare")
}

fn spec(paths: Value, schemas: Value) -> Value {
    json!({
        "openapi": "3.0.3",
        "info": { "title": "T", "version": "1" },
        "paths": paths,
        "components": { "schemas": schemas },
    })
}

fn request(schema: Value) -> Value {
    json!({ "/a": { "post": {
        "requestBody": { "content": { "application/json": { "schema": schema } } },
        "responses": { "200": { "description": "ok" } },
    } } })
}

fn response(schema: Value) -> Value {
    json!({ "/a": { "get": { "responses": { "200": {
        "description": "ok",
        "content": { "application/json": { "schema": schema } },
    } } } } })
}

fn schema_ref(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn compare_request(old: Value, new: Value) -> DiffReport {
    compare(
        &spec(request(old), json!({})),
        &spec(request(new), json!({})),
    )
}

fn compare_response(old: Value, new: Value) -> DiffReport {
    compare(
        &spec(response(old), json!({})),
        &spec(response(new), json!({})),
    )
}

/// The single change with this title; fails when it is missing or duplicated.
fn only<'a>(report: &'a DiffReport, title: &str) -> &'a Change {
    let found: Vec<_> = report.changes.iter().filter(|c| c.title == title).collect();
    assert_eq!(found.len(), 1, "{title}: {:#?}", report.changes);
    found[0]
}

fn assert_severity(report: &DiffReport, title: &str, severity: Severity) {
    assert_eq!(only(report, title).severity, severity, "{title}");
}

// --- Shared component schemas -------------------------------------------------

#[test]
fn required_field_added_to_referenced_request_schema_is_breaking() {
    let old = json!({ "In": { "type": "object", "properties": { "a": { "type": "string" } } } });
    let new = json!({ "In": { "type": "object", "required": ["b"], "properties": {
        "a": { "type": "string" }, "b": { "type": "string" },
    } } });
    let report = compare(
        &spec(request(schema_ref("In")), old),
        &spec(request(schema_ref("In")), new),
    );
    assert_severity(&report, "Property added", Severity::Breaking);
    // "Property added" already covers it; it must not be counted twice.
    assert_eq!(report.changes.len(), 1);
}

#[test]
fn required_field_added_to_response_only_schema_is_safe() {
    let old = json!({ "Out": { "type": "object", "properties": {} } });
    let new = json!({ "Out": { "type": "object", "required": ["b"], "properties": {
        "b": { "type": "string" },
    } } });
    let report = compare(
        &spec(response(schema_ref("Out")), old),
        &spec(response(schema_ref("Out")), new),
    );
    assert!(!report.has_breaking_changes(), "{:#?}", report.changes);
}

#[test]
fn request_usage_is_followed_through_nested_references() {
    let schemas = |inner: Value| {
        json!({
            "Outer": { "type": "object", "properties": {
                "list": { "type": "array", "items": schema_ref("Inner") },
            } },
            "Inner": inner,
        })
    };
    let report = compare(
        &spec(
            request(schema_ref("Outer")),
            schemas(json!({ "type": "object", "properties": { "x": { "type": "string" } } })),
        ),
        &spec(
            request(schema_ref("Outer")),
            schemas(json!({ "type": "object", "required": ["x"], "properties": {
                "x": { "type": "string" },
            } })),
        ),
    );
    assert_severity(&report, "Property became required", Severity::Breaking);
}

#[test]
fn schema_used_in_both_directions_reports_the_worst_severity_once() {
    let paths = json!({ "/a": { "post": {
        "requestBody": { "content": { "application/json": { "schema": schema_ref("S") } } },
        "responses": { "200": {
            "description": "ok",
            "content": { "application/json": { "schema": schema_ref("S") } },
        } },
    } } });
    let report = compare(
        &spec(
            paths.clone(),
            json!({ "S": { "type": "string", "enum": ["x", "y"] } }),
        ),
        &spec(paths, json!({ "S": { "type": "string", "enum": ["x"] } })),
    );
    assert_severity(&report, "Enum values changed", Severity::Breaking);
}

#[test]
fn read_only_properties_do_not_constrain_requests() {
    let paths = request(schema_ref("S"));
    let report = compare(
        &spec(
            paths.clone(),
            json!({ "S": { "type": "object", "properties": {} } }),
        ),
        &spec(
            paths,
            json!({ "S": { "type": "object", "required": ["id"], "properties": {
            "id": { "type": "string", "readOnly": true },
        } } }),
        ),
    );
    assert!(!report.has_breaking_changes(), "{:#?}", report.changes);
}

// --- Direction of schema rules ------------------------------------------------

#[test]
fn enum_severity_depends_on_direction() {
    let one = json!({ "type": "string", "enum": ["x"] });
    let two = json!({ "type": "string", "enum": ["x", "y"] });
    let title = "Enum values changed";

    let removed = compare_request(two.clone(), one.clone());
    assert_severity(&removed, title, Severity::Breaking);
    let added = compare_request(one.clone(), two.clone());
    assert_severity(&added, title, Severity::Safe);
    let removed = compare_response(two.clone(), one.clone());
    assert_severity(&removed, title, Severity::Safe);
    let added = compare_response(one, two);
    assert_severity(&added, title, Severity::LikelyBreaking);
}

#[test]
fn enum_introduced_on_request_is_breaking() {
    let report = compare_request(
        json!({ "type": "string" }),
        json!({ "type": "string", "enum": ["x"] }),
    );
    assert_severity(&report, "Enum values changed", Severity::Breaking);
}

#[test]
fn nullable_severity_depends_on_direction() {
    let plain = json!({ "type": "string" });
    let nullable = json!({ "type": "string", "nullable": true });
    let title = "Nullable flag changed";

    let report = compare_response(plain.clone(), nullable.clone());
    assert_severity(&report, title, Severity::Breaking);
    let report = compare_response(nullable.clone(), plain.clone());
    assert_severity(&report, title, Severity::Safe);
    let report = compare_request(plain.clone(), nullable.clone());
    assert_severity(&report, title, Severity::Safe);
    let report = compare_request(nullable, plain);
    assert_severity(&report, title, Severity::Breaking);
}

#[test]
fn property_becoming_optional_breaks_responses_only() {
    let required = json!({ "type": "object", "required": ["a"], "properties": {
        "a": { "type": "string" },
    } });
    let optional = json!({ "type": "object", "properties": { "a": { "type": "string" } } });
    let title = "Property became optional";

    let report = compare_response(required.clone(), optional.clone());
    assert_severity(&report, title, Severity::Breaking);
    let report = compare_request(required, optional);
    assert_severity(&report, title, Severity::Safe);
}

#[test]
fn integer_format_change_is_detected() {
    let wide = json!({ "type": "integer", "format": "int64" });
    let narrow = json!({ "type": "integer", "format": "int32" });
    let title = "format changed";

    let report = compare_request(wide.clone(), narrow.clone());
    assert_severity(&report, title, Severity::Breaking);
    let report = compare_request(narrow.clone(), wide.clone());
    assert_severity(&report, title, Severity::Safe);
    let report = compare_response(narrow, wide);
    assert_severity(&report, title, Severity::LikelyBreaking);
}

#[test]
fn relaxing_a_request_bound_is_safe_and_tightening_is_not() {
    let short = json!({ "type": "string", "maxLength": 5 });
    let long = json!({ "type": "string", "maxLength": 10 });

    let report = compare_request(short.clone(), long.clone());
    assert_severity(&report, "maxLength changed", Severity::Safe);
    let report = compare_request(long, short);
    assert_severity(&report, "maxLength changed", Severity::LikelyBreaking);
}

#[test]
fn one_of_branch_severity_depends_on_direction() {
    let short = json!({ "type": "string", "maxLength": 5 });
    let one = json!({ "oneOf": [short] });
    let two = json!({ "oneOf": [{ "type": "integer" }, short] });
    let title = "oneOf branch count changed";

    // The surviving branch moved to another index; that alone is not a type change.
    let report = compare_request(two.clone(), one.clone());
    assert_severity(&report, title, Severity::Breaking);
    assert_eq!(report.changes.len(), 1, "{:#?}", report.changes);
    let report = compare_response(one, two);
    assert_severity(&report, title, Severity::LikelyBreaking);
}

#[test]
fn schema_gaining_a_composition_keyword_is_still_compared() {
    let report = compare_response(
        json!({ "type": "object", "properties": { "a": { "type": "string" } } }),
        json!({ "type": "object", "properties": {}, "allOf": [{ "type": "object" }] }),
    );
    assert_severity(&report, "Property removed", Severity::Breaking);
}

// --- Parameters, responses, security ------------------------------------------

#[test]
fn path_level_parameters_are_compared() {
    let paths = |required: bool| {
        json!({ "/a": {
            "parameters": [
                { "name": "q", "in": "query", "required": required, "schema": { "type": "string" } },
            ],
            "get": { "responses": { "200": { "description": "ok" } } },
        } })
    };
    let report = compare(
        &spec(paths(false), json!({})),
        &spec(paths(true), json!({})),
    );
    assert_severity(&report, "Parameter became required", Severity::Breaking);
}

#[test]
fn moving_a_parameter_to_path_level_is_not_a_change() {
    let q = json!([{ "name": "q", "in": "query", "schema": { "type": "string" } }]);
    let ok = json!({ "200": { "description": "ok" } });
    let report = compare(
        &spec(
            json!({ "/a": { "get": { "parameters": q, "responses": ok } } }),
            json!({}),
        ),
        &spec(
            json!({ "/a": { "parameters": q, "get": { "responses": ok } } }),
            json!({}),
        ),
    );
    assert!(report.changes.is_empty(), "{:#?}", report.changes);
}

#[test]
fn removed_default_response_is_detected() {
    let paths = |responses: Value| json!({ "/a": { "get": { "responses": responses } } });
    let ok = json!({ "description": "ok" });
    let title = "Response status code removed";

    let report = compare(
        &spec(paths(json!({ "200": ok, "default": ok })), json!({})),
        &spec(paths(json!({ "200": ok })), json!({})),
    );
    assert_severity(&report, title, Severity::Warning);

    // With no 2xx documented, `default` was the success response.
    let report = compare(
        &spec(paths(json!({ "default": ok })), json!({})),
        &spec(paths(json!({ "404": ok })), json!({})),
    );
    assert_severity(&report, title, Severity::Breaking);
}

#[test]
fn response_headers_are_compared() {
    let paths = |headers: Value| {
        json!({ "/a": { "get": { "responses": { "200": {
            "description": "ok", "headers": headers,
        } } } } })
    };
    let header = |required: bool, ty: &str| json!({ "X-Next": { "required": required, "schema": { "type": ty } } });
    let run = |old: Value, new: Value| {
        compare(&spec(paths(old), json!({})), &spec(paths(new), json!({})))
    };

    let report = run(header(true, "string"), json!({}));
    assert_severity(&report, "Response header removed", Severity::Breaking);
    let report = run(header(false, "string"), json!({}));
    assert_severity(&report, "Response header removed", Severity::LikelyBreaking);
    let report = run(header(true, "string"), header(true, "integer"));
    assert_severity(&report, "Schema type changed", Severity::Breaking);
}

fn secured(global: Value, operation: Option<Value>) -> Value {
    let mut op = json!({ "responses": { "200": { "description": "ok" } } });
    if let Some(security) = operation {
        op["security"] = security;
    }
    let mut spec = spec(
        json!({ "/a": { "get": op.clone() }, "/b": { "get": op } }),
        json!({}),
    );
    spec["security"] = global;
    spec
}

#[test]
fn global_security_change_is_reported_once() {
    let title = "Global security requirements changed";
    let report = compare(
        &secured(json!([]), None),
        &secured(json!([{ "key": [] }]), None),
    );
    assert_severity(&report, title, Severity::Breaking);
    assert_eq!(report.changes.len(), 1);

    let report = compare(
        &secured(json!([{ "key": [] }]), None),
        &secured(json!([{ "key": [] }, { "token": [] }]), None),
    );
    assert_severity(&report, title, Severity::Safe);
}

#[test]
fn global_security_is_ignored_when_every_operation_overrides_it() {
    let own = Some(json!([{ "token": [] }]));
    let report = compare(
        &secured(json!([]), own.clone()),
        &secured(json!([{ "key": [] }]), own),
    );
    assert!(report.changes.is_empty(), "{:#?}", report.changes);
}

#[test]
fn restating_global_security_on_operations_is_not_a_change() {
    let key = json!([{ "key": [] }]);
    let report = compare(
        &secured(key.clone(), None),
        &secured(key.clone(), Some(key)),
    );
    assert!(report.changes.is_empty(), "{:#?}", report.changes);
}

#[test]
fn new_oauth_scope_is_breaking() {
    let report = compare(
        &secured(json!([]), Some(json!([{ "oauth": ["read"] }]))),
        &secured(json!([]), Some(json!([{ "oauth": ["read", "write"] }]))),
    );
    let severities: Vec<_> = report.changes.iter().map(|c| c.severity).collect();
    assert_eq!(severities, [Severity::Breaking, Severity::Breaking]);
}

// --- References ---------------------------------------------------------------

#[test]
fn changed_external_path_reference_is_flagged() {
    let old = spec(json!({ "/a": { "$ref": "./a.yaml" } }), json!({}));
    let new = spec(json!({ "/a": { "$ref": "./b.yaml" } }), json!({}));
    let report = compare(&old, &new);
    assert_severity(&report, "Reference changed", Severity::LikelyBreaking);
    assert!(compare(&old, &old).changes.is_empty());
}

#[test]
fn removed_path_reference_is_an_endpoint_removal() {
    let report = compare(
        &spec(json!({ "/a": { "$ref": "./a.yaml" } }), json!({})),
        &spec(json!({}), json!({})),
    );
    assert_severity(&report, "Endpoint removed", Severity::Breaking);
}

#[test]
fn unresolvable_request_body_is_not_reported_as_removed() {
    let paths = |body: Value| {
        json!({ "/a": { "post": {
            "requestBody": body, "responses": { "200": { "description": "ok" } },
        } } })
    };
    let report = compare(
        &spec(paths(json!({ "content": {} })), json!({})),
        &spec(paths(json!({ "$ref": "./body.yaml" })), json!({})),
    );
    assert_severity(&report, "Reference changed", Severity::LikelyBreaking);
    assert_eq!(report.changes.len(), 1);
}

#[test]
fn swapping_recursive_schemas_terminates() {
    let node = |name: &str, extra: &str| {
        json!({ "type": "object", "properties": {
            "child": schema_ref(name), extra: { "type": "string" },
        } })
    };
    let schemas = json!({ "N1": node("N1", "a"), "N2": node("N2", "b") });
    let report = compare(
        &spec(response(schema_ref("N1")), schemas.clone()),
        &spec(response(schema_ref("N2")), schemas),
    );
    assert_severity(&report, "Property removed", Severity::Breaking);
}

#[test]
fn reference_cycle_terminates() {
    let schemas = json!({ "A": schema_ref("B"), "B": schema_ref("A") });
    let report = compare(
        &spec(response(schema_ref("A")), schemas.clone()),
        &spec(response(json!({ "type": "string" })), schemas),
    );
    assert_severity(&report, "Reference changed", Severity::LikelyBreaking);
}

#[test]
fn removing_the_whole_components_section_is_detected() {
    let old = spec(json!({}), json!({ "A": { "type": "string" } }));
    let mut new = spec(json!({}), json!({}));
    new.as_object_mut().expect("object").remove("components");
    assert_severity(&compare(&old, &new), "Schema removed", Severity::Warning);
}

#[test]
fn ignored_changes_do_not_affect_the_confidence() {
    let old = json!({ "/a": {}, "/b": {} });
    let removed = compare(&spec(old, json!({})), &spec(json!({}), json!({})));
    let counted = score::compute(&removed.changes[..1]);

    let mut changes = removed.changes;
    assert_eq!(changes.len(), 2);
    changes[1].severity = Severity::Information;
    changes[1].tags.push("ignored".to_string());
    // Enough ignored changes to lift the confidence off its lower bound if they counted.
    let ignored = changes[1].clone();
    changes.extend(std::iter::repeat_n(ignored, 8));

    let score = score::compute(&changes);
    assert_eq!(score.score, counted.score);
    assert!((score.confidence - counted.confidence).abs() < f32::EPSILON);
}

fn path_with_parameter(path: &str, name: &str, ty: &str) -> Value {
    json!({ path: { "get": {
        "parameters": [
            { "name": name, "in": "path", "required": true, "schema": { "type": ty } },
        ],
        "responses": { "200": { "description": "ok" } },
    } } })
}

#[test]
fn renaming_a_path_parameter_keeps_the_endpoint() {
    let old = spec(path_with_parameter("/u/{id}/x", "id", "string"), json!({}));
    let renamed = spec(
        path_with_parameter("/u/{userId}/x", "userId", "string"),
        json!({}),
    );
    let report = compare(&old, &renamed);
    assert_eq!(report.changes.len(), 1, "{:?}", report.changes);
    assert_eq!(report.changes[0].kind, ChangeKind::Renamed);
    assert_eq!(report.changes[0].severity, Severity::Information);
    assert_eq!(report.statistics.endpoints_modified, 1);

    // Other changes to the renamed endpoint are still found.
    let retyped = spec(
        path_with_parameter("/u/{userId}/x", "userId", "integer"),
        json!({}),
    );
    let report = compare(&old, &retyped);
    assert!(report
        .breaking_changes()
        .any(|c| c.path == "/u/{userId}/x [GET] parameter path.userId"));
}

#[test]
fn ambiguous_path_parameter_renames_are_not_guessed() {
    let old = spec(json!({ "/u/{a}": {}, "/u/{b}": {} }), json!({}));
    let new = spec(json!({ "/u/{c}": {} }), json!({}));
    let report = compare(&old, &new);
    assert_eq!(report.compatibility.breaking_count, 2);
    assert_eq!(report.statistics.endpoints_added, 1);
    assert_eq!(report.changes.len(), 3, "{:?}", report.changes);
}

fn with_config(config: &str) -> DiffReport {
    let server = |url: &str| {
        let mut spec = spec(json!({}), json!({}));
        spec["servers"] = json!([{ "url": url }]);
        spec
    };
    let mut report = compare(&server("https://a.example"), &server("https://b.example"));
    let config: Config = toml::from_str(config).expect("config");
    finalize_report(&mut report, &config);
    report
}

#[test]
fn likely_breaking_changes_recommend_a_major_version() {
    let report = with_config("");
    assert_eq!(report.compatibility.likely_breaking_count, 1);
    assert_eq!(report.version_recommendation.bump, VersionBump::Major);
    assert!(!report.has_changes_at_least(Severity::Breaking));
    assert!(report.has_changes_at_least(Severity::LikelyBreaking));
    assert!(report.has_changes_at_least(Severity::Warning));
}

#[test]
fn likely_breaking_changes_can_be_treated_as_breaking() {
    let rule = "[rules]\ntreat_likely_breaking_as_breaking = true\n";
    assert_eq!(with_config(rule).compatibility.breaking_count, 1);

    let overridden = format!("{rule}[severity_overrides]\nservers = \"LIKELY_BREAKING\"\n");
    assert_eq!(with_config(&overridden).compatibility.breaking_count, 0);

    for severity in ["LIKELY_BREAKING", "BREAKING"] {
        let ignore = format!("[[ignore]]\npath = \"servers\"\nseverity = \"{severity}\"\n");
        let ignored = with_config(&format!("{rule}{ignore}"));
        assert_eq!(ignored.compatibility.breaking_count, 0, "{severity}");
        assert_eq!(ignored.compatibility.score, 100, "{severity}");
    }
}
