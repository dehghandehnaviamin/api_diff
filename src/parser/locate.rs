//! Finds the line of a specification that a reported change is about.

use crate::diff::Change;
use crate::parser::link::{Document, Target};
use crate::parser::source::Source;
use crate::utils::normalize_path;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::rc::Rc;
use yaml_rust2::parser::{Event, Parser};

/// A parsed document that remembers where everything is. JSON is read as YAML.
#[derive(Debug, Clone)]
struct Node {
    line: usize,
    content: Content,
}

#[derive(Debug, Clone)]
enum Content {
    Scalar(String),
    Sequence(Vec<Rc<Node>>),
    /// Keys with the line each one is on, which is not always the line of its value.
    Mapping(Vec<(String, usize, Rc<Node>)>),
}

impl Node {
    fn entries(&self) -> &[(String, usize, Rc<Node>)] {
        match &self.content {
            Content::Mapping(entries) => entries,
            _ => &[],
        }
    }

    fn items(&self) -> &[Rc<Node>] {
        match &self.content {
            Content::Sequence(items) => items,
            _ => &[],
        }
    }

    fn text(&self) -> Option<&str> {
        match &self.content {
            Content::Scalar(text) => Some(text),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&Node> {
        let mut entries = self.entries().iter();
        entries.find(|(k, _, _)| k == key).map(|(_, _, v)| &**v)
    }

    fn text_at(&self, key: &str) -> Option<&str> {
        self.get(key)?.text()
    }
}

/// Line numbers of a specification and the files it refers to.
#[derive(Debug, Clone)]
pub struct Locator<'s> {
    /// Files that could not be read as YAML are left out, but never the first one.
    files: Vec<(&'s Source, Rc<Node>)>,
    copied_schemas: &'s BTreeMap<String, Target>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location<'s> {
    pub file: &'s Path,
    /// Counted from 1.
    pub line: usize,
}

/// A position while following a change path: the innermost known node and its line.
#[derive(Clone, Copy)]
struct Cursor<'a> {
    file: &'a Source,
    node: &'a Node,
    line: usize,
}

impl<'a> Cursor<'a> {
    fn to(self, node: &'a Node, line: usize) -> Self {
        Self { node, line, ..self }
    }

    /// Moves to an item of a list, which starts on the line of its first field.
    fn to_item(self, node: &'a Node) -> Self {
        self.to(node, node.line)
    }
}

impl<'s> Locator<'s> {
    pub fn new(documents: &'s [Document], copied_schemas: &'s BTreeMap<String, Target>) -> Self {
        let empty = || {
            Rc::new(Node {
                line: 1,
                content: Content::Scalar(String::new()),
            })
        };
        let mut files = Vec::new();
        for (index, document) in documents.iter().enumerate() {
            match build(&document.content) {
                Some(node) => files.push((&document.source, node)),
                None if index == 0 => files.push((&document.source, empty())),
                None => {}
            }
        }
        Self {
            files,
            copied_schemas,
        }
    }

    /// Where a change is. Something that is not in the specification, such as a removed
    /// property, is placed at the closest parent that is.
    pub fn locate(&self, change: &Change) -> Option<Location<'_>> {
        let root = self.root()?;
        let cursor = if change.path == "servers" {
            // Servers have no names, so the path does not say which one it is.
            self.item(self.enter(root, "servers"), |server| {
                let url = server.text_at("url");
                url.is_some() && url == change.new_value.as_deref()
            })
        } else {
            self.find(root, &change.path)
        };
        Some(Location {
            file: cursor.file.path(),
            line: cursor.line,
        })
    }

    fn root(&self) -> Option<Cursor<'_>> {
        self.files.first().map(|(source, node)| Cursor {
            file: source,
            node,
            line: node.line,
        })
    }

