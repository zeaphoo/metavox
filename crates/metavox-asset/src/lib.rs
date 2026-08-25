//! metavox-asset: Resource loading from Minecraft assets.
//!
//! Reads textures, models, blockstates, shaders, and language files
//! from a Minecraft client JAR or extracted assets directory.
//!
//! ## Architecture
//! - `AssetSource` trait — abstracts over JAR files, directories, or virtual filesystems
//! - `AssetSystem` — central registry that loads/caches assets by path
//! - Individual asset types (texture, model, etc.) live in their own modules

pub mod atlas;
pub mod blockstate;
pub mod model;
pub mod source;
pub mod texture;

use std::path::Path;

use source::AssetSource;

/// Central asset management system.
pub struct AssetSystem {
    source: Box<dyn AssetSource>,
}

impl AssetSystem {
    /// Create a new asset system backed by the given source.
    pub fn new(source: impl AssetSource + 'static) -> Self {
        Self {
            source: Box::new(source),
        }
    }

    /// Open an asset system reading from a Minecraft client JAR.
    pub fn from_jar(jar_path: impl AsRef<Path>) -> Result<Self, anyhow::Error> {
        let source = source::JarAssetSource::open(jar_path)?;
        Ok(Self::new(source))
    }

    /// Open an asset system reading from an extracted assets directory.
    pub fn from_dir(dir_path: impl AsRef<Path>) -> Result<Self, anyhow::Error> {
        let source = source::DirAssetSource::new(dir_path)?;
        Ok(Self::new(source))
    }

    /// Check if a path exists in this asset source.
    pub fn exists(&self, path: &str) -> bool {
        self.source.exists(path)
    }

    /// Read raw bytes for an asset.
    pub fn read(&self, path: &str) -> Result<Vec<u8>, anyhow::Error> {
        self.source.read(path)
    }

    /// Read a JSON asset and deserialize it.
    pub fn read_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, anyhow::Error> {
        let data = self.source.read(path)?;
        Ok(serde_json::from_slice(&data)?)
    }
}
