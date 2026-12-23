//! Changes with a known answer: what clients notice when a schema changes, by direction.
#![allow(clippy::expect_used)]

use serde_json::{json, Value};
use specquake::diff::{self, DiffReport, Severity};
use specquake::parser::parse_content;
use std::path::Path;
use Severity::{Breaking, LikelyBreaking, Safe, Warning};

fn compare(old: &Value, new: &Value) -> DiffReport {
    let parse =
        |spec: &Value| parse_content(Path::new("spec.json"), &spec.to_string()).expect("parse");
    diff::compare(&parse(old), &parse(new)).expect("compare")
}

fn document(version: &str, operation: Value) -> Value {
    let object = |name: &str| json!({ "type": "object", "properties": { name: {} } });
    let mut nullable = object("a");
    nullable["nullable"] = json!(true);
    json!({
        "openapi": version,
        "info": { "title": "T", "version": "1" },
        "paths": { "/a": { "post": operation } },
        "components": { "schemas": {
            "A": object("a"), "SameAsA": object("a"), "NullableA": nullable,
            "B": object("b"), "C": object("c"),
            "Several": { "anyOf": [reference("A"), reference("B")] },
        } },
    })
}

fn reference(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn request(version: &str, content: Value) -> Value {
    let ok = json!({ "200": { "description": "ok" } });
    document(
        version,
        json!({ "requestBody": { "content": content }, "responses": ok }),
    )
}

fn response(version: &str, content: Value) -> Value {
    document(
        version,
        json!({ "responses": { "200": { "description": "ok", "content": content } } }),
    )
}

fn body(schema: &Value) -> Value {
    json!({ "application/json": { "schema": schema } })
}

fn worst(report: &DiffReport) -> Severity {
    let severities = report.changes.iter().map(|change| change.severity);
    severities
        .max_by_key(|severity| severity.score_penalty())
        .expect("a change")
}

/// The most severe change when the schema is sent and when it is received.
fn severities(old: &Value, new: &Value) -> (Severity, Severity) {
    let (old, new) = (body(old), body(new));
    let sent = compare(
        &request("3.0.3", old.clone()),
        &request("3.0.3", new.clone()),
    );
    let received = compare(&response("3.0.3", old), &response("3.0.3", new));
    (worst(&sent), worst(&received))
}

#[test]
fn changes_are_judged_by_what_clients_notice() {
    let string = json!({ "type": "string" });
    let integer = json!({ "type": "integer" });
    let number = json!({ "type": "number" });
    let strings = json!({ "type": "array", "items": string });
    let object = json!({ "type": "object" });
    let with = |schema: &Value, keyword: &str, value: Value| {
        let mut schema = schema.clone();
        schema[keyword] = value;
        schema
    };
    let map = |values: &Value| with(&object, "additionalProperties", values.clone());
    let any_of = |names: &[&str]| {
        let branches: Vec<_> = names.iter().map(|name| reference(name)).collect();
        json!({ "anyOf": branches })
    };

    // Each is checked in both directions: (sent, received), and the same for the way back.
    for (old, new, forward, back) in [
        // Types
        (&integer, &number, (Safe, Breaking), (Breaking, Safe)),
        (
            &string,
            &integer,
            (Breaking, Breaking),
            (Breaking, Breaking),
        ),
        (&string, &json!({}), (Safe, Breaking), (Breaking, Safe)),
        (
            &with(&integer, "format", json!("int32")),
            &with(&number, "format", json!("double")),
            (Safe, Breaking),
            (Breaking, Safe),
        ),
        (
            &json!({ "type": "array", "items": integer }),
            &json!({ "type": "array", "items": number }),
            (Safe, Breaking),
            (Breaking, Safe),
        ),
        (
            &string,
            &json!({ "oneOf": [string, integer] }),
            (Safe, Breaking),
            (Breaking, Safe),
        ),
        // Limits
        (
            &with(&string, "maxLength", json!(5)),
            &with(&string, "maxLength", json!(9)),
            (Safe, LikelyBreaking),
            (LikelyBreaking, Safe),
        ),
        (
            &with(&integer, "multipleOf", json!(5)),
            &integer,
            (Safe, LikelyBreaking),
            (LikelyBreaking, Safe),
        ),
        (
            &with(&strings, "uniqueItems", json!(true)),
            &strings,
            (Safe, LikelyBreaking),
            (LikelyBreaking, Safe),
        ),
        (
            &json!({ "type": "integer", "minimum": 1, "exclusiveMinimum": true }),
            &json!({ "type": "integer", "minimum": 1 }),
            (Safe, LikelyBreaking),
            (LikelyBreaking, Safe),
        ),
        (
            &with(&string, "pattern", json!("^a")),
            &with(&string, "pattern", json!("^b")),
            (LikelyBreaking, Warning),
            (LikelyBreaking, Warning),
        ),
        // Properties that are not listed
        (&map(&json!(false)), &object, (Safe, Safe), (Breaking, Safe)),
        (
            &map(&string),
            &object,
            (Safe, LikelyBreaking),
            (LikelyBreaking, Safe),
        ),
        (
            &map(&json!(false)),
            &map(&string),
            (Safe, Safe),
            (Breaking, LikelyBreaking),
        ),
        (
            &map(&string),
            &map(&integer),
            (Breaking, Breaking),
            (Breaking, Breaking),
        ),
        // Null
        (
            &reference("A"),
            &reference("NullableA"),
            (Safe, Breaking),
            (Breaking, Safe),
        ),
        (
            &any_of(&["A", "B"]),
            &any_of(&["NullableA", "B"]),
            (Safe, Breaking),
            (Breaking, Safe),
        ),
        // Branches
        (
            &any_of(&["A", "B"]),
            &any_of(&["A", "B", "C"]),
            (Safe, LikelyBreaking),
            (Breaking, Warning),
        ),
        (
            &any_of(&["A", "B"]),
            &json!({ "oneOf": [reference("A"), reference("B")] }),
            (Warning, Warning),
            (Warning, Warning),
        ),
    ] {
        assert_eq!(severities(old, new), forward, "{old} → {new}");
        assert_eq!(severities(new, old), back, "{new} → {old}");
    }
}

#[test]
fn different_spellings_are_not_changes() {
    let string = json!({ "type": "string" });
    let a_or_b = json!([reference("A"), reference("B")]);
    for (old, new_version, new) in [
        (reference("A"), "3.0.3", reference("SameAsA")),
        (
            reference("A"),
            "3.0.3",
            json!({ "allOf": [reference("A")] }),
        ),
        (
            json!({ "type": "object" }),
            "3.0.3",
            json!({ "type": "object", "additionalProperties": true }),
        ),
        (
            json!({ "anyOf": a_or_b }),
            "3.0.3",
            json!({ "type": "object", "anyOf": a_or_b }),
        ),
        (reference("Several"), "3.0.3", json!({ "anyOf": a_or_b })),
        (
            json!({ "allOf": [reference("Several")] }),
            "3.0.3",
            json!({ "anyOf": a_or_b }),
        ),
        (
            json!({ "type": "integer", "minimum": 1 }),
            "3.0.3",
            json!({ "type": "integer", "minimum": 1, "exclusiveMinimum": false }),
        ),
        // How GitHub writes the same schemas in its 3.0 and 3.1 specifications.
        (
            reference("NullableA"),
            "3.1.0",
            json!({ "anyOf": [{ "type": "null" }, reference("A")] }),
        ),
        (
            json!({ "nullable": true, "anyOf": a_or_b }),
            "3.1.0",
            json!({ "type": ["null", "object"], "anyOf": a_or_b }),
        ),
        (
            json!({ "oneOf": [string, { "type": "integer" }] }),
            "3.1.0",
            json!({ "type": ["string", "integer"] }),
        ),
        (
            json!({ "nullable": true, "anyOf": [string, { "type": "number" }, { "type": "integer" }] }),
            "3.1.0",
            json!({ "type": ["null", "string", "number", "integer"], "anyOf": [string, { "type": "number" }, { "type": "integer" }] }),
        ),
    ] {
        let (old, new) = (body(&old), body(&new));
        for (old, new) in [
            (
                request("3.0.3", old.clone()),
                request(new_version, new.clone()),
            ),
            (response("3.0.3", old), response(new_version, new)),
        ] {
            for (old, new) in [(&old, &new), (&new, &old)] {
                let report = compare(old, new);
                assert!(
                    report.changes.is_empty(),
                    "{old} → {new}: {:#?}",
                    report.changes
                );
            }
        }
    }
}

#[test]
fn overlapping_branches_of_one_of_are_not_a_list_of_types() {
    // An integer matches both, so only other numbers are valid.
    let numbers = json!({ "oneOf": [{ "type": "integer" }, { "type": "number" }] });
    // As the type `number`, it would be breaking in responses.
    assert_eq!(
        severities(&json!({ "type": "integer" }), &numbers),
        (Safe, LikelyBreaking)
    );
}

#[test]
fn null_has_to_match_one_branch_of_one_of() {
    let one_of = |names: [&str; 2]| json!({ "oneOf": [reference(names[0]), reference(names[1])] });
    let one = one_of(["NullableA", "B"]);
    let two = json!({ "oneOf": [reference("NullableA"), { "type": "string", "nullable": true }] });
    let none = json!({ "oneOf": [reference("A"), { "type": "string" }] });
    assert_eq!(severities(&one_of(["A", "B"]), &one), (Safe, Breaking));
    let title = |old: &Value, new: &Value| {
        let report = compare(&request("3.0.3", body(old)), &request("3.0.3", body(new)));
        let titles = report.changes.iter().map(|change| change.title.clone());
        titles.collect::<Vec<_>>()
    };
    assert!(!title(&none, &two).contains(&"Nullable flag changed".to_string()));

    // All keywords next to each other have to allow it.
    let both = |all: &str| json!({ "anyOf": [reference("NullableA")], "allOf": [reference(all)] });
    assert_eq!(
        title(&both("SameAsA"), &both("NullableA")),
        ["Nullable flag changed"]
    );
}

#[test]
fn schemas_that_allow_anything_do_not_limit() {
    let object = json!({ "type": "object" });
    let any_map = json!({ "type": "object", "additionalProperties": reference("Anything") });
    let several =
        json!({ "type": "object", "additionalProperties": { "type": ["string", "integer"] } });
    let with = |version: &str, schema: &Value| {
        let mut spec = request(version, body(schema));
        spec["components"]["schemas"]["Anything"] = json!({});
        spec
    };
    let changes = |old: &Value, new: &Value| {
        let report = compare(&with("3.1.0", old), &with("3.1.0", new));
        let severities = report.changes.iter().map(|change| change.severity);
        severities.collect::<Vec<_>>()
    };
    assert_eq!(changes(&object, &any_map), []);
    assert_eq!(changes(&any_map, &object), []);
    assert_eq!(changes(&object, &several), [LikelyBreaking]);

    let pattern = |schema: Value, others: bool| json!({ "type": "object", "patternProperties": { "^x": schema }, "additionalProperties": others });
    let without = |others: bool| json!({ "type": "object", "additionalProperties": others });
    let string = json!({ "type": "string" });
    for (schema, others, added, removed) in [
        (json!({}), true, vec![], vec![]),
        (json!({}), false, vec![Safe], vec![LikelyBreaking]),
        (string.clone(), true, vec![LikelyBreaking], vec![Safe]),
        (string, false, vec![Safe], vec![LikelyBreaking]),
    ] {
        let (old, new) = (without(others), pattern(schema, others));
        assert_eq!(changes(&old, &new), added, "{new}");
        assert_eq!(changes(&new, &old), removed, "{new}");
    }
    let dependent = json!({ "type": "object", "dependentSchemas": { "a": {} } });
    assert_eq!(changes(&object, &dependent), []);

    // One branch that allows anything is enough for the whole.
    let any_of = json!({ "type": "string", "anyOf": [{ "maxLength": 5 }, { "type": "string" }] });
    let untyped = json!({ "anyOf": [{ "maxLength": 5 }, { "type": "string" }], "minLength": 1 });
    let typed = json!({ "type": "string", "anyOf": [{ "maxLength": 5 }, { "type": "string" }], "minLength": 1 });
    assert_eq!(changes(&untyped, &typed), [Breaking]);
    assert_eq!(changes(&any_of, &any_of), []);
}

#[test]
fn limits_next_to_a_wrapped_composition_are_compared() {
    let branches = json!([reference("A"), reference("B")]);
    let wrapped = json!({ "allOf": [reference("Several")], "minProperties": 1 });
    let report = compare(
        &response("3.0.3", body(&wrapped)),
        &response("3.0.3", body(&json!({ "anyOf": branches }))),
    );
    let mut titles = report.changes.iter().map(|change| &change.title);
    assert!(titles.any(|title| title == "minProperties changed"));
}

#[test]
fn compositions_that_share_branches_end() {
    let spec = |last: Value| {
        let mut spec = request("3.0.3", body(&reference("S0")));
        for level in 0..60 {
            let next = reference(&format!("S{}", level + 1));
            spec["components"]["schemas"][format!("S{level}")] =
                json!({ "anyOf": [next, { "allOf": [next] }], "minProperties": 1 });
        }
        spec["components"]["schemas"]["S60"] = last;
        spec
    };
    let old = spec(json!({ "type": "object" }));
    let mut new = spec(json!({ "type": "object", "nullable": true }));
    new["components"]["schemas"]["S0"]["type"] = json!("object");
    assert!(!compare(&old, &new).changes.is_empty());
}

#[test]
fn removing_a_media_type_is_breaking_unless_a_range_includes_it() {
    let types = |names: &[&str]| -> Value {
        let entries = names.iter().map(|name| (name.to_string(), json!({})));
        Value::Object(entries.collect())
    };
    for (old, new, expected) in [
        (
            types(&["a/b", "a/c"]),
            types(&["a/b"]),
            (Breaking, Breaking),
        ),
        (types(&["a/b"]), types(&["a/*"]), (Safe, Breaking)),
        (types(&["a/b"]), types(&["*/*"]), (Safe, Breaking)),
        (types(&["ab/c"]), types(&["a/*"]), (Breaking, Breaking)),
        (types(&["A/b"]), types(&["a/B", "a/c"]), (Safe, Safe)),
        (types(&["A/b"]), types(&["a/*"]), (Safe, Breaking)),
    ] {
        let sent = compare(
            &request("3.0.3", old.clone()),
            &request("3.0.3", new.clone()),
        );
        let received = compare(&response("3.0.3", old), &response("3.0.3", new));
        assert_eq!((worst(&sent), worst(&received)), expected);
    }
}

#[test]
fn a_range_has_to_accept_the_old_content() {
    let limited = |media: &str, limit: usize| json!({ media: { "schema": { "type": "string", "maxLength": limit } } });
    let mut new = limited("text/*", 5);
    new["*/*"] = json!({ "schema": { "type": "string", "maxLength": 1 } });
    let report = compare(
        &request("3.0.3", limited("text/plain", 9)),
        &request("3.0.3", new.clone()),
    );
    assert_eq!(worst(&report), LikelyBreaking);
    let report = compare(
        &request("3.0.3", limited("text/plain", 5)),
        &request("3.0.3", new),
    );
    assert_eq!(worst(&report), Safe);
}

#[test]
fn renaming_a_schema_is_only_a_warning() {
    let old = response("3.0.3", body(&reference("A")));
    let mut new = response("3.0.3", body(&reference("SameAsA")));
    let schemas = new["components"]["schemas"].as_object_mut();
    schemas.expect("schemas").remove("A");
    new["components"]["schemas"]["Several"]["anyOf"][0] = reference("SameAsA");
    let report = compare(&old, &new);
    assert_eq!(report.changes.len(), 1, "{:#?}", report.changes);
    assert_eq!(report.changes[0].title, "Schema removed");
    assert_eq!(report.changes[0].severity, Warning);
}

#[test]
fn writing_a_list_parameter_in_another_way_is_breaking() {
    let spec = |mut parameter: Value| {
        parameter["name"] = json!("q");
        parameter["in"] = json!("query");
        let ok = json!({ "200": { "description": "ok" } });
        document(
            "3.0.3",
            json!({ "parameters": [parameter], "responses": ok }),
        )
    };
    let list = json!({ "type": "array", "items": { "type": "string" } });
    let default = spec(json!({ "schema": list }));
    let explicit = spec(json!({ "schema": list, "style": "form", "explode": true }));
    let commas = spec(json!({ "schema": list, "explode": false }));
    assert!(compare(&default, &explicit).changes.is_empty());
    let report = compare(&default, &commas);
    assert_eq!(report.changes.len(), 1, "{:#?}", report.changes);
    assert_eq!(report.changes[0].title, "Parameter serialization changed");
    assert_eq!(report.changes[0].severity, Breaking);

    // The list can also be one of several branches, or have no type.
    for schema in [
        json!({ "oneOf": [{ "type": "string" }, list] }),
        json!({ "properties": { "a": {} } }),
        reference("Several"),
    ] {
        let style = |explode: bool| spec(json!({ "schema": schema, "explode": explode }));
        let report = compare(&style(true), &style(false));
        assert_eq!(report.changes.len(), 1, "{schema}: {:#?}", report.changes);
    }

    // There is nothing to separate in a single value.
    let single =
        |explode: bool| spec(json!({ "schema": { "type": "string" }, "explode": explode }));
    assert!(compare(&single(true), &single(false)).changes.is_empty());
}
