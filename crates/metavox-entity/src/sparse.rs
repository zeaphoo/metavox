use std::any::TypeId;

use crate::Entity;

/// Per-component-type sparse set storage.
///
/// `sparse` maps entity index → dense slot (None if absent).
/// `dense` stores entity IDs at each slot.
/// `data` stores the actual component values.
///
/// Insert/remove are O(1). Iteration is a linear scan over `data`.
pub struct SparseSet<T> {
    pub(crate) sparse: Vec<Option<usize>>,
    pub(crate) dense: Vec<Entity>,
    pub(crate) data: Vec<T>,
}

impl<T: 'static> SparseSet<T> {
    pub fn new() -> Self {
        Self {
            sparse: Vec::new(),
            dense: Vec::new(),
            data: Vec::new(),
        }
    }

    /// Insert a component for `entity`. Overwrites if already present.
    pub fn insert(&mut self, entity: Entity, value: T) {
        let idx = entity.index() as usize;
        if idx >= self.sparse.len() {
            self.sparse.resize(idx + 1, None);
        }
        if let Some(dense_idx) = self.sparse[idx] {
            // Already present — overwrite.
            self.data[dense_idx] = value;
        } else {
            let dense_idx = self.dense.len();
            self.sparse[idx] = Some(dense_idx);
            self.dense.push(entity);
            self.data.push(value);
        }
    }

    /// Remove the component for `entity`. Returns the removed value, if any.
    pub fn remove(&mut self, entity: Entity) -> Option<T> {
        let idx = entity.index() as usize;
        if idx >= self.sparse.len() {
            return None;
        }
        let dense_idx = self.sparse[idx].take()?;
        // Swap-remove to keep the dense array packed.
        let last = self.dense.len() - 1;
        if dense_idx != last {
            self.dense.swap(dense_idx, last);
            self.data.swap(dense_idx, last);
            // Update the sparse entry for the swapped entity.
            let swapped = self.dense[dense_idx];
            self.sparse[swapped.index() as usize] = Some(dense_idx);
        }
        self.dense.pop();
        Some(self.data.pop().unwrap())
    }

    /// Get a reference to the component for `entity`.
    pub fn get(&self, entity: Entity) -> Option<&T> {
        let idx = entity.index() as usize;
        let dense_idx = self.sparse.get(idx)?.as_ref()?;
        Some(&self.data[*dense_idx])
    }

    /// Get a mutable reference to the component for `entity`.
    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut T> {
        let idx = entity.index() as usize;
        let dense_idx = self.sparse.get(idx)?.as_ref()?;
        Some(&mut self.data[*dense_idx])
    }

    /// Iterate over (entity, &component) pairs.
    pub fn iter(&self) -> impl Iterator<Item = (Entity, &T)> {
        self.dense.iter().copied().zip(self.data.iter())
    }

    /// Iterate over (entity, &mut component) pairs.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Entity, &mut T)> {
        self.dense.iter().copied().zip(self.data.iter_mut())
    }

    /// Number of entities with this component.
    pub fn len(&self) -> usize {
        self.dense.len()
    }

    /// Returns true if no entities have this component.
    pub fn is_empty(&self) -> bool {
        self.dense.is_empty()
    }

    /// Remove all components for `entity` (called during despawn).
    pub(crate) fn remove_all_for(&mut self, entity: Entity) {
        self.remove(entity);
    }

    /// TypeId for downcasting in the world.
    pub(crate) fn type_id() -> TypeId {
        TypeId::of::<SparseSet<T>>()
    }
}
