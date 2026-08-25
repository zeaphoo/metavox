//! Anvil region file format (.mca) — MC's chunk storage.
//!
//! Layout: 8192-byte header (1024 offset entries + 1024 timestamp entries),
//! followed by 4096-byte sectors. Each chunk occupies ceil((5+data)/4096) sectors.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const SECTOR_SIZE: usize = 4096;
const HEADER_SECTORS: usize = 2;
const HEADER_BYTES: usize = SECTOR_SIZE * HEADER_SECTORS;
const COMPRESSION_NONE: u8 = 0;
const COMPRESSION_GZIP: u8 = 1;
const COMPRESSION_DEFLATE: u8 = 2;

/// A single open region file.
pub struct RegionFile {
    file: File,
    path: PathBuf,
    /// Offset table: sector index (0 = not present) for each of 1024 chunks.
    offsets: [u32; 1024],
    /// Number of sectors currently allocated (file size / 4096).
    sector_count: usize,
}

impl RegionFile {
    /// Open or create a region file.
    pub fn open(path: &Path) -> io::Result<Self> {
        let exists = path.exists();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(path)?;

        let mut offsets = [0u32; 1024];
        let sector_count;

        if exists {
            let metadata = file.metadata()?;
            let file_size = metadata.len() as usize;
            sector_count = (file_size / SECTOR_SIZE).max(HEADER_SECTORS);

            if file_size >= HEADER_BYTES {
                let mut header = [0u8; HEADER_BYTES];
                let mut f = &file;
                f.seek(SeekFrom::Start(0))?;
                f.read_exact(&mut header)?;
                for i in 0..1024 {
                    let off = u32::from_be_bytes([
                        header[i * 4],
                        header[i * 4 + 1],
                        header[i * 4 + 2],
                        header[i * 4 + 3],
                    ]);
                    offsets[i] = off;
                }
            }
        } else {
            sector_count = HEADER_SECTORS;
        }

        Ok(Self {
            file,
            path: path.to_path_buf(),
            offsets,
            sector_count,
        })
    }

    fn chunk_index(local_x: u8, local_z: u8) -> usize {
        (local_x as usize & 31) + (local_z as usize & 31) * 32
    }

    /// Read a chunk's raw (decompressed) data. Returns None if not present.
    pub fn read_chunk(&mut self, local_x: u8, local_z: u8) -> Option<Vec<u8>> {
        let idx = Self::chunk_index(local_x, local_z);
        let offset_entry = self.offsets[idx];
        if offset_entry == 0 {
            return None;
        }

        let sector_offset = (offset_entry >> 8) as usize;
        let byte_offset = sector_offset * SECTOR_SIZE;

        // Read 5-byte chunk header: u32 BE length + u8 compression type
        let mut header = [0u8; 5];
        self.file.seek(SeekFrom::Start(byte_offset as u64)).ok()?;
        self.file.read_exact(&mut header).ok()?;

        let data_len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let compression = header[4];

        // length field counts the compression byte + payload; must be >= 1.
        if data_len < 1 {
            return None;
        }

        let mut compressed = vec![0u8; data_len - 1]; // -1 for compression byte already read
        self.file.read_exact(&mut compressed).ok()?;

        match compression {
            COMPRESSION_GZIP => {
                use flate2::read::GzDecoder;
                let mut decoder = GzDecoder::new(&compressed[..]);
                let mut decompressed = Vec::new();
                decoder.read_to_end(&mut decompressed).ok()?;
                Some(decompressed)
            }
            COMPRESSION_DEFLATE => {
                use flate2::read::DeflateDecoder;
                let mut decoder = DeflateDecoder::new(&compressed[..]);
                let mut decompressed = Vec::new();
                decoder.read_to_end(&mut decompressed).ok()?;
                Some(decompressed)
            }
            COMPRESSION_NONE => Some(compressed),
            _ => None,
        }
    }

    /// Write a chunk's raw data (will be DEFLATE-compressed).
    ///
    /// The 4-byte length field uses MC semantics: it counts the compression
    /// byte plus the compressed payload, but NOT the length field itself.
    /// If the chunk already has an allocation large enough for the new data,
    /// it is rewritten in place; otherwise new sectors are appended.
    pub fn write_chunk(&mut self, local_x: u8, local_z: u8, data: &[u8]) -> io::Result<()> {
        use flate2::write::DeflateEncoder;
        use flate2::Compression;

        let idx = Self::chunk_index(local_x, local_z);

        // Compress
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data)?;
        let compressed = encoder.finish()?;

