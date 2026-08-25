//! Section occlusion culling — a 1:1 port of Minecraft's `VisGraph` +
//! `VisibilitySet` (`net.minecraft.client.renderer.chunk`).
//!
//! Each 16×16×16 section is reduced to a 4096-bit occupancy grid. A flood fill
//! over the non-opaque cells discovers which of the six cube faces can see each
//! other through the section's air space; the section-graph BFS (in the app) then
//! uses that result to avoid traversing into sections hidden behind solid terrain.

/// Direction ordinals — must match `net.minecraft.core.Direction` declaration
/// order, since they are used as bit positions throughout.
pub const DOWN: usize = 0;
pub const UP: usize = 1;
pub const NORTH: usize = 2;
pub const SOUTH: usize = 3;
pub const WEST: usize = 4;
pub const EAST: usize = 5;
pub const NUM_DIRECTIONS: usize = 6;

/// Opposite direction ordinal (DOWN↔UP, NORTH↔SOUTH, WEST↔EAST).
#[inline]
pub fn opposite(d: usize) -> usize {
    d ^ 1
}

/// Unit step `(dx, dy, dz)` for a direction ordinal.
#[inline]
pub fn step(d: usize) -> [i32; 3] {
    match d {
        DOWN => [0, -1, 0],
        UP => [0, 1, 0],
        NORTH => [0, 0, -1],
        SOUTH => [0, 0, 1],
        WEST => [-1, 0, 0],
        EAST => [1, 0, 0],
        _ => unreachable!(),
    }
}

/// Face-to-face visibility through a section: a symmetric 6×6 matrix packed
/// into the low 36 bits of a `u64` (bit `a + b*6`).
#[derive(Clone, Copy, Default)]
pub struct VisibilitySet {
    data: u64,
}

impl VisibilitySet {
    pub fn new() -> Self {
        Self { data: 0 }
    }

    /// Mark every face pair as mutually visible (`true`) or none (`false`).
    pub fn set_all(&mut self, v: bool) {
        self.data = if v { (1u64 << 36) - 1 } else { 0 };
    }

    fn set_pair(&mut self, a: usize, b: usize) {
        self.data |= 1 << (a + b * NUM_DIRECTIONS);
        self.data |= 1 << (b + a * NUM_DIRECTIONS);
    }

    /// Record one connected air region, described by the bitmask of cube faces it
    /// touches: every pair of those faces can see each other.
    pub fn add_region(&mut self, faces: u8) {
        for a in 0..NUM_DIRECTIONS {
            if faces & (1 << a) == 0 {
                continue;
            }
            for b in 0..NUM_DIRECTIONS {
                if faces & (1 << b) != 0 {
                    self.set_pair(a, b);
                }
            }
        }
    }

    /// True if face `a` can see face `b` through this section's air space.
    pub fn visibility_between(&self, a: usize, b: usize) -> bool {
        self.data & (1 << (a + b * NUM_DIRECTIONS)) != 0
    }
}

const SIZE: usize = 4096;
const DX: usize = 1;
const DZ: usize = 16;
const DY: usize = 256;

/// Per-section occupancy grid + flood-fill solver. Mirrors `VisGraph`: the same
/// bitset is reused as the "visited" mark during the flood fill, so each
/// connected air region is filled exactly once.
pub struct VisGraph {
    /// One bit per cell; set = opaque OR already visited by a flood fill.
    bits: [u64; SIZE / 64],
    /// Count of non-opaque cells (starts at 4096, decremented per opaque block).
    empty: i32,
}

impl VisGraph {
    pub fn new() -> Self {
        Self {
            bits: [0; SIZE / 64],
            empty: SIZE as i32,
        }
    }

    #[inline]
    fn index(x: usize, y: usize, z: usize) -> usize {
        x | (z << 4) | (y << 8)
    }

    #[inline]
    fn get(&self, i: usize) -> bool {
        self.bits[i >> 6] & (1 << (i & 63)) != 0
    }

    #[inline]
    fn set(&mut self, i: usize) {
        self.bits[i >> 6] |= 1 << (i & 63);
    }

    /// Mark the cell at local `(x, y, z)` as opaque (an occluder).
    pub fn set_opaque(&mut self, x: usize, y: usize, z: usize) {
        self.set(Self::index(x, y, z));
        self.empty -= 1;
    }