    fn find<'a>(&'a self, root: Cursor<'a>, path: &str) -> Cursor<'a> {
        if path.starts_with('/') {
            return self.endpoint(self.enter(root, "paths"), path);
        }
        if let Some(rest) = path.strip_prefix("components.schemas.") {
            let copied = self
                .copied_schemas
                .iter()
                .filter_map(|(name, target)| Some((target, after_key(rest, name, &['.'])?)))
                .min_by_key(|(_, rest)| rest.len())
                .and_then(|(target, rest)| Some((self.target(target)?, rest)));
            let schemas = self.enter(self.enter(root, "components"), "schemas");
            return match copied.or_else(|| longest_key(schemas, rest, &['.'])) {
                Some((schema, rest)) => self.schema(schema, rest),
                None => schemas,
            };
        }
        if let Some(path) = path.strip_prefix("webhooks.") {
            return self.endpoint(self.enter(root, "webhooks"), path);
        }
        if let Some(name) = path.strip_prefix("components.securitySchemes.") {
            let schemes = self.enter(self.enter(root, "components"), "securitySchemes");
            return self.enter(schemes, name);
        }
        if let Some(name) = path.strip_prefix("tags.") {
            return self.item(self.enter(root, "tags"), |tag| {
                tag.text_at("name") == Some(name)
            });
        }
        path.split('.')
            .fold(root, |cursor, key| self.enter(cursor, key))
    }

    /// `paths` is the object that has the path items.
    fn endpoint<'a>(&'a self, paths: Cursor<'a>, path: &str) -> Cursor<'a> {
        // A path can contain ` [` itself, so split where a method follows.
        let (path, rest) = path
            .match_indices(" [")
            .map(|(at, _)| path.split_at(at))
            .find(|(_, rest)| method(rest).is_some())
            .unwrap_or((path, ""));
        let Some(item) = paths
            .node
            .entries()
            .iter()
            .find(|(key, _, _)| key == path || normalize_path(key) == path)
            .map(|(_, line, node)| paths.to(node, *line))
        else {
            return paths;
        };
        self.path_item(item, rest)
    }

    /// `rest` starts with ` [GET]` and continues into that operation.
    fn path_item<'a>(&'a self, item: Cursor<'a>, rest: &str) -> Cursor<'a> {
        let item = self.follow(item);
        let Some((method, rest)) = method(rest) else {
            return item;
        };
        let operation = self.enter(item, &method);

        if let Some(rest) = rest.strip_prefix("parameter ") {
            return [operation, item]
                .into_iter()
                .find_map(|owner| self.parameter(self.enter(owner, "parameters"), rest))
                .unwrap_or_else(|| self.enter(operation, "parameters"));
        }
        if let Some(rest) = rest.strip_prefix("requestBody") {
            return self.content(self.enter(operation, "requestBody"), rest);
        }
        if let Some(rest) = rest.strip_prefix("response ") {
            let responses = self.enter(operation, "responses");
            let Some((response, rest)) = longest_key(responses, rest, &['.', ' ']) else {
                return responses;
            };
            let response = self.follow(response);
            if let Some(rest) = rest.strip_prefix(" header ") {
                let headers = self.enter(response, "headers");
                return match longest_key(headers, rest, &['.', ' ']) {
                    Some((header, rest)) => self.typed(header, rest),
                    None => headers,
                };
            }
            return self.content(response, rest);
        }
        if let Some(rest) = rest.strip_prefix("callback ") {
            let callbacks = self.enter(operation, "callbacks");
            let Some((callback, rest)) = longest_key(callbacks, rest, &[' ']) else {
                return callbacks;
            };
            let callback = self.follow(callback);
            return match longest_key(callback, rest.trim_start(), &[' ']) {
                Some((item, rest)) => self.path_item(item, rest),
                None => callback,
            };
        }
        operation
    }

    /// `rest` is the location and name of a parameter, then a path into its schema.
    fn parameter<'a>(&'a self, parameters: Cursor<'a>, rest: &str) -> Option<Cursor<'a>> {
        let (location, rest) = rest.split_once('.')?;
        let items = parameters.node.items().iter();
        items
            .map(|node| self.follow(parameters.to_item(node)))
            .filter(|p| p.node.text_at("in") == Some(location))
            .filter_map(|p| {
                let name = p.node.text_at("name")?;
                Some((name.len(), p, after_key(rest, name, &['.', ' '])?))
            })
            .max_by_key(|(length, _, _)| *length)
            .map(|(_, parameter, rest)| self.typed(parameter, rest))
    }

    /// Continues into something that has either a `schema` or `content`.
    fn typed<'a>(&'a self, owner: Cursor<'a>, rest: &str) -> Cursor<'a> {
        let owner = self.follow(owner);
        if rest.is_empty() {
            owner
        } else if owner.node.get("schema").is_some() {
            self.schema(self.enter(owner, "schema"), rest)
        } else {
            self.content(owner, rest)
        }
    }

