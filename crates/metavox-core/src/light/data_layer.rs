//! `DataLayer` — MC's `net.minecraft.world.level.chunk.DataLayer`.
//!
//! A 16×16×16 section's worth of 4-bit light values packed into 2048 bytes.
//! Storage is lazy: a layer whose values all equal `default_value` keeps
//! `data == None` and materializes the byte array only on first write or on
//! `get_data` (MC's `getData()`), which keeps empty sections nearly free.

/// 2048 bytes of packed nibbles (MC's `DataLayer.SIZE_BYTES`).
pub const SIZE_BYTES: usize = 2048;

/// Packed nibble array for one section (MC's `DataLayer`).
#[derive(Clone, Debug)]
pub struct DataLayer {
    /// `None` while every cell still equals `default_value` (lazy allocation).
    data: Option<Box<[u8; SIZE_BYTES]>>,
    default_value: u8,
}

impl DataLayer {
    /// An empty layer whose cells all read `default_value` (0..=15).
    pub const fn new(default_value: u8) -> Self {
        Self {
            data: None,
            default_value: default_value & 15,
        }
    }

    /// Wrap an existing 2048-byte payload (read from NBT).
    pub fn from_bytes(bytes: [u8; SIZE_BYTES]) -> Self {
        Self {
            data: Some(Box::new(bytes)),
            default_value: 0,
        }
    }

    /// MC's `DataLayer.getIndex`: `y<<8 | z<<4 | x`.
    #[inline]
    pub const fn index(x: usize, y: usize, z: usize) -> usize {
        (y << 8) | (z << 4) | x
    }

    #[inline]
    const fn byte_index(index: usize) -> usize {
        index >> 1
    }

    #[inline]
    const fn is_low_nibble(index: usize) -> bool {
        (index & 1) == 0
    }

    /// Pack a 4-bit value into both nibbles of a byte (MC fills the array with
    /// `defaultValue | defaultValue << 4`).
    #[inline]
    const fn packed(value: u8) -> u8 {
        let v = value & 15;
        v | (v << 4)
    }

    /// Read the light level (0..=15) at a section-local coordinate.
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u8 {
        self.get_index(Self::index(x, y, z))
    }

    #[inline]
    pub fn get_index(&self, index: usize) -> u8 {
        match &self.data {
            None => self.default_value,
            Some(data) => {
                let b = data[Self::byte_index(index)];
                if Self::is_low_nibble(index) {
                    b & 15
                } else {
                    (b >> 4) & 15
                }
            }
        }
    }

    /// Write a light level (0..=15) at a section-local coordinate.
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, value: u8) {
        self.set_index(Self::index(x, y, z), value);
    }

    #[inline]
    pub fn set_index(&mut self, index: usize, value: u8) {
        let value = value & 15;
        if self.data.is_none() {
            if value == self.default_value {
                return; // still uniformly the default
            }
            self.data = Some(Box::new([Self::packed(self.default_value); SIZE_BYTES]));
        }
        let data = self.data.as_mut().unwrap();
        let i = Self::byte_index(index);
        if Self::is_low_nibble(index) {
            data[i] = (data[i] & 0xF0) | value;
        } else {
            data[i] = (data[i] & 0x0F) | (value << 4);
        }
    }

    /// Reset every cell to `value` by dropping the backing array (MC's `fill`).
    pub fn fill(&mut self, value: u8) {
        self.default_value = value & 15;
        self.data = None;
    }

    /// Materialize and return the packed bytes (MC's `getData`), allocating and
    /// filling with the default if the layer was lazy.
    pub fn get_data(&mut self) -> &mut [u8; SIZE_BYTES] {
        if self.data.is_none() {
            self.data = Some(Box::new([Self::packed(self.default_value); SIZE_BYTES]));
        }
        self.data.as_mut().unwrap()
    }

    /// The packed bytes without materializing (None if lazy).
    pub fn data(&self) -> Option<&[u8; SIZE_BYTES]> {
        self.data.as_deref()
    }

    /// MC's `isEmpty`: lazy and default 0.
    pub fn is_empty(&self) -> bool {
        self.data.is_none() && self.default_value == 0
    }

    /// The uniform value if lazy (None once any cell differs).
    pub fn uniform_value(&self) -> Option<u8> {
        self.data.as_ref().map(|_| ()).map_or(Some(self.default_value), |_| None)
    }
}

