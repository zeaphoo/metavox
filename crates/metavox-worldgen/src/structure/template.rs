//! Structure template loader — parses `.nbt` structure files and places blocks.
//!
//! A [`StructureTemplate`] holds the palette (block name → index), block list
//! (position + palette index), and bounding-box size loaded from gzip-compressed
//! NBT files under `data/minecraft/structure/`.

use std::io;
use std::path::Path;

use metavox_core::block::BlockId;

use crate::blocks;
use crate::feature::blocks as feature_blocks;
use crate::nbt;

/// A loaded structure template ready for placement.
#[derive(Clone, Debug)]
pub struct StructureTemplate {
    /// Bounding box size in blocks (x, y, z).
    pub size: (i32, i32, i32),
    /// Palette: index → block name (e.g. "minecraft:stone").
    pub palette: Vec<String>,
    /// Blocks: (x, y, z, palette_index).
    pub blocks: Vec<(i32, i32, i32, u32)>,
}

impl StructureTemplate {
    /// Load a structure from a gzip-compressed `.nbt` file.
    pub fn load(path: &Path) -> io::Result<Self> {
        let data = std::fs::read(path)?;
        let (_name, root) = nbt::read_nbt_gzip(&data)?;

        let size = read_size(&root)?;
        let palette = read_palette(&root)?;
        let blocks = read_blocks(&root)?;

        Ok(Self { size, palette, blocks })
    }

    /// Resolve the palette to [`crate::BlockId`] values. Entries that can't be
    /// resolved become [`blocks::AIR`]. Returns `(resolved_ids, unresolved_count)`.
    pub fn resolve_palette(&self) -> (Vec<BlockId>, usize) {
        let mut unresolved = 0;
        let ids: Vec<_> = self
            .palette
            .iter()
            .map(|name| {
                feature_blocks::block_id_from_state(name, &[]).unwrap_or_else(|| {
                    unresolved += 1;
                    blocks::AIR
                })
            })
            .collect();
        (ids, unresolved)
    }
}

fn read_size(root: &nbt::NbtCompound) -> io::Result<(i32, i32, i32)> {
    let list = root
        .get("size")
        .and_then(|v| v.as_list())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing 'size' list"))?;
    if list.len() != 3 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "'size' must have 3 elements"));
    }
    let x = list[0].as_int().unwrap_or(0);
    let y = list[1].as_int().unwrap_or(0);
    let z = list[2].as_int().unwrap_or(0);
    Ok((x, y, z))
}

fn read_palette(root: &nbt::NbtCompound) -> io::Result<Vec<String>> {
    let list = root
        .get("palette")
        .and_then(|v| v.as_list())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing 'palette' list"))?;
    let mut names = Vec::with_capacity(list.len());
    for tag in list {
        let compound = tag
            .as_compound()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "palette entry not compound"))?;
        let name = compound
            .get("Name")
            .and_then(|v| v.as_string())
            .unwrap_or("minecraft:air")
            .to_string();
        names.push(name);
    }
    Ok(names)
}

fn read_blocks(root: &nbt::NbtCompound) -> io::Result<Vec<(i32, i32, i32, u32)>> {
    let list = root
        .get("blocks")
        .and_then(|v| v.as_list())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing 'blocks' list"))?;
    let mut blocks = Vec::with_capacity(list.len());
    for tag in list {
        let compound = tag
            .as_compound()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "block entry not compound"))?;
        let pos = compound
            .get("pos")
            .and_then(|v| v.as_list())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing 'pos'"))?;
        let state = compound
            .get("state")
            .and_then(|v| v.as_int())
            .unwrap_or(0) as u32;
        if pos.len() != 3 {
            continue;
        }
        let x = pos[0].as_int().unwrap_or(0);
        let y = pos[1].as_int().unwrap_or(0);
        let z = pos[2].as_int().unwrap_or(0);
        blocks.push((x, y, z, state));
    }
    Ok(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_igloo_bottom() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../.links/minecraft_client_1.21.11/data/minecraft/structure/igloo/bottom.nbt"
        );
        let tmpl = StructureTemplate::load(Path::new(path)).expect("load igloo bottom");
        assert_eq!(tmpl.size, (7, 6, 9));
        assert!(tmpl.palette.len() > 10);
        assert!(tmpl.blocks.len() > 100);
        assert!(tmpl.palette.contains(&"minecraft:stone".to_string()));
    }

    #[test]
    fn resolve_palette_maps_known_blocks() {
        let tmpl = StructureTemplate {
            size: (1, 1, 1),
            palette: vec!["minecraft:stone".into(), "minecraft:dirt".into()],
            blocks: vec![(0, 0, 0, 0), (0, 0, 0, 1)],
        };
        let (ids, unresolved) = tmpl.resolve_palette();
        assert_eq!(unresolved, 0);
        assert_eq!(ids[0], blocks::STONE);
        assert_eq!(ids[1], blocks::DIRT);
    }
}
