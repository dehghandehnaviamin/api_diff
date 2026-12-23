use crate::diff::Severity;
use crate::theme::Theme;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub ignore: Vec<IgnoreRule>,
    #[serde(default)]
    pub severity_overrides: HashMap<String, Severity>,
    #[serde(default)]
    pub theme: ThemeConfig,
    #[serde(default)]
    pub rules: RuleConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IgnoreRule {
    pub path: String,
    #[serde(default)]
    pub severity: Option<Severity>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeConfig {
    /// Theme of the HTML report when `--theme` is not given.
    #[serde(default)]
    pub default: Theme,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleConfig {
    /// Reports every `LIKELY_BREAKING` change as `BREAKING`, except where a severity
    /// override asks for another verdict.
    #[serde(default)]
    pub treat_likely_breaking_as_breaking: bool,
}

impl Config {
    pub fn load(path: &Path) -> crate::errors::Result<Self> {
        let content = std::fs::read_to_string(path).map_err(|source| {
            crate::errors::SpecquakeError::IoRead {
                path: path.to_path_buf(),
                source,
            }
        })?;
        toml::from_str(&content)
            .map_err(|e| crate::errors::SpecquakeError::Config(format!("{}: {e}", path.display())))
    }

    /// Loads the configuration from the working directory, if there is one.
    pub fn discover() -> crate::errors::Result<Option<Self>> {
        // specquake was called api_diff before 0.5.0.
        let candidates = [
            "specquake.toml",
            ".specquake.toml",
            "api_diff.toml",
            ".api_diff.toml",
        ];
        for candidate in candidates {
            let path = Path::new(candidate);
            if path.exists() {
                return Self::load(path).map(Some);
            }
        }
        Ok(None)
    }

    pub fn should_ignore(&self, path: &str, severity: Severity) -> bool {
        self.ignore.iter().any(|rule| {
            let path_match = path.contains(&rule.path) || regex_match(&rule.path, path);
            let severity_match = rule.severity.is_none() || rule.severity == Some(severity);
            path_match && severity_match
        })
    }

    pub fn severity_override(&self, path: &str) -> Option<Severity> {
        self.severity_overrides.get(path).copied()
    }
}

fn regex_match(pattern: &str, text: &str) -> bool {
    regex::Regex::new(pattern)
        .map(|re| re.is_match(text))
        .unwrap_or(false)
}
