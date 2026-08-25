//! MC `GossipContainer` + `GossipType` (world/entity/ai/gossip) — the
//! reputation table villagers keep about players and other villagers.
//!
//! Entries are keyed by target entity id (the engine's `Entity` is a u64, in
//! place of MC's UUID). Reputation values are integers clamped per type;
//! values < 2 are discarded (MC `DISCARD_THRESHOLD`).

use std::collections::HashMap;

/// MC `GossipType` enum (GossipType.java) — `(id, weight, max, decayPerDay,
/// decayPerTransfer)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GossipType {
    MajorNegative,
    MinorNegative,
    MinorPositive,
    MajorPositive,
    Trading,
}

impl GossipType {
    pub fn id(self) -> &'static str {
        match self {
            GossipType::MajorNegative => "major_negative",
            GossipType::MinorNegative => "minor_negative",
            GossipType::MinorPositive => "minor_positive",
            GossipType::MajorPositive => "major_positive",
            GossipType::Trading => "trading",
        }
    }

    pub fn weight(self) -> i32 {
        match self {
            GossipType::MajorNegative => -5,
            GossipType::MinorNegative => -1,
            GossipType::MinorPositive => 1,
            GossipType::MajorPositive => 5,
            GossipType::Trading => 1,
        }
    }

    pub fn max(self) -> i32 {
        match self {
            GossipType::MajorNegative => 100,
            GossipType::MinorNegative => 200,
            GossipType::MinorPositive => 25,
            GossipType::MajorPositive => 20,
            GossipType::Trading => 25,
        }
    }

    pub fn decay_per_day(self) -> i32 {
        match self {
            GossipType::MajorNegative => 10,
            GossipType::MinorNegative => 20,
            GossipType::MinorPositive => 1,
            GossipType::MajorPositive => 0,
            GossipType::Trading => 2,
        }
    }

    pub fn decay_per_transfer(self) -> i32 {
        match self {
            GossipType::MajorNegative => 10,
            GossipType::MinorNegative => 20,
            GossipType::MinorPositive => 5,
            GossipType::MajorPositive => 20,
            GossipType::Trading => 20,
        }
    }
}

/// One stored gossip entry: the target entity and the current value for a
/// gossip type (MC `GossipEntry`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GossipEntry {
    pub target: u64,
    pub ty: GossipType,
    pub value: i32,
}

impl GossipEntry {
    /// MC `weightedValue()` — `value * type.weight`.
    pub fn weighted_value(&self) -> i32 {
        self.value * self.ty.weight()
    }
}

/// Per-target gossip values (MC `EntityGossips`).
#[derive(Clone, Debug, Default)]
struct EntityGossips {
    entries: HashMap<GossipType, i32>,
}

impl EntityGossips {
    fn weighted_value(&self, pred: impl Fn(GossipType) -> bool) -> i32 {
        self.entries
            .iter()
            .filter(|(t, _)| pred(**t))
            .map(|(t, v)| v * t.weight())
            .sum()
    }

    fn unpack(&self, target: u64) -> Vec<GossipEntry> {
        // MC `EntityGossips.entries` is an EnumMap — iterate in enum order.
        let mut entries: Vec<(GossipType, i32)> =
            self.entries.iter().map(|(t, v)| (*t, *v)).collect();
        entries.sort_by_key(|(t, _)| *t as u8);
        entries
            .into_iter()
            .map(|(t, v)| GossipEntry { target, ty: t, value: v })
            .collect()
    }

    fn decay(&mut self) {
        self.entries.retain(|t, v| {
            let next = *v - t.decay_per_day();
            *v = next;
            next >= 2
        });
    }

    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// MC `makeSureValueIsntTooLowOrTooHigh`: clamp to `type.max`, drop < 2.
    fn clamp(&mut self, ty: GossipType) {
        if let Some(v) = self.entries.get_mut(&ty) {
            if *v > ty.max() {
                *v = ty.max();
            }
            if *v < 2 {
                self.entries.remove(&ty);
            }
        }
    }

    fn remove(&mut self, ty: GossipType) {
        self.entries.remove(&ty);
    }
}

/// MC `GossipContainer` (GossipContainer.java). Not `Clone`-derived to match
/// the mutable-merge semantics of `putAll`/`copy`.
#[derive(Clone, Debug, Default)]
pub struct GossipContainer {
    gossips: HashMap<u64, EntityGossips>,
}

impl GossipContainer {
    pub fn new() -> Self {
        Self::default()
    }

