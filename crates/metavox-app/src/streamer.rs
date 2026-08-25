//! Progressive chunk streaming.
//!
//! Mirrors Minecraft's client chunk pipeline: a background worker generates
//! chunk columns within the view distance of the camera, nearest-first (like
//! `CompileTaskDynamicQueue`), while the main thread integrates them into the
//! world and meshes them incrementally under a per-frame budget. Columns that
//! fall outside the render distance are unloaded (like `ClientChunkCache`).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};

use crate::fast_hash::FastSet;
use std::collections::HashSet;
use std::sync::mpsc;
use std::sync::{
    Arc, Condvar, Mutex};

use metavox_core::block::BlockState;
use metavox_render::chunk::{ChunkColumn, ChunkSection, ChunkWorld, SectionMesh};
use metavox_worldgen::feature::decorator::decorate_own;
use metavox_worldgen::feature::region::DecorWrite;
use metavox_worldgen::feature::features::DecorationData;
use metavox_worldgen::surface::ColumnBuffer;
use metavox_worldgen::OverworldGenerator;

/// Section Y-index range (inclusive) covering the full world height.
pub const SEC_Y_MIN: i32 = metavox_worldgen::MIN_Y / 16;
pub const SEC_Y_MAX: i32 = (metavox_worldgen::MIN_Y + metavox_worldgen::WORLD_HEIGHT - 1) / 16;

/// Shared generation work queue. The main thread rebuilds `queue` whenever the
/// view center changes (nearest-first, excluding `sent`); the worker pool pops
/// and claims columns from it. A single mutex makes pop-and-claim atomic so a
/// rebuild can never hand the same column to two workers.
struct WorkQueue {
    /// Pending columns, ordered nearest-first.
    queue: VecDeque<(i32, i32)>,
    /// Columns already generated or claimed by a worker.
    sent: HashSet<(i32, i32)>,
    /// Current view center.
    center: (i32, i32),
    /// Render radius in chunks.
    radius: i32,
    /// Shutdown flag.
    stop: bool,
}

/// State shared between the main thread and the generation worker pool.
struct Shared {
    wq: Mutex<WorkQueue>,
    condvar: Condvar,
    /// Base-terrain columns shared by all generation workers. Decorating a chunk
    /// needs the 5×5 of base columns around it; sharing means each column is
    /// generated once no matter which worker decorates the chunks that use it.
    /// `Arc` so decoration regions can borrow the columns read-only and only
    /// copy a column on first write (no 16 MB of per-chunk memcpy).
    base: Mutex<HashMap<(i32, i32), Arc<ColumnBuffer>>>,
    /// Decoration overflow: blocks a chunk's decoration pass spilled into a
    /// neighbor chunk (tree canopies, grass offsets). Keyed by the *target*
    /// chunk; the worker applies them when that chunk generates, mirroring MC
    /// writing overflow into the already-generated neighbor chunk storage.
    overflow: Mutex<HashMap<(i32, i32), Vec<DecorWrite>>>,
}

/// A generated column delivered from the worker to the main thread.
pub struct GeneratedColumn {
    pub cx: i32,
    pub cz: i32,
    pub column: ChunkColumn,
}

/// Split a full-height column (base terrain, possibly decorated) into a
/// `ChunkColumn` of 16-high sections covering the entire world height.
pub(crate) fn build_chunk_column(col: &ColumnBuffer, cx: i32, cz: i32) -> ChunkColumn {
    let start = metavox_worldgen::MIN_Y / 16;
    let end = (metavox_worldgen::MIN_Y + metavox_worldgen::WORLD_HEIGHT - 1) / 16;
    let mut sections = Vec::with_capacity(((end - start) + 1) as usize);
    for cy in start..=end {
        let world_origin_y = cy * 16;
        let mut blocks = [BlockState::AIR; 4096];
        for ly in 0..16i32 {
            let wy = world_origin_y + ly;
            if wy < metavox_worldgen::MIN_Y
                || wy >= metavox_worldgen::MIN_Y + metavox_worldgen::WORLD_HEIGHT
            {
                continue;
            }
            for lz in 0..16i32 {
                for lx in 0..16i32 {
                    let id = col.get(lx as usize, lz as usize, wy);
                    let dst_idx = (lx + lz * 16 + ly * 256) as usize;
                    blocks[dst_idx] = BlockState {
                        block_id: id,
                        state_data: metavox_core::registry::default_state_data(id.0),
                    };
                }
            }
        }
        sections.push(ChunkSection {
            blocks,
            origin: [cx * 16, world_origin_y, cz * 16],
            sky_light: metavox_core::light::DataLayer::new(0),
            block_light: metavox_core::light::DataLayer::new(0),
        });
    }
    ChunkColumn::new(sections, cx, cz)
}

