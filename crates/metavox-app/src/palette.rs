//! PalettedContainer — MC's palette + bit-packed block storage per section.
//!
//! Each 16×16×16 section stores blocks as palette indices packed into i64 longs.

use crate::nbt::{NbtCompound, NbtTag};

/// A paletted container for one section's 4096 blocks.
#[derive(Clone, Debug)]
pub struct PalettedContainer {
    /// Palette: maps index → block state ID.
    pub palette: Vec<u16>,
    /// Bits per entry (0 for single-value, 4-8 for indirect, 15 for direct).
    pub bits_per_entry: u8,
    /// Packed index data (each i64 holds floor(64/bpe) indices).
    pub data: Vec<i64>,
}

impl PalettedContainer {
    /// Build from a flat array of 4096 block state IDs.
    pub fn from_blocks(blocks: &[u16; 4096]) -> Self {
        // Build palette
        let mut palette: Vec<u16> = Vec::new();
        let mut indices = [0u16; 4096];

        for (i, &block) in blocks.iter().enumerate() {
            let idx = match palette.iter().position(|&p| p == block) {
                Some(idx) => idx,
                None => {
                    palette.push(block);
                    palette.len() - 1
                }
            };
            indices[i] = idx as u16;
        }

        // Single-value optimization
        if palette.len() == 1 {
            return Self {
                palette,
                bits_per_entry: 0,
                data: Vec::new(),
            };
        }

        // Determine bits per entry (MC uses min 4 for block states)
        let bits = (palette.len() as f64).log2().ceil() as u8;
        let bits_per_entry = bits.max(4).min(15);

        let data = pack_indices(&indices, bits_per_entry);

        Self {
            palette,
            bits_per_entry,
            data,
        }
    }

    /// Decode back to 4096 block state IDs.
    pub fn to_blocks(&self) -> [u16; 4096] {
        let mut blocks = [0u16; 4096];

        if self.bits_per_entry == 0 {
            let val = self.palette.first().copied().unwrap_or(0);
            blocks.fill(val);
            return blocks;
        }

        let indices = unpack_indices(&self.data, self.bits_per_entry, 4096);
        for (i, &idx) in indices.iter().enumerate() {
            blocks[i] = self.palette.get(idx as usize).copied().unwrap_or(0);
        }
        blocks
    }

    /// Serialize to NBT compound (MC's `block_states` format).
    pub fn to_nbt(&self) -> NbtCompound {
        let mut compound = NbtCompound::new();

        let palette_nbt: Vec<NbtTag> = self
            .palette
            .iter()
            .map(|&id| NbtTag::Int(id as i32))
            .collect();
        compound.insert("palette".into(), NbtTag::List(palette_nbt));

        if !self.data.is_empty() {
            compound.insert(
                "data".into(),
                NbtTag::LongArray(self.data.clone()),
            );
        }

        compound
    }

    /// Deserialize from NBT compound.
    pub fn from_nbt(compound: &NbtCompound) -> Option<Self> {
        let palette_list = match compound.get("palette")? {
            NbtTag::List(items) => items,
            _ => return None,
        };

        let palette: Vec<u16> = palette_list
            .iter()
            .filter_map(|t| t.as_int().map(|v| v as u16))
            .collect();

        if palette.len() == 1 {
            return Some(Self {
                palette,
                bits_per_entry: 0,
                data: Vec::new(),
            });
        }

        let data = match compound.get("data") {
            Some(NbtTag::LongArray(arr)) => arr.clone(),
            _ => Vec::new(),
        };

        let bits = (palette.len() as f64).log2().ceil() as u8;
        let bits_per_entry = bits.max(4).min(15);

        Some(Self {
            palette,
            bits_per_entry,
            data,
        })
    }
}

/// Pack indices into i64 longs (MC format: no splitting across longs).
pub(crate) fn pack_indices(indices: &[u16], bits_per_entry: u8) -> Vec<i64> {
    if bits_per_entry == 0 {
        return Vec::new();
    }

    let entries_per_long = 64 / bits_per_entry as usize;
    let num_longs = (indices.len() + entries_per_long - 1) / entries_per_long;
    let mut data = vec![0i64; num_longs];
    let mask = (1i64 << bits_per_entry) - 1;

    for (i, &idx) in indices.iter().enumerate() {
        let long_idx = i / entries_per_long;
        let bit_offset = (i % entries_per_long) * bits_per_entry as usize;
        data[long_idx] |= ((idx as i64) & mask) << bit_offset;
    }

    data
}

/// Unpack indices from i64 longs.
pub(crate) fn unpack_indices(data: &[i64], bits_per_entry: u8, count: usize) -> Vec<u16> {
    if bits_per_entry == 0 || data.is_empty() {
        return vec![0; count];
    }

    let entries_per_long = 64 / bits_per_entry as usize;
    let mask = (1i64 << bits_per_entry) - 1;
    let mut indices = Vec::with_capacity(count);

    for i in 0..count {
        let long_idx = i / entries_per_long;
        let bit_offset = (i % entries_per_long) * bits_per_entry as usize;
        if long_idx < data.len() {
            let val = ((data[long_idx] >> bit_offset) & mask) as u16;
            indices.push(val);
        } else {
            indices.push(0);
        }
    }

    indices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_value_optimization() {
        let blocks = [42u16; 4096];
        let pc = PalettedContainer::from_blocks(&blocks);
        assert_eq!(pc.bits_per_entry, 0);
        assert_eq!(pc.palette, vec![42]);
        assert!(pc.data.is_empty());

        let decoded = pc.to_blocks();
        assert_eq!(decoded, blocks);
    }

    #[test]
    fn roundtrip_two_values() {
        let mut blocks = [0u16; 4096];
        blocks[0] = 1;
        blocks[100] = 5;
        blocks[4095] = 1;

        let pc = PalettedContainer::from_blocks(&blocks);
        assert!(pc.bits_per_entry >= 4);
        assert_eq!(pc.palette.len(), 3); // 0, 1, 5

        let decoded = pc.to_blocks();
        assert_eq!(decoded, blocks);
    }

    #[test]
    fn roundtrip_many_values() {
        let mut blocks = [0u16; 4096];
        for i in 0..4096 {
            blocks[i] = (i % 256) as u16;
        }

        let pc = PalettedContainer::from_blocks(&blocks);
        let decoded = pc.to_blocks();
        assert_eq!(decoded, blocks);
    }

    #[test]
    fn nbt_roundtrip() {
        let mut blocks = [0u16; 4096];
        blocks[0] = 3;
        blocks[1] = 7;
        blocks[2048] = 3;

        let pc = PalettedContainer::from_blocks(&blocks);
        let nbt = pc.to_nbt();
        let pc2 = PalettedContainer::from_nbt(&nbt).unwrap();
        let decoded = pc2.to_blocks();
        assert_eq!(decoded, blocks);
    }

    #[test]
    fn pack_unpack_roundtrip() {
        let indices: Vec<u16> = (0..4096).map(|i| (i % 16) as u16).collect();
        let packed = pack_indices(&indices, 4);
        let unpacked = unpack_indices(&packed, 4, 4096);
        assert_eq!(indices, unpacked);
    }
}
