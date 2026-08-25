//! Block model JSON parsing — maps to `assets/minecraft/models/block/*.json`.
//!
//! Handles model inheritance (parent resolution), element geometry,
//! texture variable substitution, and face UV/culling data.

use serde::Deserialize;
use std::collections::HashMap;

// ── JSON structures ────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub struct BlockModelJson {
    pub parent: Option<String>,
    #[serde(default)]
    pub textures: HashMap<String, String>,
    #[serde(default)]
    pub elements: Vec<ElementJson>,
    pub gui_light: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ElementJson {
    pub from: [f32; 3],
    pub to: [f32; 3],
    #[serde(default)]
    pub faces: HashMap<String, FaceJson>,
    pub rotation: Option<ElementRotationJson>,
    pub shade: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ElementRotationJson {
    pub origin: [f32; 3],
    pub axis: String,
    pub angle: f32,
    pub rescale: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FaceJson {
    #[serde(default = "default_uv")]
    pub uv: [f32; 4],
    pub texture: String,
    pub cullface: Option<String>,
    #[serde(default)]
    pub rotation: i32,
    #[serde(default)]
    pub tintindex: Option<i32>,
}

fn default_uv() -> [f32; 4] {
    [0.0, 0.0, 16.0, 16.0]
}

// ── Resolved (in-memory) model ─────────────────────────────────────────

/// A fully-resolved block model ready for baking into vertices.
#[derive(Debug, Clone)]
pub struct BakedBlockModel {
    pub elements: Vec<BakedElement>,
    /// Whether this model uses biome tinting (tintindex: 0 on any face).
    pub has_tint: bool,
}

impl BakedBlockModel {
    /// Apply blockstate-level rotation (MC's ModelRef x/y fields).
    /// x: rotation around X axis in 90° steps. y: rotation around Y axis in 90° steps.
    /// Coordinates are in 0-16 pixel space.
    pub fn rotated(&self, x: i32, y: i32) -> BakedBlockModel {
        if x == 0 && y == 0 {
            return self.clone();
        }
        let elements = self.elements.iter().map(|el| {
            let mut from = el.from;
            let mut to = el.to;
            let mut faces = el.faces.clone();

            // Apply X rotation (around X axis, affects Y and Z)
            let x_steps = ((x % 360) + 360) % 360 / 90;
            for _ in 0..x_steps {
                // 90° around X: y' = 16 - z, z' = y
                let (fy, fz) = (from[1], from[2]);
                let (ty, tz) = (to[1], to[2]);
                from[1] = 16.0 - tz;
                from[2] = fy;
                to[1] = 16.0 - fz;
                to[2] = ty;
                if from[1] > to[1] { std::mem::swap(&mut from[1], &mut to[1]); }
                if from[2] > to[2] { std::mem::swap(&mut from[2], &mut to[2]); }
                for face in &mut faces {
                    face.direction = match face.direction {
                        FaceDirection::Up => FaceDirection::South,
                        FaceDirection::South => FaceDirection::Down,
                        FaceDirection::Down => FaceDirection::North,
                        FaceDirection::North => FaceDirection::Up,
                        other => other,
                    };
                }
            }

            // Apply Y rotation (around Y axis, affects X and Z)
            let y_steps = ((y % 360) + 360) % 360 / 90;
            for _ in 0..y_steps {
                // 90° around Y: x' = 16 - z, z' = x
                let (fx, fz) = (from[0], from[2]);
                let (tx, tz) = (to[0], to[2]);
                from[0] = 16.0 - tz;
                from[2] = fx;
                to[0] = 16.0 - fz;
                to[2] = tx;
                if from[0] > to[0] { std::mem::swap(&mut from[0], &mut to[0]); }
                if from[2] > to[2] { std::mem::swap(&mut from[2], &mut to[2]); }
                for face in &mut faces {
                    face.direction = match face.direction {
                        FaceDirection::North => FaceDirection::East,
                        FaceDirection::East => FaceDirection::South,
                        FaceDirection::South => FaceDirection::West,
                        FaceDirection::West => FaceDirection::North,
                        other => other,
                    };
                }
            }

            BakedElement {
                from,
                to,
                faces,
                rotation: el.rotation,
            }
        }).collect();

        BakedBlockModel {
            elements,
            has_tint: self.has_tint,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BakedElement {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub faces: Vec<BakedFace>,
    /// Optional element rotation (e.g. 45° Y-rotation for cross plant models).
    pub rotation: Option<BakedRotation>,
}

/// Element rotation about an axis through an origin point.
#[derive(Debug, Clone, Copy)]
pub struct BakedRotation {
    pub origin: [f32; 3],
    /// 0 = X, 1 = Y, 2 = Z
    pub axis: u8,
    pub angle: f32,
    pub rescale: bool,
}

/// A single face of an element, with resolved texture name and UVs.
#[derive(Debug, Clone)]
pub struct BakedFace {
    pub direction: FaceDirection,
    /// Resolved texture path, e.g. "minecraft:block/stone"
    pub texture: String,
    pub uv: [f32; 4],
    pub cull_dir: Option<FaceDirection>,
    pub rotation: i32,
    pub tintindex: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceDirection {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl FaceDirection {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "down" => Some(Self::Down),
            "up" => Some(Self::Up),
            "north" => Some(Self::North),
            "south" => Some(Self::South),
            "west" => Some(Self::West),
            "east" => Some(Self::East),
            _ => None,
        }
    }
}

// ── Model resolver ─────────────────────────────────────────────────────

/// Resolves a block model from JSON, following the `parent` chain.
pub struct ModelResolver<'a> {
    asset_system: &'a crate::AssetSystem,
    /// Cache of already-resolved resolved models: path -> BakedBlockModel
    cache: HashMap<String, BakedBlockModel>,
}

impl<'a> ModelResolver<'a> {
    pub fn new(asset_system: &'a crate::AssetSystem) -> Self {
        Self {
            asset_system,
            cache: HashMap::new(),
        }
    }

    /// Resolve and bake a block model by its path (e.g. "models/block/stone.json").
    pub fn resolve(&mut self, model_path: &str) -> Result<&BakedBlockModel, anyhow::Error> {
        if self.cache.contains_key(model_path) {
            return Ok(&self.cache[model_path]);
        }

        let baked = self.bake_model(model_path)?;
        self.cache.insert(model_path.to_string(), baked);
        Ok(&self.cache[model_path])
    }

    fn bake_model(&mut self, model_path: &str) -> Result<BakedBlockModel, anyhow::Error> {
        let json: BlockModelJson = self.asset_system.read_json(model_path)?;

        // Resolve textures from parent chain
        let textures = self.resolve_textures(&json)?;

        // Collect elements from this model and all parents
        let elements = self.collect_elements(&json)?;

        // Substitute texture variables in faces
        let mut baked_elements = Vec::new();
        let mut has_tint = false;

        for elem in &elements {
            let mut baked_faces = Vec::new();
            for (face_name, face) in &elem.faces {
                let direction = FaceDirection::from_name(face_name)
                    .ok_or_else(|| anyhow::anyhow!("unknown face direction: {}", face_name))?;

                // Resolve #variable references in face texture
                let texture = Self::resolve_texture_ref(&face.texture, &textures)?;

                let cull_dir = face.cullface.as_ref().and_then(|c| FaceDirection::from_name(c));

                if face.tintindex.is_some() {
                    has_tint = true;
                }

                baked_faces.push(BakedFace {
                    direction,
                    texture,
                    uv: face.uv,
                    cull_dir,
                    rotation: face.rotation,
                    tintindex: face.tintindex,
                });
            }

            baked_elements.push(BakedElement {
                from: elem.from,
                to: elem.to,
                faces: baked_faces,
                rotation: elem.rotation.as_ref().map(|r| BakedRotation {
                    origin: r.origin,
                    axis: match r.axis.as_str() {
                        "x" => 0,
                        "z" => 2,
                        _ => 1,
                    },
                    angle: r.angle,
                    rescale: r.rescale.unwrap_or(false),
                }),
            });
        }

        Ok(BakedBlockModel {
            elements: baked_elements,
            has_tint,
        })
    }

    /// Walk the parent chain and merge all `textures` maps.
    fn resolve_textures(
        &self,
        json: &BlockModelJson,
    ) -> Result<HashMap<String, String>, anyhow::Error> {
        let mut resolved = HashMap::new();

        // First, collect parent textures (parent's textures are overridden by child)
        if let Some(parent_path) = &json.parent {
            let parent_json: BlockModelJson = self.load_json(parent_path)?;
            let parent_textures = self.resolve_textures(&parent_json)?;
            resolved.extend(parent_textures);
        }

        // Child textures override parent
        for (k, v) in &json.textures {
            resolved.insert(k.clone(), v.clone());
        }

        Ok(resolved)
    }

    /// Collect elements from this model and recursively from parents.
    fn collect_elements(
        &self,
        json: &BlockModelJson,
    ) -> Result<Vec<ElementJson>, anyhow::Error> {
        let mut all = Vec::new();

        // Parent elements come first
        if let Some(parent_path) = &json.parent {
            let parent_json: BlockModelJson = self.load_json(parent_path)?;
            all.extend(self.collect_elements(&parent_json)?);
        }

        // Child elements override / add to parent
        if !json.elements.is_empty() {
            all = json.elements.clone(); // Child replaces parent geometry entirely
        }

        Ok(all)
    }

    /// Load a JSON model, resolving relative paths.
    fn load_json(&self, path: &str) -> Result<BlockModelJson, anyhow::Error> {
        // Paths like "block/cube" need "models/block/cube.json"
        let full_path = if path.starts_with("minecraft:") {
            // "minecraft:block/stone" -> "models/block/stone.json"
            let rest = path.strip_prefix("minecraft:").unwrap();
            format!("models/{}.json", rest)
        } else if path.starts_with("block/") {
            format!("models/{}.json", path)
        } else {
            path.to_string()
        };

        self.asset_system.read_json(&full_path)
    }

    /// Resolve a `#variable` texture reference to a concrete path.
    /// Resolves recursively: `#down` → `#all` → `minecraft:block/stone`.
    fn resolve_texture_ref(
        ref_str: &str,
        textures: &HashMap<String, String>,
    ) -> Result<String, anyhow::Error> {
        let mut current = ref_str.to_string();
        // Guard against infinite loops
        for _ in 0..8 {
            if let Some(var) = current.strip_prefix('#') {
                current = textures
                    .get(var)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("unresolved texture variable: {}", ref_str))?;
            } else {
                return Ok(current);
            }
        }
        Err(anyhow::anyhow!("texture variable resolution exceeded max depth: {}", ref_str))
    }
}
