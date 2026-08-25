//! Section-graph occlusion traversal — a port of Minecraft's
//! `SectionOcclusionGraph.runUpdates` BFS (`net.minecraft.client.renderer`).
//!
//! Starting from the camera's section, a breadth-first search walks the loaded
//! section graph. It only crosses from one section into a neighbour when the
//! current section's `VisibilitySet` says the entry face can see the exit face,
//! so sections hidden behind solid terrain are never marked visible and are
//! skipped at draw time.
//!
//! Like MC, the BFS is **incremental**: `update` processes a bounded number of
//! nodes per call and resumes on later calls, so a full traversal of a 15k-
//! section world spreads ~30 ms of work across several frames instead of
//! stalling one. The queue/node state persists between calls and is re-seeded
//! when the camera crosses a section boundary or the section set changes.

use std::collections::VecDeque;

use crate::fast_hash::{FastMap, FastSet};
use metavox_render::chunk::SectionMesh;
use metavox_render::occlusion::{opposite, step, NUM_DIRECTIONS};

/// A BFS queue element: a section plus the faces we entered it from (`source`)
/// and the faces already used to leave ancestors (`dirs`, inherited down the
/// tree to forbid backtracking). Mirrors `SectionOcclusionGraph.Node`.
#[derive(Clone)]
struct Node {
    sec: [i32; 3],
    source: u8,
    dirs: u8,
}

impl Node {
    fn has_dir(&self, d: usize) -> bool {
        self.dirs & (1 << d) != 0
    }

    fn set_dir(&mut self, d: usize) {
        self.dirs |= 1 << d;
    }

    fn has_source(&self, d: usize) -> bool {
        self.source & (1 << d) != 0
    }

    fn has_source_dirs(&self) -> bool {
        self.source != 0
    }

    fn add_source(&mut self, d: usize) {
        self.source |= 1 << d;
    }
}

/// Nodes processed per `update` call — a full 15k-section traversal spreads
/// over ~25 frames at this budget (~2-4 ms/frame, bounded per-frame cost).
const NODE_BUDGET: usize = 600;

/// Caches the set of visible sections, maintained incrementally like MC's
/// `SectionOcclusionGraph.runUpdates` (a bounded number of nodes per call).
pub struct SectionOcclusionGraph {
    nodes_processed: u64,
    /// Current visible set, used by the draw loop. It is only ever *replaced*
    /// (atomically) when a traversal completes — never cleared mid-traversal,
    /// so the camera's view stays stable while a new traversal runs instead of
    /// distant sections flickering in and out.
    visible: FastSet<[i32; 3]>,
    /// Visible set being built by the in-progress traversal.
    pending_visible: FastSet<[i32; 3]>,
    cam_section: Option<[i32; 3]>,
    dirty: bool,
    /// Pending BFS work (persists across `update` calls).
    queue: VecDeque<Node>,
    node_map: FastMap<[i32; 3], Node>,
    seeded: bool,
}

impl SectionOcclusionGraph {
    pub fn new() -> Self {
        Self {
            nodes_processed: 0,
            visible: FastSet::default(),
            pending_visible: FastSet::default(),
            cam_section: None,
            dirty: true,
            queue: VecDeque::new(),
            node_map: FastMap::default(),
            seeded: false,
        }
    }

    /// Force a re-traversal on the next `update` (call after sections are
    /// added, removed, or re-meshed).
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Advance the traversal: re-seed when the camera moved or the section set
    /// changed, then process up to `NODE_BUDGET` nodes. The camera crossing a
    /// section boundary always restarts immediately; map changes restart with
    /// the budget (new sections appear over the next few frames, like MC).
    pub fn update(
        &mut self,
        sections: &crate::fast_hash::FastMap<[i32; 3], SectionMesh>,
        cam_section: [i32; 3],
        smart_cull: bool,
    ) {
        let camera_moved = self.cam_section != Some(cam_section);
        let t0 = std::time::Instant::now();
        let mut seeded = false;
        if camera_moved || !self.seeded {
            // Camera crossed a section boundary (or first run): restart the
            // traversal from the new section.
            self.seed(sections, cam_section);
            self.cam_section = Some(cam_section);
            self.seeded = true;
            seeded = true;
        } else if self.dirty && self.queue.is_empty() {
            // The traversal finished but the section set changed (new sections
            // streamed in): restart so they are picked up.
            self.seed(sections, cam_section);
            seeded = true;
        }
        self.dirty = false;
        let t1 = std::time::Instant::now();
        let q0 = self.queue.len();
        let nodes0 = self.nodes_processed;
        // Right after a re-seed, spend more budget so the new traversal
        // completes in ~8 frames instead of ~25: this is when the previous
        // visible set is most stale (camera just moved), so finishing fast
        // shortens the window where newly-exposed distant sections wait to
        // appear. Camera crossings are rare (every few seconds), so the extra
        // ~5-10 ms/frame for a few frames is invisible.
        let budget = if seeded { NODE_BUDGET * 3 } else { NODE_BUDGET };
        self.process_budget(sections, smart_cull, budget);
        let t2 = std::time::Instant::now();
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() && (t2 - t0).as_millis() > 5 {
            eprintln!(
                "[OCC] total={:.1}ms seed={:.1}ms budget={:.1}ms q_before={} cam_moved={} seeded={} nodes={}",
                (t2 - t0).as_secs_f64() * 1000.0,
                (t1 - t0).as_secs_f64() * 1000.0,
                (t2 - t1).as_secs_f64() * 1000.0,
                q0,
                camera_moved,
                seeded,
                self.nodes_processed - nodes0
            );
        }
    }

