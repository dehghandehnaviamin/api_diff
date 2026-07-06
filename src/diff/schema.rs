use crate::diff::{
    change::make_change,
    resolve::SpecRefs,
    types::{Change, ChangeCategory, ChangeKind, Severity},
};
use openapiv3::{
    AnySchema, ArrayType, BooleanType, IntegerType, NumberType, ObjectType, ReferenceOr, Schema,
    SchemaKind, StringType, Type,
};
use std::collections::BTreeSet;

pub struct SchemaCompareCtx<'a> {
    pub old_refs: &'a SpecRefs<'a>,
    pub new_refs: &'a SpecRefs<'a>,
}

impl<'a> SchemaCompareCtx<'a> {
    pub fn compare_schema_refs(
        &self,
        path: &str,
        old: Option<&ReferenceOr<Schema>>,
        new: Option<&ReferenceOr<Schema>>,
        request: bool,
        push: &mut dyn FnMut(Change),
    ) {
        match (old, new) {
            (None, None) => {}
            (Some(_), None) | (None, Some(_)) => {
                push(make_change(
                    Severity::LikelyBreaking,
                    ChangeCategory::Schema,
                    ChangeKind::Modified,
                    path,
                    "Schema presence changed",
                    "Schema was added or removed at this location.",
                    old.map(schema_ref_label),
                    new.map(schema_ref_label),
                    "Structural changes may break clients.",
                    "Review schema changes carefully.",
                    vec!["schema".into()],
                ));
            }
            (Some(old_ref), Some(new_ref)) => {
                if let (ReferenceOr::Item(old_s), ReferenceOr::Item(new_s)) = (old_ref, new_ref) {
                    self.compare_schemas_deep(path, old_s, new_s, request, push);
                    return;
                }
                if same_reference(old_ref, new_ref) {
                    return;
                }

                let mut visiting = BTreeSet::new();
                let old_schema = match old_ref {
                    ReferenceOr::Item(schema) => Some(schema),
                    ReferenceOr::Reference { .. } => {
                        self.old_refs.schema_from_ref(old_ref, &mut visiting)
                    }
                };
                let mut visiting_new = BTreeSet::new();
                let new_schema = match new_ref {
                    ReferenceOr::Item(schema) => Some(schema),
                    ReferenceOr::Reference { .. } => {
                        self.new_refs.schema_from_ref(new_ref, &mut visiting_new)
                    }
                };

                match (old_schema, new_schema) {
                    (Some(old_s), Some(new_s)) => {
                        self.compare_schemas_deep(path, old_s, new_s, request, push);
                    }
                    _ => {
                        if reference_string(old_ref) != reference_string(new_ref) {
                            push(make_change(
                                Severity::Warning,
                                ChangeCategory::Schema,
                                ChangeKind::Modified,
                                path,
                                "Schema reference changed",
                                "The $ref target changed.",
                                reference_string(old_ref),
                                reference_string(new_ref),
                                "May indicate incompatible model swap.",
                                "Verify referenced schema compatibility.",
                                vec!["schema".into(), "reference".into()],
                            ));
                        }
                    }
                }
            }
        }
    }

    pub fn compare_box_schema_refs(
        &self,
        path: &str,
        old: Option<&ReferenceOr<Box<Schema>>>,
        new: Option<&ReferenceOr<Box<Schema>>>,
        request: bool,
        push: &mut dyn FnMut(Change),
    ) {
        let old_unboxed = old.map(|r| match r {
            ReferenceOr::Reference { reference } => ReferenceOr::Reference {
                reference: reference.clone(),
            },
            ReferenceOr::Item(s) => ReferenceOr::Item(s.as_ref().clone()),
        });
        let new_unboxed = new.map(|r| match r {
            ReferenceOr::Reference { reference } => ReferenceOr::Reference {
                reference: reference.clone(),
            },
            ReferenceOr::Item(s) => ReferenceOr::Item(s.as_ref().clone()),
        });
        self.compare_schema_refs(
            path,
            old_unboxed.as_ref(),
            new_unboxed.as_ref(),
            request,
            push,
        );
    }

