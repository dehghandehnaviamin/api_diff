//! Knows where the parts of an OpenAPI document are, so that passes over the raw document can
//! tell a schema from an example that merely looks like one.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Document,
    Components,
    PathItem,
    Operation,
    Parameter,
    Header,
    RequestBody,
    Response,
    MediaType,
    Encoding,
    Callback,
    Schema,
    SecurityScheme,
}

enum Shape {
    One,
    List,
    Map,
}

/// What `key` holds in an object of this kind, if it is something worth visiting.
fn field(kind: Kind, key: &str) -> Option<(Shape, Kind)> {
    use Kind::*;
    use Shape::*;
    Some(match (kind, key) {
        (Document, "paths" | "webhooks") => (Map, PathItem),
        (Document, "components") => (One, Components),

        (Components, "schemas") => (Map, Schema),
        (Components, "parameters") => (Map, Parameter),
        (Components, "headers") => (Map, Header),
        (Components, "requestBodies") => (Map, RequestBody),
        (Components, "responses") => (Map, Response),
        (Components, "callbacks") => (Map, Callback),
        (Components, "pathItems") => (Map, PathItem),
        (Components, "securitySchemes") => (Map, SecurityScheme),

        (PathItem, "parameters") | (Operation, "parameters") => (List, Parameter),
        (PathItem, "get" | "put" | "post" | "delete" | "options" | "head" | "patch" | "trace") => {
            (One, Operation)
        }
        (Callback, key) if !key.starts_with("x-") && key != "$ref" => (One, PathItem),

        (Operation, "requestBody") => (One, RequestBody),
        (Operation, "responses") => (Map, Response),
        (Operation, "callbacks") => (Map, Callback),

        (Parameter | Header, "schema") | (MediaType, "schema") => (One, Schema),
        (Parameter | Header | RequestBody | Response, "content") => (Map, MediaType),
        (Response | Encoding, "headers") => (Map, Header),
        (MediaType, "encoding") => (Map, Encoding),

        (
            Schema,
            "items"
            | "additionalProperties"
            | "not"
            | "contains"
            | "propertyNames"
            | "if"
            | "then"
            | "else"
            | "unevaluatedItems"
            | "unevaluatedProperties"
            | "contentSchema"
            | "additionalItems",
        ) => (One, Schema),
        (Schema, "allOf" | "oneOf" | "anyOf" | "prefixItems") => (List, Schema),
        (Schema, "properties" | "patternProperties" | "dependentSchemas" | "dependencies") => {
            (Map, Schema)
        }
        _ => return None,
    })
}

/// Whether a boolean stands for a schema here. These two keywords have their own meaning for it.
fn boolean_is_schema(key: &str) -> bool {
    !matches!(key, "additionalProperties" | "unevaluatedProperties")
}

/// The direct children of `value` that are part of the specification's structure.
pub fn children(kind: Kind, value: &mut Value) -> Vec<(Kind, &mut Value)> {
    let mut found = Vec::new();
    let Value::Object(object) = value else {
        return found;
    };
    for (key, value) in object.iter_mut() {
        match (field(kind, key), value) {
            (Some((Shape::One, _)), Value::Bool(_)) if !boolean_is_schema(key) => {}
            (Some((Shape::One, kind)), value) => found.push((kind, value)),
            (Some((Shape::List, kind)), Value::Array(items)) => {
                found.extend(items.iter_mut().map(|item| (kind, item)));
            }
            (Some((Shape::Map, kind)), Value::Object(entries)) => {
                found.extend(entries.iter_mut().map(|(_, entry)| (kind, entry)));
            }
            _ => {}
        }
    }
    found
}
