use openapiv3::{
    Components, Header, OpenAPI, Parameter, PathItem, ReferenceOr, RequestBody, Response, Schema,
};
use std::cell::RefCell;
use std::collections::BTreeSet;

/// Outcome of following a `$ref`: the target, or the reference text when it cannot be
/// resolved inside the document.
pub type Resolved<'s, T> = std::result::Result<&'s T, &'s str>;

/// Resolves internal OpenAPI `$ref` pointers.
///
/// References that cannot be resolved (external files, cycles, missing targets) are
/// recorded so callers can tell the user what was left out of the comparison.
pub struct SpecRefs<'a> {
    spec: &'a OpenAPI,
    unresolved: RefCell<BTreeSet<String>>,
}

impl<'a> SpecRefs<'a> {
    pub fn new(spec: &'a OpenAPI) -> Self {
        Self {
            spec,
            unresolved: RefCell::new(BTreeSet::new()),
        }
    }

    /// References that failed to resolve so far.
    pub fn unresolved(&self) -> BTreeSet<String> {
        self.unresolved.borrow().clone()
    }

    pub fn resolve_schema(&self, reference: &str) -> Option<&'a Schema> {
        self.follow(reference, |r| self.component(r, "schemas", |c| &c.schemas))
    }

    pub fn path_item<'s>(&self, item: &'s ReferenceOr<PathItem>) -> Resolved<'s, PathItem>
    where
        'a: 's,
    {
        self.resolve(item, |r| {
            let name = decode_pointer_token(r.strip_prefix("#/paths/")?);
            self.spec.paths.paths.get(&name)
        })
    }

    pub fn parameter<'s>(&self, item: &'s ReferenceOr<Parameter>) -> Resolved<'s, Parameter>
    where
        'a: 's,
    {
        self.resolve(item, |r| self.component(r, "parameters", |c| &c.parameters))
    }

    pub fn request_body<'s>(&self, item: &'s ReferenceOr<RequestBody>) -> Resolved<'s, RequestBody>
    where
        'a: 's,
    {
        self.resolve(item, |r| {
            self.component(r, "requestBodies", |c| &c.request_bodies)
        })
    }

    pub fn response<'s>(&self, item: &'s ReferenceOr<Response>) -> Resolved<'s, Response>
    where
        'a: 's,
    {
        self.resolve(item, |r| self.component(r, "responses", |c| &c.responses))
    }

    pub fn header<'s>(&self, item: &'s ReferenceOr<Header>) -> Resolved<'s, Header>
    where
        'a: 's,
    {
        self.resolve(item, |r| self.component(r, "headers", |c| &c.headers))
    }

    fn resolve<'s, T: 'a>(
        &self,
        item: &'s ReferenceOr<T>,
        lookup: impl Fn(&str) -> Option<&'a ReferenceOr<T>>,
    ) -> Resolved<'s, T>
    where
        'a: 's,
    {
        match item {
            ReferenceOr::Item(value) => Ok(value),
            ReferenceOr::Reference { reference } => {
                self.follow(reference, lookup).ok_or(reference.as_str())
            }
        }
    }

    /// Follows a chain of references, stopping when it loops back on itself.
    fn follow<T: 'a>(
        &self,
        reference: &str,
        lookup: impl Fn(&str) -> Option<&'a ReferenceOr<T>>,
    ) -> Option<&'a T> {
        let mut seen = BTreeSet::new();
        let mut current = reference;
        while seen.insert(current) {
            match lookup(current) {
                Some(ReferenceOr::Item(value)) => return Some(value),
                Some(ReferenceOr::Reference { reference: next }) => current = next,
                None => break,
            }
        }
        self.unresolved.borrow_mut().insert(reference.to_string());
        None
    }

    fn component<T>(
        &self,
        reference: &str,
        section: &str,
        entries: impl Fn(&'a Components) -> &'a indexmap::IndexMap<String, ReferenceOr<T>>,
    ) -> Option<&'a ReferenceOr<T>> {
        let name = component_name(reference, section)?;
        entries(self.spec.components.as_ref()?).get(&name)
    }
}

/// The component name in `#/components/<section>/<name>`, or `None` for any other reference.
pub fn component_name(reference: &str, section: &str) -> Option<String> {
    let token = reference
        .strip_prefix("#/components/")?
        .strip_prefix(section)?
        .strip_prefix('/')?;
    (!token.is_empty() && !token.contains('/')).then(|| decode_pointer_token(token))
}

/// Decodes the JSON Pointer escapes (RFC 6901): `~1` is `/` and `~0` is `~`.
pub(crate) fn decode_pointer_token(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn spec_with_schemas(schemas: serde_json::Value) -> OpenAPI {
        serde_json::from_value(serde_json::json!({
            "openapi": "3.0.3",
            "info": { "title": "test", "version": "1" },
            "paths": {},
            "components": { "schemas": schemas },
        }))
        .expect("spec")
    }

    #[test]
    fn resolves_component_schema_ref() {
        let spec = spec_with_schemas(serde_json::json!({ "Pet": { "type": "string" } }));
        let refs = SpecRefs::new(&spec);
        let schema = refs
            .resolve_schema("#/components/schemas/Pet")
            .expect("schema");
        assert!(matches!(
            schema.schema_kind,
            openapiv3::SchemaKind::Type(openapiv3::Type::String(_))
        ));
        assert!(refs.unresolved().is_empty());
    }

    #[test]
    fn reference_cycles_and_external_files_are_unresolved() {
        let spec = spec_with_schemas(serde_json::json!({
            "A": { "$ref": "#/components/schemas/B" },
            "B": { "$ref": "#/components/schemas/A" },
        }));
        let refs = SpecRefs::new(&spec);
        assert!(refs.resolve_schema("#/components/schemas/A").is_none());
        assert!(refs.resolve_schema("./pet.yaml").is_none());
        assert_eq!(refs.unresolved().len(), 2);
    }

    #[test]
    fn decodes_escaped_component_names() {
        assert_eq!(
            component_name("#/components/schemas/a~1b~0c", "schemas").as_deref(),
            Some("a/b~c")
        );
        assert_eq!(
            component_name("#/components/schemas/A/properties/b", "schemas"),
            None
        );
    }
}
