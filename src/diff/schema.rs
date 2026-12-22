use crate::diff::{
    change::make_change,
    keywords,
    resolve::SpecRefs,
    types::{Change, ChangeCategory, ChangeKind, Severity},
    usage::Direction,
};
use openapiv3::{
    AdditionalProperties, AnySchema, ArrayType, BooleanType, IntegerType, NumberType, ObjectType,
    ReferenceOr, Schema, SchemaData, SchemaKind, StringType, Type, VariantOrUnknownOrEmpty,
};
use std::cell::RefCell;
use std::collections::BTreeSet;

/// A schema position: written inline or referenced by name.
#[derive(Clone, Copy)]
enum Node<'s> {
    Inline(&'s Schema),
    Ref(&'s str),
}

impl<'s> From<&'s ReferenceOr<Schema>> for Node<'s> {
    fn from(schema: &'s ReferenceOr<Schema>) -> Self {
        match schema {
            ReferenceOr::Item(schema) => Self::Inline(schema),
            ReferenceOr::Reference { reference } => Self::Ref(reference),
        }
    }
}

impl<'s> From<&'s ReferenceOr<Box<Schema>>> for Node<'s> {
    fn from(schema: &'s ReferenceOr<Box<Schema>>) -> Self {
        match schema {
            ReferenceOr::Item(schema) => Self::Inline(schema),
            ReferenceOr::Reference { reference } => Self::Ref(reference),
        }
    }
}

impl<'s> Node<'s> {
    fn label(self) -> String {
        match self {
            Self::Inline(schema) => schema_type_label(schema),
            Self::Ref(reference) => reference.to_string(),
        }
    }

    fn resolve(self, refs: &SpecRefs<'s>) -> Option<&'s Schema> {
        match self {
            Self::Inline(schema) => Some(schema),
            Self::Ref(reference) => refs.resolve_schema(reference),
        }
    }
}

/// Which side of a range a constraint limits.
#[derive(Clone, Copy)]
pub(crate) enum Bound {
    Lower,
    Upper,
}

pub struct SchemaCompareCtx<'a> {
    pub old_refs: &'a SpecRefs<'a>,
    pub new_refs: &'a SpecRefs<'a>,
    /// Pairs of differing `$ref`s already followed below the current root. Following a pair
    /// again would only repeat its changes, or never end for recursive schemas.
    visited: RefCell<BTreeSet<(String, String)>>,
    /// Compositions that are being compared with a schema that is not one. That schema stays the
    /// same while the references in the branches are followed, so they can lead back here.
    comparing: RefCell<Vec<(String, String)>>,
}

impl<'a> SchemaCompareCtx<'a> {
    pub fn new(old_refs: &'a SpecRefs<'a>, new_refs: &'a SpecRefs<'a>) -> Self {
        Self {
            old_refs,
            new_refs,
            visited: RefCell::new(BTreeSet::new()),
            comparing: RefCell::new(Vec::new()),
        }
    }

    pub fn compare_schema_refs(
        &self,
        path: &str,
        old: Option<&ReferenceOr<Schema>>,
        new: Option<&ReferenceOr<Schema>>,
        request: bool,
        push: &mut dyn FnMut(Change),
    ) {
        self.visited.borrow_mut().clear();
        self.compare_nodes(
            path,
            old.map(Node::from),
            new.map(Node::from),
            request,
            push,
        );
    }

    /// Compares a shared schema in every direction it is used in, reporting each change once
    /// with its most severe verdict.
    pub fn compare_in_directions(
        &self,
        path: &str,
        old: &ReferenceOr<Schema>,
        new: &ReferenceOr<Schema>,
        directions: &[Direction],
        push: &mut dyn FnMut(Change),
    ) {
        let mut merged: Vec<Change> = Vec::new();
        for direction in directions {
            let request = *direction == Direction::Request;
            self.compare_schema_refs(path, Some(old), Some(new), request, &mut |change| {
                let same = merged.iter_mut().find(|c| {
                    c.path == change.path
                        && c.title == change.title
                        && c.old_value == change.old_value
                        && c.new_value == change.new_value
                });
                match same {
                    None => merged.push(change),
                    Some(known)
                        if change.severity.score_penalty() > known.severity.score_penalty() =>
                    {
                        *known = change;
                    }
                    Some(_) => {}
                }
            });
        }
        merged.into_iter().for_each(push);
    }

    /// Compares schemas below the current one.
    pub(crate) fn compare_nested(
        &self,
        path: &str,
        old: &ReferenceOr<Schema>,
        new: &ReferenceOr<Schema>,
        request: bool,
        push: &mut dyn FnMut(Change),
    ) {
        self.compare_nodes(path, Some(old.into()), Some(new.into()), request, push);
    }