    /// MC `decay()` — every entry loses `decayPerDay` per MC day (24000
    /// ticks); entries below the discard threshold are dropped.
    pub fn decay(&mut self) {
        self.gossips.retain(|_, g| {
            g.decay();
            !g.is_empty()
        });
    }

    /// MC `selectGossipsForTransfer(random, i)` — weighted-random selection
    /// of up to `i` distinct entries (weight = `|weightedValue|`, cumulative
    /// array + binary search, MC's exact algorithm).
    fn select_for_transfer(
        &self,
        next_int: &mut impl FnMut(i32) -> i32,
        count: i32,
    ) -> Vec<GossipEntry> {
        // MC `GossipContainer.gossips` is a LinkedHashMap — deterministic
        // iteration; the engine's HashMap gets sorted by target instead.
        let mut targets: Vec<u64> = self.gossips.keys().copied().collect();
        targets.sort_unstable();
        let all: Vec<GossipEntry> = targets
            .iter()
            .flat_map(|target| self.gossips[target].unpack(*target))
            .collect();
        if all.is_empty() {
            return Vec::new();
        }
        let mut cum: Vec<i32> = Vec::with_capacity(all.len());
        let mut total = 0;
        for e in &all {
            total += e.weighted_value().abs();
            cum.push(total - 1);
        }
        let mut chosen: Vec<GossipEntry> = Vec::new();
        for _ in 0..count {
            if total <= 0 {
                break;
            }
            let roll = next_int(total);
            let idx = match cum.binary_search(&roll) {
                Ok(i) => i,
                Err(i) => i,
            };
            if !chosen.contains(&all[idx]) {
                chosen.push(all[idx]);
            }
        }
        chosen
    }

    /// MC `transferFrom(other, random, i)` — the receiving container merges
    /// `value - decayPerTransfer` of each selected entry (>= 2), keeping the
    /// max on conflict.
    pub fn transfer_from(
        &mut self,
        other: &GossipContainer,
        next_int: &mut impl FnMut(i32) -> i32,
        count: i32,
    ) {
        for entry in other.select_for_transfer(next_int, count) {
            let v = entry.value - entry.ty.decay_per_transfer();
            if v >= 2 {
                let g = self.gossips.entry(entry.target).or_default();
                let merged = match g.entries.get(&entry.ty) {
                    Some(cur) => (*cur).max(v),
                    None => v,
                };
                g.entries.insert(entry.ty, merged);
            }
        }
    }

    /// MC `getReputation(uuid, predicate)` — sum of `value * weight` for the
    /// matching types of one target.
    pub fn reputation(&self, target: u64, pred: impl Fn(GossipType) -> bool) -> i32 {
        self.gossips
            .get(&target)
            .map(|g| g.weighted_value(pred))
            .unwrap_or(0)
    }

    /// MC `getCountForType(type, predicate)` — count of targets whose raw
    /// entry value × weight passes the predicate.
    pub fn count_for_type(&self, ty: GossipType, pred: impl Fn(f64) -> bool) -> usize {
        self.gossips
            .values()
            .filter(|g| {
                pred((g.entries.get(&ty).copied().unwrap_or(0) * ty.weight()) as f64)
            })
            .count()
    }

    /// MC `add(uuid, type, i)` — merge with the addition clamp
    /// (`k > max ? max(max, cur) : k`), then clamp + discard empties.
    pub fn add(&mut self, target: u64, ty: GossipType, value: i32) {
        let g = self.gossips.entry(target).or_default();
        let merged = match g.entries.get(&ty) {
            Some(cur) => {
                let k = *cur + value;
                if k > ty.max() {
                    ty.max().max(*cur)
                } else {
                    k
                }
            }
            None => value,
        };
        g.entries.insert(ty, merged);
        g.clamp(ty);
        if g.is_empty() {
            self.gossips.remove(&target);
        }
    }

    /// MC `remove(uuid, type, i)` — `add(uuid, type, -i)`.
    pub fn remove(&mut self, target: u64, ty: GossipType, value: i32) {
        self.add(target, ty, -value);
    }

    /// MC `remove(uuid, type)` — drop the whole type for a target.
    pub fn remove_type(&mut self, target: u64, ty: GossipType) {
        if let Some(g) = self.gossips.get_mut(&target) {
            g.remove(ty);
            if g.is_empty() {
                self.gossips.remove(&target);
            }
        }
    }

