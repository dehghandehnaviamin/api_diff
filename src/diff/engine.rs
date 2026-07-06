use crate::diff::{
    change::make_change,
    resolve::SpecRefs,
    schema::{SchemaCompareCtx, schema_type_label},
    ApiMetadata, Change, ChangeCategory, ChangeKind, DiffReport, DiffStatistics, Severity,
};
use crate::parser::ParsedSpec;
use crate::utils::normalize_path;
use indexmap::IndexMap;
use openapiv3::{
    Components, OpenAPI, Operation, Parameter, ParameterSchemaOrContent, PathItem, ReferenceOr,
};
use std::collections::{BTreeMap, BTreeSet};

fn components(spec: &OpenAPI) -> Option<&Components> {
    spec.components.as_ref()
}

fn resolve_path_item(item: &ReferenceOr<PathItem>) -> Option<&PathItem> {
    match item {
        ReferenceOr::Item(path_item) => Some(path_item),
        ReferenceOr::Reference { .. } => None,
    }
}

fn path_operations(path_item: &PathItem) -> Vec<(&'static str, &Operation)> {
    let mut ops = Vec::new();
    if let Some(op) = &path_item.get {
        ops.push(("GET", op));
    }
    if let Some(op) = &path_item.post {
        ops.push(("POST", op));
    }
    if let Some(op) = &path_item.put {
        ops.push(("PUT", op));
    }
    if let Some(op) = &path_item.patch {
        ops.push(("PATCH", op));
    }
    if let Some(op) = &path_item.delete {
        ops.push(("DELETE", op));
    }
    if let Some(op) = &path_item.options {
        ops.push(("OPTIONS", op));
    }
    if let Some(op) = &path_item.head {
        ops.push(("HEAD", op));
    }
    if let Some(op) = &path_item.trace {
        ops.push(("TRACE", op));
    }
    ops
}

fn parameter_location(parameter: &Parameter) -> &'static str {
    match parameter {
        Parameter::Query { .. } => "query",
        Parameter::Header { .. } => "header",
        Parameter::Path { .. } => "path",
        Parameter::Cookie { .. } => "cookie",
    }
}

pub fn compare(old: &ParsedSpec, new: &ParsedSpec) -> crate::errors::Result<DiffReport> {
    let mut changes = Vec::new();
    let mut counter = 0usize;

    let mut push = |change: Change| {
        counter += 1;
        changes.push(change);
    };

    let old_refs = SpecRefs::new(&old.spec);
    let new_refs = SpecRefs::new(&new.spec);
    let schema_ctx = SchemaCompareCtx {
        old_refs: &old_refs,
        new_refs: &new_refs,
    };

    compare_info(old, new, &mut push);
    compare_servers(old, new, &mut push);
    compare_tags(old, new, &mut push);
    compare_security_schemes(old, new, &mut push);
    compare_paths(old, new, &schema_ctx, &old_refs, &new_refs, &mut push);
    compare_schemas(old, new, &schema_ctx, &mut push);

    let report = build_report(old, new, changes);
    let _ = counter; // used for future id generation expansion
    Ok(report)
}

fn build_report(old: &ParsedSpec, new: &ParsedSpec, changes: Vec<Change>) -> DiffReport {
    let compatibility = crate::compatibility::score::compute(&changes);
    let version_recommendation = crate::compatibility::semver::recommend(&changes, &compatibility);
    let statistics = compute_statistics(&changes);

    DiffReport {
        old_api: metadata_from_spec(&old.spec, &old.raw_version),
        new_api: metadata_from_spec(&new.spec, &new.raw_version),
        generated_at: chrono::Utc::now().to_rfc3339(),
        changes,
        compatibility,
        version_recommendation,
        statistics,
    }
}

fn metadata_from_spec(spec: &OpenAPI, raw_version: &str) -> ApiMetadata {
    ApiMetadata {
        title: spec.info.title.clone(),
        version: spec.info.version.clone(),
        openapi_version: raw_version.to_string(),
    }
}