    fn compare_nodes(
        &self,
        path: &str,
        old: Option<Node<'_>>,
        new: Option<Node<'_>>,
        request: bool,
        push: &mut dyn FnMut(Change),
    ) {
        let (old, new) = match (old, new) {
            (None, None) => return,
            (Some(old), Some(new)) => (old, new),
            (old, new) => {
                push(make_change(
                    Severity::LikelyBreaking,
                    ChangeCategory::Schema,
                    ChangeKind::Modified,
                    path,
                    "Schema presence changed",
                    "Schema was added or removed at this location.",
                    old.map(Node::label),
                    new.map(Node::label),
                    "Structural changes may break clients.",
                    "Review schema changes carefully.",
                    vec!["schema".into()],
                ));
                return;
            }
        };

        let (old_schema, new_schema) = (old.resolve(self.old_refs), new.resolve(self.new_refs));
        if let (Node::Ref(old_ref), Node::Ref(new_ref)) = (old, new) {
            // A shared component is compared once, on its own, not at every use.
            if old_ref == new_ref {
                return;
            }
            let pair = (old_ref.to_string(), new_ref.to_string());
            if !self.visited.borrow_mut().insert(pair) {
                return;
            }
        }

        match (old_schema, new_schema) {
            (Some(old), Some(new)) => self.compare_schemas_deep(path, old, new, request, push),
            _ => push(unverifiable_reference(
                ChangeCategory::Schema,
                path,
                old.label(),
                new.label(),
            )),
        }
    }

    /// Whether a property takes part in this direction: `readOnly` ones are never sent by
    /// clients and `writeOnly` ones are never returned.
    fn property_applies(
        refs: &SpecRefs<'_>,
        property: Option<&ReferenceOr<Box<Schema>>>,
        request: bool,
    ) -> bool {
        let schema = match property {
            Some(ReferenceOr::Item(schema)) => Some(schema.as_ref()),
            Some(ReferenceOr::Reference { reference }) => refs.resolve_schema(reference),
            None => None,
        };
        schema.is_none_or(|schema| {
            if request {
                !schema.schema_data.read_only
            } else {
                !schema.schema_data.write_only
            }
        })
    }

    /// Compares schemas of which at least one only combines others. A schema that does not is the
    /// same as a single branch, and with a single branch all keywords mean the same.
    ///
    /// Returns whether the schemas could be compared like this.
    fn compare_compositions(
        &self,
        path: &str,
        old: &Schema,
        new: &Schema,
        request: bool,
        push: &mut dyn FnMut(Change),
    ) -> bool {
        let (keyword, old_items, new_items) =
            match (composition(&old.schema_kind), composition(&new.schema_kind)) {
                (Some((old_keyword, old)), Some((new_keyword, new))) => {
                    let keyword = if old.len() == 1 {
                        new_keyword
                    } else {
                        old_keyword
                    };
                    if old_keyword != new_keyword && old.len() != 1 && new.len() != 1 {
                        return false;
                    }
                    (keyword, old.to_vec(), new.to_vec())
                }
                (Some((keyword, items)), None) => match single_branch(new, keyword, items) {
                    Some(single) => (keyword, items.to_vec(), vec![single]),
                    None => return false,
                },
                (None, Some((keyword, items))) => match single_branch(old, keyword, items) {
                    Some(single) => (keyword, vec![single], items.to_vec()),
                    None => return false,
                },
                (None, None) => return false,
            };
        let both =
            composition(&old.schema_kind).is_some() && composition(&new.schema_kind).is_some();
        if both {
            compare_composition(self, path, keyword, &old_items, &new_items, request, push);
            return true;
        }

        let pair = (format!("{old_items:?}"), format!("{new_items:?}"));
        if self.comparing.borrow().contains(&pair) {
            return true;
        }
        self.comparing.borrow_mut().push(pair);
        match (&old_items[..], &new_items[..]) {
            // The keyword is only on one side, so it does not belong in the path.
            ([old], [new]) => {
                self.compare_nodes(path, Some(old.into()), Some(new.into()), request, push);
            }
            (old, new) => compare_composition(self, path, keyword, old, new, request, push),
        }
        self.comparing.borrow_mut().pop();
        true
    }

    fn compare_schemas_deep(
        &self,
        path: &str,
        old: &Schema,
        new: &Schema,
        request: bool,
        push: &mut dyn FnMut(Change),
    ) {
        compare_schema_metadata(path, old, new, request, push);
        keywords::compare(self, path, old, new, request, push);

        if keywords::types(old).is_some() || keywords::types(new).is_some() {
            if compare_type_sets(path, old, new, request, push) {
                let untyped = |schema: &Schema| AnySchema {
                    typ: None,
                    ..as_any_schema(&schema.schema_kind)
                };
                compare_any_schema(self, path, &untyped(old), &untyped(new), request, push);
            }
            return;
        }

        if self.compare_compositions(path, old, new, request, push) {
            return;
        }

        match (&old.schema_kind, &new.schema_kind) {
            (SchemaKind::Type(old_ty), SchemaKind::Type(new_ty)) => {
                compare_types(self, path, old_ty, new_ty, request, push);
            }
            (SchemaKind::Not { not: old_not }, SchemaKind::Not { not: new_not }) => {
                self.compare_nodes(
                    &format!("{path}.not"),
                    Some(old_not.as_ref().into()),
                    Some(new_not.as_ref().into()),
                    request,
                    push,
                );
            }
            (SchemaKind::Any(old_any), SchemaKind::Any(new_any)) => {
                compare_any_schema(self, path, old_any, new_any, request, push);
            }
            (old_kind, new_kind) if schema_kind_label(old_kind) != schema_kind_label(new_kind) => {
                push(make_change(
                    Severity::Breaking,
                    ChangeCategory::Schema,
                    ChangeKind::Modified,
                    path,
                    "Schema type changed",
                    "The schema data type changed.",
                    Some(schema_kind_label(old_kind)),
                    Some(schema_kind_label(new_kind)),
                    "Clients expecting the old type may fail parsing.",
                    "Avoid changing types; add new fields instead.",
                    vec!["schema".into()],
                ));
            }
            // Same declared type, but one side also uses keywords from outside that type
            // (an object that gained `allOf`, for example).
            (old_kind, new_kind) => {
                compare_any_schema(
                    self,
                    path,
                    &as_any_schema(old_kind),
                    &as_any_schema(new_kind),
                    request,
                    push,
                );
            }
        }
    }
}

