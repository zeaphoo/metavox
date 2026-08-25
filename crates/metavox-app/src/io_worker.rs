//! Asynchronous chunk saving — MC's `IOWorker` model.
//!
//! Saves are write-behind: the game thread only enqueues columns (`store`),
//! and a dedicated IO thread serializes, compresses, and writes them to the
//! region files one at a time. Disk I/O and zlib compression therefore never
//! block the render thread, which is what causes movement stutter if done
//! synchronously (MC does the same via `Util.ioPool()` + `IOWorker`).
//!
//! A `pending` map keyed by chunk coordinate coalesces repeated stores of the
//! same column — only the latest data is written, exactly like MC's
//! `IOWorker.pendingWrites` (a `SequencedMap` updated with `computeIfAbsent`
//! then `data = latest`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::JoinHandle;

use metavox_render::chunk::ChunkColumn;

use crate::region::RegionFileStorage;

enum Msg {
    /// Enqueue/replace a pending write for `(cx, cz)` (latest wins).
    Store { cx: i32, cz: i32, column: ChunkColumn },
    /// Signal `done` once every column enqueued so far has hit disk.
    Flush(mpsc::Sender<()>),
    /// Drain anything pending and exit.
    Stop,
}

/// Write-behind asynchronous chunk saver (MC's `IOWorker`).
pub struct ChunkIoWorker {
    tx: mpsc::Sender<Msg>,
    handle: Option<JoinHandle<()>>,
}

impl ChunkIoWorker {
    /// Spawn the IO thread writing into `region_dir` (the world's `region/`).
    pub fn new(region_dir: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("IO-Worker-0".to_string())
            .spawn(move || io_loop(rx, region_dir))
            .expect("failed to spawn chunk IO worker");
        Self { tx, handle: Some(handle) }
    }

    /// Enqueue a column for saving (non-blocking). Repeated stores for the same
    /// chunk coalesce; only the latest column is written.
    pub fn store(&self, cx: i32, cz: i32, column: ChunkColumn) {
        let _ = self.tx.send(Msg::Store { cx, cz, column });
    }

    /// Block until every column enqueued so far has been written (MC's
    /// `synchronize`).
    pub fn flush(&self) {
        let (done_tx, done_rx) = mpsc::channel();
        if self.tx.send(Msg::Flush(done_tx)).is_ok() {
            let _ = done_rx.recv();
        }
    }

