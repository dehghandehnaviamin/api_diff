//! Compares the JSON Schema keywords of OpenAPI 3.1 that the 3.0 model has no place for.
//! [`crate::parser::lower`] keeps them in extensions of the schema.

use crate::diff::schema::{
    compare_bound, constraint_severity, push_constraint_change, Bound, SchemaCompareCtx,
};
use crate::diff::types::{Change, Severity};
use crate::parser::lower::{KEYWORDS, TYPES};
use openapiv3::{ReferenceOr, Schema};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// The types of a schema that allows more than one.
pub fn types(schema: &Schema) -> Option<BTreeSet<&str>> {
    let types = schema.schema_data.extensions.get(TYPES)?.as_array()?;
    Some(types.iter().filter_map(Value::as_str).collect())
}

fn keywords(schema: &Schema) -> Option<&Map<String, Value>> {
    schema.schema_data.extensions.get(KEYWORDS)?.as_object()
}

fn parse(value: &Value) -> Option<ReferenceOr<Schema>> {
    match value {
        Value::Object(_) => serde_json::from_value(value.clone()).ok(),
        _ => None,
    }
}

/// Every schema inside these keywords.
pub fn subschemas(schema: &Schema) -> Vec<ReferenceOr<Schema>> {
    let Some(keywords) = keywords(schema) else {
        return Vec::new();
    };
    let nested = keywords.iter().flat_map(|(keyword, value)| {
        let values: Vec<&Value> = match (keyword.as_str(), value) {
            ("prefixItems", Value::Array(items)) => items.iter().collect(),
            ("patternProperties" | "dependentSchemas", Value::Object(map)) => {
                map.values().collect()
            }
            ("dependentRequired" | "dependencies", _) => Vec::new(),
            (_, value) => vec![value],
        };
        values.into_iter().filter_map(parse)
    });
    nested.collect()
}

pub fn compare(
    ctx: &SchemaCompareCtx<'_>,
    path: &str,
    old: &Schema,
    new: &Schema,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    let empty = Map::new();
    let (old, new) = (
        keywords(old).unwrap_or(&empty),
        keywords(new).unwrap_or(&empty),
    );
    let names: BTreeSet<_> = old.keys().chain(new.keys()).collect();
    for name in names {
        let name = name.as_str();
        // With another condition, the branches are about something else.
        if matches!(name, "then" | "else") && old.get("if") != new.get("if") {
            continue;
        }
        let mut comparison = Comparison {
            ctx,
            path,
            name,
            request,
            push,
        };
        comparison.compare(old.get(name), new.get(name));
    }
}

/// One keyword of a pair of schemas.
struct Comparison<'a, 'c> {
    ctx: &'a SchemaCompareCtx<'c>,
    path: &'a str,
    name: &'a str,
    request: bool,
    push: &'a mut dyn FnMut(Change),
}

impl Comparison<'_, '_> {
    fn compare(&mut self, old: Option<&Value>, new: Option<&Value>) {
        if old == new {
            return;
        }
        match (self.name, old, new) {
            ("minContains", _, _) => self.bound(old, new, Bound::Lower),
            ("maxContains", _, _) => self.bound(old, new, Bound::Upper),
            ("dependentRequired", _, _) => {
                let relaxed = requires_no_more(old, new);
                self.changed(old, new, relaxed);
            }
            ("prefixItems", Some(Value::Array(old)), Some(Value::Array(new))) => {
                for (index, (old, new)) in old.iter().zip(new).enumerate() {
                    self.nested(&format!("prefixItems[{index}]"), old, new);
                }
                if old.len() != new.len() {
                    let (old, new) = (old.len().into(), new.len().into());
                    self.changed(Some(&old), Some(&new), false);
                }
            }
            (
                "patternProperties" | "dependentSchemas",
                Some(Value::Object(old)),
                Some(Value::Object(new)),
            ) => {
                let keys: BTreeSet<_> = old.keys().chain(new.keys()).collect();
                for key in keys {
                    let place = format!("{}.{key}", self.name);
                    match (old.get(key), new.get(key)) {
                        (Some(old), Some(new)) => self.nested(&place, old, new),
                        (old, new) => self.changed_at(&place, old, new, new.is_none()),
                    }
                }
            }
            // The condition decides which values the branches apply to, so any change to it can
            // go either way.
            ("if", _, _) => self.changed(old, new, new.is_none()),
            (name, Some(old), Some(new)) => self.nested(name, old, new),
            (_, old, new) => self.changed(old, new, new.is_none()),
        }
    }

    /// Compares two schemas, or two values if they are not both schemas.
    fn nested(&mut self, place: &str, old: &Value, new: &Value) {
        if let (Some(old), Some(new)) = (parse(old), parse(new)) {
            let path = format!("{}.{place}", self.path);
            self.ctx
                .compare_nested(&path, &old, &new, self.request, self.push);
        } else if old != new {
            self.changed_at(place, Some(old), Some(new), *new == Value::Bool(true));
        }
    }

    fn bound(&mut self, old: Option<&Value>, new: Option<&Value>, bound: Bound) {
        let number = |value: Option<&Value>| value.and_then(Value::as_u64);
        compare_bound(
            self.path,
            self.name,
            number(old),
            number(new),
            bound,
            self.request,
            self.push,
        );
    }

    fn changed(&mut self, old: Option<&Value>, new: Option<&Value>, relaxed: bool) {
        self.changed_at(self.name, old, new, relaxed);
    }

    fn changed_at(&mut self, place: &str, old: Option<&Value>, new: Option<&Value>, relaxed: bool) {
        let severity: Severity = constraint_severity(self.request, relaxed);
        push_constraint_change(
            self.path,
            place,
            old.map(label),
            new.map(label),
            severity,
            self.push,
        );
    }
}

/// Whether `new` has no `dependentRequired` entry that `old` did not have.
fn requires_no_more(old: Option<&Value>, new: Option<&Value>) -> bool {
    let Some(Value::Object(new)) = new else {
        return true;
    };
    new.iter().all(|(property, required)| {
        let had = old
            .and_then(|old| old.get(property))
            .and_then(Value::as_array);
        let required = required.as_array().map_or(&[][..], Vec::as_slice);
        required
            .iter()
            .all(|name| had.is_some_and(|had| had.contains(name)))
    })
}

/// Schemas can be long, and the report only has to show which one is meant.
fn label(value: &Value) -> String {
    const LIMIT: usize = 200;
    let text = match value {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    };
    match text.char_indices().nth(LIMIT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}
