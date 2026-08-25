use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::manager::ResourceManager;
use crate::pack_type::PackType;
use crate::repository::PackRepository;

pub const DATA_ENV: &str = "METAVOX_DATA";
pub const ASSETS_ENV: &str = "METAVOX_ASSETS";
pub const ROOT_MARKER: &str = ".mcassetsroot";

const COMPILE_TIME_ROOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../.links/minecraft_client_1.21.11"
);

const CWD_RELATIVE_ROOT: &str = "../.links/minecraft_client_1.21.11";

#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    #[error("could not locate vanilla data root (tried METAVOX_DATA, compile-time path, CWD-relative path); set METAVOX_DATA to the directory containing data/")]
    NotFound,
}

fn has_marker(root: &Path) -> bool {
    root.join("data").join(ROOT_MARKER).is_file()
}

pub fn discover_vanilla_root() -> Result<PathBuf, DiscoveryError> {
    if let Ok(env_root) = std::env::var(DATA_ENV) {
        let p = PathBuf::from(&env_root);
        if has_marker(&p) {
            return Ok(p);
        }
    }

    let compile_root = PathBuf::from(COMPILE_TIME_ROOT);
    if has_marker(&compile_root) {
        return Ok(compile_root);
    }

    let cwd_root = PathBuf::from(CWD_RELATIVE_ROOT);
    if has_marker(&cwd_root) {
        return Ok(cwd_root);
    }

    if let Ok(assets) = std::env::var(ASSETS_ENV) {
        let assets_path = PathBuf::from(&assets);
        if let Some(root) = assets_path.ancestors().nth(2) {
            if has_marker(root) {
                return Ok(root.to_path_buf());
            }
        }
    }

    Err(DiscoveryError::NotFound)
}

pub fn vanilla_data_manager() -> Result<Arc<ResourceManager>, DiscoveryError> {
    // Memoized: the vanilla tree is immutable for the process lifetime, and
    // building the manager scans thousands of files — concurrent rebuilds
    // (e.g. parallel test threads) waste IO and invite transient failures.
    static MANAGER: std::sync::OnceLock<Arc<ResourceManager>> = std::sync::OnceLock::new();
    if let Some(m) = MANAGER.get() {
        return Ok(m.clone());
    }
    let root = discover_vanilla_root()?;
    let repo = PackRepository::with_vanilla(root);
    let m = Arc::new(ResourceManager::from_repository(&repo, PackType::ServerData));
    let _ = MANAGER.set(m.clone());
    Ok(m)
}

pub fn asset_dir_for(root: &Path) -> PathBuf {
    if let Ok(assets) = std::env::var(ASSETS_ENV) {
        return PathBuf::from(assets);
    }
    root.join("assets").join("minecraft")
}
