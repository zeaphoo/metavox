//! Off-thread section mesh compilation.
//!
//! Mirrors Minecraft's `SectionRenderDispatcher`: tessellation, ambient
//! occlusion, and visibility resolution run on a background worker pool, and
//! only the GPU buffer upload happens on the render thread. The job queue is
//! kept nearest-first (like `CompileTaskDynamicQueue`), re-sorted when the
//! view center moves.

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};

use metavox_asset::model::BakedBlockModel;
use metavox_asset::texture::AtlasRegion;
use metavox_render::chunk::{
    compile_section_cpu, ChunkMeshBuilder, ChunkSection, ChunkWorld, CompiledSection,
};
use metavox_worldgen::OverworldGenerator;

/// One unit of mesh work: a section plus a snapshot of its 3×3×3 block
/// neighborhood and the section's mesh version at submit time.
///
/// The snapshot is an `Arc` shared by every section job of one column
/// (`snapshot_column_region`), so the render thread clones the 3×3 column
/// region once per column instead of once per section.
pub struct MeshJob {
    pub key: [i32; 3],
    pub version: u64,
    pub snapshot: Arc<ChunkWorld>,
    pub section: ChunkSection,
}

/// A completed compile, ready for GPU upload on the render thread.
pub struct CompiledMesh {
    pub key: [i32; 3],
    pub version: u64,
    pub compiled: CompiledSection,
}

struct PoolState {
    /// Pending jobs, popped from the back (nearest first after sorting).
    queue: Vec<MeshJob>,
    /// False when `queue` must be re-sorted before the next claim.
    sorted: bool,
    /// Current view center (camera chunk coordinates).
    center: (i32, i32),
    stop: bool,
}

/// Pool of background mesh-compile workers.
pub struct MeshWorkerPool {
    state: Arc<(Mutex<PoolState>, Condvar)>,
    rx: mpsc::Receiver<CompiledMesh>,
    n_workers: usize,
}

/// A `Send + Sync` handle for submitting jobs to a [`MeshWorkerPool`] from
/// other threads (the mesh feeder). Results are still drained on the render
/// thread via the pool itself.
#[derive(Clone)]
pub struct MeshPoolHandle {
    state: Arc<(Mutex<PoolState>, Condvar)>,
    n_workers: usize,
}

impl MeshPoolHandle {
    /// Enqueue a compile job (same as [`MeshWorkerPool::submit`]).
    pub fn submit(&self, job: MeshJob) {
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap();
        st.queue.push(job);
        cvar.notify_one();
    }

    /// Number of compile workers in the pool.
    pub fn worker_count(&self) -> usize {
        self.n_workers
    }
}

impl MeshWorkerPool {
    /// A shareable submit handle for off-thread producers (the mesh feeder).
    pub fn handle(&self) -> MeshPoolHandle {
        MeshPoolHandle {
            state: Arc::clone(&self.state),
            n_workers: self.n_workers,
        }
    }
}

/// Split background threads between chunk generation and mesh compilation.
///
/// Terrain generation is the loading bottleneck (a decorated column costs
/// ~0.35-0.4 s vs ~13 ms of section-compile work per column), so generation
/// gets roughly a third of the cores (capped at 4) — mirroring MC, where the
/// integrated server generates chunks on its own pool while the client's
/// `SectionBufferBuilderPool` (sized to `availableProcessors`) compiles
/// meshes. Keeping generation at ≤4 cores avoids starving the render thread
/// while the view distance fills (6+ always-busy generators visibly dropped
/// the frame rate on 12-core machines). Mesh workers keep at least 2 cores.
pub fn worker_counts() -> (usize, usize) {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    let gen = (cores / 3).clamp(1, 4);
    let mesh = (cores.saturating_sub(1).saturating_sub(gen)).max(2);
    (gen, mesh)
}

impl MeshWorkerPool {
    /// Spawn `n_workers` compile threads sharing the given models and atlas.
    /// Each worker builds its own `OverworldGenerator` from `seed` to resolve
    /// per-biome water/grass/foliage tint.
    pub fn new(
        n_workers: usize,
        models: Arc<Vec<Option<BakedBlockModel>>>,
        atlas_uvs: Arc<HashMap<String, AtlasRegion>>,
        seed: u64,
        grass_pixels: Arc<Vec<u32>>,
        foliage_pixels: Arc<Vec<u32>>,
        state_models: Option<Arc<metavox_render::state_models::StateModelTable>>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new((
            Mutex::new(PoolState {
                queue: Vec::new(),
                sorted: true,
                center: (0, 0),
                stop: false,
            }),
            Condvar::new(),
        ));
        for _ in 0..n_workers.max(1) {
            let state = Arc::clone(&state);
            let tx = tx.clone();
            let models = Arc::clone(&models);
            let atlas_uvs = Arc::clone(&atlas_uvs);
            let gp = Arc::clone(&grass_pixels);
            let fp = Arc::clone(&foliage_pixels);
            let sm = state_models.clone();
            std::thread::spawn(move || worker_loop(state, tx, models, atlas_uvs, seed, gp, fp, sm));
        }
        drop(tx); // workers hold the only remaining senders
        Self {
            state,
            rx,
            n_workers,
        }
    }