    /// MC `remove(type)` — drop the type for every target.
    pub fn remove_type_all(&mut self, ty: GossipType) {
        self.gossips.retain(|_, g| {
            g.remove(ty);
            !g.is_empty()
        });
    }

    pub fn clear(&mut self) {
        self.gossips.clear();
    }

    /// MC `putAll(other)` — raw entry replacement, used by `copy` and the
    /// cured-villager `setGossips`.
    pub fn put_all(&mut self, other: &GossipContainer) {
        for (target, g) in &other.gossips {
            let mine = self.gossips.entry(*target).or_default();
            mine.entries.extend(g.entries.iter().map(|(t, v)| (*t, *v)));
        }
    }

    /// MC `copy()`.
    pub fn copy(&self) -> GossipContainer {
        let mut c = GossipContainer::new();
        c.put_all(self);
        c
    }

    /// Debug/visibility helper mirroring `getGossipEntries`.
    pub fn entries(&self) -> Vec<GossipEntry> {
        self.gossips
            .iter()
            .flat_map(|(target, g)| g.unpack(*target))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seq_rng(values: &[i32]) -> impl FnMut(i32) -> i32 + '_ {
        let mut i = 0;
        move |bound: i32| {
            let v = values[i % values.len()];
            i += 1;
            v % bound
        }
    }

    #[test]
    fn add_clamps_and_discards() {
        let mut g = GossipContainer::new();
        g.add(1, GossipType::Trading, 2);
        assert_eq!(g.reputation(1, |_| true), 2);
        // 2 + 30 → clamped to max 25.
        g.add(1, GossipType::Trading, 30);
        assert_eq!(g.reputation(1, |_| true), 25);
        // remove below the 2 threshold drops the entry.
        g.add(1, GossipType::Trading, -30);
        assert_eq!(g.reputation(1, |_| true), 0);
        assert!(g.entries().is_empty());
    }

    #[test]
    fn decay_drops_old_entries() {
        let mut g = GossipContainer::new();
        g.add(1, GossipType::MajorPositive, 20);
        g.add(2, GossipType::MinorPositive, 25);
        g.decay();
        // major_positive decayPerDay = 0 → stays 20; minor_positive 25-1=24.
        assert_eq!(g.reputation(1, |_| true), 100);
        assert_eq!(g.reputation(2, |_| true), 24);
        // minor_positive decays 24→23 → stays above threshold.
        g.decay();
        assert_eq!(g.reputation(2, |_| true), 23);
    }

    #[test]
    fn transfer_reduces_value_and_keeps_max() {
        let mut src = GossipContainer::new();
        src.add(9, GossipType::MajorPositive, 20);
        let mut dst = GossipContainer::new();
        dst.add(9, GossipType::MajorPositive, 15);
        // Selected entry value 20 - decayPerTransfer 20 = 0 < 2 → not copied.
        let mut rng = seq_rng(&[0]);
        dst.transfer_from(&src, &mut rng, 10);
        // dst keeps its own entry: 15 × weight 5 = 75.
        assert_eq!(dst.reputation(9, |_| true), 75);
        // A decaying type keeps enough value: minor_positive 25 - 5 = 20.
        let mut src2 = GossipContainer::new();
        src2.add(9, GossipType::MinorPositive, 25);
        let mut dst2 = GossipContainer::new();
        dst2.transfer_from(&src2, &mut rng, 10);
        assert_eq!(dst2.reputation(9, |_| true), 20);
    }

    #[test]
    fn weighted_selection_uses_abs_weight() {
        let mut g = GossipContainer::new();
        g.add(1, GossipType::MajorNegative, 100); // weight -5 → abs 500
        g.add(2, GossipType::MinorPositive, 25); // weight 1 → abs 25
        // Roll 0 always lands in the 500-weight bucket.
        let mut rng = seq_rng(&[0]);
        let sel = g.select_for_transfer(&mut rng, 1);
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].target, 1);
        // Roll 520 lands in the second bucket (cumulative [499, 524]).
        let mut rng2 = seq_rng(&[520]);
        let sel2 = g.select_for_transfer(&mut rng2, 1);
        assert_eq!(sel2[0].target, 2);
    }

    #[test]
    fn copy_and_put_all() {
        let mut g = GossipContainer::new();
        g.add(1, GossipType::Trading, 25);
        let c = g.copy();
        assert_eq!(c.reputation(1, |_| true), 25);
        let mut h = GossipContainer::new();
        h.put_all(&g);
        assert_eq!(h.reputation(1, |_| true), 25);
    }
}
