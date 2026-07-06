use crate::diff::{Change, CompatibilityScore, Severity, VersionBump, VersionRecommendation};

pub fn recommend(changes: &[Change], score: &CompatibilityScore) -> VersionRecommendation {
    if score.breaking_count > 0 {
        return VersionRecommendation {
            bump: VersionBump::Major,
            reason: "Breaking changes detected".into(),
            explanation: format!(
                "{} breaking change(s) require a MAJOR version bump per semantic versioning.",
                score.breaking_count
            ),
        };
    }

    let has_additive = changes.iter().any(|c| {
        !c.tags.contains(&"ignored".to_string())
            && matches!(c.severity, Severity::Safe | Severity::Information)
            && matches!(
                c.kind,
                crate::diff::ChangeKind::Added | crate::diff::ChangeKind::Modified
            )
    });

    let has_warnings = score.likely_breaking_count > 0 || score.warning_count > 0;

    if has_warnings {
        return VersionRecommendation {
            bump: VersionBump::Minor,
            reason: "Potentially risky changes detected".into(),
            explanation: format!(
                "{} likely-breaking and {} warning change(s) suggest a MINOR version with careful review.",
                score.likely_breaking_count, score.warning_count
            ),
        };
    }

    if has_additive {
        return VersionRecommendation {
            bump: VersionBump::Minor,
            reason: "Backward-compatible additions detected".into(),
            explanation:
                "New endpoints, schemas, or optional fields were added without breaking changes."
                    .into(),
        };
    }

    VersionRecommendation {
        bump: VersionBump::Patch,
        reason: "No meaningful API contract changes".into(),
        explanation:
            "Only documentation or metadata updates detected; a PATCH release is appropriate."
                .into(),
    }
}
