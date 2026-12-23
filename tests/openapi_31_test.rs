//! OpenAPI 3.1: the same API written for either version compares as equal, and what only 3.1
//! can say is compared.
#![allow(clippy::expect_used)]

use serde_json::{json, Value};
use specquake::diff::{self, Change, DiffReport, Severity};
use specquake::parser::{parse_content, ParsedSpec};
use std::path::Path;

fn parse(spec: &Value) -> ParsedSpec {
    parse_content(Path::new("spec.json"), &spec.to_string()).expect("parse")
}

fn compare(old: &Value, new: &Value) -> DiffReport {
    diff::compare(&parse(old), &parse(new)).expect("compare")
}

fn document(version: &str, paths: Value, schemas: Value) -> Value {
    json!({
        "openapi": version,
        "info": { "title": "T", "version": "1" },
        "paths": paths,
        "components": { "schemas": schemas },
    })
}

fn request(schema: Value) -> Value {
    document(
        "3.1.0",
        json!({ "/a": { "post": {
            "requestBody": { "content": { "application/json": { "schema": schema } } },
            "responses": { "200": { "description": "ok" } },
        } } }),
        json!({}),
    )
}

fn response(schema: Value) -> Value {
    document(
        "3.1.0",
        json!({ "/a": { "get": { "responses": { "200": {
            "description": "ok",
            "content": { "application/json": { "schema": schema } },
        } } } } }),
        json!({}),
    )
}

/// Severities of the changes at `place` below the schema when it is sent and when it is received.
fn severities(old: &Value, new: &Value, place: &str) -> (Severity, Severity) {
    let only = |report: DiffReport| -> Change {
        assert_eq!(
            report.changes.len(),
            1,
            "{old} → {new}: {:#?}",
            report.changes
        );
        let change = report.changes.into_iter().next().expect("change");
        assert!(
            change.path.ends_with(&format!("application/json{place}")),
            "{}",
            change.path
        );
        change
    };
    (
        only(compare(&request(old.clone()), &request(new.clone()))).severity,
        only(compare(&response(old.clone()), &response(new.clone()))).severity,
    )
}

fn found(report: &DiffReport) -> Vec<(&str, &str, Severity)> {
    let changes = report.changes.iter();
    changes
        .map(|c| (c.path.as_str(), c.title.as_str(), c.severity))
        .collect()
}

#[test]
fn moving_to_3_1_is_not_a_change() {
    let pet = json!({ "$ref": "#/components/schemas/Pet" });
    let paths = |file: Value| {
        json!({ "/pets": { "post": {
            "requestBody": { "content": {
                "application/json": { "schema": pet },
                "application/octet-stream": file,
            } },
            "responses": { "200": { "description": "ok" } },
        } } })
    };
    let old = document(
        "3.0.3",
        paths(json!({ "schema": { "type": "string", "format": "binary" } })),
        json!({ "Pet": {
            "type": "object",
            "required": ["name"],
            "properties": {
                "name": { "type": "string", "nullable": true, "maxLength": 9 },
                "age": { "type": "integer", "minimum": 0, "exclusiveMinimum": true },
                "kind": { "type": "string", "enum": ["cat"] },
                "size": { "type": "string", "nullable": true, "enum": ["s", "m"] },
                "parent": { "allOf": [pet], "nullable": true },
                "friend": { "allOf": [pet], "description": "A friend" },
                "photo": { "type": "string", "format": "byte" },
                "any": {},
            },
        } }),
    );
    let new = document(
        "3.1.0",
        paths(json!({})),
        json!({ "Pet": {
            "type": "object",
            "required": ["name"],
            "properties": {
                "name": { "type": ["string", "null"], "maxLength": 9, "examples": ["Tom"] },
                "age": { "type": "integer", "exclusiveMinimum": 0 },
                "kind": { "type": "string", "const": "cat" },
                "size": { "type": ["string", "null"], "enum": ["s", "m", null] },
                "parent": { "anyOf": [pet, { "type": "null" }] },
                "friend": { "$ref": "#/components/schemas/Pet", "description": "A friend" },
                "photo": { "type": "string", "contentEncoding": "base64" },
                "any": true,
            },
        } }),
    );
    for (old, new) in [(&old, &new), (&new, &old)] {
        let report = compare(old, new);
        assert!(report.changes.is_empty(), "{:#?}", report.changes);
    }
}

