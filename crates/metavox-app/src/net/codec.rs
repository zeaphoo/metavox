//! Length-prefixed binary framing — metavox analogue of MC's packet splitter.
//!
//! Each frame is `[u32 big-endian length][bincode payload]`. MC uses a VarInt
//! length prefix; a fixed u32 is simpler and sufficient for our packet sizes.

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::Serialize;

/// Maximum accepted frame length (16 MiB) to guard against corrupt lengths.
const MAX_FRAME_LEN: u32 = 16 * 1024 * 1024;

/// Serialize `value` and write it as one length-prefixed frame.
pub fn write_frame<W: Write, T: Serialize>(w: &mut W, value: &T) -> io::Result<()> {
    let payload = bincode::serialize(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let len = payload.len() as u32;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(&payload)?;
    w.flush()
}

/// Blocking read of a single frame. Returns `Ok(None)` on clean EOF before any
/// bytes of a new frame; an error otherwise.
pub fn read_frame<R: Read, T: DeserializeOwned>(r: &mut R) -> io::Result<Option<T>> {
    let mut len_buf = [0u8; 4];
    match r.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_be_bytes(len_buf);
    if len > MAX_FRAME_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("frame too large: {} bytes", len),
        ));
    }
    let mut payload = vec![0u8; len as usize];
    r.read_exact(&mut payload)?;
    let value = bincode::deserialize(&payload)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(value))
}

/// Incremental frame reader for non-blocking sockets. Feed raw bytes as they
/// arrive and drain complete frames with [`FrameReader::try_next`].
#[derive(Default)]
pub struct FrameReader {
    buf: Vec<u8>,
}

impl FrameReader {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    /// Append received bytes to the internal buffer.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Try to decode one complete frame, leaving any partial trailing data
    /// buffered for the next call. Returns `None` if no full frame is ready.
    pub fn try_next<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        if self.buf.len() < 4 {
            return Ok(None);
        }
        let len = u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]);
        if len > MAX_FRAME_LEN {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("frame too large: {} bytes", len),
            ));
        }
        let total = 4 + len as usize;
        if self.buf.len() < total {
            return Ok(None);
        }
        let payload = self.buf[4..total].to_vec();
        self.buf.drain(..total);
        let value = bincode::deserialize(&payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::protocol::{C2S, Intent, S2C, PROTOCOL_VERSION};

    #[test]
    fn blocking_roundtrip() {
        let mut buf: Vec<u8> = Vec::new();
        write_frame(&mut buf, &C2S::KeepAlive { id: 7 }).unwrap();
        write_frame(&mut buf, &C2S::Hello { name: "x".into(), profile_id: 1 }).unwrap();
        let mut cur = io::Cursor::new(buf);
        let a: Option<C2S> = read_frame(&mut cur).unwrap();
        let b: Option<C2S> = read_frame(&mut cur).unwrap();
        let c: Option<C2S> = read_frame(&mut cur).unwrap();
        assert_eq!(a, Some(C2S::KeepAlive { id: 7 }));
        assert_eq!(b, Some(C2S::Hello { name: "x".into(), profile_id: 1 }));
        assert_eq!(c, None);
    }

    #[test]
    fn incremental_handles_split_frames() {
        let mut wire: Vec<u8> = Vec::new();
        write_frame(&mut wire, &S2C::KeepAlive { id: 1 }).unwrap();
        write_frame(&mut wire, &S2C::SystemMessage { text: "hi".into() }).unwrap();

        let mut reader = FrameReader::new();
        // Feed one byte at a time to exercise partial buffering.
        let mut got = Vec::new();
        for chunk in wire.chunks(3) {
            reader.feed(chunk);
            while let Some(frame) = reader.try_next::<S2C>().unwrap() {
                got.push(frame);
            }
        }
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], S2C::KeepAlive { id: 1 });
        assert_eq!(got[1], S2C::SystemMessage { text: "hi".into() });
    }

    #[test]
    fn intention_frame() {
        let mut buf: Vec<u8> = Vec::new();
        let pkt = C2S::Intention {
            protocol_version: PROTOCOL_VERSION,
            host: "h".into(),
            port: 4445,
            intent: Intent::Login,
        };
        write_frame(&mut buf, &pkt).unwrap();
        let mut reader = FrameReader::new();
        reader.feed(&buf);
        let out: Option<C2S> = reader.try_next().unwrap();
        assert_eq!(out, Some(pkt));
    }
}