    /// Flush all pending writes and stop the IO thread.
    pub fn close(mut self) {
        self.flush();
        let _ = self.tx.send(Msg::Stop);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for ChunkIoWorker {
    fn drop(&mut self) {
        // Never lose buffered edits if the worker is dropped without close().
        let _ = self.tx.send(Msg::Stop);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn io_loop(rx: mpsc::Receiver<Msg>, region_dir: PathBuf) {
    let mut storage = RegionFileStorage::new(&region_dir);
    // Latest-wins pending writes keyed by chunk coordinate (MC's pendingWrites).
    let mut pending: HashMap<(i32, i32), ChunkColumn> = HashMap::new();
    let mut flush_waiters: Vec<mpsc::Sender<()>> = Vec::new();

    loop {
        // Block for the first message.
        let msg = match rx.recv() {
            Ok(m) => m,
            Err(_) => {
                // All senders dropped — drain what's left and exit.
                drain_pending(&mut pending, &mut storage);
                notify_flushes(&mut flush_waiters);
                return;
            }
        };
        if matches!(msg, Msg::Stop) {
            drain_pending(&mut pending, &mut storage);
            notify_flushes(&mut flush_waiters);
            return;
        }
        handle_msg(msg, &mut pending, &mut flush_waiters);

        // Collect any additional messages that are already queued.
        while let Ok(m) = rx.try_recv() {
            if matches!(m, Msg::Stop) {
                drain_pending(&mut pending, &mut storage);
                notify_flushes(&mut flush_waiters);
                return;
            }
            handle_msg(m, &mut pending, &mut flush_waiters);
        }

        // Write all pending columns, interleaving newly arrived stores so a
        // burst of unloads stays responsive.
        while let Some(key) = pending.keys().next().copied() {
            let column = pending.remove(&key).unwrap();
            write_column(&mut storage, key.0, key.1, &column);
            while let Ok(m) = rx.try_recv() {
                if matches!(m, Msg::Stop) {
                    drain_pending(&mut pending, &mut storage);
                    notify_flushes(&mut flush_waiters);
                    return;
                }
                handle_msg(m, &mut pending, &mut flush_waiters);
            }
        }

        // Everything is on disk — wake any flush() callers.
        notify_flushes(&mut flush_waiters);
    }
}

fn handle_msg(
    msg: Msg,
    pending: &mut HashMap<(i32, i32), ChunkColumn>,
    flush_waiters: &mut Vec<mpsc::Sender<()>>,
) {
    match msg {
        Msg::Store { cx, cz, column } => {
            pending.insert((cx, cz), column);
        }
        Msg::Flush(done) => flush_waiters.push(done),
        Msg::Stop => {}
    }
}

fn drain_pending(
    pending: &mut HashMap<(i32, i32), ChunkColumn>,
    storage: &mut RegionFileStorage,
) {
    for ((cx, cz), column) in pending.drain() {
        write_column(storage, cx, cz, &column);
    }
}

fn notify_flushes(flush_waiters: &mut Vec<mpsc::Sender<()>>) {
    for done in flush_waiters.drain(..) {
        let _ = done.send(());
    }
}

fn write_column(storage: &mut RegionFileStorage, cx: i32, cz: i32, column: &ChunkColumn) {
    let nbt = crate::anvil::chunk_to_nbt(column);
    let data = crate::nbt::write_nbt("", &nbt);
    if let Err(e) = storage.write_chunk(cx, cz, &data) {
        tracing::error!("Failed to save chunk ({}, {}): {e}", cx, cz);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::block::{BlockId, BlockState};
    use metavox_render::chunk::{ChunkColumn, ChunkSection};
    use metavox_worldgen::{MIN_Y, WORLD_HEIGHT};

    /// Build a full-height column with a recognizable marker block at y=0.
    fn test_column(cx: i32, cz: i32, marker: u16) -> ChunkColumn {
        let start = MIN_Y / 16;
        let end = (MIN_Y + WORLD_HEIGHT - 1) / 16;
        let mut sections = Vec::new();
        for cy in start..=end {
            let mut blocks = [BlockState::AIR; 4096];
            if cy == 0 {
                blocks[0] = BlockState { block_id: BlockId(marker), state_data: 0 };
            }
            sections.push(ChunkSection {
                blocks,
                origin: [cx * 16, cy * 16, cz * 16],
                sky_light: metavox_core::light::DataLayer::new(0),
                block_light: metavox_core::light::DataLayer::new(0),
            });
        }
        ChunkColumn::new(sections, cx, cz)
    }

    #[test]
    fn store_and_flush_writes_to_disk() {
        let dir = std::env::temp_dir().join("metavox_test_ioworker");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let worker = ChunkIoWorker::new(dir.clone());
        worker.store(3, -2, test_column(3, -2, 1));
        worker.store(5, 5, test_column(5, 5, 1));
        worker.flush();

        // Verify both chunks are readable from the region files.
        let mut storage = RegionFileStorage::new(&dir);
        for (cx, cz) in [(3, -2), (5, 5)] {
            let data = storage.read_chunk(cx, cz).expect("chunk should be saved");
            let (_, nbt) = crate::nbt::read_nbt(&data).unwrap();
            let col = crate::anvil::chunk_from_nbt(&nbt).expect("chunk should decode");
            assert_eq!(col.cx(), cx);
            assert_eq!(col.cz(), cz);
        }

        worker.close();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn latest_store_wins() {
        let dir = std::env::temp_dir().join("metavox_test_ioworker_coalesce");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let worker = ChunkIoWorker::new(dir.clone());
        // Two stores for the same chunk before the IO thread drains: the second
        // (marker=7) must be the one that lands on disk.
        worker.store(0, 0, test_column(0, 0, 1));
        worker.store(0, 0, test_column(0, 0, 7));
        worker.flush();

        let mut storage = RegionFileStorage::new(&dir);
        let data = storage.read_chunk(0, 0).unwrap();
        let (_, nbt) = crate::nbt::read_nbt(&data).unwrap();
        let col = crate::anvil::chunk_from_nbt(&nbt).unwrap();
        // Marker block lives in the cy=0 section at local index 0.
        let sec = col
            .sections()
            .iter()
            .find(|s| s.origin[1] == 0)
            .expect("cy=0 section");
        assert_eq!(sec.blocks[0].block_id, BlockId(7));

        worker.close();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
