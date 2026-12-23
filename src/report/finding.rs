//! What the formats that place changes in the lines of a specification have in common.

use crate::diff::{Change, DiffReport, Severity};
use std::path::{Component, Path};

/// The changes that are worth pointing out in a file.
pub fn reported(report: &DiffReport) -> impl Iterator<Item = &Change> {
    let changes = report.changes.iter();
    changes.filter(|c| c.severity <= Severity::Warning)
}

/// `Property removed` in a schema is `schema/property-removed`. Some titles are shared by
/// several categories, which need rules of their own.
pub fn rule_id(change: &Change) -> String {
    let slug = |text: &str| {
        let words = text.split(|c: char| !c.is_ascii_alphanumeric());
        words
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join("-")
    };
    format!("{}/{}", slug(change.category.label()), slug(&change.title))
}

pub fn message(change: &Change) -> String {
    let values = match (&change.old_value, &change.new_value) {
        (Some(old), Some(new)) => format!(" ({old} → {new})"),
        _ => String::new(),
    };
    format!(
        "{}: {}{values}. {}",
        change.title, change.path, change.impact
    )
}

/// The name of a file with `/` between its parts. It is relative to the working directory where
/// possible, because code hosts match files relative to the root of the repository.
pub fn file_name(file: &Path) -> String {
    let working_dir = std::env::current_dir().ok();
    let relative = working_dir
        .as_deref()
        .and_then(|dir| file.strip_prefix(dir).ok())
        .unwrap_or(file);
    let parts: Vec<_> = relative
        .components()
        .filter(|part| !matches!(part, Component::CurDir | Component::RootDir))
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    let root = if relative.is_absolute() { "/" } else { "" };
    format!("{root}{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_relative() {
        assert_eq!(file_name(Path::new("./api/v1 #2.yaml")), "api/v1 #2.yaml");
        assert_eq!(file_name(Path::new("../a.yaml")), "../a.yaml");
        let absolute = std::env::current_dir().map(|dir| dir.join("api").join("a.yaml"));
        assert!(absolute.is_ok_and(|file| file_name(&file) == "api/a.yaml"));
    }
}