/// A change behind a reference that cannot be resolved, so its effect is unknown.
pub(crate) fn unverifiable_reference(
    category: ChangeCategory,
    path: &str,
    old: String,
    new: String,
) -> Change {
    make_change(
        Severity::LikelyBreaking,
        category,
        ChangeKind::Modified,
        path,
        "Reference changed",
        "The $ref target changed and could not be resolved for comparison.",
        Some(old),
        Some(new),
        "The change may be incompatible; its contents were not compared.",
        "Make sure the target exists. Remote files have to be downloaded first.",
        vec!["reference".into()],
    )
}

fn compare_schema_metadata(
    path: &str,
    old: &Schema,
    new: &Schema,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if old.schema_data.nullable != new.schema_data.nullable {
        let breaking = request != new.schema_data.nullable;
        push(make_change(
            if breaking {
                Severity::Breaking
            } else {
                Severity::Safe
            },
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "Nullable flag changed",
            "Schema nullable property changed.",
            Some(old.schema_data.nullable.to_string()),
            Some(new.schema_data.nullable.to_string()),
            match (breaking, request) {
                (true, true) => "Null values previously accepted may now be rejected.",
                (true, false) => "Clients may receive null where a value was guaranteed.",
                (false, _) => "Existing clients are unaffected.",
            },
            "Avoid rejecting null in requests or introducing it in responses.",
            vec!["schema".into()],
        ));
    }

    if old.schema_data.read_only != new.schema_data.read_only {
        push(make_change(
            Severity::Warning,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "readOnly flag changed",
            "Schema readOnly property changed.",
            Some(old.schema_data.read_only.to_string()),
            Some(new.schema_data.read_only.to_string()),
            "May affect request/response validation behavior.",
            "Document readOnly changes for API consumers.",
            vec!["schema".into()],
        ));
    }

    if old.schema_data.write_only != new.schema_data.write_only {
        push(make_change(
            Severity::Warning,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "writeOnly flag changed",
            "Schema writeOnly property changed.",
            Some(old.schema_data.write_only.to_string()),
            Some(new.schema_data.write_only.to_string()),
            "May affect request/response validation behavior.",
            "Document writeOnly changes for API consumers.",
            vec!["schema".into()],
        ));
    }

    if old.schema_data.deprecated != new.schema_data.deprecated && new.schema_data.deprecated {
        push(make_change(
            Severity::Warning,
            ChangeCategory::Schema,
            ChangeKind::Deprecated,
            path,
            "Schema deprecated",
            "Schema marked as deprecated.",
            Some("false".into()),
            Some("true".into()),
            "Consumers should migrate to replacement models.",
            "Provide migration guidance.",
            vec!["schema".into(), "deprecated".into()],
        ));
    }
}

/// Compares schemas of which at least one allows several types. Returns whether they have a
/// type in common, so that comparing the rest makes sense.
fn compare_type_sets(
    path: &str,
    old: &Schema,
    new: &Schema,
    request: bool,
    push: &mut dyn FnMut(Change),
) -> bool {
    /// `None` is a schema that does not restrict the type.
    fn types(schema: &Schema) -> Option<BTreeSet<&str>> {
        keywords::types(schema).or_else(|| {
            let name = match &schema.schema_kind {
                SchemaKind::Type(ty) => type_name(ty),
                SchemaKind::Any(any) => any.typ.as_deref()?,
                _ => return None,
            };
            Some(BTreeSet::from([name]))
        })
    }
    let includes = |outer: &Option<BTreeSet<&str>>, inner: &Option<BTreeSet<&str>>| {
        let Some(outer) = outer else { return true };
        inner.as_ref().is_some_and(|inner| {
            inner
                .iter()
                .all(|ty| outer.contains(ty) || (*ty == "integer" && outer.contains("number")))
        })
    };
    let (old_types, new_types) = (types(old), types(new));
    if old_types == new_types {
        return true;
    }
    let breaking = if request {
        !includes(&new_types, &old_types)
    } else {
        !includes(&old_types, &new_types)
    };
    push(make_change(
        if breaking {
            Severity::Breaking
        } else {
            Severity::Safe
        },
        ChangeCategory::Schema,
        ChangeKind::Modified,
        path,
        "Schema type changed",
        "The types that a value can have changed.",
        Some(schema_type_label(old)),
        Some(schema_type_label(new)),
        match (breaking, request) {
            (true, true) => "Clients sending a type that is no longer allowed will be rejected.",
            (true, false) => "Clients may receive a type they do not expect.",
            (false, _) => "Existing clients are unaffected.",
        },
        "Keep accepting old types in requests, and do not add types to responses.",
        vec!["schema".into()],
    ));
    match (&old_types, &new_types) {
        (Some(old), Some(new)) => !old.is_disjoint(new),
        _ => true,
    }
}

