//! Expresses OpenAPI 3.1 documents in the 3.0 model that the rest of the program works on.
//!
//! Most of 3.1 is another way to write what 3.0 can say, and is rewritten to that, so that
//! moving a specification from 3.0 to 3.1 is not a change. What 3.0 cannot say is kept under
//! the extensions below, which [`crate::diff::keywords`] compares.

use crate::parser::visit::{children, Kind};
use serde_json::{json, Map, Value};

/// Every type a value can have, when there is more than one.
pub const TYPES: &str = "x-specquake-types";
/// JSON Schema keywords that are not in OpenAPI 3.0.
pub const KEYWORDS: &str = "x-specquake-keywords";

/// Keywords that are moved to [`KEYWORDS`].
const EXTRA: [&str; 18] = [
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
    simplify_type_branches(schema);
    // Some list null in the `enum` of a nullable schema and some do not.
    if schema.get("nullable") == Some(&Value::Bool(true)) {
        if let Some(Value::Array(values)) = schema.get_mut("enum") {
            if values.len() > 1 {
                values.retain(|value| !value.is_null());
            }
        }
    }
}

/// `oneOf: [{type: string}, {type: integer}]` is how 3.0 writes a list of types.
fn simplify_type_branches(schema: &mut Map<String, Value>) {
    /// Says which types a value can have.
    fn is_type(key: &str) -> bool {
        key == "type" || key == TYPES
    }
    fn types(schema: &Map<String, Value>) -> Vec<String> {
        let values = schema.iter().filter(|(key, _)| is_type(key));
        let names = values.flat_map(|(_, value)| match value {
            Value::Array(types) => types.as_slice(),
            ty => std::slice::from_ref(ty),
        });
        names.filter_map(Value::as_str).map(String::from).collect()
    }
    /// The types of a branch that says nothing else.
    fn only_types(branch: &Value) -> Option<Vec<String>> {
        let branch = branch.as_object()?;
        let only = branch.keys().all(|key| is_type(key) || is_annotation(key));
        Some(types(branch)).filter(|types| only && !types.is_empty())
    }

    for keyword in ["oneOf", "anyOf"] {
        let flags = ["nullable", "readOnly", "writeOnly", "deprecated"];
        let is_alone = schema.keys().all(|key| {
            key == keyword || is_type(key) || is_annotation(key) || flags.contains(&key.as_str())
        });
        let branches = schema.get(keyword).and_then(Value::as_array);
        let types_of_all = branches.and_then(|b| b.iter().map(only_types).collect());
        let Some::<Vec<_>>(all) = types_of_all.filter(|_| is_alone) else {
            continue;
        };
        let mut all = all.concat();
        let count = all.len();
        all.sort();
        all.dedup();
        let has = |types: &[String], name: &str| types.iter().any(|ty| ty == name);
        // What matches two branches of `oneOf` is not valid.
        let numbers_overlap = has(&all, "integer") && has(&all, "number");
        if all.is_empty() || (keyword == "oneOf" && (all.len() < count || numbers_overlap)) {
            continue;
        }
        if numbers_overlap {
            all.retain(|ty| ty != "integer");
        }
        // Types next to the branches may only repeat them.
        let own = types(schema);
        if !own.is_empty() && !all.iter().all(|ty| has(&own, ty)) {
            continue;
        }
        schema.retain(|key, _| key != keyword && !is_type(key));
        match &all[..] {
            [only] => schema.insert("type".into(), only.as_str().into()),
            _ => schema.insert(TYPES.into(), all.into()),
        };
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

    let was_nullable = schema.get("nullable") == Some(&Value::Bool(true));
    lower_null_branches(schema);
    lower_reference(schema);
    let any_type = !schema.contains_key("type");
    lower_types(schema);
    lower_enum(schema, any_type, was_nullable);
    lower_exclusive_bound(schema, "minimum", "exclusiveMinimum", |bound, limit| {
        bound >= limit
    });
    lower_exclusive_bound(schema, "maximum", "exclusiveMaximum", |bound, limit| {
        bound <= limit
    });
    lower_content(schema);
    lower_dependencies(schema);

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
    ANNOTATIONS.contains(&key) || (key.starts_with("x-") && key != TYPES && key != KEYWORDS)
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
    // Each of these has to allow null, and one of them nothing else.
    let mut only = false;
    for (key, value) in schema {
        let (null, count) = match (key.as_str(), value) {
            ("type", Value::Array(types)) => (types.contains(&"null".into()), types.len()),
            ("type", ty) => (ty == "null", 1),
            ("const", value) => (value.is_null(), 1),
            ("enum", Value::Array(values)) => (values.contains(&Value::Null), values.len()),
            (key, _) if is_annotation(key) => continue,
            _ => return false,
        };
        if !null {
            return false;
        }
        only |= count == 1;
    }
    only
}

/// Whether null is valid for a branch, as far as that can be told without following references.
fn allows_null(schema: &Value) -> bool {
    match schema {
        Value::Bool(anything) => *anything,
        Value::Object(schema) => schema.iter().all(|(key, value)| match key.as_str() {
            "type" => match value {
                Value::Array(types) => types.contains(&"null".into()),
                ty => ty == "null",
            },
            "enum" => value.as_array().is_some_and(|v| v.contains(&Value::Null)),
            "const" => value.is_null(),
            "$ref" | "$dynamicRef" | "allOf" | "anyOf" | "oneOf" | "not" | "if" => false,
            // The others only apply to values of a certain type.
            _ => true,
        }),
        _ => false,
    }
}

/// Allows nothing but `value`, in addition to what the schema already demands.
fn restrict_to(schema: &mut Map<String, Value>, value: Value) {
    let allowed = match schema.get("enum") {
        Some(Value::Array(values)) => values.contains(&value),
        _ => true,
    };
    if allowed {
        schema.insert("enum".into(), json!([value]));
    } else {
        // Nothing is left, which an empty `enum` would not say in 3.0.
        add_to_all_of(schema, json!({ "not": {} }));
    }
}

/// `anyOf: [X, {type: null}]` is how 3.1 makes something nullable that is not a plain type.
fn lower_null_branches(schema: &mut Map<String, Value>) {
    let type_allows_null = match schema.get("type") {
        None => true,
        Some(Value::Array(types)) => types.contains(&"null".into()),
        Some(_) => false,
    };
    for keyword in ["oneOf", "anyOf"] {
        let Some(Value::Array(branches)) = schema.get_mut(keyword) else {
            continue;
        };
        let count = branches.len();
        // If null matches two branches of `oneOf`, it is not valid.
        let matches = branches.iter().filter(|branch| allows_null(branch)).count();
        if keyword == "oneOf" && matches > 1 {
            continue;
        }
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
        if type_allows_null {
            schema.insert("nullable".into(), Value::Bool(true));
        }
        match only {
            Some(branch) => {
                schema.remove(keyword);
                merge_branch(schema, branch);
            }
            None if empty => {
                schema.remove(keyword);
                restrict_to(schema, Value::Null);
            }
            None => {}
        }
    }
}

/// Puts the only remaining branch into the schema itself, as 3.0 documents are written.
fn merge_branch(schema: &mut Map<String, Value>, branch: Value) {
    // Next to other keywords, those of the branch could mean something else, as
    // `additionalProperties` depends on `properties`. `not` and `if` could exclude null.
    let is_alone = schema
        .keys()
        .all(|key| key == "nullable" || is_annotation(key));
    match branch {
        Value::Object(mut branch)
            if is_alone
                && !["$ref", "not", "if"]
                    .iter()
                    .any(|key| branch.contains_key(*key)) =>
        {
            // Null is allowed next to what the branch allows.
            if let Some(value) = branch.remove("const") {
                restrict_to(&mut branch, value);
            }
            if let Some(Value::Array(values)) = branch.get_mut("enum") {
                if !values.contains(&Value::Null) {
                    values.push(Value::Null);
                }
            }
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
        [] => restrict_to(schema, Value::Null),
        [only] => {
            schema.insert("type".into(), only.as_str().into());
        }
        _ => {
            schema.insert(TYPES.into(), types.into());
        }
    }
}

/// In 3.1, null has to be allowed by both the type and the enum. `any_type` is whether there was
/// no `type`. `nullable` is not part of 3.1, but if it was there anyway, it is meant like in 3.0,
/// where many leave null out of the enum.
fn lower_enum(schema: &mut Map<String, Value>, any_type: bool, was_nullable: bool) {
    if let Some(value) = schema.remove("const") {
        restrict_to(schema, value);
    }
    let nullable = schema.get("nullable") == Some(&Value::Bool(true));
    let Some(Value::Array(values)) = schema.get_mut("enum") else {
        return;
    };
    let has_null = values.contains(&Value::Null);
    let allows_null = has_null && (any_type || nullable);
    if has_null && !allows_null && values.len() > 1 {
        values.retain(|value| !value.is_null());
    }
    if allows_null {
        schema.insert("nullable".into(), Value::Bool(true));
    } else if !was_nullable {
        schema.remove("nullable");
    }
}

/// Older drafts have one keyword for what are two now.
fn lower_dependencies(schema: &mut Map<String, Value>) {
    let Some(Value::Object(dependencies)) = schema.remove("dependencies") else {
        return;
    };
    for (property, dependency) in dependencies {
        let keyword = if dependency.is_array() {
            "dependentRequired"
        } else {
            "dependentSchemas"
        };
        let entries = schema.entry(keyword).or_insert_with(|| json!({}));
        if let Value::Object(entries) = entries {
            entries.entry(property).or_insert(dependency);
        }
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
    // These have no effect without the keyword that they belong to.
    if !schema.contains_key("then") && !schema.contains_key("else") {
        schema.remove("if");
    }
    for (keyword, owner) in [
        ("then", "if"),
        ("else", "if"),
        ("minContains", "contains"),
        ("maxContains", "contains"),
        ("contentSchema", "contentMediaType"),
    ] {
        if !schema.contains_key(owner) {
            schema.remove(keyword);
        }
    }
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
                json!({ "type": ["string", "null"], "contentMediaType": "application/octet-stream" }),
                json!({ "type": "string", "nullable": true, "format": "binary" }),
            ),
            (
                json!({ "type": ["string", "null"], "enum": ["a"] }),
                json!({ "type": "string", "enum": ["a"] }),
            ),
            (
                json!({ "type": "string", "enum": ["a", null] }),
                json!({ "type": "string", "enum": ["a"] }),
            ),
            (
                json!({ "type": "string", "const": null }),
                json!({ "type": "string", "enum": [null] }),
            ),
            (
                json!({ "enum": ["a", "b"], "const": "a" }),
                json!({ "enum": ["a"] }),
            ),
            (
                json!({ "enum": ["a"], "const": "b" }),
                json!({ "enum": ["a"], "allOf": [{ "not": {} }] }),
            ),
            (
                json!({ "anyOf": [{ "type": "string", "const": "a" }, { "type": "null" }] }),
                json!({ "type": "string", "nullable": true, "enum": ["a", null] }),
            ),
            (
                json!({ "oneOf": [{ "type": ["string", "null"] }, { "type": "null" }] }),
                json!({ "oneOf": [
                    { "type": "string", "nullable": true },
                    { "nullable": true, "enum": [null] },
                ] }),
            ),
            (
                json!({ "anyOf": [{ "type": "string" }, { "type": "null", "not": { "type": "null" } }] }),
                json!({ "anyOf": [
                    { "type": "string" },
                    { "nullable": true, "enum": [null], "not": { "nullable": true, "enum": [null] } },
                ] }),
            ),
            (
                json!({
                    "additionalProperties": false,
                    "anyOf": [{ "properties": { "a": true } }, { "type": "null" }],
                }),
                json!({
                    "additionalProperties": false,
                    "allOf": [{ "properties": { "a": {} } }],
                    "nullable": true,
                }),
            ),
            (
                json!({ "dependencies": { "a": ["b"], "c": { "const": 1 } }, "then": true, "minContains": 2 }),
                json!({ KEYWORDS: {
                    "dependentRequired": { "a": ["b"] },
                    "dependentSchemas": { "c": { "enum": [1] } },
                } }),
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
