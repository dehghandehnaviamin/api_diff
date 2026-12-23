//! Specifications that are split over several files, or that refer to places inside themselves.
#![allow(clippy::expect_used, clippy::panic)]

use openapiv3::ReferenceOr;
use specquake::diff::{self, DiffReport, Severity};
use specquake::parser::{parse_file, ParsedSpec};
use std::path::Path;

const ROOT: &str = r##"openapi: 3.0.3
info: { title: T, version: "1" }
paths:
  /pets/{id}:
    $ref: paths/pet.yaml
components:
  securitySchemes:
    key:
      $ref: "common.yaml#/securitySchemes/key"
"##;

const PATH: &str = r##"get:
  parameters:
    - $ref: "../common.yaml#/parameters/Id"
  responses:
    "200":
      description: ok
      content:
        application/json:
          schema:
            $ref: "../models/pet.json"
    default:
      $ref: "../common.yaml#/responses/Error"
"##;

const PET: &str = r##"{
  "type": "object",
  "properties": {
    "name": { "type": "string" },
    "parent": { "$ref": "pet.json" },
    "owner": { "$ref": "#/definitions/Owner" }
  },
  "definitions": {
    "Owner": { "type": "object", "properties": { "email": { "type": "string" } } }
  }
}
"##;

const COMMON: &str = r##"securitySchemes:
  key: { type: apiKey, in: header, name: X-Key }
parameters:
  Id:
    name: id
    in: path
    required: true
    schema: { type: string }
responses:
  Error:
    description: error
    content:
      application/json:
        schema:
          type: object
          properties:
            code: { type: integer }
"##;

/// Writes the split specification, with `edit` applied to every file.
fn split(dir: &Path, edit: impl Fn(&str) -> String) -> ParsedSpec {
    for (name, content) in [
        ("openapi.yaml", ROOT),
        ("paths/pet.yaml", PATH),
        ("models/pet.json", PET),
        ("common.yaml", COMMON),
    ] {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, edit(content)).expect("write");
    }
    parse_file(&dir.join("openapi.yaml")).expect("parse")
}

fn compare(old: &ParsedSpec, new: &ParsedSpec) -> DiffReport {
    diff::compare(old, new).expect("compare")
}

fn breaking(report: &DiffReport) -> Vec<&str> {
    report.breaking_changes().map(|c| c.path.as_str()).collect()
}

#[test]
fn follows_references_to_other_files() {
    let (old, new) = (tempfile::tempdir(), tempfile::tempdir());
    let (old, new) = (old.expect("old"), new.expect("new"));
    let base = split(old.path(), str::to_string);
    assert_eq!(base.documents.len(), 4);

    let same = split(new.path(), str::to_string);
    assert_eq!(compare(&base, &same).changes.len(), 0);

    for (from, to, path) in [
        ("\"email\"", "\"mail\"", "components.schemas.Owner.email"),
        ("\"name\"", "\"title\"", "components.schemas.pet.name"),
        (
            "schema: { type: string }",
            "schema: { type: integer }",
            "/pets/{id} [GET] parameter path.id",
        ),
        (
            "integer }",
            "string }",
            "/pets/{id} [GET] response default.application/json.code",
        ),
    ] {
        let edited = split(new.path(), |content| content.replace(from, to));
        let report = compare(&base, &edited);
        assert_eq!(breaking(&report), [path], "{:?}", report.changes);
    }

    let edited = split(new.path(), |content| content.replace("X-Key", "X-Token"));
    let report = compare(&base, &edited);
    assert_eq!(report.changes.len(), 1);
    assert_eq!(report.changes[0].path, "components.securitySchemes.key");
}

