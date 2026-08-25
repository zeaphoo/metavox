use metavox_data::{discover_vanilla_root, FileToIdConverter, PackRepository, PackType, ResourceManager};

fn try_manager() -> Option<ResourceManager> {
    let root = discover_vanilla_root().ok()?;
    let repo = PackRepository::with_vanilla(root);
    Some(ResourceManager::from_repository(&repo, PackType::ServerData))
}

#[test]
fn vanilla_recipes_count() {
    let Some(rm) = try_manager() else { return };
    let conv = FileToIdConverter::json("recipe");
    let map = conv.list_matching(&rm);
    assert!(map.len() > 1400, "expected ~1470 recipes, got {}", map.len());
}

#[test]
fn vanilla_item_tags_count() {
    let Some(rm) = try_manager() else { return };
    let conv = FileToIdConverter::json("tags/item");
    let map = conv.list_matching(&rm);
    assert!(map.len() >= 178, "expected >=178 item tags, got {}", map.len());
}

#[test]
fn vanilla_advancements_count() {
    let Some(rm) = try_manager() else { return };
    let conv = FileToIdConverter::json("advancement");
    let map = conv.list_matching(&rm);
    assert!(map.len() > 1500, "expected ~1584 advancements, got {}", map.len());
}

#[test]
fn vanilla_biomes_count() {
    let Some(rm) = try_manager() else { return };
    let conv = FileToIdConverter::json("worldgen/biome");
    let map = conv.list_matching(&rm);
    assert_eq!(map.len(), 65, "expected 65 biomes, got {}", map.len());
}

#[test]
fn vanilla_noise_count() {
    let Some(rm) = try_manager() else { return };
    let conv = FileToIdConverter::json("worldgen/noise");
    let map = conv.list_matching(&rm);
    assert_eq!(map.len(), 60, "expected 60 noise params, got {}", map.len());
}

#[test]
fn vanilla_get_resource_works() {
    let Some(rm) = try_manager() else { return };
    let id = metavox_data::Identifier::new("minecraft", "worldgen/biome/plains.json");
    let res = rm.get_resource(&id).expect("plains.json should exist");
    let text = res.read_to_string().unwrap();
    assert!(text.contains("temperature"));
}