    /// `rest` starts with `.` and a media type, or with ` mediaType ` and one.
    fn content<'a>(&'a self, owner: Cursor<'a>, rest: &str) -> Cursor<'a> {
        let Some(rest) = rest
            .strip_prefix('.')
            .or_else(|| rest.strip_prefix(" mediaType "))
        else {
            return owner;
        };
        let content = self.enter(owner, "content");
        match longest_key(content, rest, &['.']) {
            Some((media, "")) => media,
            Some((media, rest)) => self.schema(self.enter(media, "schema"), rest),
            None => content,
        }
    }

    /// Follows a path such as `.address.items.allOf[0].street.minLength`.
    fn schema<'a>(&'a self, start: Cursor<'a>, path: &str) -> Cursor<'a> {
        /// Enough for branches of branches, while recursive schemas still come to an end.
        const MAX_BRANCH_DEPTH: usize = 4;
        self.schema_within(start, path, MAX_BRANCH_DEPTH)
    }

    fn schema_within<'a>(&'a self, start: Cursor<'a>, path: &str, depth: usize) -> Cursor<'a> {
        let mut cursor = start;
        let mut rest = path;
        while let Some(path) = rest.strip_prefix('.') {
            let schema = self.follow(cursor);
            let named = |keyword: &str, path| {
                let entries = schema.node.get(keyword)?;
                longest_key(schema.to_item(entries), path, &['.'])
            };
            let keyed = ["patternProperties", "dependentSchemas"]
                .into_iter()
                .find_map(|keyword| named(keyword, path.strip_prefix(keyword)?.strip_prefix('.')?));
            if let Some((next, after)) = named("properties", path).or(keyed) {
                (cursor, rest) = (next, after);
                continue;
            }
            let end = path.find('.').unwrap_or(path.len());
            let (key, after) = path.split_at(end);
            let (key, index) = match key.strip_suffix(']').and_then(|k| k.split_once('[')) {
                Some((key, index)) => (key, index.parse::<usize>().ok()),
                None => (key, None),
            };
            let next = self.enter(schema, key);
            if std::ptr::eq(next.node, schema.node) {
                // A branch that is merged into the schema when it is read is not in the path.
                let mut branches = ["allOf", "anyOf", "oneOf"]
                    .into_iter()
                    .filter_map(|keyword| schema.node.get(keyword))
                    .flat_map(Node::items)
                    .map(|branch| schema.to_item(branch));
                // Otherwise, stay at the reference that led here, if there was one.
                return branches
                    .find_map(|branch| {
                        let found = self.schema_within(branch, rest, depth.checked_sub(1)?);
                        (!std::ptr::eq(found.node, branch.node)).then_some(found)
                    })
                    .unwrap_or(cursor);
            }
            cursor = index
                .and_then(|index| next.node.items().get(index))
                .map_or(next, |node| next.to_item(node));
            rest = after;
        }
        cursor
    }

    fn enter<'a>(&'a self, cursor: Cursor<'a>, key: &str) -> Cursor<'a> {
        let cursor = self.follow(cursor);
        let mut entries = cursor.node.entries().iter();
        entries
            .find(|(k, _, _)| k == key)
            .map_or(cursor, |(_, line, node)| cursor.to(node, *line))
    }

    fn item<'a>(&'a self, list: Cursor<'a>, matches: impl Fn(&Node) -> bool) -> Cursor<'a> {
        let mut items = list.node.items().iter();
        items
            .find(|node| matches(node))
            .map_or(list, |node| list.to_item(node))
    }

    /// Moves to the target of a `$ref`. Anything else stays put.
    fn follow<'a>(&'a self, start: Cursor<'a>) -> Cursor<'a> {
        let mut cursor = start;
        let mut seen = Vec::new();
        while let Some(reference) = cursor.node.text_at("$ref") {
            let Some(target) = Target::parse(cursor.file, reference) else {
                break;
            };
            if seen.contains(&target) {
                return start;
            }
            match self.target(&target) {
                Some(next) => cursor = next,
                None => break,
            }
            seen.push(target);
        }
        cursor
    }

    fn target(&self, target: &Target) -> Option<Cursor<'_>> {
        let (file, node) = self
            .files
            .iter()
            .find(|(file, _)| **file == target.source)?;
        let mut cursor = Cursor {
            file,
            node,
            line: node.line,
        };
        for token in target.pointer.split('/').skip(1) {
            let key = crate::diff::resolve::decode_pointer_token(token);
            let mut entries = cursor.node.entries().iter();
            cursor = match entries.find(|(k, _, _)| *k == key) {
                Some((_, line, node)) => cursor.to(node, *line),
                None => cursor.to_item(cursor.node.items().get(key.parse::<usize>().ok()?)?),
            };
        }
        Some(cursor)
    }
}