    /// True if the section at `sec` was reached by the traversal.
    pub fn is_visible(&self, sec: &[i32; 3]) -> bool {
        self.visible.contains(sec)
    }

    /// The sections reached by the traversal (the draw loop iterates this set).
    pub fn visible_keys(&self) -> impl Iterator<Item = &[i32; 3]> {
        self.visible.iter()
    }

    /// Reset the BFS and seed from the camera section. When the camera's own
    /// section has no mesh yet (pop-in), seed the 5×5×5 neighborhood around it
    /// instead of every loaded section — seeding all 15k sections on a camera
    /// crossing costs tens of ms, while the neighborhood is always enough to
    /// keep nearby terrain visible and the BFS explores outward from there.
    fn seed(&mut self, sections: &crate::fast_hash::FastMap<[i32; 3], SectionMesh>, cam_section: [i32; 3]) {
        // Keep `visible` stable while the new traversal builds `pending_visible`.
        self.pending_visible.clear();
        self.queue.clear();
        self.node_map.clear();
        if sections.contains_key(&cam_section) {
            let n = Node {
                sec: cam_section,
                source: 0,
                dirs: 0,
            };
            self.node_map.insert(cam_section, n.clone());
            self.queue.push_back(n);
            return;
        }
        // Camera section not meshed yet: seed the 5×5×5 neighborhood so nearby
        // terrain is never wrongly hidden (no occlusion benefit, but correct).
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    let sec = [
                        cam_section[0] + dx,
                        cam_section[1] + dy,
                        cam_section[2] + dz,
                    ];
                    if sections.contains_key(&sec) {
                        let n = Node {
                            sec,
                            source: 0,
                            dirs: 0,
                        };
                        self.node_map.insert(sec, n.clone());
                        self.queue.push_back(n);
                    }
                }
            }
        }
    }

    /// Process up to `budget` queued nodes (the BFS body).
    fn process_budget(
        &mut self,
        sections: &crate::fast_hash::FastMap<[i32; 3], SectionMesh>,
        smart_cull: bool,
        budget: usize,
    ) {
        let mut processed = 0usize;
        for _ in 0..budget {
            let Some(node) = self.queue.pop_front() else {
                break; // queue drained
            };
            processed += 1;
            self.nodes_processed += 1;
            // Empty sections (all-air placeholders) are traversed for
            // connectivity but carry no geometry — the draw loop only sees
            // sections with meshes.
            let cur_mesh = sections.get(&node.sec);
            if cur_mesh.map_or(false, |sm| !sm.is_empty()) {
                // Progressive add: newly reached sections appear immediately
                // (terrain shows up during the initial load and after a camera
                // move without waiting for the full traversal), so the view is
                // never blank mid-traversal. Additions are monotonic — nothing
                // is *removed* until the atomic swap below, so there is no
                // flicker.
                self.pending_visible.insert(node.sec);
            }

            for d in 0..NUM_DIRECTIONS {
                let s = step(d);
                let nb = [node.sec[0] + s[0], node.sec[1] + s[1], node.sec[2] + s[2]];
                if !sections.contains_key(&nb) {
                    continue;
                }
                // Don't backtrack the way we came.
                if smart_cull && node.has_dir(opposite(d)) {
                    continue;
                }
                // Occlusion test: from a face we entered through, can we see the
                // face we're exiting through within the current section?
                if smart_cull && node.has_source_dirs() {
                    // Sections with no mesh are empty (all-air, MC `hasOnlyAir`):
                    // they never occlude — air passes every face pair, matching
                    // `VisGraph.resolve` on a sparse grid.
                    let mut can_pass = cur_mesh.is_none();
                    if let Some(mesh) = cur_mesh {
                        // Only test the faces we actually entered through
                        // (usually 1-2, not all 6).
                        let mut src = node.source;
                        while src != 0 {
                            let i1 = src.trailing_zeros() as usize;
                            src &= src - 1;
                            if mesh.faces_can_see_eachother(opposite(i1), d) {
                                can_pass = true;
                                break;
                            }
                        }
                    }
                    if !can_pass {
                        continue;
                    }
                }

                match self.node_map.get_mut(&nb) {
                    Some(existing) => existing.add_source(d),
                    None => {
                        let mut nn = Node {
                            sec: nb,
                            source: 0,
                            dirs: node.dirs,
                        };
                        nn.add_source(d);
                        nn.set_dir(d);
                        self.node_map.insert(nb, nn.clone());
                        self.queue.push_back(nn);
                    }
                }
            }
        }
        // Traversal complete iff the queue is empty now. `pop_front` returning
        // None is the common drain path, but the queue can also drain *exactly*
        // at the budget limit (loop ends on the `for` bound with nothing left)
        // — check the queue directly so that case swaps too.
        let completed = self.queue.is_empty();
        // Only swap when this call actually processed nodes: if the queue was
        // already empty (traversal completed on a previous frame and nothing
        // changed since), `completed` fires with a stale/empty pending set —
        // swapping then would blank the whole world for a frame. "Nothing to
        // do" must leave the current visible set untouched.
        if completed && processed > 0 {
            std::mem::swap(&mut self.visible, &mut self.pending_visible);
            self.pending_visible.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ph(sec: [i32; 3]) -> ([i32; 3], SectionMesh) {
        (
            sec,
            SectionMesh::empty_placeholder([
                sec[0] as f32 * 16.0,
                sec[1] as f32 * 16.0,
                sec[2] as f32 * 16.0,
                16.0,
                16.0,
                16.0,
            ]),
        )
    }

    fn map(secs: &[[i32; 3]]) -> FastMap<[i32; 3], SectionMesh> {
        let mut m = FastMap::default();
        for s in secs {
            let (k, v) = ph(*s);
            m.insert(k, v);
        }
        m
    }

    /// Regression: once a traversal has completed, idle frames (nothing
    /// changed, queue empty) must NOT swap an empty set in and blank the view.
    #[test]
    fn idle_after_completion_keeps_visible() {
        let sections = map(&[[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]]);
        let mut g = SectionOcclusionGraph::new();
        for _ in 0..4 {
            g.update(&sections, [0, 0, 0], true);
        }
        // Simulate a completed traversal that produced a non-empty set.
        g.visible.insert([1, 1, 1]);
        g.pending_visible.insert([1, 1, 1]);
        // Idle frame: queue empty, nothing dirty → visible must survive.
        g.update(&sections, [0, 0, 0], true);
        assert!(g.is_visible(&[1, 1, 1]), "idle update must keep the visible set");
        // ...and keep surviving across many idle frames.
        for _ in 0..60 {
            g.update(&sections, [0, 0, 0], true);
        }
        assert!(g.is_visible(&[1, 1, 1]));
    }

    /// Camera crossing a section boundary must not clear the old visible set
    /// mid-traversal (that was the flicker: distant sections blinked out while
    /// the incremental BFS rebuilt). The old set is replaced only atomically
    /// once the new traversal completes.
    #[test]
    fn camera_move_keeps_old_visible_until_completion() {
        // Big enough grid (40*40*3 = 4800 sections) that a fresh traversal
        // spans many budget calls, so the first camera-move frame is
        // genuinely mid-traversal.
        let mut secs: Vec<[i32; 3]> = Vec::new();
        for x in 0..40 {
            for z in 0..40 {
                for y in 0..3 {
                    secs.push([x, y, z]);
                }
            }
        }
        let sections = map(&secs);
        let mut g = SectionOcclusionGraph::new();
        for _ in 0..4 {
            g.update(&sections, [0, 0, 0], true);
        }
        g.visible.insert([9, 9, 9]);
        // Camera crosses into [20,0,20]: seed runs but must keep the old set
        // while the (multi-frame) new traversal is still building.
        g.update(&sections, [20, 0, 20], true);
        assert!(
            g.is_visible(&[9, 9, 9]),
            "camera move must not clear the old set mid-traversal"
        );
        // Once the new traversal completes, the old set is replaced.
        let mut done = false;
        for _ in 0..40 {
            g.update(&sections, [20, 0, 20], true);
            if !g.is_visible(&[9, 9, 9]) {
                done = true;
                break;
            }
        }
        assert!(done, "completed traversal replaces the old set");
        // And stays replaced on idle frames afterwards.
        g.update(&sections, [20, 0, 20], true);
        assert!(!g.is_visible(&[9, 9, 9]), "idle update keeps the new set");
    }
}
