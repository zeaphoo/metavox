use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub struct Resource {
    pack_id: String,
    source: ResourceSource,
}

enum ResourceSource {
    File(PathBuf),
    Memory(Vec<u8>),
}

impl Resource {
    pub fn from_file(pack_id: impl Into<String>, path: PathBuf) -> Self {
        Self { pack_id: pack_id.into(), source: ResourceSource::File(path) }
    }

    pub fn from_memory(pack_id: impl Into<String>, data: Vec<u8>) -> Self {
        Self { pack_id: pack_id.into(), source: ResourceSource::Memory(data) }
    }

    pub fn pack_id(&self) -> &str {
        &self.pack_id
    }

    pub fn open(&self) -> io::Result<Box<dyn Read + '_>> {
        match &self.source {
            ResourceSource::File(path) => {
                let file = fs::File::open(path)?;
                Ok(Box::new(io::BufReader::new(file)))
            }
            ResourceSource::Memory(data) => Ok(Box::new(io::Cursor::new(data.as_slice()))),
        }
    }

    pub fn read_to_string(&self) -> io::Result<String> {
        match &self.source {
            ResourceSource::File(path) => fs::read_to_string(path),
            ResourceSource::Memory(data) => {
                String::from_utf8(data.clone()).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            }
        }
    }

    pub fn read_to_vec(&self) -> io::Result<Vec<u8>> {
        match &self.source {
            ResourceSource::File(path) => fs::read(path),
            ResourceSource::Memory(data) => Ok(data.clone()),
        }
    }

    pub fn source_path(&self) -> Option<&Path> {
        match &self.source {
            ResourceSource::File(path) => Some(path),
            ResourceSource::Memory(_) => None,
        }
    }
}
