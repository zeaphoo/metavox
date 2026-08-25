use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::identifier::Identifier;
use crate::pack::PackResources;
use crate::pack_type::PackType;
use crate::resource::Resource;

pub struct PathPackResources {
    id: String,
    root: PathBuf,
}

impl PathPackResources {
    pub fn new(id: impl Into<String>, root: PathBuf) -> Self {
        Self { id: id.into(), root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn decompose_path(path: &str) -> Option<Vec<&str>> {
        let mut parts = Vec::new();
        for segment in path.split('/') {
            if segment.is_empty() || segment == "." || segment == ".." {
                return None;
            }
            parts.push(segment);
        }
        if parts.is_empty() {
            return None;
        }
        Some(parts)
    }

    fn walk_dir(
        dir: &Path,
        base: &Path,
        namespace: &str,
        pack_id: &str,
        output: &mut dyn FnMut(Identifier, Resource),
    ) {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                Self::walk_dir(&path, base, namespace, pack_id, output);
            } else if path.is_file() {
                let rel = match path.strip_prefix(base) {
                    Ok(r) => r,
                    Err(_) => continue,
                };
                let rel_str = rel.components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                if let Some(id) = Identifier::try_new(namespace, &rel_str) {
                    output(id, Resource::from_file(pack_id, path));
                }
            }
        }
    }
}

impl PackResources for PathPackResources {
    fn pack_id(&self) -> &str {
        &self.id
    }

    fn get_resource(&self, pack_type: PackType, id: &Identifier) -> Option<Resource> {
        let parts = Self::decompose_path(id.path())?;
        let mut path = self.root.join(pack_type.directory()).join(id.namespace());
        for part in parts {
            path = path.join(part);
        }
        if path.is_file() {
            Some(Resource::from_file(&self.id, path))
        } else {
            None
        }
    }

    fn list_resources(
        &self,
        pack_type: PackType,
        namespace: &str,
        path_prefix: &str,
        output: &mut dyn FnMut(Identifier, Resource),
    ) {
        let base = self.root.join(pack_type.directory()).join(namespace);
        let parts = match Self::decompose_path(path_prefix) {
            Some(p) => p,
            None => return,
        };
        let mut search_dir = base.clone();
        for part in &parts {
            search_dir = search_dir.join(part);
        }
        if !search_dir.is_dir() {
            return;
        }
        Self::walk_dir(&search_dir, &base, namespace, &self.id, output);
    }

    fn namespaces(&self, pack_type: PackType) -> BTreeSet<String> {
        let dir = self.root.join(pack_type.directory());
        let mut result = BTreeSet::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if Identifier::is_valid_namespace(&name) {
                        result.insert(name);
                    }
                }
            }
        }
        result
    }
}
