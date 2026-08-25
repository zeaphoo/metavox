use std::any::{Any, TypeId};
use std::collections::HashMap;

use crate::sparse::SparseSet;
use crate::{Entity, MarkedForRemoval};

/// The central entity store.
///
/// Owns all entities and component storages. Provides type-erased access via
/// the `Any` trait for generic query operations, plus typed convenience methods.
pub struct World {
    entities: Vec<Entity>,
    generations: Vec<u32>,
    free: Vec<u32>,
    storages: HashMap<TypeId, Box<dyn AnyComponentStorage>>,
}

impl World {
    pub fn new() -> Self {
        Self {
            entities: Vec::new(),
            generations: Vec::new(),
            free: Vec::new(),
            storages: HashMap::new(),
        }
    }

    /// Allocate a new entity ID and register it.
    pub fn create_entity(&mut self) -> Entity {
        if let Some(idx) = self.free.pop() {
            let gen = self.generations[idx as usize];
            let entity = Entity::new(idx, gen);
            self.entities[idx as usize] = entity;
            entity
        } else {
            let idx = self.entities.len() as u32;
            let gen = 0u32;
            let entity = Entity::new(idx, gen);
            self.entities.push(entity);
            self.generations.push(gen);
            entity
        }
    }

    /// Get or create a component storage for type `T`.
    fn storage<T: 'static + Send + Sync>(&mut self) -> &mut SparseSet<T> {
        let tid = TypeId::of::<SparseSet<T>>();
        self.storages
            .entry(tid)
            .or_insert_with(|| Box::new(SparseSet::<T>::new()))
            .as_any_mut()
            .downcast_mut::<SparseSet<T>>()
            .expect("storage type mismatch")
    }

    fn get_storage<T: 'static>(&self) -> Option<&SparseSet<T>> {
        let tid = TypeId::of::<SparseSet<T>>();
        self.storages
            .get(&tid)?
            .as_any()
            .downcast_ref::<SparseSet<T>>()
    }

    /// Insert a component for `entity`.
    pub fn insert<T: 'static + Send + Sync>(&mut self, entity: Entity, value: T) {
        self.storage::<T>().insert(entity, value);
    }

    /// Remove a component from `entity`. Returns the removed value, if any.
    pub fn remove<T: 'static + Send + Sync>(&mut self, entity: Entity) -> Option<T> {
        self.storage::<T>().remove(entity)
    }

    /// Get a reference to the component `T` for `entity`.
    pub fn get<T: 'static>(&self, entity: Entity) -> Option<&T> {
        self.get_storage::<T>()?.get(entity)
    }

    /// Get a mutable reference to the component `T` for `entity`.
    pub fn get_mut<T: 'static + Send + Sync>(&mut self, entity: Entity) -> Option<&mut T> {
        self.storage::<T>().get_mut(entity)
    }

    /// Iterate over all (entity, &T) pairs where T exists.
    pub fn query<T: 'static>(&self) -> QueryIter<T> {
        let storage = self.get_storage::<T>();
        QueryIter {
            storage,
            idx: 0,
        }
    }

    /// Iterate over all (entity, (&A, &B)) pairs where both A and B exist.
    /// For best performance, iterates the smaller storage and checks the other.
    pub fn query2<A: 'static, B: 'static>(&self) -> Query2Iter<A, B> {
        let sa = self.get_storage::<A>();
        let sb = self.get_storage::<B>();
        let len = sa.map_or(0, |s| s.len());
        Query2Iter {
            storage_a: sa,
            storage_b: sb,
            idx: 0,
            len,
        }
    }

    /// Remove all components for entities marked with `MarkedForRemoval`,
    /// then recycle their IDs.
    pub fn maintain(&mut self) {
        let to_remove: Vec<Entity> = self
            .query::<MarkedForRemoval>()
            .map(|(e, _)| e)
            .collect();
        for entity in to_remove {
            // Remove from all storages.
            for storage in self.storages.values_mut() {
                storage.remove_all_for(entity);
            }
            // Recycle the entity ID.
            let idx = entity.index() as usize;
            let new_gen = entity.generation().wrapping_add(1);
            self.generations[idx] = new_gen;
            self.entities[idx] = Entity::new(idx as u32, new_gen);
            self.free.push(idx as u32);
        }
    }

    /// Total number of living entities.
    pub fn entity_count(&self) -> usize {
        self.entities.len() - self.free.len()
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

// ── Trait for type-erased storage ────────────────────────────────────────

trait AnyComponentStorage: Any + Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn remove_all_for(&mut self, entity: Entity);
}

impl<T: 'static + Send + Sync> AnyComponentStorage for SparseSet<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn remove_all_for(&mut self, entity: Entity) {
        SparseSet::<T>::remove_all_for(self, entity);
    }
}

// ── Query iterators ──────────────────────────────────────────────────────

pub struct QueryIter<'a, T> {
    storage: Option<&'a SparseSet<T>>,
    idx: usize,
}

impl<'a, T: 'static> Iterator for QueryIter<'a, T> {
    type Item = (Entity, &'a T);

    fn next(&mut self) -> Option<Self::Item> {
        let s = self.storage?;
        if self.idx >= s.dense.len() {
            return None;
        }
        let entity = s.dense[self.idx];
        let val = &s.data[self.idx];
        self.idx += 1;
        Some((entity, val))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.storage.map_or(0, |s| s.dense.len().saturating_sub(self.idx));
        (len, Some(len))
    }
}

pub struct Query2Iter<'a, A, B> {
    storage_a: Option<&'a SparseSet<A>>,
    storage_b: Option<&'a SparseSet<B>>,
    idx: usize,
    len: usize,
}

impl<'a, A: 'static, B: 'static> Iterator for Query2Iter<'a, A, B> {
    type Item = (Entity, (&'a A, &'a B));

    fn next(&mut self) -> Option<Self::Item> {
        let sa = self.storage_a?;
        let sb = self.storage_b?;
        loop {
            if self.idx >= self.len {
                return None;
            }
            let entity = sa.dense[self.idx];
            let val_a = &sa.data[self.idx];
            self.idx += 1;
            if let Some(val_b) = sb.get(entity) {
                return Some((entity, (val_a, val_b)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The world must be movable to a dedicated simulation thread.
    #[test]
    fn world_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<World>();
    }
}