#[test]
fn splitting_a_specification_up_is_not_a_change() {
    let single = r##"openapi: 3.0.3
info: { title: T, version: "1" }
paths:
  /pets:
    get:
      responses:
        "200":
          description: ok
          content:
            application/json:
              schema: { $ref: "#/components/schemas/Pet" }
components:
  schemas:
    Pet: { type: object, properties: { name: { type: string } } }
"##;
    let dir = tempfile::tempdir().expect("tempdir");
    let write = |name: &str, content: &str| {
        std::fs::write(dir.path().join(name), content).expect("write");
    };
    write("single.yaml", single);
    let (head, schemas) = single.split_once("components:").expect("components");
    write(
        "split.yaml",
        &head.replace("#/components/schemas/Pet", "models.yaml#/schemas/Pet"),
    );
    write("models.yaml", schemas.trim_start_matches('\n'));

    let parse = |name: &str| parse_file(&dir.path().join(name)).expect("parse");
    let report = compare(&parse("single.yaml"), &parse("split.yaml"));
    assert_eq!(report.changes.len(), 0, "{:?}", report.changes);
}

#[test]
fn names_that_clash_are_told_apart() {
    let dir = tempfile::tempdir().expect("tempdir");
    let write = |name: &str, content: &str| {
        std::fs::write(dir.path().join(name), content).expect("write");
    };
    let spec = |second: &str| {
        write(
            "spec.yaml",
            &format!(
                r##"openapi: 3.0.3
info: {{ title: T, version: "1" }}
paths:
  /a:
    get:
      responses:
        "200":
          description: ok
          content:
            application/json: {{ schema: {{ $ref: "a.yaml#/Error" }} }}
            application/xml: {{ schema: {{ $ref: "{second}#/Error" }} }}
"##
            ),
        );
        parse_file(&dir.path().join("spec.yaml")).expect("parse")
    };
    write(
        "a.yaml",
        "Error: { type: object, properties: { a: { type: string } } }\n",
    );
    write(
        "b.yaml",
        "Error: { type: object, properties: { b: { type: string } } }\n",
    );

    let both = spec("b.yaml");
    let names: Vec<_> = both.copied_schemas.keys().map(String::as_str).collect();
    assert_eq!(names, ["a.yaml#/Error", "b.yaml#/Error"]);

    // The names change once there is no clash, but what clients see for /a does not.
    let report = compare(&both, &spec("a.yaml"));
    assert_eq!(
        breaking(&report),
        ["/a [GET] response 200.application/xml.b"]
    );
}

#[test]
fn follows_references_into_the_middle_of_the_document() {
    let spec = |ty: &str| {
        let spec = serde_json::json!({
            "openapi": "3.0.3",
            "info": { "title": "T", "version": "1" },
            "paths": {
                "/a/{id}": { "get": { "responses": { "200": {
                    "description": "ok",
                    "content": { "application/json": { "schema": {
                        "type": "object", "properties": { "x": { "type": ty } },
                    } } },
                } } } },
                "/b": { "get": { "responses": { "200": {
                    "description": "ok",
                    "content": { "application/json": { "schema": {
                        "$ref": "#/paths/~1a~1%7Bid%7D/get/responses/200/content/application~1json/schema",
                    } } },
                } } } },
            },
        });
        specquake::parser::parse_content(Path::new("spec.json"), &spec.to_string()).expect("parse")
    };
    let report = compare(&spec("string"), &spec("integer"));
    assert_eq!(report.compatibility.breaking_count, 2);
    assert!(report.breaking_changes().all(|c| c.path.ends_with(".x")));
}