/// Splits ` [GET] rest` into the lowercase method and what follows it.
fn method(text: &str) -> Option<(String, &str)> {
    let (method, rest) = text.strip_prefix(" [")?.split_once(']')?;
    let known = [
        "GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "HEAD", "TRACE",
    ];
    known
        .contains(&method)
        .then(|| (method.to_lowercase(), rest.trim_start()))
}

/// What follows `key` in `path`, if `path` starts with it and a separator or the end is next.
fn after_key<'p>(path: &'p str, key: &str, separators: &[char]) -> Option<&'p str> {
    path.strip_prefix(key)
        .filter(|rest| rest.is_empty() || rest.starts_with(separators))
}

/// The entry whose key `path` starts with. Keys can contain separators, so the longest wins.
fn longest_key<'a, 'p>(
    parent: Cursor<'a>,
    path: &'p str,
    separators: &[char],
) -> Option<(Cursor<'a>, &'p str)> {
    let entries = parent.node.entries().iter();
    entries
        .filter_map(|(key, line, node)| {
            let rest = after_key(path, key, separators)?;
            Some((parent.to(node, *line), rest))
        })
        .min_by_key(|(_, rest)| rest.len())
}

fn build(content: &str) -> Option<Rc<Node>> {
    /// A collection that is still being read, with the pending key of a mapping.
    struct Open {
        node: Node,
        key: Option<(String, usize)>,
        anchor: usize,
    }

    let mut parser = Parser::new_from_str(content);
    let mut open: Vec<Open> = Vec::new();
    // Anchor 0 stands for no anchor. Aliases share the node they refer to.
    let mut anchors: HashMap<usize, Rc<Node>> = HashMap::new();
    loop {
        let (event, mark) = parser.next_token().ok()?;
        let line = mark.line();
        let (node, anchor) = match event {
            Event::Scalar(text, _, anchor, _) => {
                let content = Content::Scalar(text);
                (Rc::new(Node { line, content }), anchor)
            }
            Event::Alias(anchor) => (Rc::clone(anchors.get(&anchor)?), 0),
            Event::SequenceStart(anchor, _) => {
                let content = Content::Sequence(Vec::new());
                let node = Node { line, content };
                open.push(Open {
                    node,
                    key: None,
                    anchor,
                });
                continue;
            }
            Event::MappingStart(anchor, _) => {
                let content = Content::Mapping(Vec::new());
                let node = Node { line, content };
                open.push(Open {
                    node,
                    key: None,
                    anchor,
                });
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let closed = open.pop()?;
                (Rc::new(closed.node), closed.anchor)
            }
            Event::StreamEnd => return None,
            _ => continue,
        };
        if anchor != 0 {
            anchors.insert(anchor, Rc::clone(&node));
        }
        match open.last_mut() {
            Some(parent) => attach(&mut parent.node, &mut parent.key, node, line),
            None => return Some(node),
        }
    }
}