pub fn compute_statistics(changes: &[Change]) -> DiffStatistics {
    let mut by_severity = IndexMap::new();
    let mut by_category = IndexMap::new();
    let mut endpoints_added = 0;
    let mut endpoints_removed = 0;
    let mut endpoints_modified = 0;
    let mut schemas_changed = 0;
    let mut auth_changes = 0;

    for change in changes {
        *by_severity.entry(change.severity).or_insert(0) += 1;
        *by_category.entry(change.category).or_insert(0) += 1;

        match (change.category, change.kind) {
            (ChangeCategory::Endpoint, ChangeKind::Added) => endpoints_added += 1,
            (ChangeCategory::Endpoint, ChangeKind::Removed) => endpoints_removed += 1,
            (ChangeCategory::Endpoint, ChangeKind::Modified | ChangeKind::Deprecated) => {
                endpoints_modified += 1
            }
            (ChangeCategory::Schema, _) => schemas_changed += 1,
            (ChangeCategory::Authentication | ChangeCategory::SecurityScheme, _) => {
                auth_changes += 1
            }
            _ => {}
        }
    }

    DiffStatistics {
        total_changes: changes.len(),
        endpoints_added,
        endpoints_removed,
        endpoints_modified,
        schemas_changed,
        auth_changes,
        by_severity,
        by_category,
    }
}

fn compare_info(old: &ParsedSpec, new: &ParsedSpec, push: &mut dyn FnMut(Change)) {
    if old.spec.info.title != new.spec.info.title {
        push(make_change(
            Severity::Information,
            ChangeCategory::Other,
            ChangeKind::Modified,
            "info.title",
            "API title changed",
            "The API title was updated.",
            Some(old.spec.info.title.clone()),
            Some(new.spec.info.title.clone()),
            "Documentation and client generators may show a different title.",
            "Ensure release notes mention branding changes.",
            vec!["info".into()],
        ));
    }

    if old.spec.info.version != new.spec.info.version {
        push(make_change(
            Severity::Information,
            ChangeCategory::Other,
            ChangeKind::Modified,
            "info.version",
            "API version metadata changed",
            "The declared API version in info.version was updated.",
            Some(old.spec.info.version.clone()),
            Some(new.spec.info.version.clone()),
            "This is metadata only and does not imply semantic versioning by itself.",
            "Align package versioning with your release process.",
            vec!["info".into()],
        ));
    }
}

fn compare_servers(old: &ParsedSpec, new: &ParsedSpec, push: &mut dyn FnMut(Change)) {
    let old_urls: BTreeSet<_> = old.spec.servers.iter().map(|s| s.url.clone()).collect();
    let new_urls: BTreeSet<_> = new.spec.servers.iter().map(|s| s.url.clone()).collect();

    for removed in old_urls.difference(&new_urls) {
        push(make_change(
            Severity::LikelyBreaking,
            ChangeCategory::Server,
            ChangeKind::Removed,
            "servers",
            "Server URL removed",
            "A server URL was removed from the specification.",
            Some(removed.clone()),
            None,
            "Clients configured to use this base URL may fail.",
            "Deprecate server URLs before removal and document migration paths.",
            vec!["server".into(), "removed".into()],
        ));
    }

    for added in new_urls.difference(&old_urls) {
        push(make_change(
            Severity::Safe,
            ChangeCategory::Server,
            ChangeKind::Added,
            "servers",
            "Server URL added",
            "A new server URL was added.",
            None,
            Some(added.clone()),
            "Existing clients are unaffected; new environments may be targeted.",
            "Document the new server for consumers.",
            vec!["server".into(), "added".into()],
        ));
    }
}

