use std::sync::Arc;

use metavox_data::{
    FileToIdConverter, Identifier, MemoryPackResources, PackType, ResourceManager,
};

fn make_manager(packs: Vec<Arc<dyn metavox_data::PackResources>>) -> ResourceManager {
    ResourceManager::new(PackType::ServerData, packs)
}

#[test]
fn memory_pack_get_resource() {
    let mut pack = MemoryPackResources::new("test");
    let id = Identifier::new("minecraft", "recipe/test.json");
    pack.insert(PackType::ServerData, id.clone(), b"hello".to_vec());

    let rm = make_manager(vec![Arc::new(pack)]);
    let res = rm.get_resource(&id).unwrap();
    assert_eq!(res.read_to_string().unwrap(), "hello");
    assert_eq!(res.pack_id(), "test");
}

#[test]
fn overlay_high_priority_wins() {
    let id = Identifier::new("minecraft", "recipe/test.json");

    let mut low = MemoryPackResources::new("low");
    low.insert(PackType::ServerData, id.clone(), b"low".to_vec());

    let mut high = MemoryPackResources::new("high");
    high.insert(PackType::ServerData, id.clone(), b"high".to_vec());

    let rm = make_manager(vec![Arc::new(low), Arc::new(high)]);
    let res = rm.get_resource(&id).unwrap();
    assert_eq!(res.read_to_string().unwrap(), "high");
}

#[test]
fn resource_stack_low_to_high() {
    let id = Identifier::new("minecraft", "recipe/test.json");

    let mut low = MemoryPackResources::new("low");
    low.insert(PackType::ServerData, id.clone(), b"low".to_vec());

    let mut high = MemoryPackResources::new("high");
    high.insert(PackType::ServerData, id.clone(), b"high".to_vec());

    let rm = make_manager(vec![Arc::new(low), Arc::new(high)]);
    let stack = rm.get_resource_stack(&id);
    assert_eq!(stack.len(), 2);
    assert_eq!(stack[0].pack_id(), "low");
    assert_eq!(stack[1].pack_id(), "high");
}

#[test]
fn list_resources_later_pack_overrides() {
    let id = Identifier::new("minecraft", "recipe/a.json");

    let mut low = MemoryPackResources::new("low");
    low.insert(PackType::ServerData, id.clone(), b"low".to_vec());

    let mut high = MemoryPackResources::new("high");
    high.insert(PackType::ServerData, id.clone(), b"high".to_vec());

    let rm = make_manager(vec![Arc::new(low), Arc::new(high)]);
    let map = rm.list_resources("recipe", &|_| true);
    assert_eq!(map.len(), 1);
    let res = map.get(&id).unwrap();
    assert_eq!(res.read_to_string().unwrap(), "high");
}

#[test]
fn list_resource_stacks_collects_all() {
    let id = Identifier::new("minecraft", "recipe/a.json");

    let mut low = MemoryPackResources::new("low");
    low.insert(PackType::ServerData, id.clone(), b"low".to_vec());

    let mut high = MemoryPackResources::new("high");
    high.insert(PackType::ServerData, id.clone(), b"high".to_vec());

    let rm = make_manager(vec![Arc::new(low), Arc::new(high)]);
    let map = rm.list_resource_stacks("recipe", &|_| true);
    let stack = map.get(&id).unwrap();
    assert_eq!(stack.len(), 2);
    assert_eq!(stack[0].pack_id(), "low");
    assert_eq!(stack[1].pack_id(), "high");
}

#[test]
fn file_to_id_converter_with_list_matching() {
    let mut pack = MemoryPackResources::new("test");
    pack.insert(
        PackType::ServerData,
        Identifier::new("minecraft", "recipe/crafting_table.json"),
        b"{}".to_vec(),
    );
    pack.insert(
        PackType::ServerData,
        Identifier::new("minecraft", "recipe/stone.json"),
        b"{}".to_vec(),
    );
    pack.insert(
        PackType::ServerData,
        Identifier::new("minecraft", "recipe/readme.txt"),
        b"not json".to_vec(),
    );

    let rm = make_manager(vec![Arc::new(pack)]);
    let conv = FileToIdConverter::json("recipe");
    let map = conv.list_matching(&rm);
    assert_eq!(map.len(), 2);
    assert!(map.contains_key(&Identifier::new("minecraft", "recipe/crafting_table.json")));
    assert!(map.contains_key(&Identifier::new("minecraft", "recipe/stone.json")));
}

#[test]
fn scan_json_parses_and_deduplicates() {
    let mut pack = MemoryPackResources::new("test");
    pack.insert(
        PackType::ServerData,
        Identifier::new("minecraft", "recipe/a.json"),
        br#"{"value": 1}"#.to_vec(),
    );
    pack.insert(
        PackType::ServerData,
        Identifier::new("minecraft", "recipe/b.json"),
        br#"{"value": 2}"#.to_vec(),
    );

    let rm = make_manager(vec![Arc::new(pack)]);
    let conv = FileToIdConverter::json("recipe");
    let map = metavox_data::scan_json(&rm, &conv, |text| {
        serde_json::from_str::<serde_json::Value>(text)
    });
    assert_eq!(map.len(), 2);
    assert!(map.contains_key(&Identifier::new("minecraft", "a")));
    assert!(map.contains_key(&Identifier::new("minecraft", "b")));
}

#[test]
fn namespaces_discovered() {
    let mut pack = MemoryPackResources::new("test");
    pack.insert(
        PackType::ServerData,
        Identifier::new("minecraft", "recipe/a.json"),
        b"{}".to_vec(),
    );
    pack.insert(
        PackType::ServerData,
        Identifier::new("mymod", "recipe/b.json"),
        b"{}".to_vec(),
    );

    let rm = make_manager(vec![Arc::new(pack)]);
    let ns = rm.namespaces();
    assert!(ns.contains("minecraft"));
    assert!(ns.contains("mymod"));
}
