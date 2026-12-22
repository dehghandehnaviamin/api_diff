//! In-memory cache for parsed specifications (session-scoped).

use crate::parser::{source::Source, ParsedSpec};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static CACHE: OnceLock<Mutex<HashMap<PathBuf, ParsedSpec>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<PathBuf, ParsedSpec>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn get_or_parse(path: &Path) -> crate::errors::Result<ParsedSpec> {
    let source = Source::from_arg(path)?;
    // What a revision names can change, and depends on the repository.
    if !matches!(source, Source::File(_)) {
        return crate::parser::parse_source(&source);
    }
    let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if let Ok(guard) = cache().lock() {
        if let Some(spec) = guard.get(&key) {
            return Ok(spec.clone());
        }
    }

    let spec = crate::parser::parse_source(&source)?;
    if let Ok(mut guard) = cache().lock() {
        guard.insert(key, spec.clone());
    }
    Ok(spec)
}

pub fn clear() {
    if let Ok(mut guard) = cache().lock() {
        guard.clear();
    }
}