    /// Solve face-to-face visibility. Destructive (consumes the grid).
    pub fn resolve(mut self) -> VisibilitySet {
        let mut vs = VisibilitySet::new();
        let opaque = SIZE as i32 - self.empty;
        if opaque < 256 {
            // Sparse section: treat as fully open.
            vs.set_all(true);
            return vs;
        }
        if self.empty == 0 {
            // Fully solid: nothing sees through.
            vs.set_all(false);
            return vs;
        }
        for i in 0..SIZE {
            if is_boundary(i) && !self.get(i) {
                let faces = self.flood_fill(i);
                vs.add_region(faces);
            }
        }
        vs
    }

    /// BFS over non-opaque cells from `start`, returning the bitmask of cube faces
    /// the connected region touches. Marks visited cells in the shared bitset.
    fn flood_fill(&mut self, start: usize) -> u8 {
        let mut edges = 0u8;
        let mut queue = Vec::with_capacity(256);
        queue.push(start);
        self.set(start);
        let mut head = 0;
        while head < queue.len() {
            let j = queue[head];
            head += 1;
            edges |= cell_faces(j);
            for d in 0..NUM_DIRECTIONS {
                if let Some(n) = neighbor(j, d) {
                    if !self.get(n) {
                        self.set(n);
                        queue.push(n);
                    }
                }
            }
        }
        edges
    }
}

/// True if a cell index lies on any face of the 16×16×16 cube.
fn is_boundary(i: usize) -> bool {
    let x = i & 15;
    let z = (i >> 4) & 15;
    let y = (i >> 8) & 15;
    x == 0 || x == 15 || y == 0 || y == 15 || z == 0 || z == 15
}

/// Bitmask of cube faces a cell touches (only meaningful for boundary cells).
fn cell_faces(i: usize) -> u8 {
    let mut e = 0u8;
    let x = i & 15;
    if x == 0 {
        e |= 1 << WEST;
    } else if x == 15 {
        e |= 1 << EAST;
    }
    let y = (i >> 8) & 15;
    if y == 0 {
        e |= 1 << DOWN;
    } else if y == 15 {
        e |= 1 << UP;
    }
    let z = (i >> 4) & 15;
    if z == 0 {
        e |= 1 << NORTH;
    } else if z == 15 {
        e |= 1 << SOUTH;
    }
    e
}

/// Bounded 6-neighbour step within the section; `None` at the boundary.
fn neighbor(i: usize, d: usize) -> Option<usize> {
    let x = i & 15;
    let z = (i >> 4) & 15;
    let y = (i >> 8) & 15;
    match d {
        DOWN => (y != 0).then(|| i - DY),
        UP => (y != 15).then(|| i + DY),
        NORTH => (z != 0).then(|| i - DZ),
        SOUTH => (z != 15).then(|| i + DZ),
        WEST => (x != 0).then(|| i - DX),
        EAST => (x != 15).then(|| i + DX),
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_section_is_fully_visible() {
        let vs = VisGraph::new().resolve();
        for a in 0..NUM_DIRECTIONS {
            for b in 0..NUM_DIRECTIONS {
                assert!(vs.visibility_between(a, b));
            }
        }
    }

    #[test]
    fn solid_section_is_fully_hidden() {
        let mut g = VisGraph::new();
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    g.set_opaque(x, y, z);
                }
            }
        }
        let vs = g.resolve();
        for a in 0..NUM_DIRECTIONS {
            for b in 0..NUM_DIRECTIONS {
                assert!(!vs.visibility_between(a, b));
            }
        }
    }

    #[test]
    fn horizontal_wall_blocks_top_bottom_visibility() {
        // A solid slab across y=8 splits the section: the top and bottom air
        // halves are disconnected, so DOWN cannot see UP.
        let mut g = VisGraph::new();
        for z in 0..16 {
            for x in 0..16 {
                g.set_opaque(x, 8, z);
            }
        }
        let vs = g.resolve();
        assert!(!vs.visibility_between(DOWN, UP));
        assert!(!vs.visibility_between(UP, DOWN));
        // Faces within the same half still see each other.
        assert!(vs.visibility_between(NORTH, SOUTH));
        assert!(vs.visibility_between(WEST, EAST));
    }

    #[test]
    fn vertical_wall_blocks_east_west_visibility() {
        let mut g = VisGraph::new();
        for y in 0..16 {
            for z in 0..16 {
                g.set_opaque(8, y, z);
            }
        }
        let vs = g.resolve();
        assert!(!vs.visibility_between(WEST, EAST));
        assert!(vs.visibility_between(DOWN, UP));
    }

    #[test]
    fn opposite_helpers() {
        assert_eq!(opposite(DOWN), UP);
        assert_eq!(opposite(UP), DOWN);
        assert_eq!(opposite(NORTH), SOUTH);
        assert_eq!(opposite(WEST), EAST);
    }
}
