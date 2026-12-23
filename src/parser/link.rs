//! Brings everything a specification refers to into one document.
//!
//! The rest of the program only follows references to named components. Anything else that a
//! `$ref` can point at — other files, or places deep inside the document — is copied into
//! `components` here, and the reference is pointed at the copy.

use crate::errors::{Result, SpecquakeError};
use crate::parser::source::Source;
use crate::parser::visit::{children, Kind};
use crate::utils::decode_pointer_token;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// References that are replaced by what they refer to can multiply. No real specification comes
/// close to this many.
const MAX_INLINED: usize = 100_000;

/// How many of those references can lead to each other. Following them is recursive, so a long
/// chain would exhaust the stack.
const MAX_INLINED_DEPTH: usize = 10;

/// A place in a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    pub source: Source,
    /// A JSON Pointer, or empty for the whole file.
    pub pointer: String,
}

impl Target {
    /// What a `$ref` in the file `base` refers to, or `None` if that is not a local file.
    pub fn parse(base: &Source, reference: &str) -> Option<Self> {
        let (file, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        Some(Self {
            source: if file.is_empty() {
                base.clone()
            } else {
                base.join(&percent_decode(file))?
            },
            pointer: percent_decode(pointer),
        })
    }
}

#[derive(Debug, Clone)]
pub struct Document {
    pub source: Source,
    pub content: String,
}

#[derive(Debug)]
pub struct Linked {
    pub value: Value,
    /// Every file that was read, starting with the specification itself.
    pub documents: Vec<Document>,
    /// Schemas that were copied into `components.schemas`, and where they came from.
    pub copied_schemas: BTreeMap<String, Target>,
}

pub fn link(source: &Source, content: &str, value: Value) -> Result<Linked> {
    let mut linker = Linker {
        root: source,
        files: BTreeMap::from([(source.clone(), Some(value.clone()))]),
        documents: vec![Document {
            source: source.clone(),
            content: content.to_string(),
        }],
        copies: Vec::new(),
        indices: BTreeMap::new(),
        pending: VecDeque::new(),
        inlining: Vec::new(),
        inlined: 0,
    };
    let mut value = value;
    linker.visit(Kind::Document, &mut value, source)?;
    linker.finish(value)
}

/// Where components of a kind live, for the kinds that are copied. Of the others, path items and
/// callbacks cannot be references everywhere they occur, so they are replaced in place.
fn section(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Schema => Some("schemas"),
        Kind::Parameter => Some("parameters"),
        Kind::Header => Some("headers"),
        Kind::RequestBody => Some("requestBodies"),
        Kind::Response => Some("responses"),
        _ => None,
    }
}

struct Linker<'a> {
    root: &'a Source,
    /// Parsed files, or `None` for those that could not be read.
    files: BTreeMap<Source, Option<Value>>,
    documents: Vec<Document>,
    /// What to copy. References to an entry use its index until all names are known.
    copies: Vec<(Kind, Target)>,
    indices: BTreeMap<(Kind, Target), usize>,
    /// Copies that still have to be visited.
    pending: VecDeque<usize>,
    /// Targets that are being replaced in place, to stop at cycles.
    inlining: Vec<Target>,
    inlined: usize,
}

