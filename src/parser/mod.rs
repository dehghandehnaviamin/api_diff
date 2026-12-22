pub mod link;
pub mod locate;
pub mod source;
pub mod visit;

use crate::errors::{ApiDiffError, Result};
use crate::utils::detect_format;
use link::{Document, Target};
use locate::Locator;
use openapiv3::OpenAPI;
use source::Source;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ParsedSpec {
    /// How the specification was named, for messages.
    pub path: PathBuf,
    pub raw_version: String,
    /// The specification with everything it refers to in `components`.
    pub spec: OpenAPI,
    /// The files it was read from, starting with the one that was named.
    pub documents: Vec<Document>,
    /// Schemas that are in `components` only because something refers to them, with the place
    /// they came from.
    pub copied_schemas: BTreeMap<String, Target>,
}

impl ParsedSpec {
    /// Line numbers for this specification. Building it parses the text again, so do it once
    /// and only when lines are needed.
    pub fn locator(&self) -> Locator<'_> {
        Locator::new(&self.documents, &self.copied_schemas)
    }
}

/// Reads a specification from a path or a git `REVISION:PATH`, and the files it refers to.
pub fn parse_file(path: &Path) -> Result<ParsedSpec> {
    parse_source(&Source::from_arg(path)?)
}

pub fn parse_source(source: &Source) -> Result<ParsedSpec> {
    let source = source.pinned();
    parse(&source, &source.read()?)
}

/// Parses text as if it had been read from `path`.
pub fn parse_content(path: &Path, content: &str) -> Result<ParsedSpec> {
    parse(&Source::File(path.to_path_buf()), content)
}

pub(crate) fn parse_value(path: &Path, content: &str) -> Result<serde_json::Value> {
    match detect_format(path) {
        "json" => serde_json::from_str(content).map_err(|e| e.to_string()),
        // JSON is YAML too, so this is also right for names without an extension.
        _ => serde_yaml::from_str(content).map_err(|e| e.to_string()),
    }
    .map_err(|message| ApiDiffError::parse(path, message))
}

fn parse(source: &Source, content: &str) -> Result<ParsedSpec> {
    let path = PathBuf::from(source.to_string());
    let value = parse_value(source.path(), content)?;

    let raw_version = value
        .get("openapi")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    if !raw_version.starts_with("3.0") && !raw_version.starts_with("3.1") {
        return Err(ApiDiffError::UnsupportedVersion {
            path,
            version: raw_version,
        });
    }

    let linked = link::link(source, content, value)?;
    let spec: OpenAPI = serde_json::from_value(linked.value).map_err(|e| {
        let hint = if raw_version.starts_with("3.1") {
            " (OpenAPI 3.1 support is limited: `type` arrays, numeric exclusiveMinimum/\
             exclusiveMaximum and documents without `paths` cannot be read yet)"
        } else {
            ""
        };
        ApiDiffError::parse(&path, format!("{e}{hint}"))
    })?;

    Ok(ParsedSpec {
        path,
        raw_version,
        spec,
        documents: linked.documents,
        copied_schemas: linked.copied_schemas,
    })
}
