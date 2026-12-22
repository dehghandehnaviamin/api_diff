//! Finds the line of a specification that a reported change is about.

use crate::diff::Change;
use crate::utils::normalize_path;
use std::collections::HashMap;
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

/// Line numbers of a specification.
#[derive(Debug, Clone)]
pub struct Locator {
    root: Rc<Node>,
}

/// A position while following a change path: the innermost known node and its line.
#[derive(Clone, Copy)]
struct Cursor<'a> {
    node: &'a Node,
    line: usize,
}

impl Locator {
    pub fn new(content: &str) -> Option<Self> {
        let root = build(content)?;
        Some(Self { root })
    }

    /// The 1-based line of a change. Something that is not in the document, such as a removed
    /// property, is placed at the closest parent that is.
    pub fn line(&self, change: &Change) -> usize {
        if change.path == "servers" {
            // Servers have no names, so the path does not say which one it is.
            let servers = self.enter(self.root(), "servers");
            let is_changed = |server: &Node| {
                let url = server.text_at("url");
                url.is_some() && url == change.new_value.as_deref()
            };
            return self.item(servers, is_changed).line;
        }
        self.line_of(&change.path)
    }

    fn root(&self) -> Cursor<'_> {
        Cursor {
            node: &self.root,
            line: self.root.line,
        }
    }

    fn line_of(&self, path: &str) -> usize {
        let root = self.root();
        if path.starts_with('/') {
            return self.endpoint(root, path).line;
        }
        if let Some(rest) = path.strip_prefix("components.schemas.") {
            let schemas = self.enter(self.enter(root, "components"), "schemas");
            return match longest_key(schemas.node, rest, &['.']) {
                Some((schema, rest)) => self.schema(schema, rest).line,
                None => schemas.line,
            };
        }
        if let Some(name) = path.strip_prefix("components.securitySchemes.") {
            let schemes = self.enter(self.enter(root, "components"), "securitySchemes");
            return self.enter(schemes, name).line;
        }
        if let Some(name) = path.strip_prefix("tags.") {
            return self
                .item(self.enter(root, "tags"), |tag| {
                    tag.text_at("name") == Some(name)
                })
                .line;
        }
        path.split('.')
            .fold(root, |cursor, key| self.enter(cursor, key))
            .line
    }

    fn endpoint<'a>(&'a self, root: Cursor<'a>, path: &str) -> Cursor<'a> {
        let paths = self.enter(root, "paths");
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
            .find(|(key, _, _)| normalize_path(key) == path)
            .map(|(_, line, node)| self.follow(Cursor { node, line: *line }))
        else {
            return paths;
        };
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
            let Some((response, rest)) = longest_key(responses.node, rest, &['.', ' ']) else {
                return responses;
            };
            let response = self.follow(response);
            if let Some(rest) = rest.strip_prefix(" header ") {
                let headers = self.enter(response, "headers");
                return match longest_key(headers.node, rest, &['.', ' ']) {
                    Some((header, rest)) => self.typed(header, rest),
                    None => headers,
                };
            }
            return self.content(response, rest);
        }
        operation
    }

    /// `rest` is the location and name of a parameter, then a path into its schema.
    fn parameter<'a>(&'a self, parameters: Cursor<'a>, rest: &str) -> Option<Cursor<'a>> {
        let (location, rest) = rest.split_once('.')?;
        let items = parameters.node.items().iter();
        items
            .map(|node| {
                self.follow(Cursor {
                    node,
                    line: node.line,
                })
            })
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
        match longest_key(content.node, rest, &['.']) {
            Some((media, "")) => media,
            Some((media, rest)) => self.schema(self.enter(media, "schema"), rest),
            None => content,
        }
    }

    /// Follows a path such as `.address.items.allOf[0].street.minLength`.
    fn schema<'a>(&'a self, start: Cursor<'a>, path: &str) -> Cursor<'a> {
        let mut cursor = start;
        let mut rest = path;
        while let Some(path) = rest.strip_prefix('.') {
            let schema = self.follow(cursor);
            let property = schema
                .node
                .get("properties")
                .and_then(|properties| longest_key(properties, path, &['.']));
            if let Some((next, after)) = property {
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
                // Not in this document. Keep the line of the reference that led here.
                return Cursor {
                    line: cursor.line,
                    ..schema
                };
            }
            cursor = index
                .and_then(|index| next.node.items().get(index))
                .map_or(next, |node| Cursor {
                    node,
                    line: node.line,
                });
            rest = after;
        }
        cursor
    }

    fn enter<'a>(&'a self, cursor: Cursor<'a>, key: &str) -> Cursor<'a> {
        let cursor = self.follow(cursor);
        let mut entries = cursor.node.entries().iter();
        entries
            .find(|(k, _, _)| k == key)
            .map_or(cursor, |(_, line, node)| Cursor { node, line: *line })
    }

    fn item<'a>(&'a self, list: Cursor<'a>, matches: impl Fn(&Node) -> bool) -> Cursor<'a> {
        let mut items = list.node.items().iter();
        items
            .find(|node| matches(node))
            .map_or(list, |node| Cursor {
                node,
                line: node.line,
            })
    }

    /// Moves to the target of a `$ref` within the document. Anything else stays put.
    fn follow<'a>(&'a self, start: Cursor<'a>) -> Cursor<'a> {
        let mut cursor = start;
        let mut seen = Vec::new();
        while let Some(pointer) = cursor
            .node
            .text_at("$ref")
            .and_then(|r| r.strip_prefix("#/"))
        {
            if seen.contains(&pointer) {
                return start;
            }
            seen.push(pointer);
            match self.at(pointer) {
                Some(target) => cursor = target,
                None => break,
            }
        }
        cursor
    }

    /// The target of a JSON Pointer, given without its leading slash.
    fn at(&self, pointer: &str) -> Option<Cursor<'_>> {
        let mut cursor = self.root();
        for token in pointer.split('/') {
            let key = crate::diff::resolve::decode_pointer_token(token);
            let mut entries = cursor.node.entries().iter();
            cursor = match entries.find(|(k, _, _)| *k == key) {
                Some((_, line, node)) => Cursor { node, line: *line },
                None => {
                    let node = cursor.node.items().get(key.parse::<usize>().ok()?)?;
                    Cursor {
                        node,
                        line: node.line,
                    }
                }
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
    node: &'a Node,
    path: &'p str,
    separators: &[char],
) -> Option<(Cursor<'a>, &'p str)> {
    let entries = node.entries().iter();
    entries
        .filter_map(|(key, line, node)| {
            let rest = after_key(path, key, separators)?;
            Some((Cursor { node, line: *line }, rest))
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

    #[test]
    fn finds_the_line_of_every_kind_of_change() {
        let locator = Locator::new(SPEC).expect("locator");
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
            assert_eq!(locator.line_of(path), line, "{path}");
        }
    }

    #[test]
    fn reads_json_and_survives_reference_cycles() {
        let locator = Locator::new(
            "{\n\t\"components\": {\n\t\t\"schemas\": {\n\t\t\t\"A\": { \"$ref\": \"#/components/schemas/B\" },\n\t\t\t\"B\": { \"$ref\": \"#/components/schemas/A\" }\n\t\t}\n\t}\n}",
        )
        .expect("locator");
        assert_eq!(locator.line_of("components.schemas.A.x"), 4);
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
        let locator = Locator::new(&spec).expect("locator");
        for schema in ["Base.allOf[1]", "Alias", "Item", "C0"] {
            let path = format!("components.schemas.{schema}.name");
            assert_eq!(locator.line_of(&path), 9, "{path}");
        }
    }
}
