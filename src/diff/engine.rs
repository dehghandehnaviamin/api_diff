use crate::diff::{
    change::make_change,
    resolve::{Resolved, SpecRefs},
    schema::{schema_type_label, unverifiable_reference, SchemaCompareCtx},
    usage::SchemaUsage,
    ApiMetadata, Change, ChangeCategory, ChangeKind, DiffReport, DiffStatistics, Severity,
};
use crate::parser::ParsedSpec;
use crate::utils::normalize_path;
use indexmap::IndexMap;
use openapiv3::{
    Components, Header, OpenAPI, Operation, Parameter, ParameterSchemaOrContent, PathItem,
    ReferenceOr, RequestBody, Response, Responses, SecurityRequirement,
};
use std::collections::{BTreeMap, BTreeSet};

type Security = Option<Vec<SecurityRequirement>>;

/// Old path parameter names mapped to the new ones, for a path where only those differ.
type ParameterRenames = BTreeMap<String, String>;

/// One version of an operation, with what it inherits from its path and the document.
struct OperationSide<'s> {
    operation: &'s Operation,
    path_parameters: &'s [ReferenceOr<Parameter>],
    global_security: &'s Security,
    renames: &'s ParameterRenames,
}

impl<'s> OperationSide<'s> {
    fn security(&self) -> &'s Security {
        if self.operation.security.is_some() {
            &self.operation.security
        } else {
            self.global_security
        }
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
    let mut push = |change: Change| changes.push(change);

    let old_refs = SpecRefs::new(&old.spec);
    let new_refs = SpecRefs::new(&new.spec);
    let schema_ctx = SchemaCompareCtx::new(&old_refs, &new_refs);
    let usage = SchemaUsage::collect(&[(&old.spec, &old_refs), (&new.spec, &new_refs)]);

    compare_info(old, new, &mut push);
    compare_servers(old, new, &mut push);
    compare_tags(old, new, &mut push);
    compare_security_schemes(old, new, &mut push);
    compare_paths(old, new, &schema_ctx, &mut push);
    compare_schemas(old, new, &schema_ctx, &usage, &mut push);

    for (spec, refs) in [(old, &old_refs), (new, &new_refs)] {
        let unresolved = refs.unresolved();
        if !unresolved.is_empty() {
            tracing::warn!(
                "{}: {} reference(s) could not be resolved, so their contents were not compared: {}",
                spec.path.display(),
                unresolved.len(),
                unresolved.into_iter().collect::<Vec<_>>().join(", ")
            );
        }
    }

    Ok(build_report(old, new, changes))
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
            (
                ChangeCategory::Endpoint,
                ChangeKind::Modified | ChangeKind::Deprecated | ChangeKind::Renamed,
            ) => endpoints_modified += 1,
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
    let empty = Components::default();
    let old_components = old.spec.components.as_ref().unwrap_or(&empty);
    let new_components = new.spec.components.as_ref().unwrap_or(&empty);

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

fn paths_by_name(spec: &OpenAPI) -> BTreeMap<String, &ReferenceOr<PathItem>> {
    let paths = spec.paths.paths.iter();
    paths.map(|(k, v)| (normalize_path(k), v)).collect()
}

/// Splits a path template into its shape, which is all that matters on the wire, and its
/// parameter names: `/users/{id}` is `/users/{}` and `id`.
fn path_shape(path: &str) -> (String, Vec<&str>) {
    let mut shape = String::with_capacity(path.len());
    let mut names = Vec::new();
    let mut rest = path;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, after)) = after.split_once('}') else {
            break;
        };
        shape.push_str(before);
        shape.push_str("{}");
        names.push(name);
        rest = after;
    }
    shape.push_str(rest);
    (shape, names)
}

/// Pairs removed paths with added ones that differ only in parameter names. A shape that
/// occurs more than once on either side is left alone, because the pairing would be a guess.
fn renamed_paths(removed: &[&String], added: &[&String]) -> Vec<(String, String)> {
    let by_shape = |paths: &[&String]| {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for path in paths {
            map.entry(path_shape(path).0)
                .or_default()
                .push(path.to_string());
        }
        map
    };
    let mut added = by_shape(added);
    by_shape(removed)
        .into_iter()
        .filter_map(
            |(shape, old)| match (&old[..], &added.remove(&shape)?[..]) {
                ([old], [new]) => Some((old.clone(), new.clone())),
                _ => None,
            },
        )
        .collect()
}