        // MC length field = 1 (compression byte) + payload, excluding the 4
        // length bytes themselves. On-disk footprint adds those 4 back plus
        // the compression byte.
        let length_field = 1 + compressed.len();
        let on_disk = 5 + compressed.len();
        let sectors_needed = (on_disk + SECTOR_SIZE - 1) / SECTOR_SIZE;

        if sectors_needed > 0xFF {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "chunk too large for a region file",
            ));
        }

        // Reuse the existing allocation if the new data fits, else append.
        let old_entry = self.offsets[idx];
        let (start_sector, sector_count) = if old_entry != 0 {
            let old_start = (old_entry >> 8) as usize;
            let old_count = (old_entry & 0xFF) as usize;
            if sectors_needed <= old_count {
                (old_start, old_count)
            } else {
                let start = self.sector_count;
                self.sector_count += sectors_needed;
                (start, sectors_needed)
            }
        } else {
            let start = self.sector_count;
            self.sector_count += sectors_needed;
            (start, sectors_needed)
        };

        if start_sector >= 1 << 24 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "region file sector offset overflow",
            ));
        }

        // Write chunk data at the allocated position
        let byte_offset = start_sector * SECTOR_SIZE;
        self.file.seek(SeekFrom::Start(byte_offset as u64))?;

        let len_bytes = (length_field as u32).to_be_bytes();
        self.file.write_all(&len_bytes)?;
        self.file.write_all(&[COMPRESSION_DEFLATE])?;
        self.file.write_all(&compressed)?;

        // Pad to the end of the allocated region
        let written = 5 + compressed.len();
        let padding = sector_count * SECTOR_SIZE - written;
        if padding > 0 {
            self.file.write_all(&vec![0u8; padding])?;
        }

        // Update offset table
        let offset_entry = ((start_sector as u32) << 8) | (sector_count as u32 & 0xFF);
        self.offsets[idx] = offset_entry;

        // Write the offset entry to the header
        self.file.seek(SeekFrom::Start((idx * 4) as u64))?;
        self.file.write_all(&offset_entry.to_be_bytes())?;

        self.file.flush()?;
        Ok(())
    }

    /// Enumerate all present chunks as `(local_x, local_z)` pairs.
    pub fn present_chunks(&self) -> Vec<(u8, u8)> {
        let mut out = Vec::new();
        for idx in 0..1024 {
            if self.offsets[idx] != 0 {
                let lx = (idx % 32) as u8;
                let lz = (idx / 32) as u8;
                out.push((lx, lz));
            }
        }
        out
    }
}

/// Region file storage with LRU cache.
pub struct RegionFileStorage {
    base_dir: PathBuf,
    cache: HashMap<(i32, i32), RegionFile>,
    order: VecDeque<(i32, i32)>,
    cap: usize,
}

impl RegionFileStorage {
    pub fn new(base_dir: &Path) -> Self {
        Self {
            base_dir: base_dir.to_path_buf(),
            cache: HashMap::new(),
            order: VecDeque::new(),
            cap: 256,
        }
    }

    fn region_path(&self, rx: i32, rz: i32) -> PathBuf {
        self.base_dir.join(format!("r.{}.{}.mca", rx, rz))
    }

    fn get_region(&mut self, rx: i32, rz: i32) -> io::Result<&mut RegionFile> {
        let key = (rx, rz);
        if !self.cache.contains_key(&key) {
            // Evict if at capacity
            if self.cache.len() >= self.cap {
                if let Some(evict_key) = self.order.pop_front() {
                    self.cache.remove(&evict_key);
                }
            }
            let path = self.region_path(rx, rz);
            let _ = fs::create_dir_all(&self.base_dir);
            let region = RegionFile::open(&path)?;
            self.cache.insert(key, region);
            self.order.push_back(key);
        }
        Ok(self.cache.get_mut(&key).unwrap())
    }

    /// Read a chunk at world chunk coordinates.
    pub fn read_chunk(&mut self, cx: i32, cz: i32) -> Option<Vec<u8>> {
        let rx = cx.div_euclid(32);
        let rz = cz.div_euclid(32);
        let lx = cx.rem_euclid(32) as u8;
        let lz = cz.rem_euclid(32) as u8;
        self.get_region(rx, rz).ok()?.read_chunk(lx, lz)
    }