impl PartialEq for DataLayer {
    fn eq(&self, other: &Self) -> bool {
        (0..4096).all(|i| self.get_index(i) == other.get_index(i))
    }
}

impl Eq for DataLayer {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_matches_mc() {
        assert_eq!(DataLayer::index(0, 0, 0), 0);
        assert_eq!(DataLayer::index(15, 0, 0), 15);
        assert_eq!(DataLayer::index(0, 0, 15), 240);
        assert_eq!(DataLayer::index(0, 15, 0), 3840);
        assert_eq!(DataLayer::index(15, 15, 15), 4095);
    }

    #[test]
    fn lazy_reads_default() {
        let layer = DataLayer::new(0);
        assert!(layer.is_empty());
        assert_eq!(layer.get(3, 4, 5), 0);

        let layer = DataLayer::new(15);
        assert!(!layer.is_empty()); // default != 0
        assert_eq!(layer.get(3, 4, 5), 15);
        assert_eq!(layer.data(), None); // still lazy
    }

    #[test]
    fn set_materializes_and_packs_nibbles() {
        let mut layer = DataLayer::new(0);
        layer.set(0, 0, 0, 7); // index 0 -> low nibble of byte 0
        layer.set(1, 0, 0, 9); // index 1 -> high nibble of byte 0
        assert_eq!(layer.get(0, 0, 0), 7);
        assert_eq!(layer.get(1, 0, 0), 9);
        // Golden byte: low=7, high=9 -> 0x97.
        assert_eq!(layer.data().unwrap()[0], 0x97);
    }

    #[test]
    fn golden_bytes_against_hand_computed() {
        let mut layer = DataLayer::new(0);
        // Set a spread of cells and verify the exact packed bytes.
        layer.set(2, 0, 0, 5); // index 2 -> byte 1 low
        layer.set(3, 0, 0, 10); // index 3 -> byte 1 high
        layer.set(15, 0, 0, 15); // index 15 -> byte 7 high
        let d = layer.data().unwrap();
        assert_eq!(d[1], (10 << 4) | 5);
        assert_eq!(d[7], 0xF0);
        assert_eq!(d[0], 0x00);
    }

    #[test]
    fn setting_to_default_stays_lazy() {
        let mut layer = DataLayer::new(4);
        layer.set(1, 2, 3, 4); // equals default -> no allocation
        assert_eq!(layer.data(), None);
        layer.set(1, 2, 3, 5); // differs -> materializes
        assert!(layer.data().is_some());
        assert_eq!(layer.get(0, 0, 0), 4); // untouched cells keep default
        assert_eq!(layer.get(1, 2, 3), 5);
    }

    #[test]
    fn fill_resets_to_lazy() {
        let mut layer = DataLayer::new(0);
        layer.set(5, 5, 5, 12);
        assert!(layer.data().is_some());
        layer.fill(15);
        assert_eq!(layer.data(), None);
        assert_eq!(layer.get(5, 5, 5), 15);
        assert_eq!(layer.get(0, 0, 0), 15);
    }

    #[test]
    fn from_bytes_roundtrip_via_get_data() {
        let mut src = DataLayer::new(0);
        for i in 0..4096 {
            src.set_index(i, (i % 16) as u8);
        }
        let bytes = *src.get_data();
        let restored = DataLayer::from_bytes(bytes);
        for i in 0..4096 {
            assert_eq!(restored.get_index(i), (i % 16) as u8);
        }
    }

    #[test]
    fn get_data_materializes_default_fill() {
        let mut layer = DataLayer::new(9);
        {
            let d = layer.get_data();
            assert_eq!(d.len(), SIZE_BYTES);
            // Every nibble should read 9.
            assert_eq!(d[0], 0x99);
            assert_eq!(d[SIZE_BYTES - 1], 0x99);
        }
        assert_eq!(layer.get(7, 7, 7), 9);
    }
}