fn compare_types(
    ctx: &SchemaCompareCtx<'_>,
    path: &str,
    old: &Type,
    new: &Type,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if type_name(old) != type_name(new) {
        push(make_change(
            Severity::Breaking,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "Schema type changed",
            "The schema data type changed.",
            Some(type_name(old).into()),
            Some(type_name(new).into()),
            "Clients expecting the old type may fail parsing.",
            "Avoid changing types; add new fields instead.",
            vec!["schema".into()],
        ));
        return;
    }

    match (old, new) {
        (Type::String(old_s), Type::String(new_s)) => {
            compare_string_type(path, old_s, new_s, request, push);
        }
        (Type::Number(old_n), Type::Number(new_n)) => {
            compare_number_type(path, old_n, new_n, request, push);
        }
        (Type::Integer(old_i), Type::Integer(new_i)) => {
            compare_integer_type(path, old_i, new_i, request, push);
        }
        (Type::Boolean(old_b), Type::Boolean(new_b)) => {
            compare_boolean_type(path, old_b, new_b, request, push);
        }
        (Type::Array(old_a), Type::Array(new_a)) => {
            compare_array_type(ctx, path, old_a, new_a, request, push);
        }
        (Type::Object(old_o), Type::Object(new_o)) => {
            compare_object_type(ctx, path, old_o, new_o, request, push);
        }
        _ => {}
    }
}

fn compare_string_type(
    path: &str,
    old: &StringType,
    new: &StringType,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    compare_format(
        path,
        format_name(&old.format),
        format_name(&new.format),
        request,
        push,
    );
    compare_optional_field(path, "pattern", &old.pattern, &new.pattern, request, push);
    compare_length(
        path,
        old.min_length,
        new.min_length,
        old.max_length,
        new.max_length,
        request,
        push,
    );
    compare_enum_values(path, &old.enumeration, &new.enumeration, request, push);
}

fn compare_number_type(
    path: &str,
    old: &NumberType,
    new: &NumberType,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    compare_format(
        path,
        format_name(&old.format),
        format_name(&new.format),
        request,
        push,
    );
    compare_numeric_constraints(
        path,
        old.minimum,
        new.minimum,
        old.maximum,
        new.maximum,
        old.exclusive_minimum,
        new.exclusive_minimum,
        old.exclusive_maximum,
        new.exclusive_maximum,
        old.multiple_of,
        new.multiple_of,
        request,
        push,
    );
    compare_enum_values(path, &old.enumeration, &new.enumeration, request, push);
}

fn compare_integer_type(
    path: &str,
    old: &IntegerType,
    new: &IntegerType,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    compare_format(
        path,
        format_name(&old.format),
        format_name(&new.format),
        request,
        push,
    );
    let old_min = old.minimum.map(|v| v as f64);
    let new_min = new.minimum.map(|v| v as f64);
    let old_max = old.maximum.map(|v| v as f64);
    let new_max = new.maximum.map(|v| v as f64);
    let old_mult = old.multiple_of.map(|v| v as f64);
    let new_mult = new.multiple_of.map(|v| v as f64);
    compare_numeric_constraints(
        path,
        old_min,
        new_min,
        old_max,
        new_max,
        old.exclusive_minimum,
        new.exclusive_minimum,
        old.exclusive_maximum,
        new.exclusive_maximum,
        old_mult,
        new_mult,
        request,
        push,
    );
    compare_enum_values(path, &old.enumeration, &new.enumeration, request, push);
}

fn compare_boolean_type(
    path: &str,
    old: &BooleanType,
    new: &BooleanType,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    compare_enum_values(path, &old.enumeration, &new.enumeration, request, push);
}

fn compare_array_type(
    ctx: &SchemaCompareCtx<'_>,
    path: &str,
    old: &ArrayType,
    new: &ArrayType,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    ctx.compare_nodes(
        &format!("{path}.items"),
        old.items.as_ref().map(Node::from),
        new.items.as_ref().map(Node::from),
        request,
        push,
    );
    compare_bound(
        path,
        "minItems",
        old.min_items,
        new.min_items,
        Bound::Lower,
        request,
        push,
    );
    compare_bound(
        path,
        "maxItems",
        old.max_items,
        new.max_items,
        Bound::Upper,
        request,
        push,
    );
    if old.unique_items != new.unique_items {
        push(make_change(
            Severity::Warning,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "uniqueItems changed",
            "Array uniqueItems constraint changed.",
            Some(old.unique_items.to_string()),
            Some(new.unique_items.to_string()),
            "May affect validation of array payloads.",
            "Review array uniqueness requirements.",
            vec!["schema".into(), "array".into()],
        ));
    }
}

