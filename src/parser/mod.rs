pub mod locate;
pub mod source;

use crate::errors::{ApiDiffError, Result};
use crate::utils::detect_format;
use locate::Locator;
use openapiv3::OpenAPI;
use source::Source;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ParsedSpec {
    /// How the specification was named, for messages.
    pub path: PathBuf,
    /// The file it was read from, without a git revision.
    pub file: PathBuf,
    /// The text it was read from.
    pub content: String,
    pub raw_version: String,
    pub spec: OpenAPI,
}

impl ParsedSpec {
    /// Line numbers for this specification. Building it parses the text again, so do it once
    /// and only when lines are needed.
    pub fn locator(&self) -> Option<Locator> {
        Locator::new(&self.content)
    }
}

/// Reads a specification from a path or a git `REVISION:PATH`.
pub fn parse_file(path: &Path) -> Result<ParsedSpec> {
    parse_source(&Source::from_arg(path)?)
}

pub fn parse_source(source: &Source) -> Result<ParsedSpec> {
    let mut spec = parse_content(Path::new(&source.to_string()), &source.read()?)?;
    spec.file = source.path().to_path_buf();
    Ok(spec)
}

pub fn parse_content(path: &Path, content: &str) -> Result<ParsedSpec> {
    let format = detect_format(path);
    let value: serde_json::Value =
        match format {
            "yaml" | "yml" => serde_yaml::from_str(content)
                .map_err(|e| ApiDiffError::parse(path, e.to_string()))?,
            "json" | "unknown" => serde_json::from_str(content)
                .map_err(|e| ApiDiffError::parse(path, e.to_string()))?,
            _ => {
                return Err(ApiDiffError::parse(
                    path,
                    format!("unsupported file format: {format}"),
                ));
            }
        };

    let raw_version = value
        .get("openapi")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    if !raw_version.starts_with("3.0") && !raw_version.starts_with("3.1") {
        return Err(ApiDiffError::UnsupportedVersion {
            path: path.to_path_buf(),
            version: raw_version,
        });
    }

    let spec: OpenAPI = serde_json::from_value(value).map_err(|e| {
        let hint = if raw_version.starts_with("3.1") {
            " (OpenAPI 3.1 support is limited: `type` arrays, numeric exclusiveMinimum/\
             exclusiveMaximum and documents without `paths` cannot be read yet)"
        } else {
            ""
        };
        ApiDiffError::parse(path, format!("{e}{hint}"))
    })?;

    Ok(ParsedSpec {
        path: path.to_path_buf(),
        file: path.to_path_buf(),
        content: content.to_string(),
        raw_version,
        spec,
    })
}
