use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::identifier::Identifier;
use crate::pack::PackResources;
use crate::pack_type::PackType;
use crate::repository::PackRepository;
use crate::resource::Resource;

pub struct ResourceManager {
    pack_type: PackType,
    packs: Vec<Arc<dyn PackResources>>,
    namespaces: BTreeSet<String>,
}

impl ResourceManager {
    pub fn from_repository(repo: &PackRepository, pack_type: PackType) -> Self {
        let packs = repo.open_all().to_vec();
        let mut namespaces = BTreeSet::new();
        for pack in &packs {
            namespaces.extend(pack.namespaces(pack_type));
        }
        Self { pack_type, packs, namespaces }
    }

    pub fn new(pack_type: PackType, packs: Vec<Arc<dyn PackResources>>) -> Self {
        let mut namespaces = BTreeSet::new();
        for pack in &packs {
            namespaces.extend(pack.namespaces(pack_type));
        }
        Self { pack_type, packs, namespaces }
    }

    pub fn pack_type(&self) -> PackType {
        self.pack_type
    }

    pub fn namespaces(&self) -> &BTreeSet<String> {
        &self.namespaces
    }

    pub fn get_resource(&self, id: &Identifier) -> Option<Resource> {
        for pack in self.packs.iter().rev() {
            if let Some(r) = pack.get_resource(self.pack_type, id) {
                return Some(r);
            }
        }
        None
    }

    pub fn get_resource_stack(&self, id: &Identifier) -> Vec<Resource> {
        let mut result = Vec::new();
        for pack in self.packs.iter().rev() {
            if let Some(r) = pack.get_resource(self.pack_type, id) {
                result.push(r);
            }
        }
        result.reverse();
        result
    }

    pub fn list_resources(
        &self,
        category: &str,
        predicate: &dyn Fn(&Identifier) -> bool,
    ) -> BTreeMap<Identifier, Resource> {
        let mut map = BTreeMap::new();
        for pack in &self.packs {
            for ns in &self.namespaces {
                pack.list_resources(self.pack_type, ns, category, &mut |id, res| {
                    if predicate(&id) {
                        map.insert(id, res);
                    }
                });
            }
        }
        map
    }

    pub fn list_resource_stacks(
        &self,
        category: &str,
        predicate: &dyn Fn(&Identifier) -> bool,
    ) -> BTreeMap<Identifier, Vec<Resource>> {
        let mut map: BTreeMap<Identifier, Vec<Resource>> = BTreeMap::new();
        for pack in &self.packs {
            for ns in &self.namespaces {
                pack.list_resources(self.pack_type, ns, category, &mut |id, res| {
                    if predicate(&id) {
                        map.entry(id).or_default().push(res);
                    }
                });
            }
        }
        map
    }
}