/// Adds a finished node to its parent. In a mapping, every other node is a key.
fn attach(parent: &mut Node, key: &mut Option<(String, usize)>, node: Rc<Node>, line: usize) {
    match &mut parent.content {
        Content::Sequence(items) => items.push(node),
        Content::Mapping(entries) => match key.take() {
            Some((name, line)) => entries.push((name, line, node)),
            None => *key = Some((node.text().unwrap_or_default().to_string(), line)),
        },
        Content::Scalar(_) => {}
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const SPEC: &str = r##"openapi: 3.0.3
info:
  title: T
  version: "1"
tags:
  - name: a
  - name: b
paths:
  /pets/{id}:
    parameters:
      - $ref: "#/components/parameters/Id"
    get:
      parameters:
        - name: filter.by
          in: query
          schema:
            type: string
            maxLength: 5
      responses:
        "200":
          description: ok
          headers:
            X-Rate:
              schema: { type: integer }
          content:
            application/vnd.a+json:
              schema:
                $ref: "#/components/schemas/Pet"
components:
  parameters:
    Id:
      name: id
      in: path
      required: true
      schema:
        type: string
  schemas:
    Pet:
      type: object
      properties:
        name: { type: string }
        items:
          type: array
          items:
            allOf:
              - type: object
              - type: object
                properties:
                  deep.key: { type: string }
"##;

    fn line_of(content: &str, path: &str) -> usize {
        let documents = [Document {
            source: Source::File("spec.yaml".into()),
            content: content.into(),
        }];
        let copied = BTreeMap::new();
        let locator = Locator::new(&documents, &copied);
        locator.find(locator.root().expect("root"), path).line
    }

    #[test]
    fn finds_the_line_of_every_kind_of_change() {
        for (path, line) in [
            ("info.title", 3),
            ("servers", 1),
            ("tags.b", 7),
            ("/pets/{id}", 9),
            ("/gone", 8),
            ("/pets/{id} [GET]", 12),
            ("/pets/{id} [POST]", 9),
            ("/pets/{id} [GET] parameter query.filter.by", 14),
            ("/pets/{id} [GET] parameter query.filter.by.maxLength", 18),
            ("/pets/{id} [GET] parameter query.gone", 13),
            ("/pets/{id} [GET] parameter path.id", 31),
            ("/pets/{id} [GET] response 200", 20),
            ("/pets/{id} [GET] response 404", 19),
            ("/pets/{id} [GET] response 200 header X-Rate", 23),
            (
                "/pets/{id} [GET] response 200 mediaType application/vnd.a+json",
                26,
            ),
            (
                "/pets/{id} [GET] response 200.application/vnd.a+json.name",
                41,
            ),
            ("components.schemas.Pet", 38),
            ("components.schemas.Pet.items", 42),
            ("components.schemas.Pet.items.items.allOf[1].deep.key", 49),
            ("components.schemas.Pet.gone", 38),
            ("components.schemas.Gone", 37),
        ] {
            assert_eq!(line_of(SPEC, path), line, "{path}");
        }
    }

    #[test]
    fn finds_what_3_1_adds() {
        let spec = r##"openapi: 3.1.0
webhooks:
  new.pet:
    post:
      requestBody:
        content:
          application/json:
            schema:
              anyOf:
                - type: "null"
                - type: object
                  properties:
                    name: { type: string }
paths:
  /a:
    post:
      callbacks:
        done:
          "{$request.body#/url}":
            post:
              requestBody:
                content:
                  application/json:
                    schema:
                      prefixItems:
                        - type: string
                        - type: object
                          patternProperties:
                            "^x.y":
                              maxLength: 5
"##;
        let callback = "/a [POST] callback done {$request.body#/url}";
        for (path, line) in [
            ("webhooks.gone", 2),
            ("webhooks.new.pet", 3),
            ("webhooks.new.pet [POST]", 4),
            ("webhooks.new.pet [POST] requestBody.application/json.name", 13),
            ("/a [POST] callback gone {$url}", 17),
            (callback, 19),
            (&format!("{callback} [POST]"), 20),
            (
                &format!("{callback} [POST] requestBody.application/json.prefixItems[1].patternProperties.^x.y.maxLength"),
                30,
            ),
        ] {
            assert_eq!(line_of(spec, path), line, "{path}");
        }
        let cycle = "components:\n  schemas:\n    A: { allOf: [{ $ref: '#/components/schemas/A' }, { $ref: '#/components/schemas/A' }] }\n";
        assert_eq!(line_of(cycle, "components.schemas.A.x"), 3);
    }

    #[test]
    fn reads_json_and_survives_reference_cycles() {
        let spec = "{\n\t\"components\": {\n\t\t\"schemas\": {\n\t\t\t\"A\": { \"$ref\": \"#/components/schemas/B\" },\n\t\t\t\"B\": { \"$ref\": \"#/components/schemas/A\" }\n\t\t}\n\t}\n}";
        assert_eq!(line_of(spec, "components.schemas.A.x"), 4);
    }

    #[test]
    fn follows_aliases_list_items_and_long_reference_chains() {
        let mut spec = String::from(
            r##"components:
  schemas:
    Base:
      allOf:
        - type: object
        - &shared
          type: object
          properties:
            name: { type: string }
    Alias: *shared
    Item: { $ref: "#/components/schemas/Base/allOf/1" }
"##,
        );
        for i in 0..50 {
            spec.push_str(&format!(
                "    C{i}: {{ $ref: '#/components/schemas/C{}' }}\n",
                i + 1
            ));
        }
        spec.push_str("    C50: { $ref: '#/components/schemas/Item' }\n");
        for schema in ["Base.allOf[1]", "Alias", "Item", "C0"] {
            let path = format!("components.schemas.{schema}.name");
            assert_eq!(line_of(&spec, &path), 9, "{path}");
        }
    }
}
