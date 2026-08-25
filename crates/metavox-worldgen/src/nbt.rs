//! Minimal NBT (Named Binary Tag) reader for structure template files.
//!
//! Structure `.nbt` files use uncompressed big-endian NBT. Tags 0-12 per spec.

use std::collections::HashMap;

/// NBT tag values.
#[derive(Clone, Debug, PartialEq)]
pub enum NbtTag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<NbtTag>),
    Compound(NbtCompound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

pub type NbtCompound = HashMap<String, NbtTag>;

impl NbtTag {
    pub fn as_byte(&self) -> Option<i8> {
        match self { NbtTag::Byte(v) => Some(*v), _ => None }
    }
    pub fn as_int(&self) -> Option<i32> {
        match self { NbtTag::Int(v) => Some(*v), _ => None }
    }
    pub fn as_long(&self) -> Option<i64> {
        match self { NbtTag::Long(v) => Some(*v), _ => None }
    }
    pub fn as_float(&self) -> Option<f32> {
        match self { NbtTag::Float(v) => Some(*v), _ => None }
    }
    pub fn as_string(&self) -> Option<&str> {
        match self { NbtTag::String(v) => Some(v), _ => None }
    }
    pub fn as_compound(&self) -> Option<&NbtCompound> {
        match self { NbtTag::Compound(v) => Some(v), _ => None }
    }
    pub fn as_list(&self) -> Option<&[NbtTag]> {
        match self { NbtTag::List(v) => Some(v), _ => None }
    }
}

const TAG_END: u8 = 0;
const TAG_BYTE: u8 = 1;
const TAG_SHORT: u8 = 2;
const TAG_INT: u8 = 3;
const TAG_LONG: u8 = 4;
const TAG_FLOAT: u8 = 5;
const TAG_DOUBLE: u8 = 6;
const TAG_BYTE_ARRAY: u8 = 7;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;
const TAG_INT_ARRAY: u8 = 11;
const TAG_LONG_ARRAY: u8 = 12;

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_u8(&mut self) -> std::io::Result<u8> {
        if self.pos >= self.data.len() {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "nbt"));
        }
        let v = self.data[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn read_bytes(&mut self, n: usize) -> std::io::Result<&'a [u8]> {
        if self.pos + n > self.data.len() {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "nbt"));
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn read_i16(&mut self) -> std::io::Result<i16> {
        let b = self.read_bytes(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    fn read_i32(&mut self) -> std::io::Result<i32> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i64(&mut self) -> std::io::Result<i64> {
        let b = self.read_bytes(8)?;
        Ok(i64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn read_f32(&mut self) -> std::io::Result<f32> {
        let b = self.read_bytes(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f64(&mut self) -> std::io::Result<f64> {
        let b = self.read_bytes(8)?;
        Ok(f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn read_string(&mut self) -> std::io::Result<String> {
        let len = self.read_i16()? as usize;
        let b = self.read_bytes(len)?;
        String::from_utf8(b.to_vec())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    fn read_tag_payload(&mut self, tag_type: u8) -> std::io::Result<NbtTag> {
        match tag_type {
            TAG_BYTE => Ok(NbtTag::Byte(self.read_u8()? as i8)),
            TAG_SHORT => Ok(NbtTag::Short(self.read_i16()?)),
            TAG_INT => Ok(NbtTag::Int(self.read_i32()?)),
            TAG_LONG => Ok(NbtTag::Long(self.read_i64()?)),
            TAG_FLOAT => Ok(NbtTag::Float(self.read_f32()?)),
            TAG_DOUBLE => Ok(NbtTag::Double(self.read_f64()?)),
            TAG_BYTE_ARRAY => {
                let len = self.read_i32()? as usize;
                let mut arr = Vec::with_capacity(len);
                for _ in 0..len {
                    arr.push(self.read_u8()? as i8);
                }
                Ok(NbtTag::ByteArray(arr))
            }
            TAG_STRING => Ok(NbtTag::String(self.read_string()?)),
            TAG_LIST => {
                let elem_type = self.read_u8()?;
                let len = self.read_i32()? as usize;
                let mut items = Vec::with_capacity(len);
                for _ in 0..len {
                    items.push(self.read_tag_payload(elem_type)?);
                }
                Ok(NbtTag::List(items))
            }
            TAG_COMPOUND => {
                let map = self.read_compound()?;
                Ok(NbtTag::Compound(map))
            }
            TAG_INT_ARRAY => {
                let len = self.read_i32()? as usize;
                let mut arr = Vec::with_capacity(len);
                for _ in 0..len {
                    arr.push(self.read_i32()?);
                }
                Ok(NbtTag::IntArray(arr))
            }
            TAG_LONG_ARRAY => {
                let len = self.read_i32()? as usize;
                let mut arr = Vec::with_capacity(len);
                for _ in 0..len {
                    arr.push(self.read_i64()?);
                }
                Ok(NbtTag::LongArray(arr))
            }
            _ => Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "unknown tag")),
        }
    }

    fn read_compound(&mut self) -> std::io::Result<NbtCompound> {
        let mut map = HashMap::new();
        loop {
            let tag_type = self.read_u8()?;
            if tag_type == TAG_END {
                break;
            }
            let name = self.read_string()?;
            let tag = self.read_tag_payload(tag_type)?;
            map.insert(name, tag);
        }
        Ok(map)
    }
}

/// Read uncompressed NBT bytes, returning (root_name, root_compound).
pub fn read_nbt(data: &[u8]) -> std::io::Result<(String, NbtCompound)> {
    let mut r = Reader::new(data);
    let tag_type = r.read_u8()?;
    if tag_type != TAG_COMPOUND {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "root not compound"));
    }
    let name = r.read_string()?;
    let compound = r.read_compound()?;
    Ok((name, compound))
}

/// Read GZIP-compressed NBT (structure `.nbt` files use this format).
pub fn read_nbt_gzip(data: &[u8]) -> std::io::Result<(String, NbtCompound)> {
    use flate2::read::GzDecoder;
    use std::io::Read;

    let mut decoder = GzDecoder::new(data);
    let mut decompressed = Vec::new();
    decoder.read_to_end(&mut decompressed)?;
    read_nbt(&decompressed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_empty_compound() {
        let mut compound = NbtCompound::new();
        compound.insert("int".into(), NbtTag::Int(42));
        compound.insert("string".into(), NbtTag::String("hello".into()));

        // Use the metavox-app nbt writer to create bytes, then read with our reader
        // Since we can't depend on metavox-app, we test with manual bytes.
        let data: &[u8] = &[
            10, 0, 0, // TAG_COMPOUND, name=""
            3, 0, 3, 105, 110, 116, 0, 0, 0, 42, // TAG_INT "int"=42
            8, 0, 6, 115, 116, 114, 105, 110, 103, 0, 5, 104, 101, 108, 108, 111, // TAG_STRING "string"="hello"
            0, // TAG_END
        ];

        let (name, read_back) = read_nbt(data).unwrap();
        assert_eq!(name, "");
        assert_eq!(read_back["int"], NbtTag::Int(42));
        assert_eq!(read_back["string"], NbtTag::String("hello".into()));
    }

    #[test]
    fn read_list_of_compounds() {
        // A list containing two compounds: [{x:1,y:2,z:3}, {x:4,y:5,z:6}]
        let data: &[u8] = &[
            10, 0, 0, // TAG_COMPOUND, name=""
            9, 0, 4, 108, 105, 115, 116, 10, 0, 0, 0, 2, // TAG_LIST "list" of COMPOUND, 2 items
            // Item 0
            3, 0, 1, 120, 0, 0, 0, 1, // TAG_INT "x"=1
            3, 0, 1, 121, 0, 0, 0, 2, // TAG_INT "y"=2
            3, 0, 1, 122, 0, 0, 0, 3, // TAG_INT "z"=3
            0, // TAG_END
            // Item 1
            3, 0, 1, 120, 0, 0, 0, 4, // TAG_INT "x"=4
            3, 0, 1, 121, 0, 0, 0, 5, // TAG_INT "y"=5
            3, 0, 1, 122, 0, 0, 0, 6, // TAG_INT "z"=6
            0, // TAG_END
            0, // TAG_END of root
        ];

        let (_, root) = read_nbt(data).unwrap();
        let list = root["list"].as_list().unwrap();
        assert_eq!(list.len(), 2);
        let c0 = list[0].as_compound().unwrap();
        assert_eq!(c0["x"], NbtTag::Int(1));
        assert_eq!(c0["y"], NbtTag::Int(2));
        assert_eq!(c0["z"], NbtTag::Int(3));
        let c1 = list[1].as_compound().unwrap();
        assert_eq!(c1["x"], NbtTag::Int(4));
        assert_eq!(c1["y"], NbtTag::Int(5));
        assert_eq!(c1["z"], NbtTag::Int(6));
    }
}