    /// Number of compile workers in the pool (MC's buffer-pool concurrency).
    pub fn worker_count(&self) -> usize {
        self.n_workers
    }

    /// Update the view center; the queue is re-sorted nearest-first before
    /// the next job is claimed.
    pub fn update_center(&self, center: (i32, i32)) {
        let (lock, _) = &*self.state;
        let mut st = lock.lock().unwrap();
        if st.center != center {
            st.center = center;
            st.sorted = false;
        }
    }

    /// Enqueue a compile job.
    pub fn submit(&self, job: MeshJob) {
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap();
        st.queue.push(job);
        cvar.notify_one();
    }

    /// Collect all completed compiles (non-blocking).
    pub fn drain(&self) -> Vec<CompiledMesh> {
        let mut out = Vec::new();
        while let Ok(r) = self.rx.try_recv() {
            out.push(r);
        }
        out
    }

    /// Stop all workers; pending jobs are discarded.
    pub fn stop(&self) {
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap();
        st.stop = true;
        cvar.notify_all();
    }
}

std::thread_local! {
    static COMPILED: std::cell::RefCell<u64> = const { std::cell::RefCell::new(0) };
}

fn worker_loop(
    state: Arc<(Mutex<PoolState>, Condvar)>,
    tx: mpsc::Sender<CompiledMesh>,
    models: Arc<Vec<Option<BakedBlockModel>>>,
    atlas_uvs: Arc<HashMap<String, AtlasRegion>>,
    seed: u64,
    grass_pixels: Arc<Vec<u32>>,
    foliage_pixels: Arc<Vec<u32>>,
    state_models: Option<Arc<metavox_render::state_models::StateModelTable>>,
) {
    let generator = OverworldGenerator::new(seed, grass_pixels, foliage_pixels);
    let (lock, cvar) = &*state;
    loop {
        let job = {
            let mut st = lock.lock().unwrap();
            loop {
                if st.stop {
                    return;
                }
                if !st.sorted {
                    let (ccx, ccz) = st.center;
                    st.queue.sort_by_key(|j| {
                        let d = (j.key[0] - ccx).abs().max((j.key[2] - ccz).abs());
                        (d, j.key[1], j.key[0], j.key[2])
                    });
                    st.sorted = true;
                }
                // Pop from the back: the queue is sorted nearest-first.
                if let Some(job) = st.queue.pop() {
                    break job;
                }
                st = cvar.wait(st).unwrap();
            }
        };
        generator.clear_biome_cache();
        let water_tint = |x: i32, y: i32, z: i32| generator.blended_water_color(x, y, z);
        let grass_tint = |x: i32, y: i32, z: i32| generator.blended_grass_color(x, y, z);
        let foliage_tint = |x: i32, y: i32, z: i32| generator.blended_foliage_color(x, y, z);
        let mut builder = ChunkMeshBuilder::new(&job.snapshot, &models, &atlas_uvs)
            .with_water_tint(&water_tint)
            .with_grass_tint(&grass_tint)
            .with_foliage_tint(&foliage_tint);
        if let Some(ref sm) = state_models {
            builder = builder.with_state_models(sm);
        }
        let compiled = compile_section_cpu(&mut builder, &job.section);
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
            COMPILED.with(|c| *c.borrow_mut() += 1);
            let n = COMPILED.with(|c| *c.borrow());
            if n % 500 == 0 {
                eprintln!("[MW] compiled {n} sections");
            }
        }
        if tx
            .send(CompiledMesh {
                key: job.key,
                version: job.version,
                compiled,
            })
            .is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_asset::model::{BakedBlockModel, BakedElement, BakedFace, FaceDirection};
    use metavox_core::block::{BlockId, BlockState};
    use metavox_render::chunk::{snapshot_neighborhood, ChunkColumn, ChunkSection};
    use metavox_render::mesh::Vertex;
    use std::collections::HashSet;

    /// Every submitted section must come back exactly once, with its version
    /// intact and geometry identical to a direct full-world compile.
    #[test]
    fn pool_compiles_all_sections_exactly_once() {
        // 2×2 columns × 2 sections: stone below y=20, air above.
        let mut columns = Vec::new();
        for cz in 0..2i32 {
            for cx in 0..2i32 {
                let mut sections = Vec::new();
                for sy in 0..2i32 {
                    let mut blocks = [BlockState::AIR; 4096];
                    for y in 0..16i32 {
                        if sy * 16 + y >= 20 {
                            continue;
                        }
                        for z in 0..16i32 {
                            for x in 0..16i32 {
                                blocks[(x + z * 16 + y * 256) as usize] =
                                    BlockState { block_id: BlockId(1), state_data: 0 };
                            }
                        }
                    }
                    sections.push(ChunkSection {
                        blocks,
                        origin: [cx * 16, sy * 16, cz * 16],
                        sky_light: metavox_core::light::DataLayer::new(0),
                        block_light: metavox_core::light::DataLayer::new(0),
                    });
                }
                columns.push(ChunkColumn::new(sections, cx, cz));
            }
        }
        let world = ChunkWorld::new(columns);

        let faces = [
            FaceDirection::Down,
            FaceDirection::Up,
            FaceDirection::North,
            FaceDirection::South,
            FaceDirection::West,
            FaceDirection::East,
        ]
        .into_iter()
        .map(|dir| BakedFace {
            direction: dir,
            texture: "minecraft:block/stone".to_string(),
            uv: [0.0, 0.0, 16.0, 16.0],
            cull_dir: Some(dir),
            rotation: 0,
            tintindex: None,
        })
        .collect();
        let model = BakedBlockModel {
            elements: vec![BakedElement {
                from: [0.0; 3],
                to: [16.0; 3],
                faces,
                rotation: None,
            }],
            has_tint: false,
        };
        let ref_models: Vec<Option<BakedBlockModel>> = vec![None, Some(model.clone())];
        let models = Arc::new(vec![None, Some(model)]);
        let mut atlas_map = HashMap::new();
        atlas_map.insert(
            "textures/block/stone.png".to_string(),
            AtlasRegion { u0: 0.0, v0: 0.0, u1: 1.0, v1: 1.0 },
        );
        let atlas = Arc::new(atlas_map.clone());

        let pool = MeshWorkerPool::new(3, models, atlas, 12345, Arc::new(vec![0u32; 65536]), Arc::new(vec![0u32; 65536]), None);
        pool.update_center((0, 0));

        let mut expected = HashSet::new();
        for sz in 0..2i32 {
            for sx in 0..2i32 {
                for sy in 0..2i32 {
                    let key = [sx, sy, sz];
                    expected.insert(key);
                    let section = world
                        .get_column(sx, sz)
                        .unwrap()
                        .sections()
                        .iter()
                        .find(|s| s.origin[1] == sy * 16)
                        .unwrap()
                        .clone();
                    pool.submit(MeshJob {
                        key,
                        version: 7,
                        snapshot: std::sync::Arc::new(snapshot_neighborhood(&world, sx, sy, sz)),
                        section,
                    });
                }
            }
        }

        let mut got = HashSet::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while got.len() < expected.len() {
            for r in pool.drain() {
                assert_eq!(r.version, 7);
                assert!(got.insert(r.key), "duplicate result for {:?}", r.key);
                // Geometry must match a direct compile against the full world.
                let section = world
                    .get_column(r.key[0], r.key[2])
                    .unwrap()
                    .sections()
                    .iter()
                    .find(|s| s.origin[1] == r.key[1] * 16)
                    .unwrap();
                let mut builder = ChunkMeshBuilder::new(&world, &ref_models, &atlas_map);
                let reference = compile_section_cpu(&mut builder, section);
                assert_eq!(
                    bytemuck::cast_slice::<Vertex, u8>(&reference.opaque.vertices),
                    bytemuck::cast_slice::<Vertex, u8>(&r.compiled.opaque.vertices),
                    "opaque vertices differ for {:?}",
                    r.key
                );
                assert_eq!(reference.opaque.indices, r.compiled.opaque.indices);
                assert_eq!(
                    bytemuck::cast_slice::<Vertex, u8>(&reference.translucent.vertices),
                    bytemuck::cast_slice::<Vertex, u8>(&r.compiled.translucent.vertices)
                );
                assert_eq!(reference.translucent.indices, r.compiled.translucent.indices);
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out with {}/{} results",
                got.len(),
                expected.len()
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(got, expected);
        pool.stop();
    }
}