#[test]
fn type_lists_are_judged_by_direction() {
    use Severity::{Breaking, Safe};
    let string = json!({ "type": "string" });
    let either = json!({ "type": ["string", "integer"] });
    let number = json!({ "type": ["string", "number"] });
    let object = json!({ "type": ["object", "array"] });
    let anything = json!({});
    for (old, new, expected) in [
        (&string, &either, (Safe, Breaking)),
        (&either, &string, (Breaking, Safe)),
        (&either, &number, (Safe, Breaking)),
        (&either, &object, (Breaking, Breaking)),
        (&either, &anything, (Safe, Breaking)),
        (&anything, &either, (Breaking, Safe)),
    ] {
        assert_eq!(severities(old, new, ""), expected, "{old} → {new}");
    }

    // The rest of the schema still counts.
    let limited = json!({ "type": ["string", "integer"], "maxLength": 5 });
    assert_eq!(
        severities(&either, &limited, ".maxLength"),
        (Severity::LikelyBreaking, Severity::Safe)
    );
}

#[test]
fn keywords_that_3_0_does_not_have_are_compared() {
    use Severity::{Breaking, LikelyBreaking, Safe, Warning};
    let string = json!({ "type": "string" });
    let integer = json!({ "type": "integer" });
    // Some keywords do nothing without another one.
    let schema = |keyword: &str, value: Value| {
        let mut schema = match keyword {
            "if" => json!({ "then": {} }),
            "then" => json!({ "if": {} }),
            "minContains" | "maxContains" => json!({ "contains": {} }),
            _ => json!({}),
        };
        schema[keyword] = value;
        schema
    };
    for (keyword, old, new, place, expected) in [
        (
            "prefixItems",
            json!([string, string]),
            json!([string, integer]),
            ".prefixItems[1]",
            (Breaking, Breaking),
        ),
        (
            "prefixItems",
            json!([string]),
            json!([string, string]),
            ".prefixItems",
            (LikelyBreaking, Safe),
        ),
        (
            "patternProperties",
            json!({ "^a.b": string }),
            json!({ "^a.b": integer }),
            ".patternProperties.^a.b",
            (Breaking, Breaking),
        ),
        (
            "dependentSchemas",
            json!({ "a": string }),
            json!({}),
            ".dependentSchemas.a",
            (Safe, LikelyBreaking),
        ),
        (
            "dependentRequired",
            json!({ "a": ["b"] }),
            json!({ "a": ["b", "c"] }),
            ".dependentRequired",
            (LikelyBreaking, Safe),
        ),
        (
            "dependentRequired",
            json!({ "a": ["b", "c"] }),
            json!({ "a": ["c"] }),
            ".dependentRequired",
            (Safe, LikelyBreaking),
        ),
        (
            "contains",
            string.clone(),
            integer.clone(),
            ".contains",
            (Breaking, Breaking),
        ),
        (
            "minContains",
            json!(1),
            json!(2),
            ".minContains",
            (LikelyBreaking, Safe),
        ),
        (
            "maxContains",
            json!(1),
            json!(2),
            ".maxContains",
            (Safe, LikelyBreaking),
        ),
        (
            "propertyNames",
            json!({ "maxLength": 5 }),
            json!({ "maxLength": 4 }),
            ".propertyNames.maxLength",
            (LikelyBreaking, Safe),
        ),
        (
            "if",
            string.clone(),
            integer.clone(),
            ".if",
            (LikelyBreaking, Warning),
        ),
        (
            "then",
            string.clone(),
            integer.clone(),
            ".then",
            (Breaking, Breaking),
        ),
        (
            "contentMediaType",
            json!("text/a"),
            json!("text/b"),
            ".contentMediaType",
            (LikelyBreaking, Warning),
        ),
    ] {
        let (old, new) = (schema(keyword, old), schema(keyword, new));
        assert_eq!(severities(&old, &new, place), expected, "{old} → {new}");
        // Neither side has to have the keyword.
        let mut without = new.clone();
        without.as_object_mut().expect("object").remove(keyword);
        let report = compare(&request(without), &request(new.clone()));
        // An empty keyword says nothing.
        let expected = usize::from(new[keyword] != json!({}));
        assert_eq!(
            report.changes.len(),
            expected,
            "{new}: {:#?}",
            report.changes
        );
    }
}

#[test]
fn schemas_inside_new_keywords_are_used() {
    let spec = |properties: Value, required: Value| {
        let mut spec = request(json!({
            "type": "array",
            "prefixItems": [{ "$ref": "#/components/schemas/A" }],
        }));
        spec["components"]["schemas"]["A"] =
            json!({ "type": "object", "properties": properties, "required": required });
        spec
    };
    let report = compare(
        &spec(json!({}), json!([])),
        &spec(json!({ "x": {} }), json!(["x"])),
    );
    assert_eq!(
        found(&report),
        [(
            "components.schemas.A.x",
            "Property added",
            Severity::Breaking
        )]
    );

    // Only sent by clients, so removing a property is safe.
    let report = compare(
        &spec(json!({ "x": {} }), json!([])),
        &spec(json!({}), json!([])),
    );
    assert_eq!(
        found(&report),
        [("components.schemas.A.x", "Property removed", Severity::Safe)]
    );
}