/// All columns within `radius` of `center` that are not yet `sent`, ordered
/// nearest-first (Chebyshev distance, then a deterministic tiebreak).
fn pending_columns(
    center: (i32, i32),
    radius: i32,
    sent: &HashSet<(i32, i32)>,
) -> VecDeque<(i32, i32)> {
    let (ccx, ccz) = center;
    let mut coords: Vec<(i32, i32)> = Vec::new();
    for cx in (ccx - radius)..=(ccx + radius) {
        for cz in (ccz - radius)..=(ccz + radius) {
            if !sent.contains(&(cx, cz)) {
                coords.push((cx, cz));
            }
        }
    }
    coords.sort_by_key(|&(cx, cz)| {
        let d = (cx - ccx).abs().max((cz - ccz).abs());
        (d, cx, cz)
    });
    coords.into()
}

/// One generation worker. Owns its own (expensive) generator — construction is
/// cheap (~3 ms) and this avoids any `Sync` constraint on the generator while
/// keeping the thread-local density caches per-thread. Workers pop the nearest
/// in-view column, claim it, generate it off the lock, and deliver it. This
/// mirrors Minecraft generating chunks on `Util.backgroundExecutor()`.
///
/// Columns are generated fully decorated: the worker keeps a cache of base
/// terrain columns and runs the 3×3-neighborhood decoration passes for each
/// claimed chunk (see `generate_decorated_column`).
fn worker_loop(
    seed: u64,
    shared: Arc<Shared>,
    tx: mpsc::Sender<GeneratedColumn>,
    decoration: Arc<DecorationData>,
) {
    let generator = OverworldGenerator::new(
        seed,
        std::sync::Arc::new(vec![0u32; 65536]),
        std::sync::Arc::new(vec![0u32; 65536]),
    );
    let decor_seed = seed as i64;
    loop {
        // Claim the nearest in-view column, parking until work exists.
        let job = {
            let mut wq = shared.wq.lock().unwrap();
            loop {
                if wq.stop {
                    break None;
                }
                let mut claimed = None;
                while let Some((cx, cz)) = wq.queue.pop_front() {
                    let in_view = (cx - wq.center.0).abs() <= wq.radius
                        && (cz - wq.center.1).abs() <= wq.radius;
                    if in_view {
                        wq.sent.insert((cx, cz));
                        claimed = Some((cx, cz));
                        break;
                    }
                    // stale — camera moved away; drop it (a later rebuild will
                    // re-add it if still needed).
                }
                if claimed.is_some() {
                    break claimed;
                }
                wq = shared.condvar.wait(wq).unwrap();
            }
        };
        let Some((cx, cz)) = job else { return };

        // Ensure the base columns around this chunk exist in the shared cache,
        // generating any missing ones outside the lock (the expensive part) so
        // other workers aren't blocked. MC decorates with a 3×3 WorldGenRegion
        // whose chunks are already generated; sharing the base across workers
        // means each column is generated once. Structure candidate chunks (or
        // chunks whose 5×5 neighborhood contains one) pay for the wider 5×5
        // base — structure pieces read terrain up to two chunks from their
        // center chunk.
        let structure_5x5 = (cx - 2..=cx + 2).any(|bx| {
            (cz - 2..=cz + 2).any(|bz| {
                metavox_worldgen::structure::pieces::is_builtin_structure_chunk(decor_seed, bx, bz)
            })
        });
        let radius = if structure_5x5 { 2 } else { 1 };
        for bx in (cx - radius)..=(cx + radius) {
            for bz in (cz - radius)..=(cz + radius) {
                let present = shared.base.lock().unwrap().contains_key(&(bx, bz));
                if !present {
                    let col = generator.generate_column(bx, bz);
                    let mut base = shared.base.lock().unwrap();
                    base.entry((bx, bz)).or_insert(Arc::new(col));
                    // Bound memory under long play: once the cache grows large,
                    // drop columns far from the current chunk.
                    if base.len() > 240 {
                        base.retain(|&(x, z), _| (x - cx).abs() <= 6 && (z - cz).abs() <= 6);
                    }
                }
            }
        }

        // Share the base into a local map (regenerating the rare entry evicted
        // between the ensure and share steps), then decorate off the lock.
        let mut local: HashMap<(i32, i32), Arc<ColumnBuffer>> = HashMap::new();
        {
            let base = shared.base.lock().unwrap();
            for bx in (cx - radius)..=(cx + radius) {
                for bz in (cz - radius)..=(cz + radius) {
                    if let Some(c) = base.get(&(bx, bz)) {
                        local.insert((bx, bz), Arc::clone(c));
                    }
                }
            }
        }
        for bx in (cx - radius)..=(cx + radius) {
            for bz in (cz - radius)..=(cz + radius) {
                local.entry((bx, bz)).or_insert_with(|| Arc::new(generator.generate_column(bx, bz)));
            }
        }

        // MC order per chunk: structures → neighbor overflow (already-produced
        // decoration spilling into us) → our own decoration pass.
        let (mut col, center_writes, overflow) =
            decorate_own(&generator, &decoration, decor_seed, cx, cz, &local);
        let neighbor_overflow = {
            let mut ov = shared.overflow.lock().unwrap();
            ov.remove(&(cx, cz)).unwrap_or_default()
        };
        for w in neighbor_overflow {
            col.set((w.x & 15) as usize, (w.z & 15) as usize, w.y, w.block);
        }
        for w in center_writes {
            col.set((w.x & 15) as usize, (w.z & 15) as usize, w.y, w.block);
        }
        // Publish our spill so neighbor chunks apply it when they generate
        // (MC writes overflow into the already-generated neighbor storage).
        if !overflow.is_empty() {
            let mut ov = shared.overflow.lock().unwrap();
            for w in overflow {
                ov.entry((w.x >> 4, w.z >> 4)).or_default().push(w);
            }
            if ov.len() > 512 {
                ov.clear();
            }
        }

        // No generation-side light bake: the column is delivered unlit and the
        // light worker lights it over the whole loaded world. A 3×3 bake (the
        // old `light_column_in_region`) truncated horizontal sky spread at the
        // region edge — open water surfaces spread light dozens of blocks, so
        // column edges (water edges) came out black.
        let column = build_chunk_column(&col, cx, cz);
        if tx.send(GeneratedColumn { cx, cz, column }).is_err() {
            return;
        }
    }
}

