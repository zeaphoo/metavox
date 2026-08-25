use std::path::PathBuf;
use std::sync::Arc;

use crate::pack::PackResources;
use crate::path_pack::PathPackResources;

pub struct PackRepository {
    packs: Vec<Arc<dyn PackResources>>,
}

impl PackRepository {
    pub fn new() -> Self {
        Self { packs: Vec::new() }
    }

    pub fn add_pack(&mut self, pack: Arc<dyn PackResources>) {
        self.packs.push(pack);
    }

    pub fn with_vanilla(root: PathBuf) -> Self {
        let pack = Arc::new(PathPackResources::new("vanilla", root));
        Self { packs: vec![pack] }
    }

    pub fn open_all(&self) -> &[Arc<dyn PackResources>] {
        &self.packs
    }
}

impl Default for PackRepository {
    fn default() -> Self {
        Self::new()
    }
}
