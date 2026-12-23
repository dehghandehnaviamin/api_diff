//! Compares the JSON Schema keywords of OpenAPI 3.1 that the 3.0 model has no place for.
//! [`crate::parser::lower`] keeps them in extensions of the schema.

use crate::diff::resolve::SpecRefs;
use crate::diff::schema::{
    compare_bound, constraint_severity, push_constraint_change, Accepts, Bound, Effect,
    SchemaCompareCtx,
};
use crate::diff::types::{Change, Severity};
use crate::parser::lower::{KEYWORDS, TYPES};
use openapiv3::{AdditionalProperties, ReferenceOr, Schema, SchemaKind, Type};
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

/// Whether the 3.0 model does not show everything about a schema.
pub fn has_any(schema: &Schema) -> bool {
    types(schema).is_some() || keywords(schema).is_some()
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
            ("dependentRequired", _) => Vec::new(),
            (_, value) => vec![value],
        };
        values.into_iter().filter_map(parse)
    });
    nested.collect()
}

/// What the items after `prefixItems` can be.
fn other_items(schema: &Schema, refs: &SpecRefs<'_>) -> Accepts {
    let items = match &schema.schema_kind {
        SchemaKind::Type(Type::Array(array)) => array.items.as_ref(),
        SchemaKind::Any(any) => any.items.as_ref(),
        _ => None,
    };
    items.map_or(Accepts::Anything, |items| {
        Accepts::of(&items.clone().unbox(), refs)
    })
}

/// What properties can be that match none of `patternProperties`.
fn other_properties(schema: &Schema, refs: &SpecRefs<'_>) -> Accepts {
    let others = match &schema.schema_kind {
        SchemaKind::Type(Type::Object(object)) => object.additional_properties.as_ref(),
        SchemaKind::Any(any) => any.additional_properties.as_ref(),
        _ => None,
    };
    match others {
        None | Some(AdditionalProperties::Any(true)) => Accepts::Anything,
        Some(AdditionalProperties::Any(false)) => Accepts::Nothing,
        Some(AdditionalProperties::Schema(schema)) => Accepts::of(schema, refs),
    }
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
    let items = (
        other_items(old, ctx.old_refs),
        other_items(new, ctx.new_refs),
    );
    let properties = (
        other_properties(old, ctx.old_refs),
        other_properties(new, ctx.new_refs),
    );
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
            items,
            properties,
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
    /// The rest of the items in the old and the new schema.
    items: (Accepts, Accepts),
    /// The rest of the properties in the old and the new schema.
    properties: (Accepts, Accepts),
    request: bool,
    push: &'a mut dyn FnMut(Change),
}

impl Comparison<'_, '_> {
    fn compare(&mut self, old: Option<&Value>, new: Option<&Value>) {
        if old == new {
            return;
        }
        match (self.name, old, new) {
            ("minContains", _, _) => {
                let default = Value::from(1);
                self.bound(old.or(Some(&default)), new.or(Some(&default)), Bound::Lower);
            }
            ("maxContains", _, _) => self.bound(old, new, Bound::Upper),
            ("dependentRequired", _, _) => {
                let effect = if requires_no_more(old, new) {
                    Effect::Relaxed
                } else if requires_no_more(new, old) {
                    Effect::Tightened
                } else {
                    Effect::Unclear
                };
                self.changed(old, new, effect);
            }
            ("prefixItems", _, _) => {
                let list = |value: Option<&Value>| {
                    let items = value.and_then(Value::as_array);
                    items.cloned().unwrap_or_default()
                };
                let (old, new) = (list(old), list(new));
                for (index, (old, new)) in old.iter().zip(&new).enumerate() {
                    self.nested(&format!("prefixItems[{index}]"), old, new);
                }
                if old.len() != new.len() {
                    // The positions that only one side lists are described by the other's rest.
                    let shorter = new.len() < old.len();
                    let effect = match if shorter { self.items.1 } else { self.items.0 } {
                        Accepts::Something => Effect::Unclear,
                        rest if shorter == (rest == Accepts::Anything) => Effect::Relaxed,
                        _ => Effect::Tightened,
                    };
                    let (old, new) = (old.len().into(), new.len().into());
                    self.changed(Some(&old), Some(&new), effect);
                }
            }
            ("patternProperties" | "dependentSchemas", _, _) => {
                let empty = Map::new();
                let entries = |value: Option<&'_ Value>| {
                    let entries = value.and_then(Value::as_object);
                    entries.unwrap_or(&empty).clone()
                };
                let (old, new) = (entries(old), entries(new));
                let keys: BTreeSet<_> = old.keys().chain(new.keys()).collect();
                for key in keys {
                    let place = format!("{}.{key}", self.name);
                    let (old, new) = (old.get(key), new.get(key));
                    if let (Some(old), Some(new)) = (old, new) {
                        self.nested(&place, old, new);
                        continue;
                    }
                    // Without the entry, the value is only limited by what applies to the others.
                    let others = if self.name == "patternProperties" {
                        self.properties
                    } else {
                        (Accepts::Anything, Accepts::Anything)
                    };
                    let accepts = |value: Option<&Value>, refs, others| {
                        let schema = value.and_then(parse);
                        schema.map_or(others, |schema| Accepts::of(&schema, refs))
                    };
                    let effect = Accepts::effect(
                        accepts(old, self.ctx.old_refs, others.0),
                        accepts(new, self.ctx.new_refs, others.1),
                    );
                    if let Some(effect) = effect {
                        self.changed_at(&place, old, new, effect);
                    }
                }
            }
            // The condition decides which values the branches apply to, so any change to it can
            // go either way.
            ("if", _, _) => self.changed(old, new, presence(old, new)),
            (name, Some(old), Some(new)) => self.nested(name, old, new),
            (_, old, new) => self.changed(old, new, presence(old, new)),
        }
    }

    /// Compares two schemas, or two values if they are not both schemas.
    fn nested(&mut self, place: &str, old: &Value, new: &Value) {
        if let (Some(old), Some(new)) = (parse(old), parse(new)) {
            let path = format!("{}.{place}", self.path);
            self.ctx
                .compare_nested(&path, &old, &new, self.request, self.push);
        } else if old != new {
            let effect = if *new == Value::Bool(true) || *old == Value::Bool(false) {
                Effect::Relaxed
            } else if *new == Value::Bool(false) || *old == Value::Bool(true) {
                Effect::Tightened
            } else {
                Effect::Unclear
            };
            self.changed_at(place, Some(old), Some(new), effect);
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

    fn changed(&mut self, old: Option<&Value>, new: Option<&Value>, effect: Effect) {
        self.changed_at(self.name, old, new, effect);
    }

    fn changed_at(
        &mut self,
        place: &str,
        old: Option<&Value>,
        new: Option<&Value>,
        effect: Effect,
    ) {
        let severity: Severity = constraint_severity(self.request, effect);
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

fn presence(old: Option<&Value>, new: Option<&Value>) -> Effect {
    Effect::of_presence(old.is_some(), new.is_some())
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