/// Main-thread handle for progressive chunk streaming.
pub struct ChunkStreamer {
    /// Shared work queue + condvar for the generation worker pool.
    shared: Arc<Shared>,
    from_worker: mpsc::Receiver<GeneratedColumn>,
    /// Render radius in chunks (Chebyshev distance from the view center).
    pub radius: i32,
    /// View center most recently applied to the shared queue.
    center: (i32, i32),
    /// Columns integrated into the world (main-thread source of truth).
    have: HashSet<(i32, i32)>,
    /// Section coordinates `[sx, sy, sz]` that are fully meshed and up to date.
    meshed: FastSet<[i32; 3]>,
    /// Section coordinates queued for (re-)meshing, deduplicated. A binary
    /// heap keeps the nearest-first order of MC's `CompileTaskDynamicQueue`
    /// with O(log n) enqueue/dequeue; the whole heap is re-keyed only when the
    /// view center moves. Entries hold the sort key alongside the section:
    /// `(is_recompile, Chebyshev distance, sy, sx, sz)`.
    mesh_heap: BinaryHeap<Reverse<((u8, i32, i32, i32, i32), [i32; 3])>>,
    /// View center the heap keys were computed for; a mismatch triggers a
    /// full re-key (all distances changed).
    heap_center: (i32, i32),
    mesh_queued: FastSet<[i32; 3]>,
    /// Monotonic mesh version per section, bumped on every (re-)enqueue. An
    /// in-flight compile whose version no longer matches is stale (the
    /// section changed after the snapshot was taken) and must be discarded.
    versions: HashMap<[i32; 3], u64>,
}

