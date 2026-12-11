use std::collections::HashMap;

#[derive(Clone)]
pub enum Section {
    Empty,
    Bits(Box<[u64; 64]>),
}

impl Section {
    pub fn from_bits(bits: Option<Box<[u64; 64]>>) -> Self {
        match bits {
            Some(b) => Self::Bits(b),
            None => Self::Empty,
        }
    }

    #[inline]
    fn idx(lx: i32, ly: i32, lz: i32) -> usize {
        ((ly as usize * 16 + lz as usize) * 16) + lx as usize
    }

    pub fn is_solid(&self, lx: i32, ly: i32, lz: i32) -> bool {
        match self {
            Section::Empty => false,
            Section::Bits(bits) => {
                let i = Self::idx(lx, ly, lz);
                (bits[i >> 6] >> (i & 63)) & 1 != 0
            }
        }
    }

    pub fn set_solid(&mut self, lx: i32, ly: i32, lz: i32, solid: bool) {
        let i = Self::idx(lx, ly, lz);
        let word = i >> 6;
        let mask = 1u64 << (i & 63);

        match self {
            Section::Empty if solid => {
                let mut bits = Box::new([0u64; 64]);
                bits[word] |= mask;
                *self = Section::Bits(bits);
            }
            Section::Empty => {}
            Section::Bits(bits) => {
                if solid {
                    bits[word] |= mask;
                } else {
                    bits[word] &= !mask;
                }
            }
        }
    }
}

pub struct Chunk {
    pub sections: Vec<Section>,
}

impl Chunk {
    pub fn new(num_sections: usize) -> Self {
        Self {
            sections: vec![Section::Empty; num_sections],
        }
    }

    pub fn from_raw(sections: Vec<Option<Box<[u64; 64]>>>) -> Self {
        Self {
            sections: sections.into_iter().map(Section::from_bits).collect(),
        }
    }
}

struct ChunkEntry {
    chunk: Chunk,
    refs: usize,
}

pub struct World {
    pub min_y: i32,
    pub height: i32,
    chunks: HashMap<(i32, i32), ChunkEntry>,
}

impl Default for World {
    fn default() -> Self {
        Self::new(-64, 384)
    }
}

impl World {
    pub fn new(min_y: i32, height: i32) -> Self {
        Self {
            min_y,
            height,
            chunks: HashMap::new(),
        }
    }

    pub fn ensure_dimensions(&mut self, min_y: i32, height: i32) {
        if self.min_y != min_y || self.height != height {
            self.min_y = min_y;
            self.height = height;
            self.chunks.clear();
        }
    }

    pub fn num_sections(&self) -> usize {
        (self.height / 16).max(0) as usize
    }

    pub fn retain_chunk(&mut self, cx: i32, cz: i32) -> bool {
        if let Some(entry) = self.chunks.get_mut(&(cx, cz)) {
            entry.refs += 1;
            true
        } else {
            false
        }
    }

    pub fn insert_chunk(&mut self, cx: i32, cz: i32, chunk: Chunk) {
        match self.chunks.get_mut(&(cx, cz)) {
            Some(entry) => {
                entry.chunk = chunk;
                entry.refs += 1;
            }
            None => {
                self.chunks.insert((cx, cz), ChunkEntry { chunk, refs: 1 });
            }
        }
    }

    pub fn release_chunk(&mut self, cx: i32, cz: i32) {
        if let Some(entry) = self.chunks.get_mut(&(cx, cz)) {
            entry.refs = entry.refs.saturating_sub(1);
            if entry.refs == 0 {
                self.chunks.remove(&(cx, cz));
            }
        }
    }

    pub fn has_chunk_at(&self, x: f64, z: f64) -> bool {
        let cx = (x.floor() as i32).div_euclid(16);
        let cz = (z.floor() as i32).div_euclid(16);
        self.chunks.contains_key(&(cx, cz))
    }

    pub fn set_block(&mut self, x: i32, y: i32, z: i32, solid: bool) {
        let rel_y = y - self.min_y;
        if rel_y < 0 || rel_y >= self.height {
            return;
        }
        let cx = x.div_euclid(16);
        let cz = z.div_euclid(16);
        let num_sec = self.num_sections();
        let entry = self.chunks.entry((cx, cz)).or_insert_with(|| ChunkEntry {
            chunk: Chunk::new(num_sec),
            refs: 0,
        });

        let sec_idx = (rel_y / 16) as usize;
        if let Some(sec) = entry.chunk.sections.get_mut(sec_idx) {
            sec.set_solid(x.rem_euclid(16), rel_y % 16, z.rem_euclid(16), solid);
        }
    }

    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        let rel_y = y - self.min_y;
        if rel_y < 0 || rel_y >= self.height {
            return false;
        }
        let cx = x.div_euclid(16);
        let cz = z.div_euclid(16);
        let Some(entry) = self.chunks.get(&(cx, cz)) else {
            return false;
        };
        let sec_idx = (rel_y / 16) as usize;
        entry
            .chunk
            .sections
            .get(sec_idx)
            .is_some_and(|s| s.is_solid(x.rem_euclid(16), rel_y % 16, z.rem_euclid(16)))
    }
}
