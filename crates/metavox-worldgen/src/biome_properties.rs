//! Data-driven biome properties — loads cosmetic fields from
//! `data/minecraft/worldgen/biome/*.json` (MC RegistryDataLoader + Biome.DIRECT_CODEC).

use metavox_data::{FileToIdConverter, ResourceManager};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GrassColorModifier {
    None,
    Swamp,
    DarkForest,
    PaleGarden,
}

#[derive(Debug, Clone)]
pub struct BiomeProps {
    pub temperature: f64,
    pub downfall: f64,
    pub water_color: [u8; 3],
    pub sky_color: [u8; 3],
    pub fog_color: [u8; 3],
    pub water_fog_color: [u8; 3],
    pub grass_color: Option<[u8; 3]>,
    pub foliage_color: Option<[u8; 3]>,
    pub grass_color_modifier: GrassColorModifier,
}

const DEFAULT_WATER_COLOR: [u8; 3] = [0x3F, 0x76, 0xE4];
const DEFAULT_SKY_COLOR: [u8; 3] = [0x78, 0xA7, 0xFF];
const DEFAULT_FOG_COLOR: [u8; 3] = [0xC0, 0xD8, 0xFF];
const DEFAULT_WATER_FOG_COLOR: [u8; 3] = [0x05, 0x05, 0x33];

pub struct BiomeProperties {
    by_name: HashMap<String, BiomeProps>,
}

impl BiomeProperties {
    pub fn from_resources(rm: &ResourceManager) -> Self {
        let converter = FileToIdConverter::json("worldgen/biome");
        let map = converter.list_matching(rm);
        let mut by_name = HashMap::new();

        for (file_id, resource) in &map {
            let logical_id = converter.file_to_id(file_id);
            let name = logical_id.path().to_string();
            let Ok(content) = resource.read_to_string() else { continue };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) else { continue };
            let props = Self::parse_biome(&json);
            by_name.insert(name, props);
        }

        tracing::info!("Loaded {} biome properties", by_name.len());
        Self { by_name }
    }

    fn parse_biome(json: &serde_json::Value) -> BiomeProps {
        let temperature = json["temperature"].as_f64().unwrap_or(0.5);
        let downfall = json["downfall"].as_f64().unwrap_or(0.5);

        let effects = &json["effects"];
        let water_color = parse_color(&effects["water_color"]).unwrap_or(DEFAULT_WATER_COLOR);
        let grass_color = parse_color(&effects["grass_color"]);
        let foliage_color = parse_color(&effects["foliage_color"]);
        let grass_color_modifier = match effects["grass_color_modifier"].as_str() {
            Some("swamp") => GrassColorModifier::Swamp,
            Some("dark_forest") => GrassColorModifier::DarkForest,
            Some("pale_garden") => GrassColorModifier::PaleGarden,
            _ => GrassColorModifier::None,
        };

        let attrs = &json["attributes"];
        let sky_color = parse_color(&attrs["minecraft:visual/sky_color"]).unwrap_or(DEFAULT_SKY_COLOR);
        let fog_color = parse_color(&attrs["minecraft:visual/fog_color"]).unwrap_or(DEFAULT_FOG_COLOR);
        let water_fog_color = parse_color(&attrs["minecraft:visual/water_fog_color"])
            .unwrap_or(DEFAULT_WATER_FOG_COLOR);

        BiomeProps {
            temperature,
            downfall,
            water_color,
            sky_color,
            fog_color,
            water_fog_color,
            grass_color,
            foliage_color,
            grass_color_modifier,
        }
    }

    pub fn get(&self, biome_name: &str) -> Option<&BiomeProps> {
        self.by_name.get(biome_name)
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

fn parse_color(val: &serde_json::Value) -> Option<[u8; 3]> {
    match val {
        serde_json::Value::String(s) => {
            let hex = s.strip_prefix('#')?;
            if hex.len() != 6 {
                return None;
            }
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some([r, g, b])
        }
        serde_json::Value::Number(n) => {
            let v = n.as_u64()? as u32;
            Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_color() {
        let val = serde_json::json!("#3f76e4");
        assert_eq!(parse_color(&val), Some([0x3F, 0x76, 0xE4]));
    }

    #[test]
    fn parse_int_color() {
        let val = serde_json::json!(0x3F76E4_u64);
        assert_eq!(parse_color(&val), Some([0x3F, 0x76, 0xE4]));
    }

    #[test]
    fn parse_null_color() {
        let val = serde_json::Value::Null;
        assert_eq!(parse_color(&val), None);
    }

    #[test]
    fn load_from_vanilla() {
        let Ok(rm) = metavox_data::vanilla_data_manager() else { return };
        let props = BiomeProperties::from_resources(&rm);
        assert_eq!(props.len(), 65);

        let plains = props.get("plains").expect("plains");
        assert!((plains.temperature - 0.8).abs() < 1e-9);
        assert!((plains.downfall - 0.4).abs() < 1e-9);
        assert_eq!(plains.water_color, [0x3F, 0x76, 0xE4]);
        assert_eq!(plains.sky_color, [0x78, 0xA7, 0xFF]);
        assert_eq!(plains.grass_color_modifier, GrassColorModifier::None);

        let swamp = props.get("swamp").expect("swamp");
        assert_eq!(swamp.water_color, [0x61, 0x7B, 0x64]);
        assert_eq!(swamp.foliage_color, Some([0x6A, 0x70, 0x39]));
        assert_eq!(swamp.grass_color_modifier, GrassColorModifier::Swamp);
        assert_eq!(swamp.water_fog_color, [0x23, 0x23, 0x17]);
    }
}
