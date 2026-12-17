//! Lock-free `ArcSwap` policy snapshot management and `notify`-based hot-reload.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arc_swap::ArcSwap;
use guardrail_core::{ConfigError, PoliciesConfig};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use thiserror::Error;

/// Active validated policy configuration snapshot stored in `ArcSwap`.
pub type PolicySnapshot = PoliciesConfig;

/// Errors returned while loading, reloading, or watching `policies.toml`.
#[derive(Debug, Error)]
pub enum PolicyReloadError {
    /// Failed to read the policy file from disk.
    #[error("failed to read policy file '{path}': {source}")]
    Io {
        /// Path that failed to read.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// TOML parsing or policy validation failed.
    #[error("invalid policy configuration: {0}")]
    Config(#[from] ConfigError),
    /// Filesystem watcher initialization failed.
    #[error("failed to start policy file watcher: {0}")]
    Watch(#[from] notify::Error),
}

/// Thread-safe, lock-free store for the active [`PolicySnapshot`].
#[derive(Clone)]
pub struct PolicyStore {
    path: PathBuf,
    snapshot: Arc<ArcSwap<PolicySnapshot>>,
}

impl PolicyStore {
    /// Loads and validates the policy configuration from `path`.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self, PolicyReloadError> {
        let path = path.into();
        let raw = fs::read_to_string(&path).map_err(|source| PolicyReloadError::Io {
            path: path.clone(),
            source,
        })?;
        let config = PoliciesConfig::from_toml_str(&raw)?;
        Ok(Self::from_config(path, config))
    }

    /// Creates a [`PolicyStore`] directly from an already-validated [`PoliciesConfig`].
    #[must_use]
    pub fn from_config(path: impl Into<PathBuf>, config: PoliciesConfig) -> Self {
        Self {
            path: path.into(),
            snapshot: Arc::new(ArcSwap::from_pointee(config)),
        }
    }

    /// Returns a lock-free handle to the current [`PolicySnapshot`].
    #[must_use]
    pub fn snapshot(&self) -> Arc<PolicySnapshot> {
        self.snapshot.load_full()
    }

    /// Parses and validates `raw` TOML, swapping it into `ArcSwap` only if valid.
    ///
    /// Invalid inputs leave the last-known-good snapshot untouched.
    pub fn reload_from_str(&self, raw: &str) -> Result<String, PolicyReloadError> {
        let parsed = PoliciesConfig::from_toml_str(raw)?;
        let version = parsed.version.clone();
        self.snapshot.store(Arc::new(parsed));
        Ok(version)
    }

    /// Re-reads the policy file from disk and applies it if valid.
    ///
    /// Invalid files leave the last-known-good snapshot untouched.
    pub fn reload(&self) -> Result<String, PolicyReloadError> {
        let raw = fs::read_to_string(&self.path).map_err(|source| PolicyReloadError::Io {
            path: self.path.clone(),
            source,
        })?;
        self.reload_from_str(&raw)
    }

    /// Starts a non-recursive filesystem watcher on the parent directory of `self.path`.
    ///
    /// Watching the parent directory ensures atomic editor saves/renames trigger reloads.
    pub fn start_watcher(&self) -> Result<RecommendedWatcher, PolicyReloadError> {
        let store = self.clone();
        let target_name = self.path.file_name().map(ToOwned::to_owned);
        let watch_dir = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();

        let mut watcher = notify::recommended_watcher(
            move |result: Result<notify::Event, notify::Error>| {
                let event = match result {
                    Ok(ev) => ev,
                    Err(err) => {
                        tracing::warn!(error = %err, "policy watcher reported filesystem error");
                        return;
                    }
                };

                if !matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_)) {
                    return;
                }

                let touches_target = match (&target_name, event.paths.is_empty()) {
                    (_, true) => true,
                    (Some(expected), false) => event
                        .paths
                        .iter()
                        .any(|p| p.file_name() == Some(expected.as_os_str())),
                    (None, false) => true,
                };

                if !touches_target {
                    return;
                }

                match store.reload() {
                    Ok(version) => {
                        tracing::info!(
                            policy_version = %version,
                            path = %store.path.display(),
                            "hot-reloaded policy configuration"
                        );
                    }
                    Err(err) => {
                        tracing::error!(
                            error = %err,
                            path = %store.path.display(),
                            "rejected invalid policy hot-reload; preserving last-known-good snapshot"
                        );
                    }
                }
            },
        )?;

        watcher.watch(&watch_dir, RecursiveMode::NonRecursive)?;
        Ok(watcher)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    const REPO_POLICIES_TOML: &str = include_str!("../../../config/policies.toml");

    #[test]
    fn disk_reload_rejects_invalid_and_preserves_last_known_good() {
        let dir = std::env::temp_dir().join(format!("dg-policy-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policies.toml");
        fs::write(&file, REPO_POLICIES_TOML).unwrap();

        let store = PolicyStore::load(&file).unwrap();
        assert_eq!(store.snapshot().version, "2026-12-17.1");

        // Write invalid TOML and attempt reload
        fs::write(
            &file,
            "version = \"broken\"\n[[policies]]\nid = \"bad id!\"",
        )
        .unwrap();
        assert!(store.reload().is_err());
        assert_eq!(store.snapshot().version, "2026-12-17.1");

        // Write valid updated TOML and reload
        let updated = REPO_POLICIES_TOML.replace("2026-12-17.1", "2026-12-17.9");
        fs::write(&file, updated).unwrap();
        assert_eq!(store.reload().unwrap(), "2026-12-17.9");
        assert_eq!(store.snapshot().version, "2026-12-17.9");

        let _ = fs::remove_dir_all(&dir);
    }
}