/// Text for one side of a reference that could not be compared.
fn reference_label<T>(resolved: Resolved<'_, T>) -> String {
    match resolved {
        Ok(_) => "inline".into(),
        Err(reference) => reference.to_string(),
    }
}

/// Reports a pair where at least one side is an unresolvable reference, unless both sides
/// are the same reference.
fn compare_unresolved<T>(
    category: ChangeCategory,
    path: &str,
    old: Resolved<'_, T>,
    new: Resolved<'_, T>,
    push: &mut dyn FnMut(Change),
) {
    let (old, new) = (reference_label(old), reference_label(new));
    if old != new {
        push(unverifiable_reference(category, path, old, new));
    }
}

fn compare_paths(
    old: &ParsedSpec,
    new: &ParsedSpec,
    ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_paths = paths_by_name(&old.spec);
    let new_paths = paths_by_name(&new.spec);

    let old_set: BTreeSet<_> = old_paths.keys().cloned().collect();
    let new_set: BTreeSet<_> = new_paths.keys().cloned().collect();
    let renamed = renamed_paths(
        &old_set.difference(&new_set).collect::<Vec<_>>(),
        &new_set.difference(&old_set).collect::<Vec<_>>(),
    );

    for removed in old_set.difference(&new_set) {
        if renamed.iter().any(|(old, _)| old == removed) {
            continue;
        }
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
        if renamed.iter().any(|(_, new)| new == added) {
            continue;
        }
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

    for (old_path, new_path) in &renamed {
        push(make_change(
            Severity::Information,
            ChangeCategory::Endpoint,
            ChangeKind::Renamed,
            new_path,
            "Path parameter renamed",
            "Only the names of path parameters changed.",
            Some(old_path.clone()),
            Some(new_path.clone()),
            "Requests are unchanged; generated clients may name the argument differently.",
            "Mention the new name in release notes if you publish generated clients.",
            vec!["endpoint".into(), "renamed".into()],
        ));
    }

    let mut inherits_security = false;
    let unchanged = old_set.intersection(&new_set);
    let pairs = unchanged
        .map(|path| (path, path))
        .chain(renamed.iter().map(|(old, new)| (old, new)));
    for (old_path, path) in pairs {
        let old_item = ctx.old_refs.path_item(old_paths[old_path]);
        let new_item = ctx.new_refs.path_item(new_paths[path]);
        let renames = path_shape(old_path)
            .1
            .into_iter()
            .zip(path_shape(path).1)
            .map(|(old, new)| (old.to_string(), new.to_string()))
            .collect();
        match (old_item, new_item) {
            (Ok(old_item), Ok(new_item)) => {
                inherits_security |= compare_path_item(
                    path,
                    (old_item, &old.spec.security),
                    (new_item, &new.spec.security),
                    &renames,
                    ctx,
                    push,
                );
            }
            (old_item, new_item) => {
                compare_unresolved(ChangeCategory::Endpoint, path, old_item, new_item, push);
            }
        }
    }

    // Reported once here instead of on every operation that inherits it.
    if inherits_security {
        compare_security(
            "security",
            "Global security requirements changed",
            &old.spec.security,
            &new.spec.security,
            push,
        );
    }
}

/// Returns whether any operation relies on the document-wide security in both versions.
fn compare_path_item(
    path: &str,
    (old, old_security): (&PathItem, &Security),
    (new, new_security): (&PathItem, &Security),
    renames: &ParameterRenames,
    ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) -> bool {
    let mut inherits_security = false;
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
                inherits_security |= old_op.security.is_none() && new_op.security.is_none();
                compare_operation(
                    &format!("{path} [{method}]"),
                    &OperationSide {
                        operation: old_op,
                        path_parameters: &old.parameters,
                        global_security: old_security,
                        renames,
                    },
                    &OperationSide {
                        operation: new_op,
                        path_parameters: &new.parameters,
                        global_security: new_security,
                        renames: &ParameterRenames::new(),
                    },
                    ctx,
                    push,
                );
            }
        }
    }
    inherits_security
}

