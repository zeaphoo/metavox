//! Minecraft-style box entity models.
//!
//! Mirrors `net.minecraft.client.model.geom.ModelPart` (cube vertex/UV baking),
//! the `CubeListBuilder`/`PartDefinition`/`LayerDefinition` builder pipeline, and
//! the per-model `createBodyLayer()` definitions. Vertex positions are baked in
//! part-local space; the part hierarchy is traversed at render time with animated
//! rotations, exactly like `ModelPart.render()` walks the `PoseStack`.

use std::collections::HashMap;

use glam::{Mat4, Vec3};

use crate::mesh::Vertex;

/// Model units per block (MC divides vertex positions by 16).
const SCALE: f32 = 16.0;

// ── Definition side (mirrors MC builders) ────────────────────────────────

/// A single box — mirrors `CubeDefinition`.
#[derive(Clone, Copy)]
pub struct CubeDef {
    pub u: i32,
    pub v: i32,
    pub origin: [f32; 3],
    pub size: [f32; 3],
    /// `CubeDeformation` grow amounts.
    pub grow: [f32; 3],
    pub mirror: bool,
}

impl CubeDef {
    pub fn new(u: i32, v: i32, origin: [f32; 3], size: [f32; 3]) -> Self {
        Self { u, v, origin, size, grow: [0.0; 3], mirror: false }
    }

    pub fn mirror(mut self, mirror: bool) -> Self {
        self.mirror = mirror;
        self
    }

    pub fn grow(mut self, g: f32) -> Self {
        self.grow = [g, g, g];
        self
    }
}

/// A named bone with cubes and children — mirrors `PartDefinition`.
pub struct PartDef {
    pub name: &'static str,
    /// `PartPose` offset (pivot), in model units.
    pub offset: [f32; 3],
    /// `PartPose` rotation (radians).
    pub rot: [f32; 3],
    pub cubes: Vec<CubeDef>,
    pub children: Vec<PartDef>,
}

impl PartDef {
    pub fn root() -> Self {
        Self { name: "root", offset: [0.0; 3], rot: [0.0; 3], cubes: Vec::new(), children: Vec::new() }
    }

    pub fn child(name: &'static str, offset: [f32; 3], rot: [f32; 3], cubes: Vec<CubeDef>) -> Self {
        Self { name, offset, rot, cubes, children: Vec::new() }
    }
}

/// A full model definition — mirrors `LayerDefinition` (mesh + texture size).
pub struct ModelDef {
    pub root: PartDef,
    pub tex_w: u32,
    pub tex_h: u32,
}

// ── Baked side ───────────────────────────────────────────────────────────

/// A baked quad — 4 part-local vertices (block units) with 0..1 UVs.
#[derive(Clone, Copy)]
pub struct BakedQuad {
    pub positions: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub normal: [f32; 3],
}

/// A baked part — mirrors a runtime `ModelPart`.
pub struct BakedPart {
    pub name: &'static str,
    pub offset: [f32; 3],
    pub base_rot: [f32; 3],
    pub quads: Vec<BakedQuad>,
    pub children: Vec<BakedPart>,
}

/// A baked model ready for rendering.
pub struct BakedModel {
    pub root: BakedPart,
}