fn compare_tags(old: &ParsedSpec, new: &ParsedSpec, push: &mut dyn FnMut(Change)) {
    let old_tags: BTreeSet<_> = old.spec.tags.iter().map(|t| t.name.clone()).collect();
    let new_tags: BTreeSet<_> = new.spec.tags.iter().map(|t| t.name.clone()).collect();

    for removed in old_tags.difference(&new_tags) {
        push(make_change(
            Severity::Information,
            ChangeCategory::Tag,
            ChangeKind::Removed,
            &format!("tags.{removed}"),
            "Tag removed",
            "A documentation tag was removed.",
            Some(removed.clone()),
            None,
            "Documentation grouping may change; runtime behavior is unaffected.",
            "Update docs and SDK generators if they rely on tags.",
            vec!["tag".into(), "removed".into()],
        ));
    }

    for added in new_tags.difference(&old_tags) {
        push(make_change(
            Severity::Information,
            ChangeCategory::Tag,
            ChangeKind::Added,
            &format!("tags.{added}"),
            "Tag added",
            "A documentation tag was added.",
            None,
            Some(added.clone()),
            "Improves documentation organization.",
            "No action required.",
            vec!["tag".into(), "added".into()],
        ));
    }
}

fn compare_security_schemes(old: &ParsedSpec, new: &ParsedSpec, push: &mut dyn FnMut(Change)) {
    let (Some(old_components), Some(new_components)) =
        (components(&old.spec), components(&new.spec))
    else {
        return;
    };

    let old_keys: BTreeSet<_> = old_components.security_schemes.keys().cloned().collect();
    let new_keys: BTreeSet<_> = new_components.security_schemes.keys().cloned().collect();

    for removed in old_keys.difference(&new_keys) {
        push(make_change(
            Severity::Breaking,
            ChangeCategory::SecurityScheme,
            ChangeKind::Removed,
            &format!("components.securitySchemes.{removed}"),
            "Security scheme removed",
            "An authentication scheme was removed.",
            Some(removed.clone()),
            None,
            "Clients using this auth method will fail.",
            "Deprecate auth schemes and provide migration guidance.",
            vec!["authentication".into(), "removed".into()],
        ));
    }

    for added in new_keys.difference(&old_keys) {
        push(make_change(
            Severity::Safe,
            ChangeCategory::SecurityScheme,
            ChangeKind::Added,
            &format!("components.securitySchemes.{added}"),
            "Security scheme added",
            "A new authentication scheme was added.",
            None,
            Some(added.clone()),
            "Backward compatible if optional for existing endpoints.",
            "Document new auth requirements for consumers.",
            vec!["authentication".into(), "added".into()],
        ));
    }

    for key in old_keys.intersection(&new_keys) {
        let old_scheme = &old_components.security_schemes[key];
        let new_scheme = &new_components.security_schemes[key];
        if format!("{old_scheme:?}") != format!("{new_scheme:?}") {
            push(make_change(
                Severity::LikelyBreaking,
                ChangeCategory::SecurityScheme,
                ChangeKind::Modified,
                &format!("components.securitySchemes.{key}"),
                "Security scheme modified",
                "An authentication scheme definition changed.",
                Some(key.clone()),
                Some(key.clone()),
                "Clients may fail authentication depending on the change.",
                "Treat auth changes as breaking unless strictly additive.",
                vec!["authentication".into(), "modified".into()],
            ));
        }
    }
}