fn operation(properties: Value, required: Value) -> Value {
    json!({
        "requestBody": { "required": true, "content": { "application/json": { "schema": {
            "type": "object", "properties": properties, "required": required,
        } } } },
        "responses": { "200": { "description": "ok" } },
    })
}

#[test]
fn webhooks_are_judged_as_data_that_clients_receive() {
    let spec = |webhooks: Value| {
        json!({
            "openapi": "3.1.0",
            "info": { "title": "T", "version": "1" },
            "webhooks": webhooks,
        })
    };
    let old = spec(json!({
        "gone": { "post": operation(json!({}), json!([])) },
        "pet": {
            "parameters": [{ "name": "X-Id", "in": "header", "required": true, "schema": { "type": "string" } }],
            "post": operation(json!({ "a": {}, "b": {} }), json!(["a", "b"])),
        },
    }));
    let new = spec(json!({
        "new": { "post": operation(json!({}), json!([])) },
        "pet": { "post": operation(json!({ "a": {}, "c": {} }), json!(["a", "c"])) },
    }));
    let body = "webhooks.pet [POST] requestBody.application/json";
    assert_eq!(
        found(&compare(&old, &new)),
        [
            ("webhooks.gone", "Webhook removed", Severity::Breaking),
            ("webhooks.new", "Webhook added", Severity::Safe),
            (
                "webhooks.pet [POST] parameter header.X-Id",
                "Parameter removed",
                Severity::Breaking
            ),
            (
                &*format!("{body}.b"),
                "Property removed",
                Severity::Breaking
            ),
            (&*format!("{body}.c"), "Property added", Severity::Safe),
        ]
    );
    assert!(compare(&old, &old).changes.is_empty());
}

#[test]
fn callbacks_are_compared_in_both_versions() {
    let spec = |version: &str, callbacks: Value| {
        document(
            version,
            json!({ "/a": { "post": {
                "callbacks": callbacks,
                "responses": { "200": { "description": "ok" } },
            } } }),
            json!({}),
        )
    };
    let url = "{$request.body#/url}";
    for version in ["3.0.3", "3.1.0"] {
        let old = spec(
            version,
            json!({
                "done": { url: { "post": operation(json!({ "a": {} }), json!(["a"])) } },
                "gone": { url: { "post": operation(json!({}), json!([])) } },
            }),
        );
        let new = spec(
            version,
            json!({ "done": { url: { "post": operation(json!({ "a": {} }), json!([])) } } }),
        );
        let base = "/a [POST] callback";
        assert_eq!(
            found(&compare(&old, &new)),
            [
                (
                    &*format!("{base} done {url} [POST] requestBody.application/json.a"),
                    "Property became optional",
                    Severity::Breaking
                ),
                (
                    &*format!("{base} gone {url}"),
                    "Callback removed",
                    Severity::Breaking
                ),
            ]
        );
    }
}

#[test]
fn documents_without_paths_and_empty_sections_are_read() {
    let yaml = "openapi: 3.1.0\ninfo: { title: T, version: '1' }\nwebhooks:\ncomponents:\n  pathItems:\n    A: { get: {} }\n";
    let spec = parse_content(Path::new("spec.yaml"), yaml).expect("parse");
    assert!(diff::compare(&spec, &spec)
        .expect("compare")
        .changes
        .is_empty());
}

#[test]
fn a_nullable_branch_can_get_company() {
    let nullable = json!({ "anyOf": [{ "maxLength": 1 }, { "type": "null" }] });
    let single = json!({ "oneOf": [{ "maxLength": 1 }], "nullable": true });
    assert!(compare(&request(nullable), &request(single))
        .changes
        .is_empty());

    let reference = json!({ "$ref": "#/components/schemas/A" });
    let one = json!({ "anyOf": [reference, { "type": "null" }] });
    let two = json!({ "anyOf": [reference, { "type": "string" }, { "type": "null" }] });
    let with_a = |mut spec: Value| {
        spec["components"]["schemas"]["A"] = json!({ "type": "object" });
        spec
    };
    let report = compare(&with_a(request(one.clone())), &with_a(request(two.clone())));
    assert_eq!(report.changes.len(), 1, "{:#?}", report.changes);
    assert_eq!(report.changes[0].title, "anyOf branch count changed");
    assert_eq!(report.changes[0].severity, Severity::Safe);
}