fn compare_object_type(
    ctx: &SchemaCompareCtx<'_>,
    path: &str,
    old: &ObjectType,
    new: &ObjectType,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    let old_props: BTreeSet<_> = old.properties.keys().cloned().collect();
    let new_props: BTreeSet<_> = new.properties.keys().cloned().collect();
    let old_applies = |name: &str| {
        SchemaCompareCtx::property_applies(ctx.old_refs, old.properties.get(name), request)
    };
    let new_applies = |name: &str| {
        SchemaCompareCtx::property_applies(ctx.new_refs, new.properties.get(name), request)
    };
    let rejects_unknown = matches!(
        new.additional_properties,
        Some(AdditionalProperties::Any(false))
    );

    for removed in old_props.difference(&new_props) {
        if !old_applies(removed) {
            continue;
        }
        let severity = if request && !rejects_unknown {
            Severity::Safe
        } else {
            Severity::Breaking
        };
        push(make_change(
            severity,
            ChangeCategory::Schema,
            ChangeKind::Removed,
            &format!("{path}.{removed}"),
            "Property removed",
            &format!("Field \"{removed}\" was removed."),
            Some(removed.clone()),
            None,
            if request && rejects_unknown {
                "Clients still sending this field will be rejected."
            } else if request {
                "Servers ignoring unknown fields remain compatible."
            } else {
                "Clients expecting this property may fail deserialization."
            },
            "Deprecate before removing.",
            vec!["schema".into(), "property".into(), "removed".into()],
        ));
    }

    for added in new_props.difference(&old_props) {
        if !new_applies(added) {
            continue;
        }
        let required = new.required.contains(added);
        let severity = if request && required {
            Severity::Breaking
        } else {
            Severity::Safe
        };
        push(make_change(
            severity,
            ChangeCategory::Schema,
            ChangeKind::Added,
            &format!("{path}.{added}"),
            "Property added",
            &format!("Field \"{added}\" was added."),
            None,
            Some(added.clone()),
            if required && request {
                "Required request fields break clients not sending them."
            } else {
                "Generally backward compatible."
            },
            "Default new request fields to optional.",
            vec!["schema".into(), "property".into(), "added".into()],
        ));
    }

    let old_required: BTreeSet<_> = old.required.iter().cloned().collect();
    let new_required: BTreeSet<_> = new.required.iter().cloned().collect();

    for prop in old_props.intersection(&new_props) {
        if !old_applies(prop) && !new_applies(prop) {
            continue;
        }
        ctx.compare_nodes(
            &format!("{path}.{prop}"),
            old.properties.get(prop).map(Node::from),
            new.properties.get(prop).map(Node::from),
            request,
            push,
        );
    }

    // A property that was itself added or removed is already reported above. Names missing
    // from `properties` still count: they are usually declared in a sibling `allOf` branch.
    for newly_required in new_required.difference(&old_required) {
        let added = new_props.contains(newly_required) && !old_props.contains(newly_required);
        if !added && new_applies(newly_required) {
            push(make_change(
                if request {
                    Severity::Breaking
                } else {
                    Severity::Safe
                },
                ChangeCategory::Schema,
                ChangeKind::Modified,
                &format!("{path}.{newly_required}"),
                "Property became required",
                "A property is now required.",
                Some("optional".into()),
                Some("required".into()),
                if request {
                    "Clients not sending this field will fail validation."
                } else {
                    "Response now guarantees this field."
                },
                "Avoid requiring new request fields without a major bump.",
                vec!["schema".into(), "required".into()],
            ));
        }
    }

    for newly_optional in old_required.difference(&new_required) {
        let removed = old_props.contains(newly_optional) && !new_props.contains(newly_optional);
        if !removed && old_applies(newly_optional) {
            push(make_change(
                if request {
                    Severity::Safe
                } else {
                    Severity::Breaking
                },
                ChangeCategory::Schema,
                ChangeKind::Modified,
                &format!("{path}.{newly_optional}"),
                "Property became optional",
                "A property is no longer required.",
                Some("required".into()),
                Some("optional".into()),
                if request {
                    "Relaxing requirements improves compatibility."
                } else {
                    "Clients relying on this field may find it missing."
                },
                "Keep fields that responses already guarantee required.",
                vec!["schema".into(), "required".into()],
            ));
        }
    }

    compare_bound(
        path,
        "minProperties",
        old.min_properties,
        new.min_properties,
        Bound::Lower,
        request,
        push,
    );
    compare_bound(
        path,
        "maxProperties",
        old.max_properties,
        new.max_properties,
        Bound::Upper,
        request,
        push,
    );

    if old.additional_properties != new.additional_properties && request {
        push(make_change(
            Severity::Warning,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "Additional properties policy changed",
            "additionalProperties behavior changed.",
            Some(format!("{:?}", old.additional_properties)),
            Some(format!("{:?}", new.additional_properties)),
            "Clients sending extra fields may be rejected.",
            "Keep additionalProperties permissive on requests.",
            vec!["schema".into()],
        ));
    }
}