/// Bake a single cube exactly like `ModelPart.Cube` + `Polygon`.
fn bake_cube(c: &CubeDef, tex_w: u32, tex_h: u32) -> Vec<BakedQuad> {
    let [ox, oy, oz] = c.origin;
    let [sx, sy, sz] = c.size;
    let [gx, gy, gz] = c.grow;

    let mut x0 = ox - gx;
    let mut x1 = ox + sx + gx;
    let y0 = oy - gy;
    let y1 = oy + sy + gy;
    let z0 = oz - gz;
    let z1 = oz + sz + gz;
    if c.mirror {
        std::mem::swap(&mut x0, &mut x1);
    }

    // 8 corners in model units (matching ModelPart.Cube vertex order).
    let corners = [
        [x0, y0, z0], // 0
        [x1, y0, z0], // 1
        [x1, y1, z0], // 2
        [x0, y1, z0], // 3
        [x0, y0, z1], // 4
        [x1, y0, z1], // 5
        [x1, y1, z1], // 6
        [x0, y1, z1], // 7
    ];

    let u = c.u as f32;
    let v = c.v as f32;
    let w = sx;
    let h = sy;
    let d = sz;
    let tw = tex_w as f32;
    let th = tex_h as f32;

    // (corner indices, u0, v0, u1, v1, normal) — face order matches ModelPart.Cube.
    let faces: [([usize; 4], f32, f32, f32, f32, [f32; 3]); 6] = [
        ([5, 4, 0, 1], u + d, v, u + d + w, v + d, [0.0, -1.0, 0.0]),          // DOWN
        ([2, 3, 7, 6], u + d + w, v + d, u + d + 2.0 * w, v, [0.0, 1.0, 0.0]), // UP
        ([0, 4, 7, 3], u, v + d, u + d, v + d + h, [-1.0, 0.0, 0.0]),          // WEST
        ([1, 0, 3, 2], u + d, v + d, u + d + w, v + d + h, [0.0, 0.0, -1.0]),  // NORTH
        ([5, 1, 2, 6], u + d + w, v + d, u + 2.0 * d + w, v + d + h, [1.0, 0.0, 0.0]), // EAST
        ([4, 5, 6, 7], u + 2.0 * d + w, v + d, u + 2.0 * d + 2.0 * w, v + d + h, [0.0, 0.0, 1.0]), // SOUTH
    ];

    let mut quads = Vec::with_capacity(6);
    for (idx, fu0, fv0, fu1, fv1, mut normal) in faces {
        // UV remap per the Polygon constructor.
        let mut uvs = [
            [fu1 / tw, fv0 / th],
            [fu0 / tw, fv0 / th],
            [fu0 / tw, fv1 / th],
            [fu1 / tw, fv1 / th],
        ];
        let mut positions = [corners[idx[0]], corners[idx[1]], corners[idx[2]], corners[idx[3]]];
        if c.mirror {
            // mirrorFacing flips X-axis normals; vertex order is reversed.
            if normal[0] != 0.0 {
                normal[0] = -normal[0];
            }
            positions.reverse();
            uvs.reverse();
        }
        let positions = [
            [positions[0][0] / SCALE, positions[0][1] / SCALE, positions[0][2] / SCALE],
            [positions[1][0] / SCALE, positions[1][1] / SCALE, positions[1][2] / SCALE],
            [positions[2][0] / SCALE, positions[2][1] / SCALE, positions[2][2] / SCALE],
            [positions[3][0] / SCALE, positions[3][1] / SCALE, positions[3][2] / SCALE],
        ];
        quads.push(BakedQuad { positions, uvs, normal });
    }
    quads
}

fn bake_part(def: &PartDef, tex_w: u32, tex_h: u32) -> BakedPart {
    let quads = def.cubes.iter().flat_map(|c| bake_cube(c, tex_w, tex_h)).collect();
    let children = def.children.iter().map(|c| bake_part(c, tex_w, tex_h)).collect();
    BakedPart { name: def.name, offset: def.offset, base_rot: def.rot, quads, children }
}

impl ModelDef {
    /// Bake into a renderable model — mirrors `LayerDefinition.bakeRoot()`.
    pub fn bake(&self) -> BakedModel {
        BakedModel { root: bake_part(&self.root, self.tex_w, self.tex_h) }
    }
}

// ── Animation ────────────────────────────────────────────────────────────

/// Per-part pose offset applied on top of the baked base pose.
#[derive(Clone, Copy, Default)]
pub struct PartPose {
    /// Added to the base rotation (radians, x/y/z).
    pub rot: [f32; 3],
    /// Added to the base offset (model units, x/y/z).
    pub pos: [f32; 3],
}

