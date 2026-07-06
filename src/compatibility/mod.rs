use crate::diff::{Change, Severity};

pub mod score;
pub mod semver;

pub fn apply_rules(changes: &mut [Change], config: &crate::config::Config) {
    for change in changes.iter_mut() {
        if let Some(override_severity) = config.severity_override(&change.path) {
            change.severity = override_severity;
        }
        if config.should_ignore(&change.path, change.severity) {
            change.severity = Severity::Information;
            change.tags.push("ignored".into());
        }
    }
}

pub fn finalize_report(report: &mut crate::diff::DiffReport, config: &crate::config::Config) {
    apply_rules(&mut report.changes, config);
    report.compatibility = score::compute(&report.changes);
    report.version_recommendation = semver::recommend(&report.changes, &report.compatibility);
    report.statistics = crate::diff::engine::compute_statistics(&report.changes);
}
