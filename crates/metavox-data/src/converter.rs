use std::collections::BTreeMap;

use crate::identifier::Identifier;
use crate::manager::ResourceManager;
use crate::resource::Resource;

pub struct FileToIdConverter {
    prefix: String,
    extension: String,
}

impl FileToIdConverter {
    pub fn new(prefix: impl Into<String>, extension: impl Into<String>) -> Self {
        Self { prefix: prefix.into(), extension: extension.into() }
    }

    pub fn json(prefix: &str) -> Self {
        Self::new(prefix, ".json")
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    pub fn extension(&self) -> &str {
        &self.extension
    }

    pub fn id_to_file(&self, id: &Identifier) -> Identifier {
        id.with_path(format!("{}/{}{}", self.prefix, id.path(), self.extension))
    }

    pub fn file_to_id(&self, id: &Identifier) -> Identifier {
        let path = id.path();
        let start = self.prefix.len() + 1;
        let end = path.len() - self.extension.len();
        id.with_path(path[start..end].to_string())
    }

    pub fn list_matching(&self, rm: &ResourceManager) -> BTreeMap<Identifier, Resource> {
        let ext = self.extension.clone();
        rm.list_resources(&self.prefix, &move |id| id.path().ends_with(&ext))
    }

    pub fn list_matching_stacks(&self, rm: &ResourceManager) -> BTreeMap<Identifier, Vec<Resource>> {
        let ext = self.extension.clone();
        rm.list_resource_stacks(&self.prefix, &move |id| id.path().ends_with(&ext))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_to_file_roundtrip() {
        let conv = FileToIdConverter::json("recipe");
        let id = Identifier::new("minecraft", "crafting_table");
        let file = conv.id_to_file(&id);
        assert_eq!(file.path(), "recipe/crafting_table.json");
        let back = conv.file_to_id(&file);
        assert_eq!(back, id);
    }

    #[test]
    fn nested_path_roundtrip() {
        let conv = FileToIdConverter::json("worldgen/biome");
        let id = Identifier::new("minecraft", "plains");
        let file = conv.id_to_file(&id);
        assert_eq!(file.path(), "worldgen/biome/plains.json");
        let back = conv.file_to_id(&file);
        assert_eq!(back, id);
    }

    #[test]
    fn tags_prefix() {
        let conv = FileToIdConverter::json("tags/item");
        let id = Identifier::new("minecraft", "planks");
        let file = conv.id_to_file(&id);
        assert_eq!(file.path(), "tags/item/planks.json");
        let back = conv.file_to_id(&file);
        assert_eq!(back, id);
    }
}