fn compare_paths(
    old: &ParsedSpec,
    new: &ParsedSpec,
    schema_ctx: &SchemaCompareCtx<'_>,
    old_refs: &SpecRefs<'_>,
    new_refs: &SpecRefs<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_paths: BTreeMap<String, &PathItem> = old
        .spec
        .paths
        .paths
        .iter()
        .filter_map(|(k, v)| resolve_path_item(v).map(|item| (normalize_path(k), item)))
        .collect();
    let new_paths: BTreeMap<String, &PathItem> = new
        .spec
        .paths
        .paths
        .iter()
        .filter_map(|(k, v)| resolve_path_item(v).map(|item| (normalize_path(k), item)))
        .collect();

    let old_set: BTreeSet<_> = old_paths.keys().cloned().collect();
    let new_set: BTreeSet<_> = new_paths.keys().cloned().collect();

    for removed in old_set.difference(&new_set) {
        push(make_change(
            Severity::Breaking,
            ChangeCategory::Endpoint,
            ChangeKind::Removed,
            removed,
            "Endpoint removed",
            "An API endpoint path was removed.",
            Some(removed.clone()),
            None,
            "Clients calling this path will receive 404 errors.",
            "Deprecate endpoints before removal and communicate timelines.",
            vec!["endpoint".into(), "removed".into()],
        ));
    }

    for added in new_set.difference(&old_set) {
        push(make_change(
            Severity::Safe,
            ChangeCategory::Endpoint,
            ChangeKind::Added,
            added,
            "Endpoint added",
            "A new API endpoint path was added.",
            None,
            Some(added.clone()),
            "Backward compatible addition.",
            "Document the new endpoint for consumers.",
            vec!["endpoint".into(), "added".into()],
        ));
    }

    for path in old_set.intersection(&new_set) {
        compare_path_item(
            path,
            old_paths[path],
            new_paths[path],
            schema_ctx,
            old_refs,
            new_refs,
            push,
        );
    }
}

