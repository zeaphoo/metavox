//! Asset source abstraction — reads from JAR files or directories.

use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// Trait for reading named assets from a backing store.
pub trait AssetSource: Send + Sync {
    fn exists(&self, path: &str) -> bool;
    fn read(&self, path: &str) -> Result<Vec<u8>, anyhow::Error>;
}

// ── Directory-backed source ────────────────────────────────────────────

pub struct DirAssetSource {
    root: PathBuf,
}

impl DirAssetSource {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, anyhow::Error> {
        let root = root.as_ref().to_path_buf();
        if !root.is_dir() {
            anyhow::bail!("{:?} is not a directory", root);
        }
        Ok(Self { root })
    }
}

impl AssetSource for DirAssetSource {
    fn exists(&self, path: &str) -> bool {
        self.root.join(path).is_file()
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, anyhow::Error> {
        Ok(fs::read(self.root.join(path))?)
    }
}

// ── JAR-backed source ──────────────────────────────────────────────────

/// Reads assets from a Minecraft client JAR file.
/// JAR files are ZIP archives; we read the asset entries on demand.
pub struct JarAssetSource {
    /// Map from asset path → (offset, size) in the ZIP central directory.
    entries: HashMap<String, (u64, u64)>,
    /// The JAR file kept open for reading.
    data: Vec<u8>,
}

impl JarAssetSource {
    /// Open a Minecraft JAR and build the asset entry index.
    pub fn open(jar_path: impl AsRef<Path>) -> Result<Self, anyhow::Error> {
        let path = jar_path.as_ref();
        let data = fs::read(path)?;
        let reader = Cursor::new(&data);
        let mut archive = zip::ZipArchive::new(reader)?;

        let mut entries = HashMap::new();

        for i in 0..archive.len() {
            let file = archive.by_index(i)?;
            let name = file.name().to_string();

            // We only care about assets/ entries
            if name.starts_with("assets/") {
                // Strip "assets/minecraft/" prefix for shorter lookup keys
                let key = name
                    .strip_prefix("assets/minecraft/")
                    .unwrap_or(&name);
                entries.insert(key.to_string(), (file.data_start(), file.compressed_size()));
            }
        }

        tracing::info!("Indexed {} asset entries from {:?}", entries.len(), path);

        Ok(Self { entries, data })
    }
}

impl AssetSource for JarAssetSource {
    fn exists(&self, path: &str) -> bool {
        self.entries.contains_key(path)
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, anyhow::Error> {
        let &(_offset, _size) = self
            .entries
            .get(path)
            .ok_or_else(|| anyhow::anyhow!("asset not found: {}", path))?;

        // Re-open the zip and read the specific entry.
        // In a production system we'd cache the zip::ZipArchive or use random-access,
        // but for M0 this is fine.
        let reader = Cursor::new(&self.data);
        let mut archive = zip::ZipArchive::new(reader)?;

        let full_name = format!("assets/minecraft/{}", path);
        let mut file = archive.by_name(&full_name)?;
        let mut buf = Vec::with_capacity(file.size() as usize);
        file.read_to_end(&mut buf)?;
        Ok(buf)
    }
}
