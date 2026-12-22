//! Expresses OpenAPI 3.1 documents in the 3.0 model that the rest of the program works on.
//!
//! Most of 3.1 is another way to write what 3.0 can say, and is rewritten to that, so that
//! moving a specification from 3.0 to 3.1 is not a change. What 3.0 cannot say is kept under
//! the extensions below, which [`crate::diff::keywords`] compares.

use crate::parser::visit::{children, Kind};
use serde_json::{json, Map, Value};

/// Every type a value can have, when there is more than one.
pub const TYPES: &str = "x-api-diff-types";
/// JSON Schema keywords that are not in OpenAPI 3.0.
pub const KEYWORDS: &str = "x-api-diff-keywords";

/// Keywords that are moved to [`KEYWORDS`].
const EXTRA: [&str; 19] = [
    "$dynamicRef",
    "contains",
    "contentEncoding",
    "contentMediaType",
    "contentSchema",
    "dependentRequired",
    "dependentSchemas",
    "else",
    "if",
    "maxContains",
    "minContains",
    "patternProperties",
    "prefixItems",
    "propertyNames",
    "then",
    "unevaluatedItems",
    "unevaluatedProperties",
    // Not used by 3.1 itself, but still common in schemas written for older drafts.
    "additionalItems",
    "dependencies",
];

/// Keywords that describe a schema without affecting which values are valid.
const ANNOTATIONS: [&str; 9] = [
    "$comment",
    "default",
    "description",
    "example",
    "examples",
    "externalDocs",
    "summary",
    "title",
    "xml",
];

pub fn lower(document: &mut Value) {
    if let Value::Object(document) = document {
        document.entry("paths").or_insert_with(|| json!({}));
    }
    visit(Kind::Document, document);
}

/// Removes differences in notation that both versions have.
pub fn simplify(document: &mut Value) {
    simplify_part(Kind::Document, document);
}

fn simplify_part(kind: Kind, value: &mut Value) {
    for (kind, child) in children(kind, value) {
        simplify_part(kind, child);
    }
    let (Kind::Schema, Value::Object(schema)) = (kind, value) else {
        return;
    };
    // `allOf` with one item is only there to add a description to a reference.
    let wraps_one = schema
        .get("allOf")
        .and_then(Value::as_array)
        .is_some_and(|parts| parts.len() == 1 && parts[0].is_object());
    if wraps_one
        && schema
            .keys()
            .all(|key| key == "allOf" || is_annotation(key))
    {
        if let Some(Value::Array(mut parts)) = schema.remove("allOf") {
            if let Some(Value::Object(part)) = parts.pop() {
                for (key, value) in part {
                    schema.entry(key).or_insert(value);
                }
            }
        }
    }
    // Some list null in the `enum` of a nullable schema and some do not.
    if schema.get("nullable") == Some(&Value::Bool(true)) {
        if let Some(Value::Array(values)) = schema.get_mut("enum") {
            if values.len() > 1 {
                values.retain(|value| !value.is_null());
            }
        }
    }
}

fn visit(kind: Kind, value: &mut Value) {
    match kind {
        Kind::Schema => lower_schema(value),
        Kind::Operation => {
            if let Value::Object(operation) = value {
                operation.entry("responses").or_insert_with(|| json!({}));
            }
        }
        Kind::SecurityScheme if value["type"] == "mutualTLS" => {
            *value = json!({ "type": "http", "scheme": "mutualTLS" });
        }
        _ => {}
    }
    for (kind, child) in children(kind, value) {
        visit(kind, child);
    }
    if kind == Kind::Schema {
        move_extra_keywords(value);
    }
}

fn lower_schema(value: &mut Value) {
    if let Value::Bool(anything) = value {
        *value = if *anything {
            json!({})
        } else {
            json!({ "not": {} })
        };
    }
    let Value::Object(schema) = value else {
        return;
    };
    // What these hold was copied to wherever it is used.
    schema.remove("$defs");
    schema.remove("definitions");

    lower_null_branches(schema);
    lower_reference(schema);
    lower_types(schema);
    lower_enum(schema);
    lower_exclusive_bound(schema, "minimum", "exclusiveMinimum", |bound, limit| {
        bound >= limit
    });
    lower_exclusive_bound(schema, "maximum", "exclusiveMaximum", |bound, limit| {
        bound <= limit
    });
    lower_content(schema);

    // Without anything that evaluates properties elsewhere, these mean the same.
    let combines = [
        "allOf",
        "anyOf",
        "oneOf",
        "if",
        "dependentSchemas",
        "$dynamicRef",
    ];
    if schema.get("unevaluatedProperties") == Some(&Value::Bool(false))
        && !schema.contains_key("additionalProperties")
        && !combines.iter().any(|key| schema.contains_key(*key))
    {
        schema.remove("unevaluatedProperties");
        schema.insert("additionalProperties".into(), Value::Bool(false));
    }
}

