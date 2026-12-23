//! Where a specification is read from: a file, or a revision in the current git repository.

use crate::errors::{Result, SpecquakeError};
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    File(PathBuf),
    /// A file as it is in `revision`. The path is relative to the root of the repository.
    Git {
        revision: String,
        /// What `revision` stands for, once that is known. A branch can move while files are
        /// being read.
        commit: Option<String>,
        path: String,
    },
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => write!(f, "{}", path.display()),
            Self::Git { revision, path, .. } => write!(f, "{revision}:{path}"),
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
            return Err(SpecquakeError::Other(format!(
                "cannot read '{}': download the specification first, URLs are not supported",
                arg.display()
            )));
        }
        if revision.starts_with('-') {
            return Err(SpecquakeError::Other(format!(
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
            SpecquakeError::Other(format!("'{}' is outside the repository", arg.display()))
        })?;
        Ok(Self::Git {
            revision: revision.to_string(),
            commit: None,
            path,
        })
    }

    /// Fixes a revision to its commit, so that every file is read from the same one. Something
    /// that is not a commit, such as the staged version, stays as it is.
    pub fn pinned(&self) -> Self {
        let mut pinned = self.clone();
        if let Self::Git {
            revision, commit, ..
        } = &mut pinned
        {
            let object = format!("{revision}^{{commit}}");
            if !revision.is_empty() && commit.is_none() {
                let found = git(&["rev-parse", "--verify", "--quiet", &object]);
                *commit = found.ok().map(|id| id.trim().to_string());
            }
        }
        pinned
    }

    pub fn read(&self) -> Result<String> {
        match self {
            Self::File(path) => {
                std::fs::read_to_string(path).map_err(|source| SpecquakeError::IoRead {
                    path: path.clone(),
                    source,
                })
            }
            Self::Git {
                revision,
                commit,
                path,
            } => {
                let revision = commit.as_ref().unwrap_or(revision);
                git(&["cat-file", "blob", &format!("{revision}:{path}")])
            }
        }
    }

    /// The source of a file that is named relative to this one, or `None` for URLs and absolute
    /// paths.
    pub fn join(&self, file: &str) -> Option<Self> {
        if file.contains("://") || file.starts_with('/') || Path::new(file).is_absolute() {
            return None;
        }
        Some(match self {
            Self::File(path) => {
                let directory = path.parent().unwrap_or(Path::new(""));
                Self::File(clean(&directory.join(file)))
            }
            Self::Git {
                revision,
                commit,
                path,
            } => {
                let directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
                Self::Git {
                    revision: revision.clone(),
                    commit: commit.clone(),
                    path: normalize(&format!("{directory}/{file}"))?,
                }
            }
        })
    }

    /// Reads a file that the specification `root` refers to.
    ///
    /// Files may only refer to others in the directory of the specification or the working
    /// directory. Otherwise, a specification from someone else could put any file that this
    /// user can read into a report. A git revision has nothing but the repository to read.
    pub fn read_from(&self, root: &Self) -> Result<String> {
        let (Self::File(path), Self::File(root)) = (self, root) else {
            return self.read();
        };
        let canonical = |path: &Path| {
            let path = if path.as_os_str().is_empty() {
                Path::new(".")
            } else {
                path
            };
            path.canonicalize()
                .map_err(|source| SpecquakeError::IoRead {
                    path: path.to_path_buf(),
                    source,
                })
        };
        let file = canonical(path)?;
        let directory = root.parent().unwrap_or(Path::new(""));
        for allowed in [directory, Path::new(".")] {
            if canonical(allowed).is_ok_and(|allowed| file.starts_with(allowed)) {
                // Not `path`, which could be a link that leads somewhere else by now.
                return Self::File(file).read();
            }
        }
        Err(SpecquakeError::Other(format!(
            "did not read '{}', which is outside of the working directory and the directory of \
             the specification",
            path.display()
        )))
    }

    /// The path of this file from the directory of `root`, with `/` between its parts.
    pub fn relative_to(&self, root: &Self) -> String {
        let directory = clean(root.path().parent().unwrap_or(Path::new("")));
        let path = clean(self.path());
        let mut from = directory.components().peekable();
        let mut to = path.components().peekable();
        while from.peek().is_some() && from.peek() == to.peek() {
            from.next();
            to.next();
        }
        let up = from.map(|_| "..".into());
        let down = to.map(|part| part.as_os_str().to_string_lossy());
        up.chain(down).collect::<Vec<_>>().join("/")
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

/// Resolves `.` and `..` without looking at the file system. Leading `..` are kept.
fn clean(path: &Path) -> PathBuf {
    let mut cleaned = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(cleaned.components().next_back(), Some(Component::Normal(_))) =>
            {
                cleaned.pop();
            }
            part => cleaned.push(part),
        }
    }
    cleaned
}

fn git(args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| SpecquakeError::Other(format!("failed to run git: {e}")))?;
    if !output.status.success() {
        return Err(SpecquakeError::Other(format!(
            "git: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| SpecquakeError::Other(format!("git {}: not UTF-8 text", args.join(" "))))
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
            commit: None,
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
    fn joins_and_relates_files() {
        let file = |path: &str| Source::File(path.into());
        let root = file("api/openapi.yaml");
        assert_eq!(root.join("./x/../pet.yaml"), Some(file("api/pet.yaml")));
        assert_eq!(root.join("../../pet.yaml"), Some(file("../pet.yaml")));
        assert_eq!(root.join("https://example.com/pet.yaml"), None);
        assert_eq!(root.join("/etc/passwd"), None);
        assert_eq!(file("api/x/pet.yaml").relative_to(&root), "x/pet.yaml");
        assert_eq!(
            file("common/pet.yaml").relative_to(&root),
            "../common/pet.yaml"
        );

        let git = parse("main:api/openapi.yaml").expect("git");
        assert_eq!(
            git.join("../pet.yaml"),
            Some(parse("main:pet.yaml").expect("git"))
        );
        assert_eq!(git.join("../../pet.yaml"), None);
        assert_eq!(
            parse("main:pet.yaml").expect("git").relative_to(&git),
            "../pet.yaml"
        );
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
