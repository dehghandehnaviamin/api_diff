use openapiv3::{
    Components, OpenAPI, Parameter, ReferenceOr, RequestBody, Response, Schema,
};
use std::collections::BTreeSet;

/// Resolves internal OpenAPI `$ref` pointers against `components`.
pub struct SpecRefs<'a> {
    components: Option<&'a Components>,
}

impl<'a> SpecRefs<'a> {
    pub fn new(spec: &'a OpenAPI) -> Self {
        Self {
            components: spec.components.as_ref(),
        }
    }

    pub fn resolve_schema(&self, reference: &str) -> Option<&'a Schema> {
        let (section, name) = parse_component_ref(reference)?;
        if section != "schemas" {
            return None;
        }
        let components = self.components?;
        let schema_ref = components.schemas.get(name)?;
        match schema_ref {
            ReferenceOr::Item(schema) => Some(schema),
            ReferenceOr::Reference { reference: inner } => self.resolve_schema(inner),
        }
    }

    pub fn resolve_parameter(&self, reference: &str) -> Option<&'a Parameter> {
        let (section, name) = parse_component_ref(reference)?;
        if section != "parameters" {
            return None;
        }
        let components = self.components?;
        let param_ref = components.parameters.get(name)?;
        match param_ref {
            ReferenceOr::Item(param) => Some(param),
            ReferenceOr::Reference { reference: inner } => self.resolve_parameter(inner),
        }
    }

    pub fn resolve_request_body(&self, reference: &str) -> Option<&'a RequestBody> {
        let (section, name) = parse_component_ref(reference)?;
        if section != "requestBodies" {
            return None;
        }
        let components = self.components?;
        let body_ref = components.request_bodies.get(name)?;
        match body_ref {
            ReferenceOr::Item(body) => Some(body),
            ReferenceOr::Reference { reference: inner } => self.resolve_request_body(inner),
        }
    }

    pub fn resolve_response(&self, reference: &str) -> Option<&'a Response> {
        let (section, name) = parse_component_ref(reference)?;
        if section != "responses" {
            return None;
        }
        let components = self.components?;
        let resp_ref = components.responses.get(name)?;
        match resp_ref {
            ReferenceOr::Item(resp) => Some(resp),
            ReferenceOr::Reference { reference: inner } => self.resolve_response(inner),
        }
    }

    pub fn schema_from_ref(
        &self,
        schema_ref: &ReferenceOr<Schema>,
        visiting: &mut BTreeSet<String>,
    ) -> Option<&'a Schema> {
        match schema_ref {
            ReferenceOr::Reference { reference } => {
                if !visiting.insert(reference.clone()) {
                    return None;
                }
                let resolved = self.resolve_schema(reference);
                visiting.remove(reference);
                resolved
            }
            ReferenceOr::Item(_) => None,
        }
    }
}

fn parse_component_ref(reference: &str) -> Option<(&str, &str)> {
    let pointer = reference.strip_prefix('#')?;
    let mut parts = pointer.split('/').filter(|part| !part.is_empty());
    let components = parts.next()?;
    if components != "components" {
        return None;
    }
    let section = parts.next()?;
    let name = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some((section, decode_json_pointer_token(name)))
}

fn decode_json_pointer_token(token: &str) -> &str {
    // OpenAPI refs rarely use escaped tokens; keep lookup simple for now.
    token
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapiv3::{Info, OpenAPI, Paths};

    fn minimal_spec_with_schema() -> OpenAPI {
        let mut spec = OpenAPI {
            openapi: "3.1.0".into(),
            info: Info {
                title: "test".into(),
                ..Default::default()
            },
            paths: Paths::default(),
            ..Default::default()
        };
        let mut components = Components::default();
        components.schemas.insert(
            "Pet".into(),
            ReferenceOr::Item(Schema {
                schema_data: Default::default(),
                schema_kind: openapiv3::SchemaKind::Type(openapiv3::Type::String(
                    openapiv3::StringType::default(),
                )),
            }),
        );
        spec.components = Some(components);
        spec
    }

    #[test]
    fn resolves_component_schema_ref() {
        let spec = minimal_spec_with_schema();
        let refs = SpecRefs::new(&spec);
        let schema = refs
            .resolve_schema("#/components/schemas/Pet")
            .expect("schema");
        assert!(matches!(
            schema.schema_kind,
            openapiv3::SchemaKind::Type(openapiv3::Type::String(_))
        ));
    }
}