fn is_annotation(key: &str) -> bool {
    ANNOTATIONS.contains(&key) || key.starts_with("x-")
}

/// 3.0 ignores everything next to `$ref`, while 3.1 combines it like `allOf` does.
fn lower_reference(schema: &mut Map<String, Value>) {
    if !schema.contains_key("$ref") || schema.keys().all(|key| key == "$ref" || is_annotation(key))
    {
        return;
    }
    if let Some(reference) = schema.remove("$ref") {
        add_to_all_of(schema, json!({ "$ref": reference }));
    }
}

fn add_to_all_of(schema: &mut Map<String, Value>, part: Value) {
    let all_of = schema.entry("allOf").or_insert_with(|| json!([]));
    if let Value::Array(parts) = all_of {
        parts.insert(0, part);
    }
}

fn allows_only_null(schema: &Value) -> bool {
    let Value::Object(schema) = schema else {
        return false;
    };
    let null_type = match schema.get("type") {
        Some(Value::String(ty)) => ty == "null",
        Some(Value::Array(types)) => types.len() == 1 && types[0] == "null",
        _ => false,
    };
    let null_value =
        schema.get("const") == Some(&Value::Null) || schema.get("enum") == Some(&json!([null]));
    null_type || null_value
}

/// `anyOf: [X, {type: null}]` is how 3.1 makes something nullable that is not a plain type.
fn lower_null_branches(schema: &mut Map<String, Value>) {
    let allows_null = match schema.get("type") {
        None => true,
        Some(Value::Array(types)) => types.contains(&"null".into()),
        Some(_) => false,
    };
    for keyword in ["oneOf", "anyOf"] {
        let Some(Value::Array(branches)) = schema.get_mut(keyword) else {
            continue;
        };
        let count = branches.len();
        branches.retain(|branch| !allows_only_null(branch));
        if branches.len() == count {
            continue;
        }
        let only = if branches.len() == 1 {
            branches.pop()
        } else {
            None
        };
        let empty = branches.is_empty();
        if allows_null {
            schema.insert("nullable".into(), Value::Bool(true));
        }
        match only {
            Some(branch) => {
                schema.remove(keyword);
                merge_branch(schema, branch);
            }
            None if empty => {
                schema.remove(keyword);
                schema.insert("enum".into(), json!([null]));
            }
            None => {}
        }
    }
}

/// Puts the only remaining branch into the schema itself, as 3.0 documents are written.
fn merge_branch(schema: &mut Map<String, Value>, branch: Value) {
    match branch {
        Value::Object(branch)
            if !branch.contains_key("$ref")
                && branch
                    .keys()
                    .all(|key| is_annotation(key) || !schema.contains_key(key)) =>
        {
            for (key, value) in branch {
                schema.entry(key).or_insert(value);
            }
            // The branch can have a null branch of its own.
            lower_null_branches(schema);
        }
        branch => add_to_all_of(schema, branch),
    }
}

fn lower_types(schema: &mut Map<String, Value>) {
    let mut types: Vec<String> = match schema.get("type") {
        Some(Value::String(ty)) if ty == "null" => vec![ty.clone()],
        Some(Value::Array(types)) => {
            let types = types.iter().filter_map(Value::as_str);
            types.map(String::from).collect()
        }
        _ => return,
    };
    types.sort();
    types.dedup();
    if types.iter().any(|ty| ty == "number") {
        types.retain(|ty| ty != "integer");
    }
    let count = types.len();
    types.retain(|ty| ty != "null");
    if types.len() < count {
        schema.insert("nullable".into(), Value::Bool(true));
    }
    schema.remove("type");
    match &types[..] {
        // An empty list allows nothing, but it is invalid and says nothing about the intent.
        [] if count == 0 => {}
        [] => {
            schema.insert("enum".into(), json!([null]));
        }
        [only] => {
            schema.insert("type".into(), only.as_str().into());
        }
        _ => {
            schema.insert(TYPES.into(), types.into());
        }
    }
}

fn lower_enum(schema: &mut Map<String, Value>) {
    if let Some(value) = schema.remove("const") {
        if value.is_null() {
            schema.insert("nullable".into(), Value::Bool(true));
        }
        schema.insert("enum".into(), json!([value]));
    }
}