#[test]
fn definitions_inside_schemas_are_compared() {
    let spec = |ty: &str| {
        request(json!({
            "type": "object",
            "$defs": { "Id": { "type": ty } },
            "properties": { "id": {
                "$ref": "#/paths/~1a/post/requestBody/content/application~1json/schema/$defs/Id",
            } },
        }))
    };
    let report = compare(&spec("string"), &spec("integer"));
    assert_eq!(report.changes.len(), 1, "{:#?}", report.changes);
    assert_eq!(report.changes[0].severity, Severity::Breaking);
}

#[test]
fn allowing_one_more_type_is_not_a_type_change() {
    // As generated for `str | None`, `str | int | None` and `str`.
    let optional = json!({ "anyOf": [{ "type": "string" }, { "type": "null" }] });
    let either =
        json!({ "anyOf": [{ "type": "integer" }, { "type": "string" }, { "type": "null" }] });
    let plain = json!({ "type": "string" });
    use Severity::{Breaking, Safe};
    assert_eq!(severities(&plain, &optional, ""), (Safe, Breaking));
    assert_eq!(severities(&optional, &either, ""), (Safe, Breaking));
    assert_eq!(severities(&either, &optional, ""), (Breaking, Safe));
}

#[test]
fn compositions_that_contain_themselves_end() {
    let spec = |a: Value| {
        let mut spec = request(json!({ "$ref": "#/components/schemas/A" }));
        spec["components"]["schemas"]["A"] = a;
        spec
    };
    let itself = json!({ "$ref": "#/components/schemas/A" });
    let plain = spec(json!({ "type": "string" }));
    for branches in [json!([itself]), json!([itself, { "type": "integer" }])] {
        let recursive = spec(json!({ "anyOf": branches }));
        compare(&plain, &recursive);
        compare(&recursive, &plain);
    }
}

#[test]
fn shorter_tuples_are_judged_by_the_other_items() {
    use Severity::{LikelyBreaking, Safe, Warning};
    let tuple = |count: usize, items: Value| json!({ "type": "array", "prefixItems": vec![json!({ "type": "string" }); count], "items": items });
    for (items, shorter, longer) in [
        (json!(true), (Safe, LikelyBreaking), (LikelyBreaking, Safe)),
        (json!(false), (LikelyBreaking, Safe), (Safe, LikelyBreaking)),
        (
            json!({ "type": "integer" }),
            (LikelyBreaking, Warning),
            (LikelyBreaking, Warning),
        ),
    ] {
        let (one, two) = (tuple(1, items.clone()), tuple(2, items));
        assert_eq!(severities(&two, &one, ".prefixItems"), shorter);
        assert_eq!(severities(&one, &two, ".prefixItems"), longer);
    }
}

#[test]
fn spellings_with_the_same_meaning_are_equal() {
    let string = json!({ "type": "string" });
    for (old, new) in [
        (
            json!({ "contains": string }),
            json!({ "contains": string, "minContains": 1 }),
        ),
        (json!({ "if": string }), json!({})),
        (json!({ "maxContains": 1 }), json!({ "maxContains": 2 })),
        (
            json!({ "dependencies": { "a": ["b"], "c": string } }),
            json!({ "dependentRequired": { "a": ["b"] }, "dependentSchemas": { "c": string } }),
        ),
    ] {
        let report = compare(&request(old), &request(new));
        assert!(report.changes.is_empty(), "{:#?}", report.changes);
    }
}

#[test]
fn null_in_an_enum_counts_in_3_1() {
    let without = json!({ "type": ["string", "null"], "enum": ["a"] });
    let with = json!({ "type": ["string", "null"], "enum": ["a", null] });
    assert_eq!(
        severities(&without, &with, ""),
        (Severity::Safe, Severity::Breaking)
    );
}

#[test]
fn a_named_binary_schema_can_be_left_out() {
    let spec = |version: &str, media: Value| {
        document(
            version,
            json!({ "/a": { "post": {
                "requestBody": { "content": { "application/octet-stream": media } },
                "responses": { "200": { "description": "ok" } },
            } } }),
            json!({ "File": { "type": "string", "format": "binary" } }),
        )
    };
    let named = json!({ "schema": { "$ref": "#/components/schemas/File" } });
    let report = compare(&spec("3.0.3", named), &spec("3.1.0", json!({})));
    assert!(report.changes.is_empty(), "{:#?}", report.changes);
}

#[test]
fn references_in_additional_items_are_followed() {
    let spec = |ty: &str| {
        let mut spec = request(json!({ "type": "array", "additionalItems": {
            "$ref": "#/x-types/Id",
        } }));
        spec["x-types"] = json!({ "Id": { "type": ty } });
        spec
    };
    let report = compare(&spec("string"), &spec("integer"));
    assert_eq!(report.changes.len(), 1, "{:#?}", report.changes);
}
