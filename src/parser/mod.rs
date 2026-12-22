use crate::errors::{ApiDiffError, Result};
use crate::utils::detect_format;
use openapiv3::OpenAPI;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ParsedSpec {
    pub path: PathBuf,
    pub raw_version: String,
    pub spec: OpenAPI,
}

pub fn parse_file(path: &Path) -> Result<ParsedSpec> {
    let content = fs::read_to_string(path).map_err(|source| ApiDiffError::IoRead {
        path: path.to_path_buf(),
        source,
    })?;
    parse_content(path, &content)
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
        raw_version,
        spec,
    })
}
