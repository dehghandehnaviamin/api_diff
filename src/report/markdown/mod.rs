use crate::diff::{ChangeCategory, DiffReport, Severity};

pub fn render(report: &DiffReport) -> String {
    let mut out = String::new();
    out.push_str("# API Diff Report\n\n");
    out.push_str(&format!(
        "**Generated:** {}  \n**Old API:** {} v{} ({})  \n**New API:** {} v{} ({})\n\n",
        report.generated_at,
        report.old_api.title,
        report.old_api.version,
        report.old_api.openapi_version,
        report.new_api.title,
        report.new_api.version,
        report.new_api.openapi_version,
    ));

    out.push_str("## Executive Summary\n\n");
    out.push_str(&format!(
        "| Metric | Value |\n|--------|-------|\n| Compatibility Score | **{}** |\n| Risk Level | **{}** |\n| Confidence | **{:.0}%** |\n| Version Recommendation | **{}** |\n| Total Changes | {} |\n\n",
        report.compatibility.score,
        report.compatibility.risk_level.label(),
        report.compatibility.confidence * 100.0,
        report.version_recommendation.bump.label(),
        report.statistics.total_changes,
    ));

    out.push_str(&format!(
        "**Why {}?** {}\n\n",
        report.version_recommendation.bump.label(),
        report.version_recommendation.explanation
    ));

    for severity in Severity::ALL {
        let section = render_section(report, severity);
        if !section.is_empty() {
            out.push_str(&section);
        }
    }

    out.push_str("## Statistics\n\n");
    out.push_str(&format!(
        "- Endpoints added: {}\n- Endpoints removed: {}\n- Endpoints modified: {}\n- Schema changes: {}\n- Auth changes: {}\n",
        report.statistics.endpoints_added,
        report.statistics.endpoints_removed,
        report.statistics.endpoints_modified,
        report.statistics.schemas_changed,
        report.statistics.auth_changes,
    ));

    out
}

fn render_section(report: &DiffReport, severity: Severity) -> String {
    let changes: Vec<_> = report
        .changes
        .iter()
        .filter(|c| c.severity == severity)
        .collect();
    if changes.is_empty() {
        return String::new();
    }

    let mut out = format!("## {} ({})\n\n", severity.label(), changes.len());
    for change in changes {
        out.push_str(&format!("### {} — `{}`\n\n", change.title, change.path));
        out.push_str(&format!(
            "- **Category:** {}  \n- **Kind:** {}  \n- **Reason:** {}\n",
            change.category.label(),
            change.kind.label(),
            change.reason
        ));
        if let Some(old) = &change.old_value {
            out.push_str(&format!("- **Old:** `{old}`  \n"));
        }
        if let Some(new) = &change.new_value {
            out.push_str(&format!("- **New:** `{new}`  \n"));
        }
        out.push_str(&format!(
            "\n**Impact:** {}  \n**Recommendation:** {}\n\n---\n\n",
            change.impact, change.recommendation
        ));
    }
    out
}

pub fn category_icon(category: ChangeCategory) -> &'static str {
    match category {
        ChangeCategory::Endpoint | ChangeCategory::Method => "→",
        ChangeCategory::Schema => "◇",
        ChangeCategory::Authentication | ChangeCategory::SecurityScheme => "🔒",
        ChangeCategory::Response => "↩",
        ChangeCategory::RequestBody => "↪",
        _ => "•",
    }
}