impl ChunkStreamer {
    /// Spawn a generation worker pool of `n_workers` threads centered on
    /// `center` with the given radius. `preloaded` lists columns already
    /// present in the world (e.g. loaded from disk); the workers will not
    /// regenerate them, and they are queued for meshing immediately.
    /// `decoration` is the shared feature table used to decorate each column.
    pub fn new(
        seed: u64,
        radius: i32,
        center: (i32, i32),
        preloaded: Vec<(i32, i32)>,
        n_workers: usize,
        decoration: Arc<DecorationData>,
    ) -> Self {
        let (col_tx, col_rx) = mpsc::channel();
        let sent: HashSet<(i32, i32)> = preloaded.iter().copied().collect();
        let queue = pending_columns(center, radius, &sent);
        let shared = Arc::new(Shared {
            wq: Mutex::new(WorkQueue {
                queue,
                sent,
                center,
                radius,
                stop: false,
            }),
            condvar: Condvar::new(),
            base: Mutex::new(HashMap::new()),
            overflow: Mutex::new(HashMap::new()),
        });
        for _ in 0..n_workers.max(1) {
            let shared = Arc::clone(&shared);
            let tx = col_tx.clone();
            let decoration = Arc::clone(&decoration);
            std::thread::spawn(move || worker_loop(seed, shared, tx, decoration));
        }
        drop(col_tx); // workers hold the only remaining senders
        let mut s = Self {
            shared,
            from_worker: col_rx,
            radius,
            center,
            have: preloaded.iter().copied().collect(),
            meshed: FastSet::default(),
            mesh_heap: BinaryHeap::new(),
            heap_center: center,
            mesh_queued: FastSet::default(),
            versions: HashMap::new(),
        };
        for &(cx, cz) in &preloaded {
            s.enqueue_column(cx, cz);
        }
        s
    }

    /// Notify the worker of a new view center (no-op if unchanged).
    pub fn update_center(&mut self, cx: i32, cz: i32) {
        if (cx, cz) != self.center {
            self.center = (cx, cz);
            let mut wq = self.shared.wq.lock().unwrap();
            wq.center = (cx, cz);
            wq.queue = pending_columns((cx, cz), self.radius, &wq.sent);
            self.shared.condvar.notify_all();
        }
    }

    /// Change the render radius (no-op if unchanged), re-queueing columns.
    pub fn set_radius(&mut self, radius: i32) {
        if radius != self.radius {
            self.radius = radius;
            let mut wq = self.shared.wq.lock().unwrap();
            wq.radius = radius;
            wq.queue = pending_columns(self.center, radius, &wq.sent);
            self.shared.condvar.notify_all();
        }
    }

    /// Pull completed columns from the worker. In-view columns are marked loaded
    /// and queued for meshing, then returned for integration into the world.
    /// Columns that arrived after the camera left their area are dropped and
    /// reported back so the worker can regenerate them later if needed.
    pub fn drain_generated(&mut self) -> Vec<GeneratedColumn> {
        let mut out = Vec::new();
        let mut stale = Vec::new();
        while let Ok(gc) = self.from_worker.try_recv() {
            let in_view = (gc.cx - self.center.0).abs() <= self.radius
                && (gc.cz - self.center.1).abs() <= self.radius;
            if in_view {
                self.have.insert((gc.cx, gc.cz));
                self.enqueue_column(gc.cx, gc.cz);
                out.push(gc);
            } else {
                stale.push((gc.cx, gc.cz));
            }
        }
        if !stale.is_empty() {
            let mut wq = self.shared.wq.lock().unwrap();
            for c in stale {
                wq.sent.remove(&c);
            }
        }
        out
    }

    /// Queue a single section `[sx, sy, sz]` for (re-)meshing if its column is
    /// loaded and it is not already queued. Always bumps the mesh version so
    /// that any in-flight compile snapshotted before this enqueue is stale.
    pub fn enqueue_section(&mut self, sec: [i32; 3]) {
        if self.have.contains(&(sec[0], sec[2])) && !self.mesh_queued.contains(&sec) {
            // A section already meshed once is a recompile (MC's recompile
            // quota); first-time compiles sort ahead so new chunks fill the
            // world before neighbor re-meshes are serviced.
            let recompile = u8::from(self.meshed.contains(&sec));
            let d = (sec[0] - self.center.0).abs().max((sec[2] - self.center.1).abs());
            self.mesh_queued.insert(sec);
            self.mesh_heap.push(Reverse((
                (recompile, d, sec[1], sec[0], sec[2]),
                sec,
            )));
            self.meshed.remove(&sec);
        }
        *self.versions.entry(sec).or_insert(0) += 1;
    }

