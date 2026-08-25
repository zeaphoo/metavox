//! Block state property system — 1:1 with MC's StateDefinition/Property.
//!
//! Each block has a StateDefinition listing its properties. The cartesian
//! product of all property values gives the set of possible states, indexed
//! 0..state_count. BlockState.state_data stores this local index.
//!
//! Encoding: properties are packed into state_data in declaration order.
//! Each property occupies ceil_log2(value_count) bits. get/set operate on
//! these bit fields.

/// A single block state property (MC's `Property<T>`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Property {
    Boolean { name: &'static str },
    Integer { name: &'static str, min: u8, max: u8 },
    Enum { name: &'static str, values: &'static [&'static str] },
}

impl Property {
    pub fn name(&self) -> &'static str {
        match self {
            Property::Boolean { name } => name,
            Property::Integer { name, .. } => name,
            Property::Enum { name, .. } => name,
        }
    }

    /// Number of possible values for this property.
    pub fn value_count(&self) -> u8 {
        match self {
            Property::Boolean { .. } => 2,
            Property::Integer { min, max, .. } => max - min + 1,
            Property::Enum { values, .. } => values.len() as u8,
        }
    }

    /// Bits needed to encode this property's values.
    pub fn bit_width(&self) -> u32 {
        ceil_log2(self.value_count() as u32)
    }

    /// Convert a raw stored value (0-based index) to the property's domain value.
    pub fn to_domain(&self, raw: u8) -> u8 {
        match self {
            Property::Boolean { .. } => raw,
            Property::Integer { min, .. } => min + raw,
            Property::Enum { .. } => raw,
        }
    }

    /// Convert a domain value to the raw stored index.
    pub fn to_raw(&self, domain: u8) -> u8 {
        match self {
            Property::Boolean { .. } => domain,
            Property::Integer { min, .. } => domain - min,
            Property::Enum { .. } => domain,
        }
    }

    /// Get the string name for a raw value index.
    pub fn value_name(&self, raw: u8) -> &'static str {
        match self {
            Property::Boolean { .. } => {
                if raw == 0 { "true" } else { "false" }
            }
            Property::Integer { min, .. } => {
                // Can't return dynamic strings as &'static str; use a lookup
                // only for small ranges. Caller should format if needed.
                let _ = min;
                ""
            }
            Property::Enum { values, .. } => values[raw as usize],
        }
    }

    /// Parse a string value to a raw index. Returns None if not found.
    pub fn parse_value(&self, s: &str) -> Option<u8> {
        match self {
            Property::Boolean { .. } => match s {
                "true" => Some(0),
                "false" => Some(1),
                _ => None,
            },
            Property::Integer { min, max, .. } => {
                let v: u8 = s.parse().ok()?;
                if v >= *min && v <= *max { Some(v - min) } else { None }
            }
            Property::Enum { values, .. } => {
                values.iter().position(|&v| v == s).map(|i| i as u8)
            }
        }
    }
}

/// Block state definition (MC's `StateDefinition<Block, BlockState>`).
///
/// Owns the property list and precomputed bit layout for a single block type.
#[derive(Clone, Debug)]
pub struct StateDefinition {
    pub properties: Vec<Property>,
    /// Total number of states (cartesian product of all property value counts).
    pub state_count: u16,
    /// Bit offset of each property within state_data (parallel to `properties`).
    bit_offsets: Vec<u32>,
    /// Bit mask for each property (parallel to `properties`).
    bit_masks: Vec<u16>,
}

impl StateDefinition {
    /// Build a definition from a property list. Computes state_count and bit layout.
    pub fn new(properties: Vec<Property>) -> Self {
        let mut state_count: u32 = 1;
        let mut bit_offsets = Vec::with_capacity(properties.len());
        let mut bit_masks = Vec::with_capacity(properties.len());
        let mut offset = 0u32;

        for prop in &properties {
            let count = prop.value_count() as u32;
            state_count *= count;
            let width = prop.bit_width();
            bit_offsets.push(offset);
            bit_masks.push(if width >= 16 { 0xFFFF } else { (1u16 << width) - 1 });
            offset += width;
        }

        debug_assert!(
            offset <= 16,
            "StateDefinition exceeds 16 bits: {} bits needed",
            offset
        );

        Self {
            properties,
            state_count: state_count as u16,
            bit_offsets,
            bit_masks,
        }
    }

    /// Empty definition for blocks with no properties (state_count = 1).
    pub fn empty() -> Self {
        Self {
            properties: Vec::new(),
            state_count: 1,
            bit_offsets: Vec::new(),
            bit_masks: Vec::new(),
        }
    }

    /// Find a property by name, returning its index in the properties list.
    pub fn property_index(&self, name: &str) -> Option<usize> {
        self.properties.iter().position(|p| p.name() == name)
    }

    /// Get the raw value of a property from state_data.
    pub fn get_raw(&self, state_data: u16, prop_idx: usize) -> u8 {
        let offset = self.bit_offsets[prop_idx];
        let mask = self.bit_masks[prop_idx];
        ((state_data >> offset) & mask) as u8
    }

    /// Set the raw value of a property in state_data, returning the new state_data.
    pub fn set_raw(&self, state_data: u16, prop_idx: usize, raw: u8) -> u16 {
        let offset = self.bit_offsets[prop_idx];
        let mask = self.bit_masks[prop_idx];
        let cleared = state_data & !(mask << offset);
        cleared | ((raw as u16 & mask) << offset)
    }

    /// Get the domain value of a property from state_data.
    pub fn get(&self, state_data: u16, prop_idx: usize) -> u8 {
        let raw = self.get_raw(state_data, prop_idx);
        self.properties[prop_idx].to_domain(raw)
    }

    /// Set the domain value of a property, returning new state_data.
    pub fn set(&self, state_data: u16, prop_idx: usize, domain: u8) -> u16 {
        let raw = self.properties[prop_idx].to_raw(domain);
        self.set_raw(state_data, prop_idx, raw)
    }

    /// Get a property value by name. Returns None if property not found.
    pub fn get_by_name(&self, state_data: u16, name: &str) -> Option<u8> {
        let idx = self.property_index(name)?;
        Some(self.get(state_data, idx))
    }

    /// Set a property value by name. Returns None if property not found.
    pub fn set_by_name(&self, state_data: u16, name: &str, domain: u8) -> Option<u16> {
        let idx = self.property_index(name)?;
        Some(self.set(state_data, idx, domain))
    }
}

/// Ceiling of log2. Returns 0 for n <= 1.
pub fn ceil_log2(n: u32) -> u32 {
    if n <= 1 {
        return 0;
    }
    32 - (n - 1).leading_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ceil_log2_values() {
        assert_eq!(ceil_log2(0), 0);
        assert_eq!(ceil_log2(1), 0);
        assert_eq!(ceil_log2(2), 1);
        assert_eq!(ceil_log2(3), 2);
        assert_eq!(ceil_log2(4), 2);
        assert_eq!(ceil_log2(5), 3);
        assert_eq!(ceil_log2(6), 3);
        assert_eq!(ceil_log2(7), 3);
        assert_eq!(ceil_log2(8), 3);
        assert_eq!(ceil_log2(9), 4);
        assert_eq!(ceil_log2(16), 4);
    }

    #[test]
    fn boolean_property_encoding() {
        let prop = Property::Boolean { name: "open" };
        assert_eq!(prop.value_count(), 2);
        assert_eq!(prop.bit_width(), 1);
        assert_eq!(prop.to_domain(0), 0); // true
        assert_eq!(prop.to_domain(1), 1); // false
        assert_eq!(prop.parse_value("true"), Some(0));
        assert_eq!(prop.parse_value("false"), Some(1));
    }

    #[test]
    fn integer_property_encoding() {
        let prop = Property::Integer { name: "moisture", min: 0, max: 7 };
        assert_eq!(prop.value_count(), 8);
        assert_eq!(prop.bit_width(), 3);
        assert_eq!(prop.to_domain(0), 0);
        assert_eq!(prop.to_domain(7), 7);
        assert_eq!(prop.to_raw(5), 5);
        assert_eq!(prop.parse_value("3"), Some(3));
        assert_eq!(prop.parse_value("8"), None);

        let prop2 = Property::Integer { name: "level", min: 1, max: 5 };
        assert_eq!(prop2.value_count(), 5);
        assert_eq!(prop2.bit_width(), 3);
        assert_eq!(prop2.to_domain(0), 1);
        assert_eq!(prop2.to_domain(4), 5);
        assert_eq!(prop2.to_raw(3), 2);
    }

    #[test]
    fn enum_property_encoding() {
        let prop = Property::Enum {
            name: "facing",
            values: &["north", "south", "west", "east"],
        };
        assert_eq!(prop.value_count(), 4);
        assert_eq!(prop.bit_width(), 2);
        assert_eq!(prop.value_name(0), "north");
        assert_eq!(prop.value_name(3), "east");
        assert_eq!(prop.parse_value("west"), Some(2));
        assert_eq!(prop.parse_value("up"), None);
    }

    #[test]
    fn state_definition_single_property() {
        let def = StateDefinition::new(vec![Property::Boolean { name: "open" }]);
        assert_eq!(def.state_count, 2);
        assert_eq!(def.get_raw(0, 0), 0);
        assert_eq!(def.get_raw(1, 0), 1);
        assert_eq!(def.set_raw(0, 0, 1), 1);
        assert_eq!(def.set_raw(1, 0, 0), 0);
    }

    #[test]
    fn state_definition_multiple_properties() {
        // facing(4 values=2bit) + half(2=1bit) + open(2=1bit) = 4 bits, 16 states
        let def = StateDefinition::new(vec![
            Property::Enum { name: "facing", values: &["north", "south", "west", "east"] },
            Property::Enum { name: "half", values: &["top", "bottom"] },
            Property::Boolean { name: "open" },
        ]);
        assert_eq!(def.state_count, 16);

        // Set facing=east(3), half=top(0), open=true(0) → bits: 11_0_0 = 0b0011 = 3
        let sd = def.set_raw(0, 0, 3); // facing=east
        assert_eq!(def.get_raw(sd, 0), 3);
        assert_eq!(def.get_raw(sd, 1), 0);
        assert_eq!(def.get_raw(sd, 2), 0);

        // Set half=top(0→raw 0), open=false(1)
        let sd = def.set_raw(sd, 2, 1);
        assert_eq!(def.get_raw(sd, 0), 3);
        assert_eq!(def.get_raw(sd, 2), 1);
        // bits: facing=11, half=0, open=1 → 0b1_0_11 = 0b1011 = 11
        assert_eq!(sd, 0b1_0_11);
    }

    #[test]
    fn state_definition_integer_offset() {
        // moisture 0-7 (3 bits) + stage 0-1 (1 bit) = 4 bits, 16 states
        let def = StateDefinition::new(vec![
            Property::Integer { name: "moisture", min: 0, max: 7 },
            Property::Integer { name: "stage", min: 0, max: 1 },
        ]);
        assert_eq!(def.state_count, 16);

        let sd = def.set(0, 0, 5); // moisture=5
        let sd = def.set(sd, 1, 1); // stage=1
        assert_eq!(def.get(sd, 0), 5);
        assert_eq!(def.get(sd, 1), 1);
    }

    #[test]
    fn state_definition_by_name() {
        let def = StateDefinition::new(vec![
            Property::Boolean { name: "north" },
            Property::Boolean { name: "east" },
            Property::Boolean { name: "south" },
            Property::Boolean { name: "west" },
            Property::Boolean { name: "waterlogged" },
        ]);
        assert_eq!(def.state_count, 32);

        // Default state_data=0: all booleans at raw=0 (domain=0, i.e. "true")
        assert_eq!(def.get_by_name(0, "north"), Some(0));

        // Set east=false(1), waterlogged=false(1)
        let sd = def.set_by_name(0, "east", 1).unwrap();
        let sd = def.set_by_name(sd, "waterlogged", 1).unwrap();
        assert_eq!(def.get_by_name(sd, "north"), Some(0)); // still true
        assert_eq!(def.get_by_name(sd, "east"), Some(1)); // false
        assert_eq!(def.get_by_name(sd, "south"), Some(0)); // still true
        assert_eq!(def.get_by_name(sd, "waterlogged"), Some(1)); // false
        assert_eq!(def.get_by_name(sd, "nonexist"), None);
    }

    #[test]
    fn empty_definition() {
        let def = StateDefinition::empty();
        assert_eq!(def.state_count, 1);
        assert_eq!(def.property_index("anything"), None);
    }

    #[test]
    fn door_state_count() {
        // MC oak door: facing(4) * half(2) * hinge(2) * open(2) * powered(2) = 64
        let def = StateDefinition::new(vec![
            Property::Enum { name: "facing", values: &["north", "south", "west", "east"] },
            Property::Enum { name: "half", values: &["upper", "lower"] },
            Property::Enum { name: "hinge", values: &["left", "right"] },
            Property::Boolean { name: "open" },
            Property::Boolean { name: "powered" },
        ]);
        assert_eq!(def.state_count, 64);
        // 2+1+1+1+1 = 6 bits needed
    }

    #[test]
    fn stairs_state_count() {
        // MC stairs: facing(4) * half(2) * shape(5) * waterlogged(2) = 80
        let def = StateDefinition::new(vec![
            Property::Enum { name: "facing", values: &["north", "south", "west", "east"] },
            Property::Enum { name: "half", values: &["top", "bottom"] },
            Property::Enum {
                name: "shape",
                values: &["straight", "inner_left", "inner_right", "outer_left", "outer_right"],
            },
            Property::Boolean { name: "waterlogged" },
        ]);
        assert_eq!(def.state_count, 80);
    }
}