fn compare_any_schema(
    ctx: &SchemaCompareCtx<'_>,
    path: &str,
    old: &AnySchema,
    new: &AnySchema,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if old.typ != new.typ {
        push(make_change(
            Severity::Breaking,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "Schema type changed",
            "The schema data type changed.",
            old.typ.clone(),
            new.typ.clone(),
            "Clients expecting the old type may fail parsing.",
            "Avoid changing types; add new fields instead.",
            vec!["schema".into()],
        ));
    }

    compare_optional_field(path, "pattern", &old.pattern, &new.pattern, request, push);
    compare_format(path, old.format.clone(), new.format.clone(), request, push);
    compare_length(
        path,
        old.min_length,
        new.min_length,
        old.max_length,
        new.max_length,
        request,
        push,
    );
    compare_numeric_constraints(
        path,
        old.minimum,
        new.minimum,
        old.maximum,
        new.maximum,
        old.exclusive_minimum.unwrap_or(false),
        new.exclusive_minimum.unwrap_or(false),
        old.exclusive_maximum.unwrap_or(false),
        new.exclusive_maximum.unwrap_or(false),
        old.multiple_of,
        new.multiple_of,
        request,
        push,
    );
    compare_enum_sets(
        path,
        old.enumeration.iter().map(|v| v.to_string()).collect(),
        new.enumeration.iter().map(|v| v.to_string()).collect(),
        request,
        push,
    );

    let has_object_keywords = |schema: &AnySchema| {
        !schema.properties.is_empty()
            || !schema.required.is_empty()
            || schema.additional_properties.is_some()
            || schema.min_properties.is_some()
            || schema.max_properties.is_some()
    };
    if has_object_keywords(old) || has_object_keywords(new) {
        let old_obj = ObjectType {
            properties: old.properties.clone(),
            required: old.required.clone(),
            additional_properties: old.additional_properties.clone(),
            min_properties: old.min_properties,
            max_properties: old.max_properties,
        };
        let new_obj = ObjectType {
            properties: new.properties.clone(),
            required: new.required.clone(),
            additional_properties: new.additional_properties.clone(),
            min_properties: new.min_properties,
            max_properties: new.max_properties,
        };
        compare_object_type(ctx, path, &old_obj, &new_obj, request, push);
    }

    let has_array_keywords = |schema: &AnySchema| {
        schema.items.is_some()
            || schema.min_items.is_some()
            || schema.max_items.is_some()
            || schema.unique_items.is_some()
    };
    if has_array_keywords(old) || has_array_keywords(new) {
        let old_arr = ArrayType {
            items: old.items.clone(),
            min_items: old.min_items,
            max_items: old.max_items,
            unique_items: old.unique_items.unwrap_or(false),
        };
        let new_arr = ArrayType {
            items: new.items.clone(),
            min_items: new.min_items,
            max_items: new.max_items,
            unique_items: new.unique_items.unwrap_or(false),
        };
        compare_array_type(ctx, path, &old_arr, &new_arr, request, push);
    }

    if !old.one_of.is_empty() || !new.one_of.is_empty() {
        compare_composition(ctx, path, "oneOf", &old.one_of, &new.one_of, request, push);
    }
    if !old.all_of.is_empty() || !new.all_of.is_empty() {
        compare_composition(ctx, path, "allOf", &old.all_of, &new.all_of, request, push);
    }
    if !old.any_of.is_empty() || !new.any_of.is_empty() {
        compare_composition(ctx, path, "anyOf", &old.any_of, &new.any_of, request, push);
    }

    if let (Some(old_not), Some(new_not)) = (&old.not, &new.not) {
        ctx.compare_nodes(
            &format!("{path}.not"),
            Some(old_not.as_ref().into()),
            Some(new_not.as_ref().into()),
            request,
            push,
        );
    } else if old.not.is_some() != new.not.is_some() {
        push(make_change(
            Severity::LikelyBreaking,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "not schema changed",
            "Schema negation (not) changed.",
            old.not.as_ref().map(|n| Node::from(n.as_ref()).label()),
            new.not.as_ref().map(|n| Node::from(n.as_ref()).label()),
            "Validation rules may reject previously accepted values.",
            "Review negated schema changes carefully.",
            vec!["schema".into(), "not".into()],
        ));
    }
}

/// `schema` as the only branch of a composition, to compare it with `items`. Moving a schema to
/// one of several `allOf` branches can leave it the same as a whole, so that is not compared.
fn single_branch(
    schema: &Schema,
    keyword: &str,
    items: &[ReferenceOr<Schema>],
) -> Option<ReferenceOr<Schema>> {
    let combines = match &schema.schema_kind {
        SchemaKind::Any(any) => {
            !(any.one_of.is_empty() && any.all_of.is_empty() && any.any_of.is_empty())
        }
        _ => false,
    };
    if combines || (keyword == "allOf" && items.len() != 1) {
        return None;
    }
    // Flags such as `nullable` are compared for the schema as a whole.
    let schema_data = SchemaData {
        extensions: schema.schema_data.extensions.clone(),
        ..SchemaData::default()
    };
    Some(ReferenceOr::Item(Schema {
        schema_data,
        schema_kind: schema.schema_kind.clone(),
    }))
}

