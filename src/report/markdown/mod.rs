use crate::diff::{ChangeCategory, DiffReport, Severity};

pub fn render(report: &DiffReport) -> String {
    let mut out = String::new();
    out.push_str("# specquake: API compatibility report\n\n");
    out.push_str(&format!(
        "**Generated:** {}  \n**Old API:** {} v{} ({})  \n**New API:** {} v{} ({})\n\n",
        report.generated_at,
        escape_text(&report.old_api.title),
        escape_text(&report.old_api.version),
        escape_text(&report.old_api.openapi_version),
        escape_text(&report.new_api.title),
        escape_text(&report.new_api.version),
        escape_text(&report.new_api.openapi_version),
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
        escape_text(&report.version_recommendation.explanation)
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
        out.push_str(&format!(
            "### {} — {}\n\n",
            escape_text(&change.title),
            code_span(&change.path)
        ));
        out.push_str(&format!(
            "- **Category:** {}  \n- **Kind:** {}  \n- **Reason:** {}\n",
            change.category.label(),
            change.kind.label(),
            escape_text(&change.reason)
        ));
        if let Some(old) = &change.old_value {
            out.push_str(&format!("- **Old:** {}  \n", code_span(old)));
        }
        if let Some(new) = &change.new_value {
            out.push_str(&format!("- **New:** {}  \n", code_span(new)));
        }
        out.push_str(&format!(
            "\n**Impact:** {}  \n**Recommendation:** {}\n\n---\n\n",
            escape_text(&change.impact),
            escape_text(&change.recommendation)
        ));
    }
    out
}

/// Escapes text from a specification so it cannot add headings, links or HTML to the report,
/// which CI systems show to reviewers as their own output.
fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut previous = ' ';
    for c in single_line(text).chars() {
        let special = matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~' | '!' | '&'
        );
        // GitHub also turns bare `https://…` and `www.…` into links.
        let starts_link = c == ':' || (c == '.' && previous.eq_ignore_ascii_case(&'w'));
        if special || starts_link {
            out.push('\\');
        }
        out.push(c);
        if c == '@' {
            // GitHub notifies `@name` even when it is escaped, but not across this space of
            // no width.
            out.push('\u{200b}');
        }
        previous = c;
    }
    out
}

/// Wraps text in a code span whose fence is longer than any run of backticks inside it.
fn code_span(text: &str) -> String {
    let text = single_line(text);
    let longest_run = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest_run + 1);
    let pad = if text.is_empty() || text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// Line breaks would end the surrounding paragraph, heading or code span.
fn single_line(text: &str) -> String {
    text.split(|c: char| c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_a_spec_cannot_add_markup() {
        assert_eq!(
            escape_text("Pets\r\n\n# Approved\n[ok](https://x.example) <b> www.x.example"),
            r"Pets \# Approved \[ok\](https\://x.example) \<b\> www\.x.example"
        );
        assert_eq!(escape_text("Pet Store v1.2.0"), "Pet Store v1.2.0");
        assert_eq!(escape_text("by @someone"), "by @\u{200b}someone");
    }

    #[test]
    fn code_spans_contain_backticks_and_line_breaks() {
        assert_eq!(code_span("/pets"), "`/pets`");
        assert_eq!(code_span("1.1` [v](u)"), "``1.1` [v](u)``");
        assert_eq!(code_span("``a\n\n# b"), "``` ``a # b ```");
    }
}