fn compare_operation(
    op_path: &str,
    old_side: &OperationSide<'_>,
    new_side: &OperationSide<'_>,
    ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    let (old, new) = (old_side.operation, new_side.operation);

    if old.deprecated != new.deprecated {
        if new.deprecated {
            push(make_change(
                Severity::Warning,
                ChangeCategory::Endpoint,
                ChangeKind::Deprecated,
                op_path,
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
                op_path,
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

    compare_parameters(op_path, old_side, new_side, ctx, push);
    compare_request_body(op_path, &old.request_body, &new.request_body, ctx, push);
    compare_responses(op_path, &old.responses, &new.responses, ctx, push);
    if old.security.is_some() || new.security.is_some() {
        compare_security(
            op_path,
            "Operation security requirements changed",
            old_side.security(),
            new_side.security(),
            push,
        );
    }
}

fn compare_parameters(
    base: &str,
    old: &OperationSide<'_>,
    new: &OperationSide<'_>,
    ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    let (old_map, old_unresolved) = parameter_map(old, ctx.old_refs);
    let (new_map, new_unresolved) = parameter_map(new, ctx.new_refs);
    if old_unresolved != new_unresolved {
        let label = |refs: BTreeSet<&str>| {
            if refs.is_empty() {
                "inline".to_string()
            } else {
                refs.into_iter().collect::<Vec<_>>().join(", ")
            }
        };
        push(unverifiable_reference(
            ChangeCategory::Parameter,
            &format!("{base} parameters"),
            label(old_unresolved),
            label(new_unresolved),
        ));
    }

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
            true,
            ctx,
            push,
        );
    }
}

/// Parameters in effect for an operation, plus any references that could not be resolved.
/// Those on the operation override path-level ones with the same location and name.
fn parameter_map<'s>(
    side: &OperationSide<'s>,
    refs: &SpecRefs<'s>,
) -> (BTreeMap<String, &'s Parameter>, BTreeSet<&'s str>) {
    let mut map = BTreeMap::new();
    let mut unresolved = BTreeSet::new();
    for param in side
        .path_parameters
        .iter()
        .chain(&side.operation.parameters)
    {
        match refs.parameter(param) {
            Ok(p) => {
                let location = parameter_location(p);
                let mut name = &p.parameter_data_ref().name;
                if location == "path" {
                    name = side.renames.get(name).unwrap_or(name);
                }
                map.insert(format!("{location}:{name}"), p);
            }
            Err(reference) => {
                unresolved.insert(reference);
            }
        }
    }
    (map, unresolved)
}

fn split_param_key(key: &str) -> (&str, &str) {
    let mut parts = key.splitn(2, ':');
    (parts.next().unwrap_or(""), parts.next().unwrap_or(""))
}

fn compare_parameter_schema(
    path: &str,
    old: &ParameterSchemaOrContent,
    new: &ParameterSchemaOrContent,
    request: bool,
    ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    match (old, new) {
        (
            ParameterSchemaOrContent::Schema(old_schema),
            ParameterSchemaOrContent::Schema(new_schema),
        ) => {
            ctx.compare_schema_refs(path, Some(old_schema), Some(new_schema), request, push);
        }
        (
            ParameterSchemaOrContent::Content(old_content),
            ParameterSchemaOrContent::Content(new_content),
        ) => {
            compare_media_types(path, old_content, new_content, request, ctx, push);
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
    old: &Option<ReferenceOr<RequestBody>>,
    new: &Option<ReferenceOr<RequestBody>>,
    ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_body = old.as_ref().map(|body| ctx.old_refs.request_body(body));
    let new_body = new.as_ref().map(|body| ctx.new_refs.request_body(body));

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
        (None, Some(body)) => {
            let required = body.is_ok_and(|b| b.required);
            push(make_change(
                if required {
                    Severity::Breaking
                } else {
                    Severity::LikelyBreaking
                },
                ChangeCategory::RequestBody,
                ChangeKind::Added,
                base,
                "Request body added",
                "A request body was added to the operation.",
                None,
                Some("present".into()),
                if required {
                    "Clients not sending a body will fail."
                } else {
                    "May break clients if body becomes required."
                },
                "Default new bodies to optional when possible.",
                vec!["request".into(), "added".into()],
            ));
        }
        (Some(Ok(old_body)), Some(Ok(new_body))) => {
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
                ctx,
                push,
            );
        }
        (Some(old_body), Some(new_body)) => {
            compare_unresolved(ChangeCategory::RequestBody, base, old_body, new_body, push);
        }
    }
}

/// Responses by status code, including the catch-all `default`.
fn response_map(responses: &Responses) -> BTreeMap<String, &ReferenceOr<Response>> {
    let coded = responses.responses.iter();
    coded
        .map(|(code, response)| (code.to_string(), response))
        .chain(responses.default.iter().map(|r| ("default".into(), r)))
        .collect()
}

fn compare_responses(
    base: &str,
    old: &Responses,
    new: &Responses,
    ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_map = response_map(old);
    let new_map = response_map(new);
    let old_codes: BTreeSet<_> = old_map.keys().cloned().collect();
    let new_codes: BTreeSet<_> = new_map.keys().cloned().collect();
    // Without a documented 2xx, `default` is what describes success.
    let default_is_success = !old_codes.iter().any(|code| code.starts_with('2'));

    for removed in old_codes.difference(&new_codes) {
        let success = removed.starts_with('2') || (removed == "default" && default_is_success);
        let severity = if success {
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
        let response_path = format!("{base} response {code}");
        let old_response = ctx.old_refs.response(old_map[code]);
        let new_response = ctx.new_refs.response(new_map[code]);
        match (old_response, new_response) {
            (Ok(old_r), Ok(new_r)) => {
                compare_headers(&response_path, &old_r.headers, &new_r.headers, ctx, push);
                compare_media_types(
                    &response_path,
                    &old_r.content,
                    &new_r.content,
                    false,
                    ctx,
                    push,
                );
            }
            (old_r, new_r) => {
                compare_unresolved(ChangeCategory::Response, &response_path, old_r, new_r, push);
            }
        }
    }
}

/// Response headers keyed by lowercase name, since header names are case-insensitive.
fn header_map(
    headers: &IndexMap<String, ReferenceOr<Header>>,
) -> BTreeMap<String, (&str, &ReferenceOr<Header>)> {
    let headers = headers.iter();
    headers
        .map(|(name, header)| (name.to_lowercase(), (name.as_str(), header)))
        .collect()
}

fn compare_headers(
    base: &str,
    old: &IndexMap<String, ReferenceOr<Header>>,
    new: &IndexMap<String, ReferenceOr<Header>>,
    ctx: &SchemaCompareCtx<'_>,
    push: &mut dyn FnMut(Change),
) {
    let old_map = header_map(old);
    let new_map = header_map(new);

    for (key, (name, header)) in &old_map {
        let path = format!("{base} header {name}");
        let old_header = ctx.old_refs.header(header);
        let Some((_, new_header)) = new_map.get(key) else {
            let guaranteed = old_header.is_ok_and(|h| h.required);
            push(make_change(
                if guaranteed {
                    Severity::Breaking
                } else {
                    Severity::LikelyBreaking
                },
                ChangeCategory::Header,
                ChangeKind::Removed,
                &path,
                "Response header removed",
                "A documented response header was removed.",
                Some(name.to_string()),
                None,
                "Clients reading this header may fail.",
                "Keep sending headers that clients may rely on.",
                vec!["response".into(), "header".into(), "removed".into()],
            ));
            continue;
        };

        match (old_header, ctx.new_refs.header(new_header)) {
            (Ok(old_h), Ok(new_h)) => {
                if old_h.required != new_h.required {
                    push(make_change(
                        if new_h.required {
                            Severity::Safe
                        } else {
                            Severity::Breaking
                        },
                        ChangeCategory::Header,
                        ChangeKind::Modified,
                        &path,
                        if new_h.required {
                            "Response header became required"
                        } else {
                            "Response header became optional"
                        },
                        "Response header required status changed.",
                        Some(old_h.required.to_string()),
                        Some(new_h.required.to_string()),
                        if new_h.required {
                            "The response now guarantees this header."
                        } else {
                            "Clients relying on this header may find it missing."
                        },
                        "Keep headers that responses already guarantee required.",
                        vec!["response".into(), "header".into()],
                    ));
                }
                compare_parameter_schema(&path, &old_h.format, &new_h.format, false, ctx, push);
            }
            (old_h, new_h) => {
                compare_unresolved(ChangeCategory::Header, &path, old_h, new_h, push);
            }
        }
    }

    for (key, (name, _)) in &new_map {
        if !old_map.contains_key(key) {
            push(make_change(
                Severity::Safe,
                ChangeCategory::Header,
                ChangeKind::Added,
                &format!("{base} header {name}"),
                "Response header added",
                "A new response header was documented.",
                None,
                Some(name.to_string()),
                "Backward compatible addition.",
                "Document the new header for consumers.",
                vec!["response".into(), "header".into(), "added".into()],
            ));
        }
    }
}

fn compare_media_types(
    base: &str,
    old: &IndexMap<String, openapiv3::MediaType>,
    new: &IndexMap<String, openapiv3::MediaType>,
    request: bool,
    ctx: &SchemaCompareCtx<'_>,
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
        ctx.compare_schema_refs(
            &format!("{base}.{media}"),
            old_schema,
            new_schema,
            request,
            push,
        );
    }
}

/// Accepted credential combinations: each maps scheme names to required scopes. No
/// requirements at all is the same as accepting anonymous calls.
fn security_alternatives(security: &Security) -> BTreeSet<BTreeMap<&str, BTreeSet<&str>>> {
    match security.as_deref() {
        None | Some([]) => BTreeSet::from([BTreeMap::new()]),
        Some(requirements) => requirements
            .iter()
            .map(|requirement| {
                requirement
                    .iter()
                    .map(|(scheme, scopes)| {
                        (scheme.as_str(), scopes.iter().map(String::as_str).collect())
                    })
                    .collect()
            })
            .collect(),
    }
}

fn security_label(alternatives: &BTreeSet<BTreeMap<&str, BTreeSet<&str>>>) -> String {
    let scheme_label = |(scheme, scopes): (&&str, &BTreeSet<&str>)| {
        if scopes.is_empty() {
            scheme.to_string()
        } else {
            let scopes: Vec<_> = scopes.iter().copied().collect();
            format!("{scheme} ({})", scopes.join(", "))
        }
    };
    let labels: Vec<_> = alternatives
        .iter()
        .map(|schemes| {
            if schemes.is_empty() {
                "none".to_string()
            } else {
                let schemes: Vec<_> = schemes.iter().map(scheme_label).collect();
                schemes.join(" + ")
            }
        })
        .collect();
    labels.join(" or ")
}

fn compare_security(
    path: &str,
    title: &str,
    old: &Security,
    new: &Security,
    push: &mut dyn FnMut(Change),
) {
    let old = security_alternatives(old);
    let new = security_alternatives(new);
    if old == new {
        return;
    }

    // Compatible when every credential set that used to be enough still is.
    let compatible = old.iter().all(|had| {
        new.iter().any(|needs| {
            needs.iter().all(|(scheme, scopes)| {
                had.get(scheme)
                    .is_some_and(|granted| scopes.is_subset(granted))
            })
        })
    });
    push(make_change(
        if compatible {
            Severity::Safe
        } else {
            Severity::Breaking
        },
        ChangeCategory::Authentication,
        ChangeKind::Modified,
        path,
        title,
        "Authentication requirements changed.",
        Some(security_label(&old)),
        Some(security_label(&new)),
        if compatible {
            "Credentials that worked before are still accepted."
        } else {
            "Clients may be denied access or need new credentials."
        },
        "Keep accepting existing credentials while clients migrate.",
        vec!["authentication".into()],
    ));
}

fn compare_schemas(
    old: &ParsedSpec,
    new: &ParsedSpec,
    ctx: &SchemaCompareCtx<'_>,
    usage: &SchemaUsage,
    push: &mut dyn FnMut(Change),
) {
    let empty = Components::default();
    let old_components = old.spec.components.as_ref().unwrap_or(&empty);
    let new_components = new.spec.components.as_ref().unwrap_or(&empty);

    let old_schemas = &old_components.schemas;
    let new_schemas = &new_components.schemas;

    let old_keys: BTreeSet<_> = old_schemas.keys().cloned().collect();
    let new_keys: BTreeSet<_> = new_schemas.keys().cloned().collect();

    // Copied schemas are not declared under these names. Whatever refers to one is compared
    // with what it refers to now, so only their contents matter here.
    let removed = old_keys.difference(&new_keys);
    for removed in removed.filter(|name| !old.copied_schemas.contains_key(*name)) {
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

    let added = new_keys.difference(&old_keys);
    for added in added.filter(|name| !new.copied_schemas.contains_key(*name)) {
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
        ctx.compare_in_directions(
            &format!("components.schemas.{key}"),
            &old_schemas[key],
            &new_schemas[key],
            &usage.directions(key),
            push,
        );
    }
}