#[test]
fn callbacks_can_be_references_and_cycles_end() {
    let dir = tempfile::tempdir().expect("tempdir");
    let write = |name: &str, content: &str| {
        std::fs::write(dir.path().join(name), content).expect("write");
    };
    write(
        "spec.yaml",
        "openapi: 3.0.3\ninfo: { title: T, version: '1' }\npaths: { /a: { $ref: item.yaml } }\n",
    );
    write(
        "item.yaml",
        r##"post:
  callbacks:
    done: { $ref: "#/x-callback" }
  requestBody:
    content: { application/json: { schema: { $ref: loop.yaml } } }
  responses: {}
x-callback:
  "{$request.body#/url}": { $ref: item.yaml }
"##,
    );
    write("loop.yaml", "$ref: loop.yaml\n");
    let spec = parse_file(&dir.path().join("spec.yaml")).expect("parse");
    assert_eq!(compare(&spec, &spec).changes.len(), 0);
    let ReferenceOr::Item(item) = &spec.spec.paths.paths["/a"] else {
        panic!("the path item was not replaced");
    };
    let callback = &item.post.as_ref().expect("post").callbacks["done"];
    assert_eq!(
        callback.keys().collect::<Vec<_>>(),
        ["{$request.body#/url}"]
    );
}

#[test]
fn fields_next_to_a_reference_keep_their_own_base() {
    let dir = tempfile::tempdir().expect("tempdir");
    let write = |name: &str, content: &str| {
        std::fs::write(dir.path().join(name), content).expect("write");
    };
    std::fs::create_dir(dir.path().join("items")).expect("mkdir");
    write(
        "spec.yaml",
        "openapi: 3.0.3\ninfo: { title: T, version: '1' }\npaths: { /a: { $ref: items/a.yaml, parameters: [{ $ref: id.yaml }] } }\n",
    );
    write("items/a.yaml", "get: { responses: {} }\n");
    write(
        "id.yaml",
        "{ name: id, in: query, schema: { type: string } }\n",
    );
    let old = parse_file(&dir.path().join("spec.yaml")).expect("parse");
    assert_eq!(old.documents.len(), 3);
    write(
        "id.yaml",
        "{ name: id, in: query, schema: { type: integer } }\n",
    );
    let new = parse_file(&dir.path().join("spec.yaml")).expect("parse");
    let report = compare(&old, &new);
    assert_eq!(report.changes.len(), 1);
    assert_eq!(report.changes[0].path, "/a [GET] parameter query.id");
}

#[test]
fn long_chains_of_path_items_are_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    for i in 0..5000 {
        let content = format!("$ref: item{}.yaml\n", i + 1);
        std::fs::write(dir.path().join(format!("item{i}.yaml")), content).expect("write");
    }
    let spec =
        "openapi: 3.0.3\ninfo: { title: T, version: '1' }\npaths: { /a: { $ref: item0.yaml } }\n";
    std::fs::write(dir.path().join("spec.yaml"), spec).expect("write");
    assert!(parse_file(&dir.path().join("spec.yaml")).is_err());
}

#[test]
fn does_not_read_files_elsewhere() {
    let dir = tempfile::tempdir().expect("tempdir");
    let api = dir.path().join("api");
    std::fs::create_dir(&api).expect("mkdir");
    std::fs::write(dir.path().join("secret.yaml"), "type: object\n").expect("write");
    let spec = |reference: &str| {
        let spec = format!(
            "openapi: 3.0.3\ninfo: {{ title: T, version: '1' }}\npaths: {{}}\ncomponents: {{ schemas: {{ A: {{ $ref: '{reference}' }} }} }}\n"
        );
        std::fs::write(api.join("spec.yaml"), spec).expect("write");
        parse_file(&api.join("spec.yaml")).expect("parse")
    };
    let absolute = dir.path().join("secret.yaml");
    let absolute = absolute.to_str().expect("utf-8").replace('\\', "/");
    for reference in [
        "../secret.yaml",
        &absolute,
        "https://example.com/secret.yaml",
    ] {
        let parsed = spec(reference);
        assert_eq!(parsed.documents.len(), 1, "{reference}");
        let report = compare(&parsed, &spec("missing.yaml"));
        assert_eq!(report.changes.len(), 1, "{reference}");
        assert_eq!(report.changes[0].severity, Severity::LikelyBreaking);
    }

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("../secret.yaml", api.join("link.yaml")).expect("symlink");
        assert_eq!(spec("link.yaml").documents.len(), 1);
    }
}
