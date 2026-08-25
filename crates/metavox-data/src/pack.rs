use std::collections::BTreeSet;

use crate::identifier::Identifier;
use crate::pack_type::PackType;
use crate::resource::Resource;

pub trait PackResources: Send + Sync {
    fn pack_id(&self) -> &str;

    fn get_resource(&self, pack_type: PackType, id: &Identifier) -> Option<Resource>;

    fn list_resources(
        &self,
        pack_type: PackType,
        namespace: &str,
        path_prefix: &str,
        output: &mut dyn FnMut(Identifier, Resource),
    );

    fn namespaces(&self, pack_type: PackType) -> BTreeSet<String>;
}
