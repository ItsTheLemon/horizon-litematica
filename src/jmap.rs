//! `HashMap<String, V>` with Java's iteration order, so saved files keep the order Java writes.

#[derive(Clone, Debug)]
pub struct JMap<V> {
    items: Vec<(String, V)>,
    cap: usize,
}

impl<V> Default for JMap<V> {
    fn default() -> Self {
        Self { items: Vec::new(), cap: 16 }
    }
}

pub fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
}

fn bucket(k: &str, cap: usize) -> usize {
    let h = java_hash(k) as u32;
    (h ^ (h >> 16)) as usize & (cap - 1)
}

impl<V> JMap<V> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn clear(&mut self) {
        self.items.clear();
    }
    pub fn get(&self, k: &str) -> Option<&V> {
        self.items.iter().find(|e| e.0 == k).map(|e| &e.1)
    }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut V> {
        self.items.iter_mut().find(|e| e.0 == k).map(|e| &mut e.1)
    }
    pub fn contains_key(&self, k: &str) -> bool {
        self.get(k).is_some()
    }
    /// Kept sorted by bucket; within one bucket in the order of insertion, as Java chains them.
    pub fn insert(&mut self, k: String, v: V) -> Option<V> {
        if let Some(e) = self.get_mut(&k) {
            return Some(std::mem::replace(e, v));
        }
        let b = bucket(&k, self.cap);
        let at = self.items.iter().position(|e| bucket(&e.0, self.cap) > b).unwrap_or(self.items.len());
        self.items.insert(at, (k, v));
        if self.items.len() * 4 > self.cap * 3 {
            self.cap *= 2;
            let cap = self.cap;
            self.items.sort_by_key(|e| bucket(&e.0, cap));
        }
        None
    }
    pub fn remove(&mut self, k: &str) -> Option<V> {
        let i = self.items.iter().position(|e| e.0 == k)?;
        Some(self.items.remove(i).1)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.items.iter().map(|e| (&e.0, &e.1))
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&String, &mut V)> {
        self.items.iter_mut().map(|e| (&e.0, &mut e.1))
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.items.iter().map(|e| &e.0)
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.items.iter().map(|e| &e.1)
    }
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.items.iter_mut().map(|e| &mut e.1)
    }
    pub fn first(&self) -> Option<(&String, &V)> {
        self.items.first().map(|e| (&e.0, &e.1))
    }
}
impl<'a, V> IntoIterator for &'a JMap<V> {
    type Item = (&'a String, &'a V);
    type IntoIter = std::iter::Map<std::slice::Iter<'a, (String, V)>, fn(&'a (String, V)) -> (&'a String, &'a V)>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.iter().map(|e| (&e.0, &e.1))
    }
}
impl<V> FromIterator<(String, V)> for JMap<V> {
    fn from_iter<T: IntoIterator<Item = (String, V)>>(it: T) -> Self {
        let mut m = Self::new();
        for (k, v) in it {
            m.insert(k, v);
        }
        m
    }
}