/// 3.1 has the limit in `exclusiveMinimum` itself, 3.0 has a flag for `minimum`.
fn lower_exclusive_bound(
    schema: &mut Map<String, Value>,
    limit: &str,
    exclusive: &str,
    is_stricter: fn(f64, f64) -> bool,
) {
    let Some(bound) = schema.get(exclusive).and_then(Value::as_f64) else {
        return;
    };
    let current = schema.get(limit).and_then(Value::as_f64);
    if current.is_none_or(|current| is_stricter(bound, current)) {
        if let Some(bound) = schema.insert(exclusive.into(), Value::Bool(true)) {
            schema.insert(limit.into(), bound);
        }
    } else {
        schema.remove(exclusive);
    }
}

/// 3.0 has formats for encoded and binary data.
fn lower_content(schema: &mut Map<String, Value>) {
    if schema.contains_key("format") || schema.get("type") != Some(&"string".into()) {
        return;
    }
    let is = |key: &str, value: &str| schema.get(key).and_then(Value::as_str) == Some(value);
    let format = if is("contentEncoding", "base64") {
        "byte"
    } else if is("contentMediaType", "application/octet-stream")
        && !schema.contains_key("contentEncoding")
    {
        "binary"
    } else {
        return;
    };
    schema.remove(if format == "byte" {
        "contentEncoding"
    } else {
        "contentMediaType"
    });
    schema.insert("format".into(), format.into());
}

fn move_extra_keywords(value: &mut Value) {
    let Value::Object(schema) = value else {
        return;
    };
    let extra: Map<_, _> = EXTRA
        .iter()
        .filter_map(|key| Some((key.to_string(), schema.remove(*key)?)))
        .collect();
    if !extra.is_empty() {
        schema.insert(KEYWORDS.into(), extra.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lowered(mut schema: Value) -> Value {
        visit(Kind::Schema, &mut schema);
        schema
    }

    #[test]
    fn rewrites_schemas_to_their_3_0_form() {
        let reference = json!({ "$ref": "#/components/schemas/A" });
        for (schema, expected) in [
            (
                json!({ "type": ["string", "null"], "maxLength": 5 }),
                json!({ "type": "string", "nullable": true, "maxLength": 5 }),
            ),
            (
                json!({ "type": ["string", "integer"] }),
                json!({ TYPES: ["integer", "string"] }),
            ),
            (
                json!({ "type": ["number", "integer"] }),
                json!({ "type": "number" }),
            ),
            (
                json!({ "type": "null" }),
                json!({ "nullable": true, "enum": [null] }),
            ),
            (json!({ "const": "a" }), json!({ "enum": ["a"] })),
            (
                json!({ "anyOf": [reference, { "type": "null" }] }),
                json!({ "allOf": [reference], "nullable": true }),
            ),
            (
                json!({ "title": "T", "anyOf": [{ "type": "string", "title": "x" }, { "type": "null" }] }),
                json!({ "title": "T", "type": "string", "nullable": true }),
            ),
            (
                json!({ "oneOf": [reference, { "type": "string" }, { "type": "null" }] }),
                json!({ "oneOf": [reference, { "type": "string" }], "nullable": true }),
            ),
            (
                json!({ "$ref": "#/components/schemas/A", "description": "d" }),
                json!({ "$ref": "#/components/schemas/A", "description": "d" }),
            ),
            (
                json!({ "$ref": "#/components/schemas/A", "required": ["x"] }),
                json!({ "allOf": [reference], "required": ["x"] }),
            ),
            (
                json!({ "type": "integer", "exclusiveMinimum": 0, "maximum": 5, "exclusiveMaximum": 9 }),
                json!({ "type": "integer", "minimum": 0, "exclusiveMinimum": true, "maximum": 5 }),
            ),
            (
                json!({ "type": "string", "contentEncoding": "base64" }),
                json!({ "type": "string", "format": "byte" }),
            ),
            (
                json!({ "type": "object", "properties": { "const": { "const": 1 }, "any": true } }),
                json!({ "type": "object", "properties": { "const": { "enum": [1] }, "any": {} } }),
            ),
            (
                json!({ "type": "object", "additionalProperties": false }),
                json!({ "type": "object", "additionalProperties": false }),
            ),
            (
                json!({ "type": "object", "unevaluatedProperties": false }),
                json!({ "type": "object", "additionalProperties": false }),
            ),
            (
                json!({ "type": "array", "prefixItems": [{ "type": ["string", "null"] }], "items": false }),
                json!({
                    "type": "array",
                    "items": { "not": {} },
                    KEYWORDS: { "prefixItems": [{ "type": "string", "nullable": true }] },
                }),
            ),
        ] {
            assert_eq!(lowered(schema.clone()), expected, "{schema}");
        }
    }
}