impl Linker<'_> {
    fn visit(&mut self, kind: Kind, value: &mut Value, base: &Source) -> Result<()> {
        let reference = value.get("$ref").and_then(Value::as_str);
        if let Some(target) = reference.and_then(|r| self.resolve(base, r)) {
            if let Some(section) = section(kind) {
                let name = self.component_name(&target, section);
                let name = match name {
                    Some(name) => escape_pointer_token(&name),
                    None => self.copy(kind, target),
                };
                value["$ref"] = format!("#/components/{section}/{name}").into();
            } else if matches!(kind, Kind::PathItem | Kind::Callback | Kind::SecurityScheme) {
                return self.replace(kind, value, target, base);
            }
        } else if let (Kind::Callback, Value::Object(callback)) = (kind, &mut *value) {
            // The model has no references to callbacks, so one would make the document unreadable.
            if let Some(reference) = callback.remove("$ref") {
                tracing::warn!(
                    "{}: callback {reference} could not be found, so it was not compared",
                    self.root
                );
            }
        }
        for (kind, child) in children(kind, value) {
            self.visit(kind, child, base)?;
        }
        Ok(())
    }

    /// Replaces a reference by its target. Fields next to `$ref` are kept.
    fn replace(
        &mut self,
        kind: Kind,
        value: &mut Value,
        target: Target,
        base: &Source,
    ) -> Result<()> {
        self.inlined += 1;
        if self.inlined > MAX_INLINED || self.inlining.len() >= MAX_INLINED_DEPTH {
            return Err(SpecquakeError::parse(
                self.root.path(),
                "too many nested path item references",
            ));
        }
        if let Value::Object(object) = value {
            object.remove("$ref");
        }
        // References in these are relative to this file, not to the one with the target.
        self.visit(kind, value, base)?;
        let siblings = value.take();
        if self.inlining.contains(&target) {
            tracing::warn!("{}: a path item refers to itself", self.root);
            *value = siblings;
            return Ok(());
        }
        *value = self.get(&target).cloned().unwrap_or_default();
        let base = target.source.clone();
        self.inlining.push(target);
        self.visit(kind, value, &base)?;
        self.inlining.pop();
        if let (Value::Object(object), Value::Object(siblings)) = (value, siblings) {
            object.extend(siblings);
        }
        Ok(())
    }

    /// The target of a reference, if it exists and can be read.
    fn resolve(&mut self, base: &Source, reference: &str) -> Option<Target> {
        let target = Target::parse(base, reference)?;
        self.load(&target.source);
        self.get(&target).is_some().then_some(target)
    }

    fn load(&mut self, source: &Source) {
        if self.files.contains_key(source) {
            return;
        }
        let loaded = source.read_from(self.root).and_then(|content| {
            let value = crate::parser::parse_value(source.path(), &content)?;
            Ok((content, value))
        });
        let value = match loaded {
            Ok((content, value)) => {
                self.documents.push(Document {
                    source: source.clone(),
                    content,
                });
                Some(value)
            }
            Err(error) => {
                tracing::warn!("{}: {error}", self.root);
                None
            }
        };
        self.files.insert(source.clone(), value);
    }

    fn get(&self, target: &Target) -> Option<&Value> {
        self.files
            .get(&target.source)?
            .as_ref()?
            .pointer(&target.pointer)
    }

    /// The name of a target that already is a component of the specification.
    fn component_name(&self, target: &Target, section: &str) -> Option<String> {
        let token = target
            .pointer
            .strip_prefix("/components/")?
            .strip_prefix(section)?
            .strip_prefix('/')?;
        (target.source == *self.root && !token.contains('/')).then(|| decode_pointer_token(token))
    }

    /// Registers a target to be copied, and returns a stand-in for its name.
    fn copy(&mut self, kind: Kind, target: Target) -> String {
        let copy = (kind, target);
        let next = self.copies.len();
        let index = *self.indices.entry(copy.clone()).or_insert(next);
        if index == next {
            self.copies.push(copy);
            self.pending.push_back(index);
        }
        format!("{PLACEHOLDER}{index}")
    }

    fn finish(mut self, mut value: Value) -> Result<Linked> {
        let mut contents = Vec::new();
        while let Some(index) = self.pending.pop_front() {
            let (kind, target) = self.copies[index].clone();
            let mut content = self.get(&target).cloned().unwrap_or_default();
            self.visit(kind, &mut content, &target.source)?;
            contents.push(content);
        }

        let names = self.names(&value);
        let mut copied_schemas = BTreeMap::new();
        for (((kind, target), name), content) in self.copies.iter().zip(&names).zip(contents) {
            let Some(section) = section(*kind) else {
                continue;
            };
            if *kind == Kind::Schema {
                copied_schemas.insert(name.clone(), target.clone());
            }
            if !value["components"].is_object() {
                value["components"] = Value::Object(Map::new());
            }
            if !value["components"][section].is_object() {
                value["components"][section] = Value::Object(Map::new());
            }
            value["components"][section][name] = content;
        }
        if !self.copies.is_empty() {
            rename(Kind::Document, &mut value, &names);
        }
        Ok(Linked {
            value,
            documents: self.documents,
            copied_schemas,
        })
    }

    /// Names for the copies. `pet.yaml` and `models.yaml#/Pet` become `pet` and `Pet`, like
    /// bundling tools do, so that splitting up a specification changes as little as possible.
    /// Where that is ambiguous, the name is the full location.
    fn names(&self, value: &Value) -> Vec<String> {
        let short_name = |target: &Target| -> Option<String> {
            let mut tokens = target.pointer.rsplit('/');
            let last = tokens.next().unwrap_or_default();
            if last.is_empty() {
                let stem = target.source.path().file_stem()?;
                return Some(stem.to_str()?.to_string());
            }
            // Below a property or a list, the last part says too little.
            let parent = tokens.next().unwrap_or_default();
            let is_name = matches!(
                parent,
                "" | "schemas"
                    | "definitions"
                    | "$defs"
                    | "parameters"
                    | "headers"
                    | "requestBodies"
                    | "responses"
            );
            (is_name && last.parse::<usize>().is_err()).then(|| decode_pointer_token(last))
        };
        let shorts: Vec<_> = self.copies.iter().map(|(_, t)| short_name(t)).collect();
        let mut uses: BTreeMap<(Kind, &str), usize> = BTreeMap::new();
        for ((kind, _), short) in self.copies.iter().zip(&shorts) {
            if let Some(short) = short {
                *uses.entry((*kind, short)).or_default() += 1;
            }
        }
        let mut taken = BTreeSet::new();
        self.copies
            .iter()
            .zip(&shorts)
            .map(|((kind, target), short)| {
                let declared = |name: &str| {
                    section(*kind).is_some_and(|s| !value["components"][s][name].is_null())
                };
                let mut name = match short {
                    Some(short) if uses[&(*kind, short.as_str())] == 1 && !declared(short) => {
                        short.clone()
                    }
                    _ => self.location(target),
                };
                while declared(&name) || !taken.insert((*kind, name.clone())) {
                    name.push('\'');
                }
                name
            })
            .collect()
    }

    /// Where a target is, from the directory of the specification. This does not depend on the
    /// place or revision the specification is read from, so it is the same in both versions.
    fn location(&self, target: &Target) -> String {
        let file = if target.source == *self.root {
            String::new()
        } else {
            target.source.relative_to(self.root)
        };
        match target.pointer.as_str() {
            "" => file,
            pointer => format!("{file}#{pointer}"),
        }
    }
}

/// Marks a stand-in for a name that is not known yet. No real name contains it.
const PLACEHOLDER: char = '\0';

/// Replaces the stand-ins in references by the final names.
fn rename(kind: Kind, value: &mut Value, names: &[String]) {
    if let (Some(section), Some(reference)) =
        (section(kind), value.get("$ref").and_then(Value::as_str))
    {
        let prefix = format!("#/components/{section}/");
        let name = reference
            .strip_prefix(&prefix)
            .and_then(|name| name.strip_prefix(PLACEHOLDER))
            .and_then(|index| names.get(index.parse::<usize>().ok()?));
        if let Some(name) = name {
            value["$ref"] = format!("{prefix}{}", escape_pointer_token(name)).into();
        }
    }
    for (kind, child) in children(kind, value) {
        rename(kind, child, names);
    }
}

fn escape_pointer_token(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// References are URIs, so `{id}` in a pointer or a space in a file name can be escaped.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("/a~1%7Bid%7D"), "/a~1{id}");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%é"), "%é");
    }
}
