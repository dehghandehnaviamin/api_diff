use serde::{Deserialize, Serialize};

/// Ordered from the most severe to the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    Breaking,
    LikelyBreaking,
    Warning,
    Safe,
    Information,
}

impl Severity {
    pub const ALL: [Self; 5] = [
        Self::Breaking,
        Self::LikelyBreaking,
        Self::Warning,
        Self::Safe,
        Self::Information,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Breaking => "BREAKING",
            Self::LikelyBreaking => "LIKELY BREAKING",
            Self::Warning => "WARNING",
            Self::Safe => "SAFE",
            Self::Information => "INFORMATION",
        }
    }

    pub fn score_penalty(self) -> u32 {
        match self {
            Self::Breaking => 25,
            Self::LikelyBreaking => 15,
            Self::Warning => 5,
            Self::Safe => 0,
            Self::Information => 0,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Breaking => "✕",
            Self::LikelyBreaking => "⚠",
            Self::Warning => "△",
            Self::Safe => "✓",
            Self::Information => "ℹ",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeCategory {
    Endpoint,
    Method,
    Parameter,
    RequestBody,
    Response,
    Header,
    Authentication,
    SecurityScheme,
    Schema,
    Server,
    Tag,
    Component,
    Example,
    Cookie,
    Other,
}

impl ChangeCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Endpoint => "Endpoint",
            Self::Method => "Method",
            Self::Parameter => "Parameter",
            Self::RequestBody => "Request Body",
            Self::Response => "Response",
            Self::Header => "Header",
            Self::Authentication => "Authentication",
            Self::SecurityScheme => "Security Scheme",
            Self::Schema => "Schema",
            Self::Server => "Server",
            Self::Tag => "Tag",
            Self::Component => "Component",
            Self::Example => "Example",
            Self::Cookie => "Cookie",
            Self::Other => "Other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
    Deprecated,
    Renamed,
}

impl ChangeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Removed => "Removed",
            Self::Modified => "Modified",
            Self::Deprecated => "Deprecated",
            Self::Renamed => "Renamed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    pub id: String,
    pub severity: Severity,
    pub category: ChangeCategory,
    pub kind: ChangeKind,
    pub path: String,
    pub title: String,
    pub reason: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub impact: String,
    pub recommendation: String,
    pub tags: Vec<String>,
    /// Where the change is in the new specification. Only set for reports that need it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<SourceLocation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceLocation {
    pub file: std::path::PathBuf,
    /// Counted from 1.
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum VersionBump {
    Patch,
    Minor,
    Major,
}

impl VersionBump {
    pub fn label(self) -> &'static str {
        match self {
            Self::Patch => "PATCH",
            Self::Minor => "MINOR",
            Self::Major => "MAJOR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
    Critical,
}

impl RiskLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Critical => "Critical",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompatibilityScore {
    pub score: u32,
    pub risk_level: RiskLevel,
    pub confidence: f32,
    pub breaking_count: usize,
    pub likely_breaking_count: usize,
    pub warning_count: usize,
    pub safe_count: usize,
    pub information_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionRecommendation {
    pub bump: VersionBump,
    pub reason: String,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiMetadata {
    pub title: String,
    pub version: String,
    pub openapi_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffStatistics {
    pub total_changes: usize,
    pub endpoints_added: usize,
    pub endpoints_removed: usize,
    pub endpoints_modified: usize,
    pub schemas_changed: usize,
    pub auth_changes: usize,
    pub by_severity: indexmap::IndexMap<Severity, usize>,
    pub by_category: indexmap::IndexMap<ChangeCategory, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffReport {
    pub old_api: ApiMetadata,
    pub new_api: ApiMetadata,
    pub generated_at: String,
    pub changes: Vec<Change>,
    pub compatibility: CompatibilityScore,
    pub version_recommendation: VersionRecommendation,
    pub statistics: DiffStatistics,
}

impl DiffReport {
    pub fn breaking_changes(&self) -> impl Iterator<Item = &Change> {
        self.changes
            .iter()
            .filter(|c| c.severity == Severity::Breaking)
    }

    pub fn has_breaking_changes(&self) -> bool {
        self.has_changes_at_least(Severity::Breaking)
    }

    /// Whether any change is as severe as `threshold` or worse.
    pub fn has_changes_at_least(&self, threshold: Severity) -> bool {
        let counts = &self.compatibility;
        Severity::ALL
            .into_iter()
            .zip([
                counts.breaking_count,
                counts.likely_breaking_count,
                counts.warning_count,
                counts.safe_count,
                counts.information_count,
            ])
            .any(|(severity, count)| severity <= threshold && count > 0)
    }
}
