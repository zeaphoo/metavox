//! Background "mesh feeder" thread.
//!
//! Minecraft's render thread never clones chunk data: `SectionRenderDispatcher`
//! compiles against the live level (with `SectionCopy` palette snapshots taken
//! on a background executor) and the main thread only uploads finished meshes.
//! metavox's render thread was cloning the 3×3-column mesh snapshot
//! (`snapshot_column_region`, several MB with real light data) inline every
//! frame while the world streamed, visibly dropping the frame rate.
//!
//! This module moves that clone + submit work onto its own thread: the render
//! thread pops mesh targets off the nearest-first heap (cheap bookkeeping),
//! forwards them here, and this thread takes the world read lock, clones the
//! shared column snapshots, and submits jobs to the mesh pool. The render
//! thread keeps only the GPU upload (draining the pool) and the draw.

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};

use metavox_render::chunk::{snapshot_column_region, ChunkSection};
use metavox_render::shared::SharedWorld;

use crate::mesh_worker::{MeshJob, MeshPoolHandle};

/// One batch of sections to snapshot and submit, with the mesh version read at
/// pop time (the render thread owns the version tracking).
pub struct FeedBatch {
    pub entries: Vec<([i32; 3], u64)>,
}

pub struct MeshFeeder {
    tx: Option<mpsc::Sender<FeedBatch>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl MeshFeeder {
    /// Spawn the feeder thread.
    pub fn spawn(
        world: Arc<RwLock<SharedWorld>>,
        pool: MeshPoolHandle,
        pending_light: Arc<Mutex<std::collections::HashSet<(i32, i32)>>>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<FeedBatch>();
        let handle = std::thread::Builder::new()
            .name("MeshFeeder".to_string())
            .spawn(move || {
                let mut batches = 0u64;
                let mut submitted = 0u64;
                while let Ok(batch) = rx.recv() {
                    batches += 1;
                    submitted += batch.entries.len() as u64;
                    if batches % 300 == 0 {
                        eprintln!("[FEED] batches={batches} submitted={submitted}");
                    }
                    feed_batch(&world, &pool, &pending_light, &batch.entries);
                }
            })
            .expect("failed to spawn mesh feeder");
        Self { tx: Some(tx), handle: Some(handle) }
    }

    /// Forward a batch of sections to the feeder (no-op if stopped).
    pub fn send(&self, entries: Vec<([i32; 3], u64)>) {
        if entries.is_empty() {
            return;
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(FeedBatch { entries });
        }
    }

    /// Stop the feeder (joins the thread).
    pub fn stop(&mut self) {
        self.tx = None;
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Clone shared per-column snapshots and submit every section's job. Runs on
/// the feeder thread; the world read lock is held only for the clone of one
/// column at a time.
fn feed_batch(
    world: &Arc<RwLock<SharedWorld>>,
    pool: &MeshPoolHandle,
    pending_light: &Arc<Mutex<std::collections::HashSet<(i32, i32)>>>,
    entries: &[([i32; 3], u64)],
) {
    // Group by column so each column gets one shared snapshot.
    let mut by_col: HashMap<(i32, i32), Vec<([i32; 3], u64)>> = HashMap::new();
    for &(sec, version) in entries {
        if pending_light.lock().unwrap().contains(&(sec[0], sec[2])) {
            continue; // light still computing — render thread requeues these
        }
        by_col.entry((sec[0], sec[2])).or_default().push((sec, version));
    }
    for ((sx, sz), items) in by_col {
        let snapshot = {
            let sw = world.read().unwrap();
            // Clone the shared 3×3-column region once for all of this column's
            // sections, under the read lock.
            Arc::new(snapshot_column_region(&sw.world, sx, sz))
        };
        for (sec, version) in items {
            let [sx, sy, sz] = sec;
            let origin = [sx * 16, sy * 16, sz * 16];
            // The snapshot's center column holds this section (all sections,
            // empty ones included — the caller already handles empties, but a
            // defensive skip keeps stale entries from submitting nothing).
            let section = snapshot
                .get_column(sx, sz)
                .and_then(|c| c.sections().iter().find(|s| s.origin == origin))
                .cloned();
            let Some(section) = section else { continue };
            pool.submit(MeshJob {
                version,
                snapshot: Arc::clone(&snapshot),
                section,
                key: sec,
            });
        }
    }
}
