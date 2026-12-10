//! Compact terrain tile format (`.skt`):
//!
//! ```text
//! "SKT1" | sw_lat i16 | sw_lon i16 | width u16 | height u16 | chunk u16 | n_chunks u32
//! | n_chunks × (offset u32, len u32) | LZ4 blocks (i16 LE metres, row-major, row 0 = north)
//! ```

use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::TerrainError;

pub const CHUNK: usize = 256;
pub const NODATA: i16 = i16::MIN;
const LRU_SLOTS: usize = 6;

pub fn file_name(sw_lat: i32, sw_lon: i32) -> String {
    format!("{}{:02}{}{:03}.skt", if sw_lat >= 0 { 'N' } else { 'S' }, sw_lat.abs(), if sw_lon >= 0 { 'E' } else { 'W' }, sw_lon.abs())
}

pub struct Tile {
    pub sw_lat: i32,
    pub sw_lon: i32,
    pub width: usize,
    pub height: usize,
    chunks: Vec<Vec<u8>>,
    cache: Mutex<Vec<(usize, Arc<Vec<i16>>)>>,
}

impl Tile {
    fn cx(&self) -> usize {
        self.width.div_ceil(CHUNK)
    }

    /// Build from a full row-major grid (row 0 = north edge).
    pub fn from_grid(sw_lat: i32, sw_lon: i32, width: usize, height: usize, grid: &[i16]) -> Self {
        assert_eq!(grid.len(), width * height);
        let (cx, cy) = (width.div_ceil(CHUNK), height.div_ceil(CHUNK));
        let mut chunks = Vec::with_capacity(cx * cy);
        let mut tmp = Vec::with_capacity(CHUNK * CHUNK * 2);
        for by in 0..cy {
            for bx in 0..cx {
                tmp.clear();
                for y in by * CHUNK..((by + 1) * CHUNK).min(height) {
                    for x in bx * CHUNK..((bx + 1) * CHUNK).min(width) {
                        tmp.extend_from_slice(&grid[y * width + x].to_le_bytes());
                    }
                }
                chunks.push(lz4_flex::compress_prepend_size(&tmp));
            }
        }
        Self { sw_lat, sw_lon, width, height, chunks, cache: Mutex::new(Vec::new()) }
    }

    fn chunk(&self, idx: usize) -> Option<Arc<Vec<i16>>> {
        let mut c = self.cache.lock().ok()?;
        if let Some(pos) = c.iter().position(|(i, _)| *i == idx) {
            let hit = c.remove(pos);
            let data = hit.1.clone();
            c.insert(0, hit);
            return Some(data);
        }
        let raw = lz4_flex::decompress_size_prepended(self.chunks.get(idx)?).ok()?;
        let v: Vec<i16> = raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let a = Arc::new(v);
        c.insert(0, (idx, a.clone()));
        c.truncate(LRU_SLOTS);
        Some(a)
    }

    /// Raw height at integer pixel (x east, y south from the north-west corner).
    pub fn at(&self, x: usize, y: usize) -> Option<i16> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let (bx, by) = (x / CHUNK, y / CHUNK);
        let c = self.chunk(by * self.cx() + bx)?;
        let cw = (self.width - bx * CHUNK).min(CHUNK);
        let v = c[(y - by * CHUNK) * cw + (x - bx * CHUNK)];
        (v != NODATA).then_some(v)
    }

    /// Bilinear interpolation (pixel-is-area: centres at +0.5).
    pub fn sample(&self, lat: f64, lon: f64) -> Option<f32> {
        let fx = (lon - self.sw_lon as f64) * self.width as f64 - 0.5;
        let fy = (self.sw_lat as f64 + 1.0 - lat) * self.height as f64 - 0.5;
        let x0 = fx.floor().clamp(0.0, (self.width - 1) as f64) as usize;
        let y0 = fy.floor().clamp(0.0, (self.height - 1) as f64) as usize;
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (tx, ty) = ((fx - x0 as f64).clamp(0.0, 1.0), (fy - y0 as f64).clamp(0.0, 1.0));
        let (a, b, c, d) = (self.at(x0, y0)? as f64, self.at(x1, y0)? as f64, self.at(x0, y1)? as f64, self.at(x1, y1)? as f64);
        Some(((a * (1.0 - tx) + b * tx) * (1.0 - ty) + (c * (1.0 - tx) + d * tx) * ty) as f32)
    }

    pub fn save(&self, path: &Path) -> Result<(), TerrainError> {
        let tmp = path.with_extension("skt.part");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        f.write_all(b"SKT1")?;
        f.write_all(&(self.sw_lat as i16).to_le_bytes())?;
        f.write_all(&(self.sw_lon as i16).to_le_bytes())?;
        f.write_all(&(self.width as u16).to_le_bytes())?;
        f.write_all(&(self.height as u16).to_le_bytes())?;
        f.write_all(&(CHUNK as u16).to_le_bytes())?;
        f.write_all(&(self.chunks.len() as u32).to_le_bytes())?;
        let mut off = 0u32;
        for c in &self.chunks {
            f.write_all(&off.to_le_bytes())?;
            f.write_all(&(c.len() as u32).to_le_bytes())?;
            off += c.len() as u32;
        }
        for c in &self.chunks {
            f.write_all(c)?;
        }
        f.flush()?;
        drop(f);
        std::fs::rename(tmp, path)?; // atomic: never leave a half-written tile
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, TerrainError> {
        let mut b = vec![];
        std::fs::File::open(path)?.read_to_end(&mut b)?;
        if b.len() < 18 || &b[0..4] != b"SKT1" {
            return Err(TerrainError::Format("bad magic".into()));
        }
        let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let (sw_lat, sw_lon) = (u16_at(4) as i16 as i32, u16_at(6) as i16 as i32);
        let (width, height) = (u16_at(8) as usize, u16_at(10) as usize);
        if u16_at(12) as usize != CHUNK {
            return Err(TerrainError::Format("chunk size".into()));
        }
        let n = u32_at(14) as usize;
        let data0 = 18 + n * 8;
        let mut chunks = Vec::with_capacity(n);
        for i in 0..n {
            let (o, l) = (u32_at(18 + i * 8) as usize, u32_at(22 + i * 8) as usize);
            chunks.push(b.get(data0 + o..data0 + o + l).ok_or_else(|| TerrainError::Format("truncated".into()))?.to_vec());
        }
        Ok(Self { sw_lat, sw_lon, width, height, chunks, cache: Mutex::new(Vec::new()) })
    }

    pub fn compressed_bytes(&self) -> usize {
        self.chunks.iter().map(|c| c.len()).sum()
    }
}

#[cfg(test)]
pub(crate) fn synthetic(sw_lat: i32, sw_lon: i32, n: usize) -> Tile {
    // Plane rising 1 m per pixel eastward plus 500 m base.
    let grid: Vec<i16> = (0..n * n).map(|i| 500 + (i % n) as i16).collect();
    Tile::from_grid(sw_lat, sw_lon, n, n, &grid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_save_load() {
        let t = synthetic(9, 7, 600);
        assert_eq!(t.at(10, 300), Some(510));
        let mid = t.sample(9.5, 7.5).unwrap();
        assert!((mid - 800.0).abs() < 1.0, "{mid}");
        let dir = std::env::temp_dir().join("skt_test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(file_name(9, 7));
        t.save(&p).unwrap();
        let l = Tile::load(&p).unwrap();
        assert_eq!(l.at(599, 599), Some(500 + 599));
        assert!(l.compressed_bytes() < 600 * 600 * 2 / 2, "compression works");
        assert_eq!(file_name(-3, -12), "S03W012.skt");
    }
}
