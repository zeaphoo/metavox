use std::collections::BTreeMap;

use crate::converter::FileToIdConverter;
use crate::identifier::Identifier;
use crate::manager::ResourceManager;

pub trait SimpleReloadListener {
    type Prepared;
    fn prepare(&self, rm: &ResourceManager) -> Self::Prepared;
    fn apply(&mut self, prepared: Self::Prepared, rm: &ResourceManager);
}

pub fn scan_json<T, F>(
    rm: &ResourceManager,
    converter: &FileToIdConverter,
    parse: F,
) -> BTreeMap<Identifier, T>
where
    F: Fn(&str) -> Result<T, serde_json::Error>,
{
    let mut map = BTreeMap::new();
    for (file_id, resource) in converter.list_matching(rm) {
        let logical_id = converter.file_to_id(&file_id);
        let text = match resource.read_to_string() {
            Ok(t) => t,
            Err(e) => {
                tracing::error!("Couldn't read data file '{}' from '{}': {}", logical_id, file_id, e);
                continue;
            }
        };
        match parse(&text) {
            Ok(v) => {
                if map.insert(logical_id.clone(), v).is_some() {
                    tracing::error!("Duplicate data file ignored with ID {}", logical_id);
                }
            }
            Err(e) => {
                tracing::error!("Couldn't parse data file '{}' from '{}': {}", logical_id, file_id, e);
            }
        }
    }
    map
}