    /// Write a chunk at world chunk coordinates.
    pub fn write_chunk(&mut self, cx: i32, cz: i32, data: &[u8]) -> io::Result<()> {
        let rx = cx.div_euclid(32);
        let rz = cz.div_euclid(32);
        let lx = cx.rem_euclid(32) as u8;
        let lz = cz.rem_euclid(32) as u8;
        self.get_region(rx, rz)?.write_chunk(lx, lz, data)
    }

    /// Read every chunk in every region file under `base_dir`.
    ///
    /// Returns `(world_cx, world_cz, decompressed_data)`; unreadable regions
    /// and chunks are skipped. Used to bulk-load a world at startup.
    pub fn read_all_chunks(&self) -> Vec<(i32, i32, Vec<u8>)> {
        let mut out = Vec::new();
        let entries = match fs::read_dir(&self.base_dir) {
            Ok(e) => e,
            Err(_) => return out,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            let Some((rx, rz)) = parse_region_name(&name) else {
                continue;
            };
            let Ok(mut region) = RegionFile::open(&path) else {
                continue;
            };
            for (lx, lz) in region.present_chunks() {
                let cx = rx * 32 + lx as i32;
                let cz = rz * 32 + lz as i32;
                if let Some(data) = region.read_chunk(lx, lz) {
                    out.push((cx, cz, data));
                }
            }
        }
        out
    }
}

