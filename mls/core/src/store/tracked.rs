// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! The MLS library's key/value map, plus a list of what changed since the
//! last save, so a save writes only those rows.
use std::collections::{HashMap, HashSet, hash_map::Entry};

#[derive(Debug, Default)]
pub struct Tracked {
    map: HashMap<Vec<u8>, Vec<u8>>,
    dirty: HashSet<Vec<u8>>,
}

impl Tracked {
    pub fn from_rows(rows: impl IntoIterator<Item = (Vec<u8>, Vec<u8>)>) -> Self {
        Self { map: rows.into_iter().collect(), dirty: HashSet::new() }
    }
    pub fn get(&self, k: &[u8]) -> Option<&Vec<u8>> {
        self.map.get(k)
    }
    pub fn insert(&mut self, k: Vec<u8>, v: Vec<u8>) -> Option<Vec<u8>> {
        self.dirty.insert(k.clone());
        self.map.insert(k, v)
    }
    pub fn remove(&mut self, k: &[u8]) -> Option<Vec<u8>> {
        self.dirty.insert(k.to_vec());
        self.map.remove(k)
    }
    /// Callers may change the value through the entry, so it counts as changed.
    pub fn entry(&mut self, k: Vec<u8>) -> Entry<'_, Vec<u8>, Vec<u8>> {
        self.dirty.insert(k.clone());
        self.map.entry(k)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&Vec<u8>, &Vec<u8>)> {
        self.map.iter()
    }
    /// What changed: (key, Some(new value)) or (key, None) for deleted.
    pub fn take_changes(&mut self) -> Vec<(Vec<u8>, Option<Vec<u8>>)> {
        let d: Vec<_> = self.dirty.drain().collect();
        d.into_iter().map(|k| {
            let v = self.map.get(&k).cloned();
            (k, v)
        }).collect()
    }
    /// Put changes back after a failed save (they will be written next time).
    pub fn restore_changes(&mut self, keys: impl IntoIterator<Item = Vec<u8>>) {
        self.dirty.extend(keys);
    }
}
