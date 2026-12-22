//! Where a specification is read from: a file, or a revision in the current git repository.

use crate::errors::{ApiDiffError, Result};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    File(PathBuf),
    /// A file as it is in `revision`. The path is relative to the root of the repository.
    Git {
        revision: String,
        path: String,
    },
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => write!(f, "{}", path.display()),
            Self::Git { revision, path } => write!(f, "{revision}:{path}"),
        }
    }
}

impl Source {
    /// Understands a path or git's own `REVISION:PATH`. A file that exists always wins, so
    /// names containing a colon keep working.
    pub fn from_arg(arg: &Path) -> Result<Self> {
        let file = || Ok(Self::File(arg.to_path_buf()));
        let Some((revision, path)) = arg.to_str().and_then(|arg| arg.split_once(':')) else {
            return file();
        };
        let drive = revision.len() == 1 && (cfg!(windows) || path.starts_with(['/', '\\']));
        if arg.exists() || drive || path.is_empty() {
            return file();
        }
        if path.starts_with("//") {
            return Err(ApiDiffError::Other(format!(
                "cannot read '{}': download the specification first, URLs are not supported",
                arg.display()
            )));
        }
        if revision.starts_with('-') {
            return Err(ApiDiffError::Other(format!(
                "'{revision}' is not a git revision"
            )));
        }
        // Like git, take the path from the root of the repository unless it says otherwise.
        let path = if path.starts_with("./") || path.starts_with("../") {
            let prefix = git(&["rev-parse", "--show-prefix"])?;
            normalize(&format!("{}{path}", prefix.trim_end_matches('\n')))
        } else {
            normalize(path)
        };
        let path = path.ok_or_else(|| {
            ApiDiffError::Other(format!("'{}' is outside the repository", arg.display()))
        })?;
        Ok(Self::Git {
            revision: revision.to_string(),
            path,
        })
    }

    pub fn read(&self) -> Result<String> {
        match self {
            Self::File(path) => {
                std::fs::read_to_string(path).map_err(|source| ApiDiffError::IoRead {
                    path: path.clone(),
                    source,
                })
            }
            Self::Git { .. } => git(&["cat-file", "blob", &self.to_string()]),
        }
    }

    /// The path of the file, without the revision.
    pub fn path(&self) -> &Path {
        match self {
            Self::File(path) => path,
            Self::Git { path, .. } => Path::new(path),
        }
    }
}

/// Resolves `.` and `..` in a `/`-separated path, or `None` if it leaves the root.
fn normalize(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn git(args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| ApiDiffError::Other(format!("failed to run git: {e}")))?;
    if !output.status.success() {
        return Err(ApiDiffError::Other(format!(
            "git: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| ApiDiffError::Other(format!("git {}: not UTF-8 text", args.join(" "))))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn parse(arg: &str) -> Result<Source> {
        Source::from_arg(Path::new(arg))
    }

    #[test]
    fn recognizes_git_revisions() {
        let git = |revision: &str, path: &str| Source::Git {
            revision: revision.into(),
            path: path.into(),
        };
        assert_eq!(parse("main:a.yaml").expect("git"), git("main", "a.yaml"));
        assert_eq!(
            parse("origin/main:api/x/../a.yaml").expect("git"),
            git("origin/main", "api/a.yaml")
        );
        if !cfg!(windows) {
            assert_eq!(parse("v:a.yaml").expect("git"), git("v", "a.yaml"));
        }
        // An empty revision is the staged version.
        assert_eq!(parse(":a.yaml").expect("git"), git("", "a.yaml"));
    }

    #[test]
    fn recognizes_files() {
        for arg in ["a.yaml", "missing/a.yaml", r"C:\specs\a.yaml", "C:/a.yaml"] {
            assert_eq!(parse(arg).expect("file"), Source::File(arg.into()));
        }
    }

    #[test]
    fn rejects_urls_options_and_paths_outside_the_repository() {
        for arg in [
            "https://example.com/a.yaml",
            "--output=x:a.yaml",
            "main:a/../../b.yaml",
        ] {
            assert!(parse(arg).is_err(), "{arg}");
        }
    }
}