/// Parse a `r.{rx}.{rz}.mca` file name into `(rx, rz)`. Returns None for any
/// other name.
fn parse_region_name(name: &str) -> Option<(i32, i32)> {
    let rest = name.strip_prefix("r.")?;
    let rest = rest.strip_suffix(".mca")?;
    let mut parts = rest.split('.');
    let rx = parts.next()?.parse().ok()?;
    let rz = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((rx, rz))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_single_chunk() {
        let dir = std::env::temp_dir().join("metavox_test_region");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let path = dir.join("r.0.0.mca");
        let mut region = RegionFile::open(&path).unwrap();

        let data = b"hello world chunk data 12345";
        region.write_chunk(0, 0, data).unwrap();

        let read_back = region.read_chunk(0, 0).unwrap();
        assert_eq!(read_back, data);

        // Non-existent chunk
        assert!(region.read_chunk(1, 1).is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn roundtrip_multiple_chunks() {
        let dir = std::env::temp_dir().join("metavox_test_region2");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let path = dir.join("r.0.0.mca");
        let mut region = RegionFile::open(&path).unwrap();

        for i in 0..32u8 {
            let data = format!("chunk data {}", i);
            region.write_chunk(i, 0, data.as_bytes()).unwrap();
        }

        for i in 0..32u8 {
            let expected = format!("chunk data {}", i);
            let read_back = region.read_chunk(i, 0).unwrap();
            assert_eq!(read_back, expected.as_bytes());
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_roundtrip() {
        let dir = std::env::temp_dir().join("metavox_test_storage");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut storage = RegionFileStorage::new(&dir);

        // Write chunks across region boundaries
        storage.write_chunk(0, 0, b"chunk_0_0").unwrap();
        storage.write_chunk(31, 31, b"chunk_31_31").unwrap();
        storage.write_chunk(32, 0, b"chunk_32_0").unwrap();
        storage.write_chunk(-1, -1, b"chunk_neg").unwrap();

        assert_eq!(storage.read_chunk(0, 0).unwrap(), b"chunk_0_0");
        assert_eq!(storage.read_chunk(31, 31).unwrap(), b"chunk_31_31");
        assert_eq!(storage.read_chunk(32, 0).unwrap(), b"chunk_32_0");
        assert_eq!(storage.read_chunk(-1, -1).unwrap(), b"chunk_neg");
        assert!(storage.read_chunk(5, 5).is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn length_field_matches_mc_semantics() {
        let dir = std::env::temp_dir().join("metavox_test_lenfield");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.0.0.mca");
        let mut region = RegionFile::open(&path).unwrap();
        let data = b"some chunk payload";
        region.write_chunk(3, 7, data).unwrap();
        drop(region);

        let raw = fs::read(&path).unwrap();
        let idx = 3usize + 7 * 32;
        let off = u32::from_be_bytes([
            raw[idx * 4],
            raw[idx * 4 + 1],
            raw[idx * 4 + 2],
            raw[idx * 4 + 3],
        ]);
        let sector = (off >> 8) as usize;
        let count = (off & 0xFF) as usize;
        let byte_offset = sector * SECTOR_SIZE;
        let length_field = u32::from_be_bytes([
            raw[byte_offset],
            raw[byte_offset + 1],
            raw[byte_offset + 2],
            raw[byte_offset + 3],
        ]) as usize;
        let compression = raw[byte_offset + 4];
        assert_eq!(compression, COMPRESSION_DEFLATE);
        let payload = &raw[byte_offset + 5..byte_offset + 4 + length_field];
        // MC: length field = 1 (compression byte) + payload, excluding itself.
        assert_eq!(length_field, 1 + payload.len());
        use flate2::read::DeflateDecoder;
        let mut dec = DeflateDecoder::new(payload);
        let mut out = Vec::new();
        dec.read_to_end(&mut out).unwrap();
        assert_eq!(out, data);
        assert!(count * SECTOR_SIZE >= 5 + payload.len());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_gzip_chunk() {
        let dir = std::env::temp_dir().join("metavox_test_gzip");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.0.0.mca");
        {
            let _ = RegionFile::open(&path).unwrap();
        }

        let data = b"gzip compressed chunk";
        use flate2::write::GzEncoder;
        use flate2::Compression;
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data).unwrap();
        let compressed = enc.finish().unwrap();

        // Manually place a GZIP chunk at sector 2 and point chunk (5,2) at it.
        let mut file = OpenOptions::new().read(true).write(true).open(&path).unwrap();
        let byte_offset = 2 * SECTOR_SIZE;
        file.seek(SeekFrom::Start(byte_offset as u64)).unwrap();
        let length_field = (1 + compressed.len()) as u32;
        file.write_all(&length_field.to_be_bytes()).unwrap();
        file.write_all(&[COMPRESSION_GZIP]).unwrap();
        file.write_all(&compressed).unwrap();
        let idx = 5usize + 2 * 32;
        let offset_entry = (2u32 << 8) | 1;
        file.seek(SeekFrom::Start((idx * 4) as u64)).unwrap();
        file.write_all(&offset_entry.to_be_bytes()).unwrap();
        drop(file);

        let mut region = RegionFile::open(&path).unwrap();
        assert_eq!(region.read_chunk(5, 2).unwrap(), data);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn in_place_rewrite_does_not_grow() {
        let dir = std::env::temp_dir().join("metavox_test_inplace");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.0.0.mca");
        let mut region = RegionFile::open(&path).unwrap();
        region.write_chunk(0, 0, b"first version of the chunk").unwrap();
        let size_first = fs::metadata(&path).unwrap().len();
        region.write_chunk(0, 0, b"second version of chunk!!").unwrap();
        let size_second = fs::metadata(&path).unwrap().len();
        assert_eq!(size_first, size_second);
        assert_eq!(region.read_chunk(0, 0).unwrap(), b"second version of chunk!!");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn enumerate_across_regions() {
        let dir = std::env::temp_dir().join("metavox_test_enum");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut storage = RegionFileStorage::new(&dir);
        storage.write_chunk(0, 0, b"a").unwrap();
        storage.write_chunk(31, 31, b"b").unwrap();
        storage.write_chunk(32, 0, b"c").unwrap();
        storage.write_chunk(-1, -1, b"d").unwrap();
        storage.write_chunk(-33, 5, b"e").unwrap();

        let mut all = storage.read_all_chunks();
        all.sort();
        let coords: Vec<(i32, i32)> = all.iter().map(|(x, z, _)| (*x, *z)).collect();
        assert_eq!(coords, vec![(-33, 5), (-1, -1), (0, 0), (31, 31), (32, 0)]);
        for (cx, cz, data) in &all {
            let expected: &[u8] = match (*cx, *cz) {
                (0, 0) => b"a",
                (31, 31) => b"b",
                (32, 0) => b"c",
                (-1, -1) => b"d",
                (-33, 5) => b"e",
                _ => unreachable!(),
            };
            assert_eq!(data, expected);
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