    /// Current mesh version of a section (0 if never enqueued). Submits read
    /// this at snapshot time; results are applied only if it still matches.
    pub fn section_version(&self, sec: [i32; 3]) -> u64 {
        self.versions.get(&sec).copied().unwrap_or(0)
    }

    /// Queue every section of a column (full world height) for meshing.
    pub fn enqueue_column(&mut self, cx: i32, cz: i32) {
        for sy in SEC_Y_MIN..=SEC_Y_MAX {
            self.enqueue_section([cx, sy, cz]);
        }
    }

    /// Queue all sections of the 8 horizontal neighbors of a column for
    /// remeshing — their boundary-face culling and ambient occlusion now depend
    /// on the newly loaded column.
    pub fn enqueue_neighbors(&mut self, cx: i32, cz: i32) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                self.enqueue_column(cx + dx, cz + dz);
            }
        }
    }

    /// Queue the minimal set of sections affected by a block edit at `pos`:
    /// the sections spanning the block's 3×3×3 neighborhood (its own faces plus
    /// adjacent faces/AO that read this block). Usually 1 section, up to 8 at a
    /// section corner.
    pub fn enqueue_block_edit(&mut self, pos: [i32; 3]) {
        let (wx, wy, wz) = (pos[0], pos[1], pos[2]);
        for sx in ((wx - 1) >> 4)..=((wx + 1) >> 4) {
            for sy in ((wy - 1) >> 4)..=((wy + 1) >> 4) {
                for sz in ((wz - 1) >> 4)..=((wz + 1) >> 4) {
                    self.enqueue_section([sx, sy, sz]);
                }
            }
        }
    }

    /// Pop up to `max` sections to mesh this frame, nearest to `(ccx, ccz)`
    /// first (ordered by their column's Chebyshev distance). First-time
    /// compiles sort ahead of recompiles, mirroring MC's
    /// `CompileTaskDynamicQueue` recompile quota (new chunks fill the world
    /// before neighbor re-meshes are serviced).
    ///
    /// The heap is re-keyed in O(n) only when the view center moves (every
    /// distance changed, and columns unloaded since enqueue are dropped); the
    /// common frame — static camera, streaming columns — costs O(log n) per
    /// pop with no per-frame full-queue work.
    pub fn take_mesh_targets(&mut self, max: usize, ccx: i32, ccz: i32) -> Vec<[i32; 3]> {
        if (ccx, ccz) != self.heap_center {
            self.heap_center = (ccx, ccz);
            let all = std::mem::take(&mut self.mesh_heap).into_vec();
            let mut rebuilt = Vec::with_capacity(all.len());
            for item in all {
                let Reverse(((recompile, _, _, sx, sz), sec)) = item;
                if !self.have.contains(&(sx, sz)) {
                    continue; // column unloaded since this was queued
                }
                let d = (sec[0] - ccx).abs().max((sec[2] - ccz).abs());
                rebuilt.push(Reverse(((recompile, d, sec[1], sec[0], sec[2]), sec)));
            }
            self.mesh_heap = rebuilt.into();
        }
        let take = max.min(self.mesh_heap.len());
        let mut targets = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(Reverse((_, sec))) = self.mesh_heap.pop() {
                self.mesh_queued.remove(&sec);
                targets.push(sec);
            }
        }
        targets
    }

    /// Record that a section has been (re-)meshed.
    pub fn mark_meshed(&mut self, sec: [i32; 3]) {
        self.meshed.insert(sec);
    }

    /// Unload columns outside the render radius: removes them from the world and
    /// drops their section meshes, then tells the worker so it can regenerate
    /// them if the camera returns. Returns the removed columns so the caller can
    /// persist them (preserving any player edits) before they are dropped.
    #[allow(clippy::type_complexity)]
    pub fn unload_far(
        &mut self,
        world: &mut ChunkWorld,
        section_meshes: &mut crate::fast_hash::FastMap<[i32; 3], SectionMesh>,
    ) -> (Vec<ChunkColumn>, Vec<SectionMesh>) {
        let (ccx, ccz) = self.center;
        let r = self.radius;
        let far: HashSet<(i32, i32)> = self
            .have
            .iter()
            .copied()
            .filter(|&(cx, cz)| (cx - ccx).abs() > r || (cz - ccz).abs() > r)
            .collect();
        if far.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let mut removed = Vec::with_capacity(far.len());
        for &(cx, cz) in &far {
            if let Some(col) = world.remove_column(cx, cz) {
                removed.push(col);
            }
            self.have.remove(&(cx, cz));
        }
        // Drop all per-section tracking + meshes belonging to the far columns.
        // The meshes (with their GPU buffers) are returned for deferred drop —
        // wgpu buffer deallocation is a driver call, and freeing thousands
        // inline stalls the frame (MC defers section mesh closing via the
        // render dispatcher's `toClose` queue too).
        // Heap entries for unloaded columns are dropped lazily on the next
        // re-key (their columns are absent from `have`).
        self.meshed.retain(|&[sx, _, sz]| !far.contains(&(sx, sz)));
        self.mesh_queued.retain(|&[sx, _, sz]| !far.contains(&(sx, sz)));
        let mut removed_meshes: Vec<SectionMesh> = Vec::new();
        section_meshes.retain(|&[sx, _, sz], v| {
            if far.contains(&(sx, sz)) {
                removed_meshes.push(std::mem::replace(
                    v,
                    SectionMesh::empty_placeholder([0.0; 6]),
                ));
                false
            } else {
                true
            }
        });
        {
            let mut wq = self.shared.wq.lock().unwrap();
            for c in far {
                wq.sent.remove(&c);
            }
        }
        (removed, removed_meshes)
    }

    /// True once every section of every column within `min_radius` of `center`
    /// has been meshed.
    pub fn initial_ready(&self, center: (i32, i32), min_radius: i32) -> bool {
        for cx in (center.0 - min_radius)..=(center.0 + min_radius) {
            for cz in (center.1 - min_radius)..=(center.1 + min_radius) {
                for sy in SEC_Y_MIN..=SEC_Y_MAX {
                    if !self.meshed.contains(&[cx, sy, cz]) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Progress `(done, total)` for meshing the sections of columns within
    /// `min_radius`.
    pub fn progress(&self, center: (i32, i32), min_radius: i32) -> (usize, usize) {
        let mut done = 0;
        let mut total = 0;
        for cx in (center.0 - min_radius)..=(center.0 + min_radius) {
            for cz in (center.1 - min_radius)..=(center.1 + min_radius) {
                for sy in SEC_Y_MIN..=SEC_Y_MAX {
                    total += 1;
                    if self.meshed.contains(&[cx, sy, cz]) {
                        done += 1;
                    }
                }
            }
        }
        (done, total)
    }

    /// Pending mesh-compile heap size (debug/telemetry).
    pub fn mesh_heap_size(&self) -> usize {
        self.mesh_heap.len()
    }

    /// Sections marked meshed (debug/telemetry).
    pub fn meshed_count(&self) -> usize {
        self.meshed.len()
    }

    /// True if the section is in the meshed set (debug/readiness).
    pub fn is_section_meshed(&self, sec: [i32; 3]) -> bool {
        self.meshed.contains(&sec)
    }

    /// Number of columns integrated into the world (debug/telemetry).
    pub fn have_count(&self) -> usize {
        self.have.len()
    }

    /// Re-queue sections popped by `take_mesh_targets` whose columns were not
    /// yet ready (e.g. light still computing on the light worker). Pushed back
    /// WITHOUT bumping their mesh version, so no in-flight compile is
    /// invalidated.
    pub fn requeue_sections(&mut self, secs: &[[i32; 3]]) {
        for &sec in secs {
            if self.mesh_queued.contains(&sec) {
                continue;
            }
            let recompile = u8::from(self.meshed.contains(&sec));
            let d = (sec[0] - self.center.0).abs().max((sec[2] - self.center.1).abs());
            self.mesh_queued.insert(sec);
            self.mesh_heap.push(Reverse((
                (recompile, d, sec[1], sec[0], sec[2]),
                sec,
            )));
        }
    }

    /// Number of columns still waiting for a generation worker.
    pub fn pending_count(&self) -> usize {
        self.shared.wq.lock().unwrap().queue.len()
    }

    /// Stop all worker threads.
    pub fn stop(&mut self) {
        let mut wq = self.shared.wq.lock().unwrap();
        wq.stop = true;
        self.shared.condvar.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_decoration() -> Arc<DecorationData> {
        Arc::new(DecorationData {
            configured: Vec::new(),
            placed: Vec::new(),
            biome_features: HashMap::new(),
            features_per_step: Vec::new(),
        })
    }

    /// The mesh heap must pop nearest-first, de-prioritize recompiles behind
    /// first-time compiles, re-key when the view center moves, and drop
    /// entries whose column has been unloaded.
    #[test]
    fn mesh_heap_orders_and_repairs() {
        let preloaded: Vec<(i32, i32)> = (-4..=4)
            .flat_map(|cx| (-4..=4).map(move |cz| (cx, cz)))
            .collect();
        let mut s = ChunkStreamer::new(12345, 3, (0, 0), preloaded.clone(), 1, empty_decoration());
        let per_col = (SEC_Y_MAX - SEC_Y_MIN + 1) as usize;

        // The preloaded backlog is enqueued up front: column (0,0) pops first
        // (distance 0), all its sections ordered by sy.
        let first = s.take_mesh_targets(10, 0, 0);
        assert_eq!(first.len(), 10);
        assert!(first.iter().all(|&[sx, _, sz]| sx == 0 && sz == 0));
        assert_eq!(
            s.take_mesh_targets(10_000, 0, 0).len(),
            preloaded.len() * per_col - 10
        );

        // New compiles pop nearest-first (Chebyshev distance, then sy).
        s.enqueue_section([1, 1, 3]);
        s.enqueue_section([0, 2, 0]);
        s.enqueue_section([0, 1, 0]);
        let popped = s.take_mesh_targets(10, 0, 0);
        assert_eq!(popped, vec![[0, 1, 0], [0, 2, 0], [1, 1, 3]]);

        // A section that was already meshed is a recompile: it pops after any
        // remaining first-time compile, even when closer.
        s.mark_meshed([1, 0, 1]);
        s.enqueue_section([1, 0, 1]); // recompile, distance 1
        s.enqueue_section([0, 5, 0]); // new, distance 5
        let popped = s.take_mesh_targets(10, 0, 0);
        assert_eq!(popped, vec![[0, 5, 0], [1, 0, 1]]);

        // Moving the view center re-keys every distance.
        s.enqueue_section([0, 0, 0]);
        s.enqueue_section([4, 0, 4]);
        let popped = s.take_mesh_targets(10, 4, 4);
        assert_eq!(popped, vec![[4, 0, 4], [0, 0, 0]]);

        // Entries for unloaded columns are dropped on the next re-key.
        s.have.insert((7, 7));
        s.enqueue_section([7, 0, 7]);
        s.have.remove(&(7, 7));
        s.update_center(6, 6);
        let popped = s.take_mesh_targets(10, 6, 6);
        assert!(!popped.contains(&[7, 0, 7]));

        s.stop();
    }

    /// The worker pool must deliver every column within the render radius
    /// exactly once (no duplicates, no losses, no deadlock).
    #[test]
    fn pool_generates_full_radius_exactly_once() {
        let radius = 2;
        let center = (0i32, 0i32);
        // Empty feature table: decoration is a no-op, so this exercises pure
        // base-terrain generation + delivery.
        let mut s = ChunkStreamer::new(12345, radius, center, Vec::new(), 4, empty_decoration());
        let expected = ((2 * radius + 1) * (2 * radius + 1)) as usize;

        let mut got: HashSet<(i32, i32)> = HashSet::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while got.len() < expected {
            for gc in s.drain_generated() {
                assert!(
                    got.insert((gc.cx, gc.cz)),
                    "duplicate column ({}, {})",
                    gc.cx,
                    gc.cz
                );
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out with {}/{} columns",
                got.len(),
                expected
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        for cx in -radius..=radius {
            for cz in -radius..=radius {
                assert!(got.contains(&(cx, cz)), "missing column ({cx},{cz})");
            }
        }
        s.stop();
    }
}