/// Animation inputs for a single entity — mirrors the fields of
/// `LivingEntityRenderState` consumed by `setupAnim`.
#[derive(Clone, Copy, Default)]
pub struct AnimState {
    pub walk_pos: f32,
    pub walk_speed: f32,
    pub attack_time: f32,
    pub head_yaw_deg: f32,
    pub head_pitch_deg: f32,
    /// Chicken wing flap phase / speed (mirrors `ChickenRenderState.flap/flapSpeed`).
    pub flap: f32,
    pub flap_speed: f32,
    /// >0 means red overlay active (counts down from 10).
    pub hurt_time: f32,
    /// 0..20 death progress (drives fall-over rotation).
    pub death_time: f32,
    /// Total age in ticks (for idle arm bob).
    pub age_ticks: f32,
    pub crouching: bool,
    /// 0..1 swim blend.
    pub swim_amount: f32,
}

const DEG2RAD: f32 = std::f32::consts::PI / 180.0;

/// Compute per-part pose offsets for a model kind — mirrors each model's
/// `setupAnim`. Returns a map of part name → pose offset.
pub fn compute_pose(kind: ModelKind, anim: &AnimState) -> HashMap<&'static str, PartPose> {
    let mut p: HashMap<&'static str, PartPose> = HashMap::new();
    let wp = anim.walk_pos;
    let ws = anim.walk_speed;
    let pi = std::f32::consts::PI;

    // Head look (shared by most models).
    let head_pitch = anim.head_pitch_deg * DEG2RAD;
    let head_yaw = anim.head_yaw_deg * DEG2RAD;

    match kind {
        ModelKind::Humanoid => {
            // HumanoidModel.setupAnim walk cycle.
            let arm_amp = 2.0 * ws * 0.5;
            let mut ra = PartPose { rot: [(wp * 0.6662 + pi).cos() * arm_amp, 0.0, 0.0], pos: [0.0; 3] };
            let mut la = PartPose { rot: [(wp * 0.6662).cos() * arm_amp, 0.0, 0.0], pos: [0.0; 3] };
            let mut rl = PartPose { rot: [(wp * 0.6662).cos() * 1.4 * ws, 0.005, 0.005], pos: [0.0; 3] };
            let mut ll = PartPose { rot: [(wp * 0.6662 + pi).cos() * 1.4 * ws, -0.005, -0.005], pos: [0.0; 3] };
            let mut head = PartPose { rot: [head_pitch, head_yaw, 0.0], pos: [0.0; 3] };
            let mut body = PartPose::default();

            // Idle arm bob (AnimationUtils.bobModelPart).
            let age = anim.age_ticks;
            let bob_z = (age * 0.09).cos() * 0.05 + 0.05;
            let bob_x = (age * 0.067).sin() * 0.05;
            ra.rot[2] += bob_z;
            ra.rot[0] += bob_x;
            la.rot[2] -= bob_z;
            la.rot[0] -= bob_x;

            // Attack animation (setupAttackAnimation — full MC formula).
            if anim.attack_time > 0.0 {
                let t = anim.attack_time;
                let body_yaw = (t.sqrt() * 2.0 * pi).sin() * 0.2;
                body.rot[1] = body_yaw;
                // Arm positions from body twist.
                ra.pos[2] = body_yaw.sin() * 5.0;
                ra.pos[0] = -(body_yaw.cos()) * 5.0;
                la.pos[2] = -(body_yaw.sin()) * 5.0;
                la.pos[0] = body_yaw.cos() * 5.0;
                ra.rot[1] += body_yaw;
                la.rot[1] += body_yaw;
                la.rot[0] += body_yaw;
                // WHACK swing (easeOutQuart).
                let eased = 1.0 - (1.0 - t).powi(4);
                let swing = (eased * pi).sin();
                let head_follow = (t * pi).sin() * -(head.rot[0] - 0.7) * 0.75;
                ra.rot[0] -= swing * 1.2 + head_follow;
                ra.rot[1] += body_yaw * 2.0;
                ra.rot[2] += (t * pi).sin() * -0.4;
            }

            // Crouch pose.
            if anim.crouching {
                body.rot[0] = 0.5;
                ra.rot[0] += 0.4;
                la.rot[0] += 0.4;
                rl.pos[2] += 4.0;
                ll.pos[2] += 4.0;
                head.pos[1] += 4.2;
                body.pos[1] += 3.2;
                ra.pos[1] += 3.2;
                la.pos[1] += 3.2;
            }

            // Swim arm rotation (simplified 3-phase).
            if anim.swim_amount > 0.0 {
                let s = anim.swim_amount;
                let swim_rot = (age * 0.2).sin() * 0.9 * s;
                ra.rot[0] += swim_rot;
                la.rot[0] += swim_rot;
                head.rot[0] += -0.7 * s;
            }

            p.insert("right_arm", ra);
            p.insert("left_arm", la);
            p.insert("right_leg", rl);
            p.insert("left_leg", ll);
            p.insert("head", head);
            p.insert("body", body);
        }
        ModelKind::Quadruped => {
            // QuadrupedModel.setupAnim.
            p.insert("right_hind_leg", PartPose { rot: [(wp * 0.6662).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("left_hind_leg", PartPose { rot: [(wp * 0.6662 + pi).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("right_front_leg", PartPose { rot: [(wp * 0.6662 + pi).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("left_front_leg", PartPose { rot: [(wp * 0.6662).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("head", PartPose { rot: [head_pitch, head_yaw, 0.0], pos: [0.0; 3] });
        }
        ModelKind::Creeper => {
            // CreeperModel.setupAnim — its constructor binds rightHindLeg to the
            // "left_hind_leg" part (and vice versa), so by part name the gait
            // phase is inverted relative to QuadrupedModel.
            p.insert("right_hind_leg", PartPose { rot: [(wp * 0.6662 + pi).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("left_hind_leg", PartPose { rot: [(wp * 0.6662).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("right_front_leg", PartPose { rot: [(wp * 0.6662).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("left_front_leg", PartPose { rot: [(wp * 0.6662 + pi).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("head", PartPose { rot: [head_pitch, head_yaw, 0.0], pos: [0.0; 3] });
        }
        ModelKind::Chicken => {
            p.insert("right_leg", PartPose { rot: [(wp * 0.6662).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("left_leg", PartPose { rot: [(wp * 0.6662 + pi).cos() * 1.4 * ws, 0.0, 0.0], pos: [0.0; 3] });
            p.insert("head", PartPose { rot: [head_pitch, head_yaw, 0.0], pos: [0.0; 3] });
            // Wing flap: f = (sin(flap) + 1) * flapSpeed.
            let f = (anim.flap.sin() + 1.0) * anim.flap_speed;
            p.insert("right_wing", PartPose { rot: [0.0, 0.0, f], pos: [0.0; 3] });
            p.insert("left_wing", PartPose { rot: [0.0, 0.0, -f], pos: [0.0; 3] });
        }
        ModelKind::Spider => {
            // SpiderModel.setupAnim — 8-leg wave.
            let f = wp * 0.6662;
            let f2 = -(f * 2.0).cos() * 0.4 * ws;
            let f3 = -(f * 2.0 + pi).cos() * 0.4 * ws;
            let f4 = -(f * 2.0 + std::f32::consts::FRAC_PI_2).cos() * 0.4 * ws;
            let f5 = -(f * 2.0 + 3.0 * std::f32::consts::FRAC_PI_2).cos() * 0.4 * ws;
            let f6 = (f).sin().abs() * 0.4 * ws;
            let f7 = (f + pi).sin().abs() * 0.4 * ws;
            let f8 = (f + std::f32::consts::FRAC_PI_2).sin().abs() * 0.4 * ws;
            let f9 = (f + 3.0 * std::f32::consts::FRAC_PI_2).sin().abs() * 0.4 * ws;
            p.insert("right_hind_leg", PartPose { rot: [0.0, f2, f6], pos: [0.0; 3] });
            p.insert("left_hind_leg", PartPose { rot: [0.0, -f2, -f6], pos: [0.0; 3] });
            p.insert("right_middle_hind_leg", PartPose { rot: [0.0, f3, f7], pos: [0.0; 3] });
            p.insert("left_middle_hind_leg", PartPose { rot: [0.0, -f3, -f7], pos: [0.0; 3] });
            p.insert("right_middle_front_leg", PartPose { rot: [0.0, f4, f8], pos: [0.0; 3] });
            p.insert("left_middle_front_leg", PartPose { rot: [0.0, -f4, -f8], pos: [0.0; 3] });
            p.insert("right_front_leg", PartPose { rot: [0.0, f5, f9], pos: [0.0; 3] });
            p.insert("left_front_leg", PartPose { rot: [0.0, -f5, -f9], pos: [0.0; 3] });
            p.insert("head", PartPose { rot: [head_pitch, head_yaw, 0.0], pos: [0.0; 3] });
        }
    }
    p
}

// ── Vertex collection ────────────────────────────────────────────────────

/// The kinds of models we support, keyed to their `setupAnim` behaviour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    Humanoid,
    Quadruped,
    Creeper,
    Chicken,
    Spider,
}

impl BakedModel {
    /// Traverse the part hierarchy (like `ModelPart.render`) and emit transformed
    /// vertices/indices. `entity_mat` is the model→world matrix; `atlas` is the
    /// (u0, v0, u1, v1) region of this model's texture within the entity atlas.
    pub fn collect(
        &self,
        poses: &HashMap<&'static str, PartPose>,
        entity_mat: &Mat4,
        atlas: (f32, f32, f32, f32),
        color: u32,
        lightmap: u32,
        out: &mut Vec<Vertex>,
        idx: &mut Vec<u32>,
    ) {
        collect_part(
            &self.root,
            &Mat4::IDENTITY,
            poses,
            entity_mat,
            atlas,
            color,
            lightmap,
            out,
            idx,
        );
    }

    /// Render-layer helper (MC `EyesLayer`, `EnergySwirlLayer`,
    /// `HumanoidArmorLayer`, `CrackinessLayer` re-submit a single model part
    /// with a different shader/texture): returns the world matrix of the
    /// part named `name` (its own pose applied — same matrix math as
    /// `collect_part`) and the axis-aligned box of that part's own cubes in
    /// part-local space (`center`, `half` extents, block units; children
    /// excluded). `None` when no part with that name exists.
    pub fn part_pose(
        &self,
        poses: &HashMap<&'static str, PartPose>,
        entity_mat: &Mat4,
        name: &str,
    ) -> Option<(Mat4, [f32; 3], [f32; 3])> {
        part_pose_rec(&self.root, &Mat4::IDENTITY, poses, entity_mat, name)
    }
}

/// Recursive search backing [`BakedModel::part_pose`].
fn part_pose_rec(
    part: &BakedPart,
    parent: &Mat4,
    poses: &HashMap<&'static str, PartPose>,
    entity_mat: &Mat4,
    name: &str,
) -> Option<(Mat4, [f32; 3], [f32; 3])> {
    let pose = poses.get(part.name);
    let rot = [
        part.base_rot[0] + pose.map(|p| p.rot[0]).unwrap_or(0.0),
        part.base_rot[1] + pose.map(|p| p.rot[1]).unwrap_or(0.0),
        part.base_rot[2] + pose.map(|p| p.rot[2]).unwrap_or(0.0),
    ];
    let off = [
        (part.offset[0] + pose.map(|p| p.pos[0]).unwrap_or(0.0)) / SCALE,
        (part.offset[1] + pose.map(|p| p.pos[1]).unwrap_or(0.0)) / SCALE,
        (part.offset[2] + pose.map(|p| p.pos[2]).unwrap_or(0.0)) / SCALE,
    ];
    let local = Mat4::from_translation(Vec3::from(off))
        * (Mat4::from_rotation_z(rot[2])
            * Mat4::from_rotation_y(rot[1])
            * Mat4::from_rotation_x(rot[0]));
    let model_mat = *parent * local;
    if part.name == name {
        // AABB of the part's own cubes in part-local space (block units).
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for q in &part.quads {
            for p in q.positions {
                min = min.min(Vec3::from(p));
                max = max.max(Vec3::from(p));
            }
        }
        if part.quads.is_empty() {
            return Some((*entity_mat * model_mat, [0.0; 3], [0.0; 3]));
        }
        return Some((
            *entity_mat * model_mat,
            [(min.x + max.x) * 0.5, (min.y + max.y) * 0.5, (min.z + max.z) * 0.5],
            [(max.x - min.x) * 0.5, (max.y - min.y) * 0.5, (max.z - min.z) * 0.5],
        ));
    }
    for child in &part.children {
        if let Some(found) = part_pose_rec(child, &model_mat, poses, entity_mat, name) {
            return Some(found);
        }
    }
    None
}

fn collect_part(
    part: &BakedPart,
    parent: &Mat4,
    poses: &HashMap<&'static str, PartPose>,
    entity_mat: &Mat4,
    atlas: (f32, f32, f32, f32),
    color: u32,
    lightmap: u32,
    out: &mut Vec<Vertex>,
    idx: &mut Vec<u32>,
) {
    let pose = poses.get(part.name);
    let rot = [
        part.base_rot[0] + pose.map(|p| p.rot[0]).unwrap_or(0.0),
        part.base_rot[1] + pose.map(|p| p.rot[1]).unwrap_or(0.0),
        part.base_rot[2] + pose.map(|p| p.rot[2]).unwrap_or(0.0),
    ];
    let off = [
        (part.offset[0] + pose.map(|p| p.pos[0]).unwrap_or(0.0)) / SCALE,
        (part.offset[1] + pose.map(|p| p.pos[1]).unwrap_or(0.0)) / SCALE,
        (part.offset[2] + pose.map(|p| p.pos[2]).unwrap_or(0.0)) / SCALE,
    ];

    // translateAndRotate: translate(offset/16) then rotationZYX(z, y, x).
    let local = Mat4::from_translation(Vec3::from(off))
        * (Mat4::from_rotation_z(rot[2])
            * Mat4::from_rotation_y(rot[1])
            * Mat4::from_rotation_x(rot[0]));
    let model_mat = *parent * local;
    let world_mat = *entity_mat * model_mat;

    let (au0, av0, au1, av1) = atlas;
    let base = out.len() as u32;
    for quad in &part.quads {
        let wn = world_mat.transform_vector3(Vec3::from(quad.normal)).normalize();
        let quad_color = shade(color, wn);
        for i in 0..4 {
            let p = world_mat.transform_point3(Vec3::from(quad.positions[i]));
            let uv = [
                au0 + quad.uvs[i][0] * (au1 - au0),
                av0 + quad.uvs[i][1] * (av1 - av0),
            ];
            out.push(Vertex { position: p.into(), texcoord: uv, color: quad_color, normal: 0, lightmap });
        }
    }
    let quads_added = part.quads.len() as u32;
    for q in 0..quads_added {
        let b = base + q * 4;
        idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }

    for child in &part.children {
        collect_part(child, &model_mat, poses, entity_mat, atlas, color, lightmap, out, idx);
    }
}

/// Build the model→world matrix mirroring `LivingEntityRenderer.submit`:
/// `T(pos) * S(scale) * RotY(180 - bodyRot) * S(-1,-1,1) * T(0, -1.501, 0)`.
pub fn entity_matrix(pos: [f32; 3], scale: f32, body_rot_deg: f32) -> Mat4 {
    let flip = Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0));
    Mat4::from_translation(Vec3::from(pos))
        * Mat4::from_scale(Vec3::splat(scale))
        * Mat4::from_rotation_y((180.0 - body_rot_deg) * DEG2RAD)
        * flip
}

/// Simple directional face shading — brightens faces toward a fixed sun direction.
fn shade(color: u32, world_normal: Vec3) -> u32 {
    let light = Vec3::new(0.3, 1.0, 0.2).normalize();
    let ndl = world_normal.dot(light).max(0.0);
    let brightness = 0.65 + 0.35 * ndl;
    let b = color.to_le_bytes();
    u32::from_le_bytes([
        (b[0] as f32 * brightness) as u8,
        (b[1] as f32 * brightness) as u8,
        (b[2] as f32 * brightness) as u8,
        b[3],
    ])
}
