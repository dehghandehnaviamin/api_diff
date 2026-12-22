use crate::diff::{Change, CompatibilityScore, RiskLevel, Severity};

pub fn compute(changes: &[Change]) -> CompatibilityScore {
    let mut breaking_count = 0usize;
    let mut likely_breaking_count = 0usize;
    let mut warning_count = 0usize;
    let mut safe_count = 0usize;
    let mut information_count = 0usize;
    let mut penalty = 0u32;

    for change in changes {
        if change.tags.contains(&"ignored".to_string()) {
            continue;
        }
        penalty = penalty.saturating_add(change.severity.score_penalty());
        match change.severity {
            Severity::Breaking => breaking_count += 1,
            Severity::LikelyBreaking => likely_breaking_count += 1,
            Severity::Warning => warning_count += 1,
            Severity::Safe => safe_count += 1,
            Severity::Information => information_count += 1,
        }
    }

    let score = 100u32.saturating_sub(penalty);
    let risk_level = if breaking_count > 0 {
        RiskLevel::Critical
    } else if likely_breaking_count > 0 {
        RiskLevel::High
    } else if warning_count > 0 {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    };

    // Ignored changes are left out here too, so they cannot dilute the ones that count.
    let counted =
        breaking_count + likely_breaking_count + warning_count + safe_count + information_count;
    let total = counted.max(1) as f32;
    let weighted = breaking_count as f32 * 1.0
        + likely_breaking_count as f32 * 0.7
        + warning_count as f32 * 0.3;
    let confidence = (1.0 - (weighted / total)).clamp(0.5, 1.0);

    CompatibilityScore {
        score,
        risk_level,
        confidence,
        breaking_count,
        likely_breaking_count,
        warning_count,
        safe_count,
        information_count,
    }
}
