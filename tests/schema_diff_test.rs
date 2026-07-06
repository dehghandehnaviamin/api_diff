#![allow(clippy::expect_used)]

use api_diff::cache;
use api_diff::diff::{self, Severity};
use std::io::Write;
use tempfile::NamedTempFile;

fn write_spec(yaml: &str) -> NamedTempFile {
    let mut file = NamedTempFile::with_suffix(".yaml").expect("temp file");
    write!(file, "{yaml}").expect("write");
    file
}

#[test]
fn resolves_ref_and_detects_deep_schema_change() {
    let old_yaml = r#"openapi: 3.1.0
info:
  title: Ref Test
  version: 1.0.0
paths:
  /pets:
    get:
      responses:
        '200':
          description: ok
          content:
            application/json:
              schema:
                $ref: '#/components/schemas/Pet'
components:
  schemas:
    Pet:
      type: object
      required: [id, name]
      properties:
        id:
          type: integer
        name:
          type: string
          minLength: 1
"#;

    let new_yaml = r#"openapi: 3.1.0
info:
  title: Ref Test
  version: 2.0.0
paths:
  /pets:
    get:
      responses:
        '200':
          description: ok
          content:
            application/json:
              schema:
                $ref: '#/components/schemas/Pet'
components:
  schemas:
    Pet:
      type: object
      required: [id, name]
      properties:
        id:
          type: integer
        name:
          type: string
          minLength: 3
"#;

    let old = cache::get_or_parse(write_spec(old_yaml).path()).expect("parse old");
    let new = cache::get_or_parse(write_spec(new_yaml).path()).expect("parse new");
    let report = diff::compare(&old, &new).expect("compare");

    let min_length_change = report
        .changes
        .iter()
        .any(|c| c.path.contains("minLength") && c.severity == Severity::Warning);
    assert!(
        min_length_change,
        "expected minLength constraint change, got: {:?}",
        report
            .changes
            .iter()
            .map(|c| (&c.path, c.title.clone()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn detects_enum_value_removal_in_openapi_31_schema() {
    let old_yaml = r#"openapi: 3.1.0
info:
  title: Enum Test
  version: 1.0.0
paths: {}
components:
  schemas:
    Status:
      type: string
      enum: [pending, active, done]
"#;

    let new_yaml = r#"openapi: 3.1.0
info:
  title: Enum Test
  version: 2.0.0
paths: {}
components:
  schemas:
    Status:
      type: string
      enum: [pending, active]
"#;

    let old = cache::get_or_parse(write_spec(old_yaml).path()).expect("parse old");
    let new = cache::get_or_parse(write_spec(new_yaml).path()).expect("parse new");
    let report = diff::compare(&old, &new).expect("compare");

    let enum_change = report
        .changes
        .iter()
        .any(|c| c.title == "Enum values changed" && c.severity == Severity::Breaking);
    assert!(enum_change);
}

#[test]
fn compares_ref_target_swap_by_resolving_schemas() {
    let old_yaml = r#"openapi: 3.1.0
info:
  title: Swap Test
  version: 1.0.0
paths:
  /item:
    get:
      responses:
        '200':
          description: ok
          content:
            application/json:
              schema:
                $ref: '#/components/schemas/Cat'
components:
  schemas:
    Cat:
      type: object
      properties:
        meow:
          type: string
    Dog:
      type: object
      properties:
        bark:
          type: string
"#;

    let new_yaml = r#"openapi: 3.1.0
info:
  title: Swap Test
  version: 2.0.0
paths:
  /item:
    get:
      responses:
        '200':
          description: ok
          content:
            application/json:
              schema:
                $ref: '#/components/schemas/Dog'
components:
  schemas:
    Cat:
      type: object
      properties:
        meow:
          type: string
    Dog:
      type: object
      properties:
        bark:
          type: string
"#;

    let old = cache::get_or_parse(write_spec(old_yaml).path()).expect("parse old");
    let new = cache::get_or_parse(write_spec(new_yaml).path()).expect("parse new");
    let report = diff::compare(&old, &new).expect("compare");

    let property_removed = report
        .changes
        .iter()
        .any(|c| c.path.contains("meow") && c.severity == Severity::Breaking);
    let property_added = report
        .changes
        .iter()
        .any(|c| c.path.contains("bark") && c.kind == diff::ChangeKind::Added);
    assert!(
        property_removed,
        "expected meow property removal via ref resolution"
    );
    assert!(
        property_added,
        "expected bark property addition via ref resolution"
    );
}