/// The keyword and branches of a schema that only combines others.
fn composition(kind: &SchemaKind) -> Option<(&'static str, &[ReferenceOr<Schema>])> {
    match kind {
        SchemaKind::OneOf { one_of } => Some(("oneOf", one_of)),
        SchemaKind::AllOf { all_of } => Some(("allOf", all_of)),
        SchemaKind::AnyOf { any_of } => Some(("anyOf", any_of)),
        _ => None,
    }
}

fn compare_composition(
    ctx: &SchemaCompareCtx<'_>,
    path: &str,
    keyword: &str,
    old_items: &[ReferenceOr<Schema>],
    new_items: &[ReferenceOr<Schema>],
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    let comp_path = format!("{path}.{keyword}");

    // Pair identical branches first, so inserting or removing one does not make every later
    // branch look changed.
    let mut unmatched_new: Vec<_> = new_items.iter().collect();
    let mut pairs = Vec::new();
    let mut unmatched_old = Vec::new();
    for (index, item) in old_items.iter().enumerate() {
        match unmatched_new
            .iter()
            .position(|candidate| *candidate == item)
        {
            Some(position) => pairs.push((index, item, unmatched_new.remove(position))),
            None => unmatched_old.push((index, item)),
        }
    }
    pairs.extend(
        unmatched_old
            .into_iter()
            .zip(unmatched_new)
            .map(|((index, old), new)| (index, old, new)),
    );

    if old_items.len() != new_items.len() {
        let title = format!("{keyword} branch count changed");
        let reason = format!("Number of {keyword} branches changed.");
        // Each `allOf` branch narrows what is valid; each `oneOf`/`anyOf` branch widens it.
        let fewer = new_items.len() < old_items.len();
        let severity = match (keyword == "allOf", request, fewer) {
            (true, false, true) | (false, true, true) => Severity::Breaking,
            (true, true, false) | (false, false, false) => Severity::LikelyBreaking,
            (false, true, false) => Severity::Safe,
            _ => Severity::Warning,
        };
        push(make_change(
            severity,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            &comp_path,
            &title,
            &reason,
            Some(old_items.len().to_string()),
            Some(new_items.len().to_string()),
            "Composition changes may alter accepted payloads.",
            "Review polymorphic schema changes with consumers.",
            vec!["schema".into(), keyword.to_lowercase()],
        ));
    }

    for (index, old_item, new_item) in pairs {
        ctx.compare_nodes(
            &format!("{comp_path}[{index}]"),
            Some(old_item.into()),
            Some(new_item.into()),
            request,
            push,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn compare_numeric_constraints(
    path: &str,
    old_min: Option<f64>,
    new_min: Option<f64>,
    old_max: Option<f64>,
    new_max: Option<f64>,
    old_excl_min: bool,
    new_excl_min: bool,
    old_excl_max: bool,
    new_excl_max: bool,
    old_multiple: Option<f64>,
    new_multiple: Option<f64>,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    compare_bound(
        path,
        "minimum",
        old_min,
        new_min,
        Bound::Lower,
        request,
        push,
    );
    compare_bound(
        path,
        "maximum",
        old_max,
        new_max,
        Bound::Upper,
        request,
        push,
    );
    if old_excl_min != new_excl_min {
        push(make_change(
            Severity::Warning,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "exclusiveMinimum changed",
            "Numeric exclusiveMinimum constraint changed.",
            Some(old_excl_min.to_string()),
            Some(new_excl_min.to_string()),
            "Boundary validation behavior may change.",
            "Document numeric constraint changes.",
            vec!["schema".into()],
        ));
    }
    if old_excl_max != new_excl_max {
        push(make_change(
            Severity::Warning,
            ChangeCategory::Schema,
            ChangeKind::Modified,
            path,
            "exclusiveMaximum changed",
            "Numeric exclusiveMaximum constraint changed.",
            Some(old_excl_max.to_string()),
            Some(new_excl_max.to_string()),
            "Boundary validation behavior may change.",
            "Document numeric constraint changes.",
            vec!["schema".into()],
        ));
    }
    compare_optional_field(
        path,
        "multipleOf",
        &old_multiple,
        &new_multiple,
        request,
        push,
    );
}

fn compare_enum_values<T: std::fmt::Display>(
    path: &str,
    old: &[Option<T>],
    new: &[Option<T>],
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    let labels = |values: &[Option<T>]| {
        values
            .iter()
            .map(|v| v.as_ref().map_or("null".into(), |x| x.to_string()))
            .collect()
    };
    compare_enum_sets(path, labels(old), labels(new), request, push);
}

/// An empty set means the value is not restricted at all.
fn compare_enum_sets(
    path: &str,
    old: BTreeSet<String>,
    new: BTreeSet<String>,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if old == new {
        return;
    }
    let narrowed = !new.is_empty() && (old.is_empty() || !old.is_subset(&new));
    let widened = !old.is_empty() && (new.is_empty() || !new.is_subset(&old));
    let (severity, impact) = if request && narrowed {
        (
            Severity::Breaking,
            "Clients sending values that are no longer allowed will be rejected.",
        )
    } else if !request && widened {
        (
            Severity::LikelyBreaking,
            "Clients may receive values they do not know how to handle.",
        )
    } else {
        (Severity::Safe, "Existing clients are unaffected.")
    };
    let label = |values: BTreeSet<String>| {
        (!values.is_empty()).then(|| values.into_iter().collect::<Vec<_>>().join(", "))
    };
    push(make_change(
        severity,
        ChangeCategory::Schema,
        ChangeKind::Modified,
        path,
        "Enum values changed",
        "Allowed enum values changed.",
        label(old),
        label(new),
        impact,
        "Keep accepting old values in requests; announce new values in responses.",
        vec!["schema".into(), "enum".into()],
    ));
}

fn format_name<T: serde::Serialize>(format: &VariantOrUnknownOrEmpty<T>) -> Option<String> {
    let value = serde_json::to_value(format).ok()?;
    value.as_str().map(String::from)
}

fn compare_format(
    path: &str,
    old: Option<String>,
    new: Option<String>,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if old == new {
        return;
    }
    // Numeric formats are ordered by the range they can hold.
    let width = |format: &Option<String>| match format.as_deref() {
        Some("int32" | "float") => Some(32),
        Some("int64" | "double") => Some(64),
        _ => None,
    };
    let severity = match (width(&old), width(&new)) {
        (Some(old), Some(new)) if new < old && request => Severity::Breaking,
        (Some(old), Some(new)) if new > old && !request => Severity::LikelyBreaking,
        (Some(old), Some(new)) if new != old => Severity::Safe,
        _ => constraint_severity(request, new.is_none()),
    };
    push_constraint_change(path, "format", old, new, severity, push);
}

fn compare_length(
    path: &str,
    old_min: Option<usize>,
    new_min: Option<usize>,
    old_max: Option<usize>,
    new_max: Option<usize>,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    compare_bound(
        path,
        "minLength",
        old_min,
        new_min,
        Bound::Lower,
        request,
        push,
    );
    compare_bound(
        path,
        "maxLength",
        old_max,
        new_max,
        Bound::Upper,
        request,
        push,
    );
}

pub(crate) fn compare_bound<T: std::fmt::Display + PartialOrd>(
    path: &str,
    field: &str,
    old: Option<T>,
    new: Option<T>,
    bound: Bound,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if old == new {
        return;
    }
    let relaxed = match (&old, &new, bound) {
        (_, None, _) => true,
        (None, _, _) => false,
        (Some(old), Some(new), Bound::Lower) => new < old,
        (Some(old), Some(new), Bound::Upper) => new > old,
    };
    push_constraint_change(
        path,
        field,
        old.map(|v| v.to_string()),
        new.map(|v| v.to_string()),
        constraint_severity(request, relaxed),
        push,
    );
}

fn compare_optional_field<T: std::fmt::Display + PartialEq>(
    path: &str,
    field: &str,
    old: &Option<T>,
    new: &Option<T>,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if old == new {
        return;
    }
    push_constraint_change(
        path,
        field,
        old.as_ref().map(|v| v.to_string()),
        new.as_ref().map(|v| v.to_string()),
        constraint_severity(request, new.is_none()),
        push,
    );
}

pub(crate) fn constraint_severity(request: bool, relaxed: bool) -> Severity {
    match (request, relaxed) {
        (true, true) => Severity::Safe,
        (true, false) => Severity::LikelyBreaking,
        (false, _) => Severity::Warning,
    }
}

pub(crate) fn push_constraint_change(
    path: &str,
    field: &str,
    old: Option<String>,
    new: Option<String>,
    severity: Severity,
    push: &mut dyn FnMut(Change),
) {
    push(make_change(
        severity,
        ChangeCategory::Schema,
        ChangeKind::Modified,
        &format!("{path}.{field}"),
        &format!("{field} changed"),
        &format!("Schema {field} constraint changed."),
        old,
        new,
        if severity == Severity::Safe {
            "Existing clients are unaffected."
        } else {
            "Constraint changes may affect validation."
        },
        "Review schema constraint tightening.",
        vec!["schema".into()],
    ));
}

/// Views a typed schema through the catch-all representation, which has every keyword.
fn as_any_schema(kind: &SchemaKind) -> AnySchema {
    match kind {
        SchemaKind::Any(any) => any.clone(),
        other => serde_json::to_value(other)
            .and_then(serde_json::from_value)
            .unwrap_or_default(),
    }
}

pub fn schema_type_label(schema: &Schema) -> String {
    match keywords::types(schema) {
        Some(types) => types.into_iter().collect::<Vec<_>>().join(" | "),
        None => schema_kind_label(&schema.schema_kind),
    }
}

fn schema_kind_label(kind: &SchemaKind) -> String {
    match kind {
        SchemaKind::Type(ty) => type_name(ty).into(),
        SchemaKind::Any(any) => any.typ.clone().unwrap_or_else(|| "any".into()),
        SchemaKind::OneOf { .. } => "oneOf".into(),
        SchemaKind::AllOf { .. } => "allOf".into(),
        SchemaKind::AnyOf { .. } => "anyOf".into(),
        SchemaKind::Not { .. } => "not".into(),
    }
}

fn type_name(ty: &Type) -> &'static str {
    match ty {
        Type::String(_) => "string",
        Type::Number(_) => "number",
        Type::Integer(_) => "integer",
        Type::Boolean(_) => "boolean",
        Type::Array(_) => "array",
        Type::Object(_) => "object",
    }
}
