//! Persistent pool state — atomic JSON writes.

use crate::pool::Pool;
use std::path::{Path, PathBuf};

/// Default state path under XDG state dir.
pub fn default_state_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join(".local/state")
        });
    base.join("sigmaos-load-balancer").join("pool.json")
}

/// Errors loading/saving state.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Filesystem error.
    #[error("{path}: {source}")]
    Io {
        /// Path involved.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// JSON error.
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

/// Load the pool; missing file yields an empty pool.
pub fn load(path: &Path) -> Result<Pool, StoreError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(serde_json::from_str(&text)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Pool::default()),
        Err(source) => Err(StoreError::Io {
            path: path.display().to_string(),
            source,
        }),
    }
}

/// Atomically save the pool (tmp file + rename).
pub fn save(path: &Path, pool: &Pool) -> Result<(), StoreError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| StoreError::Io {
            path: dir.display().to_string(),
            source: e,
        })?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(pool)?;
    std::fs::write(&tmp, text).map_err(|e| StoreError::Io {
        path: tmp.display().to_string(),
        source: e,
    })?;
    std::fs::rename(&tmp, path).map_err(|e| StoreError::Io {
        path: path.display().to_string(),
        source: e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::Backend;

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("pool.json");
        let mut p = Pool::default();
        p.add(Backend::new("web1", "127.0.0.1:8080".parse().unwrap(), 2))
            .unwrap();
        save(&f, &p).unwrap();
        let q = load(&f).unwrap();
        assert_eq!(q.backends.len(), 1);
        assert_eq!(q.backends[0].id, "web1");
        assert_eq!(q.backends[0].weight, 2);
    }

    #[test]
    fn missing_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let p = load(&dir.path().join("nope.json")).unwrap();
        assert!(p.backends.is_empty());
    }
}
