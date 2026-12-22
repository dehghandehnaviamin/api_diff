use crate::diff::types::{Change, ChangeCategory, ChangeKind, Severity};

static CHANGE_COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[allow(clippy::too_many_arguments)]
pub fn make_change(
    severity: Severity,
    category: ChangeCategory,
    kind: ChangeKind,
    path: &str,
    title: &str,
    reason: &str,
    old_value: Option<String>,
    new_value: Option<String>,
    impact: &str,
    recommendation: &str,
    tags: Vec<String>,
) -> Change {
    let id = CHANGE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Change {
        id: format!("change-{id}"),
        severity,
        category,
        kind,
        path: path.to_string(),
        title: title.to_string(),
        reason: reason.to_string(),
        old_value,
        new_value,
        impact: impact.to_string(),
        recommendation: recommendation.to_string(),
        tags,
        location: None,
    }
}
