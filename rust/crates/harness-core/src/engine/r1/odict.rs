// /port-r1/rust/crates/harness-core/src/engine/r1/odict.rs
//! A string-keyed map that keeps insertion order, as a Python dict does, for the dicts whose order shows in output.

use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ODict<V> {
    keys: Vec<String>,
    map: HashMap<String, V>,
}

impl<V> ODict<V> {
    pub fn new() -> Self {
        ODict { keys: Vec::new(), map: HashMap::new() }
    }
    /// d[k] = v: a new key goes last, an existing one keeps its place.
    pub fn insert(&mut self, k: &str, v: V) {
        if self.map.insert(k.to_string(), v).is_none() {
            self.keys.push(k.to_string());
        }
    }
    pub fn get(&self, k: &str) -> Option<&V> {
        self.map.get(k)
    }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut V> {
        self.map.get_mut(k)
    }
    pub fn contains_key(&self, k: &str) -> bool {
        self.map.contains_key(k)
    }
    pub fn remove(&mut self, k: &str) -> Option<V> {
        let v = self.map.remove(k)?;
        self.keys.retain(|x| x != k);
        Some(v)
    }
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.keys.iter()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.keys.iter().map(move |k| (k, &self.map[k]))
    }
}