    pub fn compare_schemas_deep(
        &self,
        path: &str,
        old: &Schema,
        new: &Schema,
        request: bool,
        push: &mut dyn FnMut(Change),
    ) {
        compare_schema_metadata(path, old, new, request, push);

        match (&old.schema_kind, &new.schema_kind) {
            (SchemaKind::Type(old_ty), SchemaKind::Type(new_ty)) => {
                compare_types(self, path, old_ty, new_ty, request, push);
            }
            (SchemaKind::OneOf { one_of: old_items }, SchemaKind::OneOf { one_of: new_items }) => {
                compare_composition(self, path, "oneOf", old_items, new_items, request, push);
            }
            (SchemaKind::AllOf { all_of: old_items }, SchemaKind::AllOf { all_of: new_items }) => {
                compare_composition(self, path, "allOf", old_items, new_items, request, push);
            }
            (SchemaKind::AnyOf { any_of: old_items }, SchemaKind::AnyOf { any_of: new_items }) => {
                compare_composition(self, path, "anyOf", old_items, new_items, request, push);
            }
            (SchemaKind::Not { not: old_not }, SchemaKind::Not { not: new_not }) => {
                self.compare_schema_refs(
                    &format!("{path}.not"),
                    Some(old_not.as_ref()),
                    Some(new_not.as_ref()),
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
            _ => {}
        }
    }
}

fn compare_schema_metadata(
    path: &str,
    old: &Schema,
    new: &Schema,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if old.schema_data.nullable != new.schema_data.nullable {
        let became_stricter = request && !new.schema_data.nullable;
        push(make_change(
            if became_stricter {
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
            if became_stricter {
                "Null values previously accepted may now be rejected."
            } else {
                "Relaxing nullability improves compatibility."
            },
            "Avoid tightening nullability on requests.",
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
            Some(type_name(old)),
            Some(type_name(new)),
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
    if old.format != new.format {
        compare_field_change(
            path,
            "format",
            Some(format!("{:?}", old.format)),
            Some(format!("{:?}", new.format)),
            request,
            push,
        );
    }
    compare_optional_field(path, "pattern", &old.pattern, &new.pattern, request, push);
    compare_optional_field(path, "minLength", &old.min_length, &new.min_length, request, push);
    compare_optional_field(path, "maxLength", &old.max_length, &new.max_length, request, push);
    compare_enum_values(path, &old.enumeration, &new.enumeration, request, push);
}

fn compare_number_type(
    path: &str,
    old: &NumberType,
    new: &NumberType,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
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
    ctx.compare_box_schema_refs(
        &format!("{path}.items"),
        old.items.as_ref(),
        new.items.as_ref(),
        request,
        push,
    );
    compare_optional_field(path, "minItems", &old.min_items, &new.min_items, request, push);
    compare_optional_field(path, "maxItems", &old.max_items, &new.max_items, request, push);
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

    for removed in old_props.difference(&new_props) {
        let severity = if request {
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
            if request {
                "Servers ignoring unknown fields remain compatible."
            } else {
                "Clients expecting this property may fail deserialization."
            },
            "Deprecate before removing.",
            vec!["schema".into(), "property".into(), "removed".into()],
        ));
    }

    for added in new_props.difference(&old_props) {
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
        ctx.compare_box_schema_refs(
            &format!("{path}.{prop}"),
            old.properties.get(prop),
            new.properties.get(prop),
            request,
            push,
        );
    }

    for newly_required in new_required.difference(&old_required) {
        if new_props.contains(newly_required.as_str()) {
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
        if old_props.contains(newly_optional.as_str()) {
            push(make_change(
                Severity::Safe,
                ChangeCategory::Schema,
                ChangeKind::Modified,
                &format!("{path}.{newly_optional}"),
                "Property became optional",
                "A property is no longer required.",
                Some("required".into()),
                Some("optional".into()),
                "Relaxing requirements improves compatibility.",
                "No action required.",
                vec!["schema".into(), "required".into()],
            ));
        }
    }

    compare_optional_field(
        path,
        "minProperties",
        &old.min_properties,
        &new.min_properties,
        request,
        push,
    );
    compare_optional_field(
        path,
        "maxProperties",
        &old.max_properties,
        &new.max_properties,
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
            "The schema type declaration changed (OpenAPI 3.1 dialect).",
            old.typ.clone(),
            new.typ.clone(),
            "Clients expecting the old type may fail parsing.",
            "Avoid changing types; use additive schema changes.",
            vec!["schema".into(), "openapi31".into()],
        ));
    }

    compare_optional_field(path, "pattern", &old.pattern, &new.pattern, request, push);
    compare_optional_field(path, "format", &old.format, &new.format, request, push);
    compare_optional_field(path, "minLength", &old.min_length, &new.min_length, request, push);
    compare_optional_field(path, "maxLength", &old.max_length, &new.max_length, request, push);
    compare_optional_field(path, "minItems", &old.min_items, &new.min_items, request, push);
    compare_optional_field(path, "maxItems", &old.max_items, &new.max_items, request, push);

    if !old.enumeration.is_empty() || !new.enumeration.is_empty() {
        let old_vals: Vec<String> = old.enumeration.iter().map(|v| v.to_string()).collect();
        let new_vals: Vec<String> = new.enumeration.iter().map(|v| v.to_string()).collect();
        if old_vals != new_vals {
            push(make_change(
                if request {
                    Severity::LikelyBreaking
                } else {
                    Severity::Breaking
                },
                ChangeCategory::Schema,
                ChangeKind::Modified,
                path,
                "Enum values changed",
                "Allowed enum values changed.",
                Some(old_vals.join(", ")),
                Some(new_vals.join(", ")),
                "Clients or servers may reject previously valid values.",
                "Prefer adding enum values over removing them.",
                vec!["schema".into(), "enum".into()],
            ));
        }
    }

    if !old.properties.is_empty() || !new.properties.is_empty() {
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

    if old.items.is_some() || new.items.is_some() {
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
        ctx.compare_schema_refs(
            &format!("{path}.not"),
            Some(old_not.as_ref()),
            Some(new_not.as_ref()),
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
            old.not.as_ref().map(|n| schema_ref_label(n.as_ref())),
            new.not.as_ref().map(|n| schema_ref_label(n.as_ref())),
            "Validation rules may reject previously accepted values.",
            "Review negated schema changes carefully.",
            vec!["schema".into(), "not".into()],
        ));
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

    if old_items.len() != new_items.len() {
        let title = format!("{keyword} branch count changed");
        let reason = format!("Number of {keyword} branches changed.");
        push(make_change(
            if old_items.len() > new_items.len() && !request {
                Severity::Breaking
            } else if new_items.len() > old_items.len() && request {
                Severity::LikelyBreaking
            } else {
                Severity::Warning
            },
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

    for (index, (old_item, new_item)) in old_items.iter().zip(new_items.iter()).enumerate() {
        ctx.compare_schema_refs(
            &format!("{comp_path}[{index}]"),
            Some(old_item),
            Some(new_item),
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
    compare_optional_field(path, "minimum", &old_min, &new_min, request, push);
    compare_optional_field(path, "maximum", &old_max, &new_max, request, push);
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
    compare_optional_field(path, "multipleOf", &old_multiple, &new_multiple, request, push);
}

fn compare_enum_values<T: std::fmt::Display + PartialEq>(
    path: &str,
    old: &[Option<T>],
    new: &[Option<T>],
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    if old.is_empty() && new.is_empty() {
        return;
    }
    let old_set: BTreeSet<String> = old
        .iter()
        .map(|v| v.as_ref().map_or("null".into(), |x| x.to_string()))
        .collect();
    let new_set: BTreeSet<String> = new
        .iter()
        .map(|v| v.as_ref().map_or("null".into(), |x| x.to_string()))
        .collect();
    if old_set == new_set {
        return;
    }
    let removed: Vec<_> = old_set.difference(&new_set).cloned().collect();
    let added: Vec<_> = new_set.difference(&old_set).cloned().collect();
    let severity = if !removed.is_empty() && !request {
        Severity::Breaking
    } else if !added.is_empty() && request {
        Severity::LikelyBreaking
    } else {
        Severity::Warning
    };
    push(make_change(
        severity,
        ChangeCategory::Schema,
        ChangeKind::Modified,
        path,
        "Enum values changed",
        "Allowed enum values changed.",
        Some(old_set.iter().cloned().collect::<Vec<_>>().join(", ")),
        Some(new_set.iter().cloned().collect::<Vec<_>>().join(", ")),
        if !removed.is_empty() {
            "Removed enum values may break existing clients."
        } else {
            "Enum constraint changes may affect validation."
        },
        "Prefer adding enum values over removing them.",
        vec!["schema".into(), "enum".into()],
    ));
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
    compare_field_change(
        path,
        field,
        old.as_ref().map(|v| v.to_string()),
        new.as_ref().map(|v| v.to_string()),
        request,
        push,
    );
}

fn compare_field_change(
    path: &str,
    field: &str,
    old: Option<String>,
    new: Option<String>,
    request: bool,
    push: &mut dyn FnMut(Change),
) {
    let field_path = format!("{path}.{field}");
    let title = format!("{field} changed");
    let reason = format!("Schema {field} constraint changed.");
    push(make_change(
        if request {
            Severity::LikelyBreaking
        } else {
            Severity::Warning
        },
        ChangeCategory::Schema,
        ChangeKind::Modified,
        &field_path,
        &title,
        &reason,
        old,
        new,
        "Constraint changes may affect validation.",
        "Review schema constraint tightening.",
        vec!["schema".into()],
    ));
}

fn same_reference(old: &ReferenceOr<Schema>, new: &ReferenceOr<Schema>) -> bool {
    match (old, new) {
        (
            ReferenceOr::Reference {
                reference: old_ref,
            },
            ReferenceOr::Reference {
                reference: new_ref,
            },
        ) => old_ref == new_ref,
        _ => false,
    }
}

fn reference_string(schema_ref: &ReferenceOr<Schema>) -> Option<String> {
    match schema_ref {
        ReferenceOr::Reference { reference } => Some(reference.clone()),
        ReferenceOr::Item(schema) => Some(schema_summary(schema)),
    }
}

fn schema_ref_label(schema: &ReferenceOr<Schema>) -> String {
    reference_string(schema).unwrap_or_else(|| "schema".into())
}

pub fn schema_type_label(schema: &Schema) -> String {
    schema_summary(schema)
}

fn schema_summary(schema: &Schema) -> String {
    schema_kind_label(&schema.schema_kind)
}

fn schema_kind_label(kind: &SchemaKind) -> String {
    match kind {
        SchemaKind::Type(ty) => type_name(ty),
        SchemaKind::Any(any) => any.typ.clone().unwrap_or_else(|| "any".into()),
        SchemaKind::OneOf { .. } => "oneOf".into(),
        SchemaKind::AllOf { .. } => "allOf".into(),
        SchemaKind::AnyOf { .. } => "anyOf".into(),
        SchemaKind::Not { .. } => "not".into(),
    }
}

fn type_name(ty: &Type) -> String {
    match ty {
        Type::String(_) => "string".into(),
        Type::Number(_) => "number".into(),
        Type::Integer(_) => "integer".into(),
        Type::Boolean(_) => "boolean".into(),
        Type::Array(_) => "array".into(),
        Type::Object(_) => "object".into(),
    }
}
