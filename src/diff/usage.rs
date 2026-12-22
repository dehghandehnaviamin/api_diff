//! Works out whether each component schema is sent by clients, returned to them, or both.
//!
//! The same edit can be harmless in one direction and breaking in the other, so a shared
//! schema can only be judged once its usage is known.

use crate::diff::keywords;
use crate::diff::resolve::{component_name, SpecRefs};
use crate::parser::ParsedSpec;
use openapiv3::{
    AdditionalProperties, MediaType, OpenAPI, Operation, Parameter, ParameterSchemaOrContent,
    PathItem, ReferenceOr, Schema, SchemaKind, Type,
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Direction {
    /// Data the client sends.
    Request,
    /// Data the client receives.
    Response,
}

impl Direction {
    pub fn flip(self) -> Self {
        match self {
            Self::Request => Self::Response,
            Self::Response => Self::Request,
        }
    }
}

/// Directions in which component schemas are used, following nested references.
#[derive(Debug, Default)]
pub struct SchemaUsage {
    used: BTreeSet<(String, Direction)>,
}

impl SchemaUsage {
    /// Collects usage across all given specs, so a schema that switches direction between
    /// versions is checked in both.
    pub fn collect(specs: &[(&ParsedSpec, &SpecRefs<'_>)]) -> Self {
        let mut usage = Self::default();
        for (spec, refs) in specs {
            let mut walker = Walker {
                spec: &spec.spec,
                refs,
                used: BTreeSet::new(),
                pending: Vec::new(),
            };
            // Webhooks are called by the server, so clients receive the requests.
            for item in spec.webhooks.values() {
                if let Ok(item) = refs.path_item(item) {
                    walker.path_item(item, Direction::Response);
                }
            }
            walker.walk();
            usage.used.append(&mut walker.used);
        }
        usage
    }

    /// Directions to check a schema in. One that no operation uses is checked in both,
    /// because nothing shows that either is irrelevant.
    pub fn directions(&self, name: &str) -> Vec<Direction> {
        let both = [Direction::Request, Direction::Response];
        let used: Vec<_> = both
            .into_iter()
            .filter(|d| self.used.contains(&(name.to_string(), *d)))
            .collect();
        if used.is_empty() {
            both.to_vec()
        } else {
            used
        }
    }
}

struct Walker<'a> {
    spec: &'a OpenAPI,
    refs: &'a SpecRefs<'a>,
    used: BTreeSet<(String, Direction)>,
    pending: Vec<(String, Direction)>,
}

impl Walker<'_> {
    fn walk(&mut self) {
        let spec = self.spec;
        for item in spec.paths.paths.values() {
            if let Ok(item) = self.refs.path_item(item) {
                self.path_item(item, Direction::Request);
            }
        }
        // Named schemas are queued rather than recursed into, so long chains and cycles
        // of references cannot exhaust the stack.
        while let Some((name, direction)) = self.pending.pop() {
            let schemas = spec.components.as_ref().map(|c| &c.schemas);
            if let Some(schema) = schemas.and_then(|s| s.get(&name)) {
                self.schema_ref(schema, direction);
            }
        }
    }

    /// `inbound` is the direction of request data: callbacks are called by the server, so
    /// there the client receives requests and sends responses.
    fn path_item(&mut self, item: &PathItem, inbound: Direction) {
        self.parameters(&item.parameters, inbound);
        for (_, operation) in item.iter() {
            self.operation(operation, inbound);
        }
    }

    fn operation(&mut self, operation: &Operation, inbound: Direction) {
        self.parameters(&operation.parameters, inbound);
        if let Some(Ok(body)) = operation
            .request_body
            .as_ref()
            .map(|b| self.refs.request_body(b))
        {
            self.content(body.content.values(), inbound);
        }

        let responses = &operation.responses;
        for response in responses.default.iter().chain(responses.responses.values()) {
            let Ok(response) = self.refs.response(response) else {
                continue;
            };
            self.content(response.content.values(), inbound.flip());
            for header in response.headers.values() {
                if let Ok(header) = self.refs.header(header) {
                    self.parameter_format(&header.format, inbound.flip());
                }
            }
        }

        for item in operation.callbacks.values().flat_map(|c| c.values()) {
            self.path_item(item, inbound.flip());
        }
    }

    fn parameters(&mut self, parameters: &[ReferenceOr<Parameter>], direction: Direction) {
        for parameter in parameters {
            if let Ok(parameter) = self.refs.parameter(parameter) {
                self.parameter_format(&parameter.parameter_data_ref().format, direction);
            }
        }
    }

    fn parameter_format(&mut self, format: &ParameterSchemaOrContent, direction: Direction) {
        match format {
            ParameterSchemaOrContent::Schema(schema) => self.schema_ref(schema, direction),
            ParameterSchemaOrContent::Content(content) => self.content(content.values(), direction),
        }
    }

    fn content<'m>(
        &mut self,
        media_types: impl Iterator<Item = &'m MediaType>,
        direction: Direction,
    ) {
        for schema in media_types.filter_map(|m| m.schema.as_ref()) {
            self.schema_ref(schema, direction);
        }
    }

    fn schema_ref(&mut self, schema: &ReferenceOr<Schema>, direction: Direction) {
        match schema {
            ReferenceOr::Item(schema) => self.schema(schema, direction),
            ReferenceOr::Reference { reference } => self.reference(reference, direction),
        }
    }

    fn boxed_ref(&mut self, schema: &ReferenceOr<Box<Schema>>, direction: Direction) {
        match schema {
            ReferenceOr::Item(schema) => self.schema(schema, direction),
            ReferenceOr::Reference { reference } => self.reference(reference, direction),
        }
    }

    fn reference(&mut self, reference: &str, direction: Direction) {
        if let Some(name) = component_name(reference, "schemas") {
            if self.used.insert((name.clone(), direction)) {
                self.pending.push((name, direction));
            }
        }
    }

    fn schema(&mut self, schema: &Schema, direction: Direction) {
        for nested in keywords::subschemas(schema) {
            self.schema_ref(&nested, direction);
        }
        match &schema.schema_kind {
            SchemaKind::Type(Type::Object(object)) => {
                for property in object.properties.values() {
                    self.boxed_ref(property, direction);
                }
                self.additional_properties(object.additional_properties.as_ref(), direction);
            }
            SchemaKind::Type(Type::Array(array)) => {
                if let Some(items) = &array.items {
                    self.boxed_ref(items, direction);
                }
            }
            SchemaKind::Type(_) => {}
            SchemaKind::OneOf { one_of: items }
            | SchemaKind::AllOf { all_of: items }
            | SchemaKind::AnyOf { any_of: items } => {
                for item in items {
                    self.schema_ref(item, direction);
                }
            }
            SchemaKind::Not { not } => self.schema_ref(not, direction),
            SchemaKind::Any(any) => {
                for property in any.properties.values().chain(&any.items) {
                    self.boxed_ref(property, direction);
                }
                self.additional_properties(any.additional_properties.as_ref(), direction);
                for item in any.one_of.iter().chain(&any.all_of).chain(&any.any_of) {
                    self.schema_ref(item, direction);
                }
                if let Some(not) = &any.not {
                    self.schema_ref(not, direction);
                }
            }
        }
    }

    fn additional_properties(
        &mut self,
        policy: Option<&AdditionalProperties>,
        direction: Direction,
    ) {
        if let Some(AdditionalProperties::Schema(schema)) = policy {
            self.schema_ref(schema, direction);
        }
    }
}
