//! Minimal NBT (Named Binary Tag) reader/writer — MC's level.dat format.
//!
//! Big-endian, GZIP-compressed. Tags 0-12 per the NBT spec.

use std::collections::HashMap;
use std::io::{self, Read, Write};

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

fn tag_id(tag: &NbtTag) -> u8 {
    match tag {
        NbtTag::Byte(_) => TAG_BYTE,
        NbtTag::Short(_) => TAG_SHORT,
        NbtTag::Int(_) => TAG_INT,
        NbtTag::Long(_) => TAG_LONG,
        NbtTag::Float(_) => TAG_FLOAT,
        NbtTag::Double(_) => TAG_DOUBLE,
        NbtTag::ByteArray(_) => TAG_BYTE_ARRAY,
        NbtTag::String(_) => TAG_STRING,
        NbtTag::List(_) => TAG_LIST,
        NbtTag::Compound(_) => TAG_COMPOUND,
        NbtTag::IntArray(_) => TAG_INT_ARRAY,
        NbtTag::LongArray(_) => TAG_LONG_ARRAY,
    }
}

// ── Writer ──────────────────────────────────────────────────────────

fn write_string(w: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    w.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    w.extend_from_slice(bytes);
}

fn write_tag_payload(w: &mut Vec<u8>, tag: &NbtTag) {
    match tag {
        NbtTag::Byte(v) => w.push(*v as u8),
        NbtTag::Short(v) => w.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Int(v) => w.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Long(v) => w.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Float(v) => w.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Double(v) => w.extend_from_slice(&v.to_be_bytes()),
        NbtTag::ByteArray(arr) => {
            w.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for b in arr {
                w.push(*b as u8);
            }
        }
        NbtTag::String(s) => write_string(w, s),
        NbtTag::List(items) => {
            if items.is_empty() {
                w.push(TAG_END);
                w.extend_from_slice(&0i32.to_be_bytes());
            } else {
                w.push(tag_id(&items[0]));
                w.extend_from_slice(&(items.len() as i32).to_be_bytes());
                for item in items {
                    write_tag_payload(w, item);
                }
            }
        }
        NbtTag::Compound(map) => write_compound_payload(w, map),
        NbtTag::IntArray(arr) => {
            w.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for v in arr {
                w.extend_from_slice(&v.to_be_bytes());
            }
        }
        NbtTag::LongArray(arr) => {
            w.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for v in arr {
                w.extend_from_slice(&v.to_be_bytes());
            }
        }
    }
}

fn write_compound_payload(w: &mut Vec<u8>, map: &NbtCompound) {
    // Sort keys for deterministic output.
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    for key in keys {
        let tag = &map[key];
        w.push(tag_id(tag));
        write_string(w, key);
        write_tag_payload(w, tag);
    }
    w.push(TAG_END);
}

/// Write a root compound as uncompressed NBT bytes.
pub fn write_nbt(name: &str, compound: &NbtCompound) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.push(TAG_COMPOUND);
    write_string(&mut buf, name);
    write_compound_payload(&mut buf, compound);
    buf
}

/// Write a root compound as GZIP-compressed NBT (level.dat format).
pub fn write_nbt_gzip(name: &str, compound: &NbtCompound) -> io::Result<Vec<u8>> {
    use flate2::write::GzEncoder;
    use flate2::Compression;

    let raw = write_nbt(name, compound);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&raw)?;
    encoder.finish()
}

