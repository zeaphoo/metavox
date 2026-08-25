//! Entity world — wraps the ECS and ties it to chunk-based entity storage.
//!
//! Entities are grouped by chunk for efficient spatial queries and streaming.
//! When chunks unload, their entities are removed. When chunks load, entities
//! in that area become active.

use std::collections::HashMap;

use metavox_entity::{Entity, Position, World};

/// Entity storage keyed by chunk coordinates.
pub struct EntityWorld {
    pub world: World,
    /// Which entities are in which chunk (chunk_x, chunk_z) → set of entities.
    chunk_map: HashMap<(i32, i32), Vec<Entity>>,
    /// Reverse map: entity → chunk.
    entity_chunk: HashMap<Entity, (i32, i32)>,
}

impl EntityWorld {
    pub fn new() -> Self {
        Self {
            world: World::new(),
            chunk_map: HashMap::new(),
            entity_chunk: HashMap::new(),
        }
    }

    /// Spawn an entity at a position, assigning it to a chunk.
    pub fn spawn_in_chunk(&mut self, pos: Position, components: impl metavox_entity::IntoComponents) -> Entity {
        let entity = self.world.spawn(components);
        self.world.insert(entity, pos);
        self.assign_chunk(entity);
        entity
    }

    /// Assign or reassign an entity to the chunk it's currently in.
    fn assign_chunk(&mut self, entity: Entity) {
        if let Some(pos) = self.world.get::<Position>(entity) {
            let chunk = pos.chunk_pos();
            // Remove from old chunk if present.
            if let Some(&old_chunk) = self.entity_chunk.get(&entity) {
                if old_chunk == chunk {
                    return; // already in correct chunk
                }
                if let Some(list) = self.chunk_map.get_mut(&old_chunk) {
                    list.retain(|&e| e != entity);
                }
            }
            self.entity_chunk.insert(entity, chunk);
            self.chunk_map.entry(chunk).or_default().push(entity);
        }
    }

    /// Update entity chunk assignments after positions change.
    pub fn update_chunk_assignments(&mut self) {
        let entities: Vec<Entity> = self
            .world
            .query::<Position>()
            .map(|(e, _)| e)
            .collect();
        for entity in entities {
            self.assign_chunk(entity);
        }
    }

    /// Remove all entities in chunks outside the given range.
    pub fn unload_distant_chunks(&mut self, center_cx: i32, center_cz: i32, radius: i32) {
        let to_unload: Vec<(i32, i32)> = self
            .chunk_map
            .keys()
            .filter(|&&(cx, cz)| (cx - center_cx).abs() > radius || (cz - center_cz).abs() > radius)
            .copied()
            .collect();

        for chunk in to_unload {
            if let Some(entities) = self.chunk_map.remove(&chunk) {
                for entity in entities {
                    self.entity_chunk.remove(&entity);
                    self.world.despawn(entity);
                }
            }
        }
        self.world.maintain();
    }

    /// Get all entities in a chunk.
    pub fn entities_in_chunk(&self, cx: i32, cz: i32) -> &[Entity] {
        self.chunk_map.get(&(cx, cz)).map_or(&[], |v| v.as_slice())
    }

    /// Number of loaded entities.
    pub fn entity_count(&self) -> usize {
        self.world.entity_count()
    }
}

impl Default for EntityWorld {
    fn default() -> Self {
        Self::new()
    }
}