fn compare_path_item(
    path: &str,
    old: &PathItem,
    new: &PathItem,
    schema_ctx: &SchemaCompareCtx<'_>,
    old_refs: &SpecRefs<'_>,
    new_refs: &SpecRefs<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_ops: BTreeMap<&str, &Operation> = path_operations(old).into_iter().collect();
    let new_ops: BTreeMap<&str, &Operation> = path_operations(new).into_iter().collect();
    let methods: BTreeSet<_> = old_ops.keys().chain(new_ops.keys()).copied().collect();

    for method in methods {
        match (old_ops.get(method), new_ops.get(method)) {
            (None, None) => {}
            (Some(_), None) => {
                push(make_change(
                    Severity::Breaking,
                    ChangeCategory::Method,
                    ChangeKind::Removed,
                    &format!("{path} [{method}]"),
                    "HTTP method removed",
                    "An HTTP method was removed from an endpoint.",
                    Some(method.to_string()),
                    None,
                    "Clients using this method will fail.",
                    "Deprecate methods before removal.",
                    vec!["endpoint".into(), "method".into(), "removed".into()],
                ));
            }
            (None, Some(_)) => {
                push(make_change(
                    Severity::Safe,
                    ChangeCategory::Method,
                    ChangeKind::Added,
                    &format!("{path} [{method}]"),
                    "HTTP method added",
                    "A new HTTP method was added to an endpoint.",
                    None,
                    Some(method.to_string()),
                    "Backward compatible addition.",
                    "Document the new operation.",
                    vec!["endpoint".into(), "method".into(), "added".into()],
                ));
            }
            (Some(old_op), Some(new_op)) => {
                compare_operation(
                    path,
                    method,
                    old_op,
                    new_op,
                    schema_ctx,
                    old_refs,
                    new_refs,
                    push,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compare_operation(
    path: &str,
    method: &str,
    old: &Operation,
    new: &Operation,
    schema_ctx: &SchemaCompareCtx<'_>,
    old_refs: &SpecRefs<'_>,
    new_refs: &SpecRefs<'_>,
    push: &mut dyn FnMut(Change),
) {
    let op_path = format!("{path} [{method}]");

    if old.deprecated != new.deprecated {
        if new.deprecated {
            push(make_change(
                Severity::Warning,
                ChangeCategory::Endpoint,
                ChangeKind::Deprecated,
                &op_path,
                "Endpoint deprecated",
                "An operation was marked as deprecated.",
                Some("false".into()),
                Some("true".into()),
                "Clients should migrate away; behavior unchanged for now.",
                "Provide sunset dates and alternatives.",
                vec!["endpoint".into(), "deprecated".into()],
            ));
        } else {
            push(make_change(
                Severity::Information,
                ChangeCategory::Endpoint,
                ChangeKind::Modified,
                &op_path,
                "Deprecation removed",
                "An operation is no longer marked deprecated.",
                Some("true".into()),
                Some("false".into()),
                "Signals the endpoint remains supported.",
                "Update consumer documentation.",
                vec!["endpoint".into()],
            ));
        }
    }

    compare_parameters(
        &op_path,
        &old.parameters,
        &new.parameters,
        schema_ctx,
        old_refs,
        new_refs,
        push,
    );
    compare_request_body(
        &op_path,
        &old.request_body,
        &new.request_body,
        schema_ctx,
        old_refs,
        new_refs,
        push,
    );
    compare_responses(
        &op_path,
        &old.responses,
        &new.responses,
        schema_ctx,
        old_refs,
        new_refs,
        push,
    );
    compare_operation_security(&op_path, &old.security, &new.security, push);
}

fn compare_parameters(
    base: &str,
    old: &[ReferenceOr<Parameter>],
    new: &[ReferenceOr<Parameter>],
    schema_ctx: &SchemaCompareCtx<'_>,
    old_refs: &SpecRefs<'_>,
    new_refs: &SpecRefs<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_map = parameter_map(old, old_refs);
    let new_map = parameter_map(new, new_refs);

    let old_keys: BTreeSet<_> = old_map.keys().cloned().collect();
    let new_keys: BTreeSet<_> = new_map.keys().cloned().collect();

    for removed in old_keys.difference(&new_keys) {
        let (location, name) = split_param_key(removed);
        let severity = if old_map[removed].parameter_data_ref().required {
            Severity::Breaking
        } else {
            Severity::Warning
        };
        push(make_change(
            severity,
            ChangeCategory::Parameter,
            ChangeKind::Removed,
            &format!("{base} parameter {location}.{name}"),
            "Parameter removed",
            "A request parameter was removed.",
            Some(name.to_string()),
            None,
            "Clients sending this parameter may break if server relied on it.",
            "Deprecate parameters before removal.",
            vec!["parameter".into(), "removed".into()],
        ));
    }

    for added in new_keys.difference(&old_keys) {
        let (location, name) = split_param_key(added);
        let severity = if new_map[added].parameter_data_ref().required {
            Severity::Breaking
        } else {
            Severity::Safe
        };
        push(make_change(
            severity,
            ChangeCategory::Parameter,
            ChangeKind::Added,
            &format!("{base} parameter {location}.{name}"),
            "Parameter added",
            "A new request parameter was added.",
            None,
            Some(name.to_string()),
            if new_map[added].parameter_data_ref().required {
                "Required parameters break clients not sending them."
            } else {
                "Optional parameters are backward compatible."
            },
            "Default new parameters to optional when possible.",
            vec!["parameter".into(), "added".into()],
        ));
    }

    for key in old_keys.intersection(&new_keys) {
        let old_p = &old_map[key];
        let new_p = &new_map[key];
        let (location, name) = split_param_key(key);
        let param_path = format!("{base} parameter {location}.{name}");

        if old_p.parameter_data_ref().required != new_p.parameter_data_ref().required {
            let severity = if new_p.parameter_data_ref().required {
                Severity::Breaking
            } else {
                Severity::Safe
            };
            push(make_change(
                severity,
                ChangeCategory::Parameter,
                ChangeKind::Modified,
                &param_path,
                if new_p.parameter_data_ref().required {
                    "Parameter became required"
                } else {
                    "Parameter became optional"
                },
                "Parameter required status changed.",
                Some(old_p.parameter_data_ref().required.to_string()),
                Some(new_p.parameter_data_ref().required.to_string()),
                if new_p.parameter_data_ref().required {
                    "Clients not sending this parameter will fail validation."
                } else {
                    "Relaxing requirements improves compatibility."
                },
                "Avoid making optional parameters required without a major version.",
                vec!["parameter".into(), "request".into()],
            ));
        }

        compare_parameter_schema(
            &param_path,
            &old_p.parameter_data_ref().format,
            &new_p.parameter_data_ref().format,
            schema_ctx,
            push,
        );
    }
}

fn parameter_map(params: &[ReferenceOr<Parameter>], refs: &SpecRefs<'_>) -> BTreeMap<String, Parameter> {
    let mut map = BTreeMap::new();
    for param in params {
        let resolved = match param {
            ReferenceOr::Item(p) => Some(p),
            ReferenceOr::Reference { reference } => refs.resolve_parameter(reference),
        };
        if let Some(p) = resolved {
            let data = p.parameter_data_ref();
            let key = format!("{}:{}", parameter_location(p), data.name);
            map.insert(key, p.clone());
        }
    }
    map
}

fn split_param_key(key: &str) -> (&str, &str) {
    let mut parts = key.splitn(2, ':');
    (parts.next().unwrap_or(""), parts.next().unwrap_or(""))
}

fn compare_parameter_schema(
    path: &str,
    old: &ParameterSchemaOrContent,
    new: &ParameterSchemaOrContent,
    schema_ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    match (old, new) {
        (
            ParameterSchemaOrContent::Schema(old_schema),
            ParameterSchemaOrContent::Schema(new_schema),
        ) => {
            schema_ctx.compare_schema_refs(path, Some(old_schema), Some(new_schema), true, push);
        }
        _ if parameter_schema_label(old) != parameter_schema_label(new) => {
            push(make_change(
                Severity::LikelyBreaking,
                ChangeCategory::Parameter,
                ChangeKind::Modified,
                path,
                "Parameter type changed",
                "The parameter schema or type changed.",
                parameter_schema_label(old),
                parameter_schema_label(new),
                "Clients may fail validation or serialization.",
                "Prefer additive schema changes and widen types cautiously.",
                vec!["parameter".into(), "schema".into()],
            ));
        }
        _ => {}
    }
}

fn parameter_schema_label(schema: &ParameterSchemaOrContent) -> Option<String> {
    match schema {
        ParameterSchemaOrContent::Schema(ReferenceOr::Item(s)) => Some(schema_type_label(s)),
        ParameterSchemaOrContent::Schema(ReferenceOr::Reference { reference }) => {
            Some(reference.clone())
        }
        ParameterSchemaOrContent::Content(content) => {
            Some(format!("content:{:?}", content.keys().collect::<Vec<_>>()))
        }
    }
}

fn compare_request_body(
    base: &str,
    old: &Option<ReferenceOr<openapiv3::RequestBody>>,
    new: &Option<ReferenceOr<openapiv3::RequestBody>>,
    schema_ctx: &SchemaCompareCtx<'_>,
    old_refs: &SpecRefs<'_>,
    new_refs: &SpecRefs<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_body = old.as_ref().and_then(|body| match body {
        ReferenceOr::Item(item) => Some(item),
        ReferenceOr::Reference { reference } => old_refs.resolve_request_body(reference),
    });
    let new_body = new.as_ref().and_then(|body| match body {
        ReferenceOr::Item(item) => Some(item),
        ReferenceOr::Reference { reference } => new_refs.resolve_request_body(reference),
    });

    match (old_body, new_body) {
        (None, None) => {}
        (Some(_), None) => {
            push(make_change(
                Severity::Breaking,
                ChangeCategory::RequestBody,
                ChangeKind::Removed,
                base,
                "Request body removed",
                "The request body was removed.",
                Some("present".into()),
                None,
                "Clients sending a body may fail or behave unexpectedly.",
                "Avoid removing request bodies without deprecation.",
                vec!["request".into(), "removed".into()],
            ));
        }
        (None, Some(_)) => {
            push(make_change(
                Severity::LikelyBreaking,
                ChangeCategory::RequestBody,
                ChangeKind::Added,
                base,
                "Request body added",
                "A request body was added to the operation.",
                None,
                Some("present".into()),
                "May break clients if body becomes required.",
                "Default new bodies to optional when possible.",
                vec!["request".into(), "added".into()],
            ));
        }
        (Some(old_body), Some(new_body)) => {
            if old_body.required != new_body.required && new_body.required {
                push(make_change(
                    Severity::Breaking,
                    ChangeCategory::RequestBody,
                    ChangeKind::Modified,
                    base,
                    "Request body became required",
                    "The request body is now required.",
                    Some(old_body.required.to_string()),
                    Some(new_body.required.to_string()),
                    "Clients not sending a body will fail.",
                    "Keep request bodies optional for compatibility.",
                    vec!["request".into()],
                ));
            }
            compare_media_types(
                &format!("{base} requestBody"),
                &old_body.content,
                &new_body.content,
                true,
                schema_ctx,
                push,
            );
        }
    }
}

fn compare_responses(
    base: &str,
    old: &openapiv3::Responses,
    new: &openapiv3::Responses,
    schema_ctx: &SchemaCompareCtx<'_>,
    old_refs: &SpecRefs<'_>,
    new_refs: &SpecRefs<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_codes = response_codes(old);
    let new_codes = response_codes(new);

    for removed in old_codes.difference(&new_codes) {
        let severity = if removed.starts_with('2') {
            Severity::Breaking
        } else {
            Severity::Warning
        };
        push(make_change(
            severity,
            ChangeCategory::Response,
            ChangeKind::Removed,
            &format!("{base} response {removed}"),
            "Response status code removed",
            "A documented response status was removed.",
            Some(removed.clone()),
            None,
            "Clients expecting this status may fail error handling.",
            "Document status code changes in release notes.",
            vec!["response".into(), "removed".into()],
        ));
    }

    for added in new_codes.difference(&old_codes) {
        push(make_change(
            Severity::Safe,
            ChangeCategory::Response,
            ChangeKind::Added,
            &format!("{base} response {added}"),
            "Response status code added",
            "A new response status was documented.",
            None,
            Some(added.clone()),
            "Generally backward compatible.",
            "Update client SDKs to handle new statuses.",
            vec!["response".into(), "added".into()],
        ));
    }

    for code in old_codes.intersection(&new_codes) {
        let old_resp = get_response(old, code).and_then(|resp| match resp {
            ReferenceOr::Item(item) => Some(item),
            ReferenceOr::Reference { reference } => old_refs.resolve_response(reference),
        });
        let new_resp = get_response(new, code).and_then(|resp| match resp {
            ReferenceOr::Item(item) => Some(item),
            ReferenceOr::Reference { reference } => new_refs.resolve_response(reference),
        });
        if let (Some(old_r), Some(new_r)) = (old_resp, new_resp) {
            compare_media_types(
                &format!("{base} response {code}"),
                &old_r.content,
                &new_r.content,
                false,
                schema_ctx,
                push,
            );
        }
    }
}

fn response_codes(responses: &openapiv3::Responses) -> BTreeSet<String> {
    let mut codes = BTreeSet::new();
    for (code, _) in &responses.responses {
        codes.insert(code.to_string());
    }
    codes
}

fn get_response<'a>(
    responses: &'a openapiv3::Responses,
    code: &str,
) -> Option<&'a ReferenceOr<openapiv3::Response>> {
    responses
        .responses
        .iter()
        .find_map(|(k, v)| if k.to_string() == code { Some(v) } else { None })
}

fn compare_media_types(
    base: &str,
    old: &IndexMap<String, openapiv3::MediaType>,
    new: &IndexMap<String, openapiv3::MediaType>,
    request: bool,
    schema_ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_types: BTreeSet<_> = old.keys().cloned().collect();
    let new_types: BTreeSet<_> = new.keys().cloned().collect();

    for removed in old_types.difference(&new_types) {
        push(make_change(
            if request {
                Severity::LikelyBreaking
            } else {
                Severity::Warning
            },
            if request {
                ChangeCategory::RequestBody
            } else {
                ChangeCategory::Response
            },
            ChangeKind::Removed,
            &format!("{base} mediaType {removed}"),
            "Media type removed",
            "A content media type was removed.",
            Some(removed.clone()),
            None,
            "Clients using this content type may fail.",
            "Support old media types during migration.",
            vec!["schema".into(), "removed".into()],
        ));
    }

    for added in new_types.difference(&old_types) {
        push(make_change(
            Severity::Safe,
            ChangeCategory::Schema,
            ChangeKind::Added,
            &format!("{base} mediaType {added}"),
            "Media type added",
            "A new content media type was added.",
            None,
            Some(added.clone()),
            "Backward compatible.",
            "Document supported media types.",
            vec!["schema".into(), "added".into()],
        ));
    }

    for media in old_types.intersection(&new_types) {
        let old_schema = old[media].schema.as_ref();
        let new_schema = new[media].schema.as_ref();
        schema_ctx.compare_schema_refs(
            &format!("{base}.{media}"),
            old_schema,
            new_schema,
            request,
            push,
        );
    }
}

fn compare_operation_security(
    base: &str,
    old: &Option<Vec<openapiv3::SecurityRequirement>>,
    new: &Option<Vec<openapiv3::SecurityRequirement>>,
    push: &mut dyn FnMut(Change),
) {
    let old_json = old.as_ref().map(|v| format!("{v:?}"));
    let new_json = new.as_ref().map(|v| format!("{v:?}"));
    if old_json != new_json {
        push(make_change(
            Severity::LikelyBreaking,
            ChangeCategory::Authentication,
            ChangeKind::Modified,
            base,
            "Operation security requirements changed",
            "Authentication requirements for this operation changed.",
            old_json,
            new_json,
            "Clients may be denied access or need new credentials.",
            "Treat auth requirement changes as potentially breaking.",
            vec!["authentication".into()],
        ));
    }
}

fn compare_schemas(
    old: &ParsedSpec,
    new: &ParsedSpec,
    schema_ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    let (Some(old_components), Some(new_components)) =
        (components(&old.spec), components(&new.spec))
    else {
        return;
    };

    let old_schemas = &old_components.schemas;
    let new_schemas = &new_components.schemas;

    let old_keys: BTreeSet<_> = old_schemas.keys().cloned().collect();
    let new_keys: BTreeSet<_> = new_schemas.keys().cloned().collect();

    for removed in old_keys.difference(&new_keys) {
        push(make_change(
            Severity::Breaking,
            ChangeCategory::Schema,
            ChangeKind::Removed,
            &format!("components.schemas.{removed}"),
            "Schema removed",
            "A component schema was removed.",
            Some(removed.clone()),
            None,
            "Clients referencing this schema may fail deserialization.",
            "Deprecate schemas before removal.",
            vec!["schema".into(), "removed".into()],
        ));
    }

    for added in new_keys.difference(&old_keys) {
        push(make_change(
            Severity::Safe,
            ChangeCategory::Schema,
            ChangeKind::Added,
            &format!("components.schemas.{added}"),
            "Schema added",
            "A new component schema was added.",
            None,
            Some(added.clone()),
            "Backward compatible addition.",
            "Document new models.",
            vec!["schema".into(), "added".into()],
        ));
    }

    for key in old_keys.intersection(&new_keys) {
        schema_ctx.compare_schema_refs(
            &format!("components.schemas.{key}"),
            Some(&old_schemas[key]),
            Some(&new_schemas[key]),
            false,
            push,
        );
    }
}