// ── Reader ──────────────────────────────────────────────────────────

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_u8(&mut self) -> io::Result<u8> {
        if self.pos >= self.data.len() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "nbt"));
        }
        let v = self.data[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn read_bytes(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if self.pos + n > self.data.len() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "nbt"));
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn read_i16(&mut self) -> io::Result<i16> {
        let b = self.read_bytes(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    fn read_i32(&mut self) -> io::Result<i32> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i64(&mut self) -> io::Result<i64> {
        let b = self.read_bytes(8)?;
        Ok(i64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn read_f32(&mut self) -> io::Result<f32> {
        let b = self.read_bytes(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f64(&mut self) -> io::Result<f64> {
        let b = self.read_bytes(8)?;
        Ok(f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    fn read_string(&mut self) -> io::Result<String> {
        let len = self.read_i16()? as usize;
        let b = self.read_bytes(len)?;
        String::from_utf8(b.to_vec()).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    fn read_tag_payload(&mut self, tag_type: u8) -> io::Result<NbtTag> {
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
            _ => Err(io::Error::new(io::ErrorKind::InvalidData, "unknown tag")),
        }
    }

    fn read_compound(&mut self) -> io::Result<NbtCompound> {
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
pub fn read_nbt(data: &[u8]) -> io::Result<(String, NbtCompound)> {
    let mut r = Reader::new(data);
    let tag_type = r.read_u8()?;
    if tag_type != TAG_COMPOUND {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "root not compound"));
    }
    let name = r.read_string()?;
    let compound = r.read_compound()?;
    Ok((name, compound))
}

/// Read GZIP-compressed NBT (level.dat format).
pub fn read_nbt_gzip(data: &[u8]) -> io::Result<(String, NbtCompound)> {
    use flate2::read::GzDecoder;

    let mut decoder = GzDecoder::new(data);
    let mut decompressed = Vec::new();
    decoder.read_to_end(&mut decompressed)?;
    read_nbt(&decompressed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_tag_types() {
        let mut compound = NbtCompound::new();
        compound.insert("byte".into(), NbtTag::Byte(-42));
        compound.insert("short".into(), NbtTag::Short(1234));
        compound.insert("int".into(), NbtTag::Int(100_000));
        compound.insert("long".into(), NbtTag::Long(9_000_000_000));
        compound.insert("float".into(), NbtTag::Float(3.14));
        compound.insert("double".into(), NbtTag::Double(2.718281828));
        compound.insert("string".into(), NbtTag::String("hello".into()));
        compound.insert("byte_array".into(), NbtTag::ByteArray(vec![1, 2, 3]));
        compound.insert("int_array".into(), NbtTag::IntArray(vec![10, 20, 30]));
        compound.insert("long_array".into(), NbtTag::LongArray(vec![100, 200]));
        compound.insert(
            "list".into(),
            NbtTag::List(vec![NbtTag::Int(1), NbtTag::Int(2)]),
        );

        let mut nested = NbtCompound::new();
        nested.insert("inner".into(), NbtTag::String("value".into()));
        compound.insert("nested".into(), NbtTag::Compound(nested));

        let data = write_nbt_gzip("root", &compound).unwrap();
        let (name, read_back) = read_nbt_gzip(&data).unwrap();

        assert_eq!(name, "root");
        assert_eq!(read_back["byte"], NbtTag::Byte(-42));
        assert_eq!(read_back["short"], NbtTag::Short(1234));
        assert_eq!(read_back["int"], NbtTag::Int(100_000));
        assert_eq!(read_back["long"], NbtTag::Long(9_000_000_000));
        assert_eq!(read_back["string"], NbtTag::String("hello".into()));
        assert_eq!(read_back["byte_array"], NbtTag::ByteArray(vec![1, 2, 3]));
        assert_eq!(read_back["int_array"], NbtTag::IntArray(vec![10, 20, 30]));
        assert_eq!(read_back["long_array"], NbtTag::LongArray(vec![100, 200]));
        assert_eq!(
            read_back["list"],
            NbtTag::List(vec![NbtTag::Int(1), NbtTag::Int(2)])
        );
        let nested_read = read_back["nested"].as_compound().unwrap();
        assert_eq!(nested_read["inner"], NbtTag::String("value".into()));
    }

    #[test]
    fn empty_compound() {
        let compound = NbtCompound::new();
        let data = write_nbt("", &compound);
        let (name, read_back) = read_nbt(&data).unwrap();
        assert_eq!(name, "");
        assert!(read_back.is_empty());
    }
}
