use std::collections::{BTreeSet, HashMap};

use crate::identifier::Identifier;
use crate::pack::PackResources;
use crate::pack_type::PackType;
use crate::resource::Resource;

pub struct MemoryPackResources {
    id: String,
    resources: HashMap<(PackType, Identifier), Vec<u8>>,
}

impl MemoryPackResources {
    pub fn new(id: impl Into<String>) -> Self {
        Self { id: id.into(), resources: HashMap::new() }
    }

    pub fn insert(&mut self, pack_type: PackType, id: Identifier, data: impl Into<Vec<u8>>) {
        self.resources.insert((pack_type, id), data.into());
    }
}

impl PackResources for MemoryPackResources {
    fn pack_id(&self) -> &str {
        &self.id
    }

    fn get_resource(&self, pack_type: PackType, id: &Identifier) -> Option<Resource> {
        self.resources
            .get(&(pack_type, id.clone()))
            .map(|data| Resource::from_memory(&self.id, data.clone()))
    }

    fn list_resources(
        &self,
        pack_type: PackType,
        namespace: &str,
        path_prefix: &str,
        output: &mut dyn FnMut(Identifier, Resource),
    ) {
        let prefix_with_slash = format!("{path_prefix}/");
        for ((pt, id), data) in &self.resources {
            if *pt != pack_type || id.namespace() != namespace {
                continue;
            }
            if id.path().starts_with(&prefix_with_slash) {
                output(id.clone(), Resource::from_memory(&self.id, data.clone()));
            }
        }
    }

    fn namespaces(&self, pack_type: PackType) -> BTreeSet<String> {
        self.resources
            .keys()
            .filter(|(pt, _)| *pt == pack_type)
            .map(|(_, id)| id.namespace().to_string())
            .collect()
    }
}
