//! The flat shapes of the title's own map: water, land, roads and buildings, in squares of 1024 m.
//! The title holds what is around the player, and all of the land and sea while its own map is open. Each square is read once and kept on disk. Their layout was worked out for
//! 1.0.2.1; everything read is checked before it is used.
use crate::world::{Area, Read};
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::{Read as _, Seek, Write},
    path::Path,
    sync::Arc,
};

/// Where the map's own object is kept.
const MAP: usize = 0x7bc7e60;
/// What a square's contents begin with once they are there; before, it is anything.
const READY: usize = 0x619bb68;
pub const SQUARES: usize = 504;
pub const SQUARE: f32 = 1024.;
const COLUMNS: usize = 21;
/// The layers, by the title's names for them (joaat of 3d01_water_std and so on), lowest first.
pub const LAYERS: [u32; 5] = [0x50a8f09d, 0x83e38b3e, 0x111a2c7, 0xaecff463, 0xb8ba6c10];
pub const WATER: u8 = 0;
pub const LAND: u8 = 1;
pub const ROADS: u8 = 2;
pub const BUILDINGS: u8 = 3;

/// Positions are kept in sixteenths of a metre from the square's middle.
pub const UNIT: f32 = 1. / 16.;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub x: i16,
    pub y: i16,
    pub z: i16,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub corners: Vec<Corner>,
    /// Three corners and the colour's code.
    pub faces: Vec<([u16; 3], u16)>,
}
pub struct Square {
    pub layer: u8,
    pub middle: [f32; 2],
    /// Left, bottom, right, top.
    pub area: Area,
    pub shapes: Vec<Shape>,
}
/// Left, bottom, right, top of a square: they go west to east from the north.
pub fn place(square: usize) -> Area {
    let (x, y) = (((square % COLUMNS) as f32 - 14.) * SQUARE, (13. - (square / COLUMNS) as f32) * SQUARE);
    [x, y - SQUARE, x + SQUARE, y]
}
fn middle(square: usize) -> [f32; 2] {
    let a = place(square);
    [a[0] + SQUARE / 2., a[1] + SQUARE / 2.]
}
fn square(layer: u8, index: usize, shapes: Vec<Shape>) -> Square {
    let m = middle(index);
    let mut b = [i16::MAX, i16::MAX, i16::MIN, i16::MIN];
    for c in shapes.iter().flat_map(|s| &s.corners) {
        b = [b[0].min(c.x), b[1].min(c.y), b[2].max(c.x), b[3].max(c.y)];
    }
    let b = b.map(|v| f32::from(v) * UNIT);
    Square { layer, middle: m, area: [m[0] + b[0], m[1] + b[1], m[0] + b[2], m[1] + b[3]], shapes }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn f32_at(b: &[u8], at: usize) -> Option<f32> {
    u32_at(b, at).map(f32::from_bits).filter(|v| v.is_finite())
}
fn bytes(read: Read, at: usize, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0; n];
    (at > 0xffff && n > 0 && read(at, &mut b)).then_some(b)
}
fn ptr(b: &[u8], at: usize) -> Option<usize> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?) as usize).filter(|p| *p != 0)
}
fn list(read: Read, at: usize, n: usize) -> Option<Vec<usize>> {
    let b = bytes(read, at, n * 8)?;
    Some(b.chunks_exact(8).map(|p| u64::from_le_bytes(p.try_into().unwrap_or_default()) as usize).collect())
}

/// One shape: `points` as the title packs them, `faces` in clusters, `parts` where the points' streams start.
fn decode(points: &[u8], faces: &[u8], parts: &[u8], from: [f32; 2]) -> Option<Shape> {
    const HEAD: usize = 0x80;
    if u32_at(points, 0)? != 0x4042 {
        return None;
    }
    let (first, codes) = (u32_at(parts, 4 * 4)? as usize, u32_at(parts, 25 * 4)? as usize);
    let count = first.checked_sub(HEAD)? / 8;
    let axis = u32_at(points, 0x6c)? as usize;
    let (origin, scale) = ([f32_at(points, 0x60)?, f32_at(points, 0x64)?, f32_at(points, 0x68)?], [f32_at(points, 0x70)?, f32_at(points, 0x74)?, f32_at(points, 0x78)?]);
    if count == 0 || count > 0x10000 || axis > 2 || codes < first {
        return None;
    }
    let packed = points.get(HEAD..HEAD + count * 8)?;
    let codes = points.get(codes..codes + count * 4)?;
    let fixed = |v: f32| (v / UNIT).round().clamp(-32768., 32767.) as i16;
    let corners: Vec<Corner> = packed
        .chunks_exact(8)
        .map(|b| {
            // Two axes in 24 bits, the shortest in 16.
            let a = u32::from(b[1]) | u32::from(b[2]) << 8 | u32::from(b[3]) << 16;
            let c = u32::from(b[0]) | u32::from(b[4]) << 8 | u32::from(b[5]) << 16;
            let d = u32::from(b[6]) | u32::from(b[7]) << 8;
            let v = [a as f32 * scale[0] + origin[0], c as f32 * scale[1] + origin[1], d as f32 * scale[2] + origin[2]];
            let v = match axis {
                2 => v,
                1 => [v[1], v[2], v[0]],
                _ => [v[2], v[1], v[0]],
            };
            Corner { x: fixed(v[0] - from[0]), y: fixed(v[1] - from[1]), z: fixed(v[2]) }
        })
        .collect();
    let (clusters, n, indices) = ((u32_at(faces, 0)? & 0x7fff_ffff) as usize, u32_at(faces, 4)? as usize, u32_at(faces, 8)? as usize);
    if clusters > 0x4000 || n > 0x40000 || indices > 0x40000 {
        return None;
    }
    let start = 12 + clusters * 16;
    let faces_at = faces.get(start..start + n * 4)?;
    let indices_at = faces.get(start + n * 4..start + n * 4 + indices * 2)?;
    // Where each cluster's indices and faces begin.
    let begin = |i: usize| if i < clusters { u32_at(faces, 12 + i * 16 + 4).map(|v| ((v & 0xffff) as usize, (v >> 16) as usize)) } else { Some((indices, n)) };
    let mut out = Vec::new();
    for i in 0..clusters {
        let ((base, a), (_, b)) = (begin(i)?, begin(i + 1)?);
        for f in faces_at.get(a * 4..b * 4)?.chunks_exact(4) {
            let f = u32_at(f, 0)?;
            let mut c = [0; 3];
            for (k, c) in c.iter_mut().enumerate() {
                *c = u16_at(indices_at, (base + (f >> (7 * k) & 127) as usize) * 2)?;
                corners.get(usize::from(*c))?;
            }
            // Walls can't be seen from above.
            let [p, q, r] = c.map(|c| corners[usize::from(c)]);
            let turn = (i64::from(q.x) - i64::from(p.x)) * (i64::from(r.y) - i64::from(p.y)) - (i64::from(q.y) - i64::from(p.y)) * (i64::from(r.x) - i64::from(p.x));
            if turn.abs() > 12 {
                let code = usize::from(c[0]) * 4;
                out.push((c, u16::from(codes[code]) << 8 | u16::from(codes[code + 1])));
            }
        }
    }
    Some(compact(&corners, out))
}
/// Without the corners no face has.
fn compact(corners: &[Corner], mut faces: Vec<([u16; 3], u16)>) -> Shape {
    let mut to = vec![u16::MAX; corners.len()];
    let mut kept = Vec::new();
    for c in faces.iter_mut().flat_map(|f| &mut f.0) {
        let t = &mut to[usize::from(*c)];
        if *t == u16::MAX {
            *t = kept.len() as u16;
            kept.push(corners[usize::from(*c)]);
        }
        *c = *t;
    }
    Shape { corners: kept, faces }
}
/// All the shapes of one thing drawn.
fn drawable(read: Read, at: usize, from: [f32; 2], out: &mut Vec<Shape>) -> Option<()> {
    let head = bytes(read, at, 0x58)?;
    let lod = bytes(read, ptr(&head, 0x50)?, 0x10)?;
    for model in list(read, ptr(&lod, 0)?, usize::from(u16_at(&lod, 8)?).min(64))? {
        let model = bytes(read, model, 0x18)?;
        for part in list(read, ptr(&model, 8)?, usize::from(u16_at(&model, 0x10)?).min(256))? {
            let part = bytes(read, part, 0xa0)?;
            let dwords = |b: &[u8], at: usize| Some(u32_at(b, at)? as usize).filter(|n| (1..0x100_0000).contains(n)).map(|n| n * 4);
            let points = bytes(read, ptr(&part, 0x68)?, dwords(&part, 0x58)?)?;
            let clusters = bytes(read, ptr(&part, 0x40)?, 8)?;
            let holder = bytes(read, ptr(&clusters, 0)?, 0x20)?;
            let faces = bytes(read, ptr(&holder, 0x18)?, dwords(&holder, 8)?)?;
            let parts = bytes(read, ptr(&part, 0x90)?, 0x80)?;
            out.push(decode(&points, &faces, &parts, from)?);
        }
    }
    Some(())
}
fn gather(read: Read, dictionary: usize, index: usize) -> Option<Vec<Shape>> {
    let head = bytes(read, dictionary, 0x40)?;
    let mut out = Vec::new();
    for item in list(read, ptr(&head, 0x30)?, usize::from(u16_at(&head, 0x28)?).min(4096))? {
        drawable(read, item, middle(index), &mut out)?;
    }
    out.retain(|s| !s.faces.is_empty());
    Some(out)
}

type Key = (u8, u16);
#[derive(Default)]
pub struct Shapes {
    squares: HashMap<Key, Arc<Square>>,
    /// The tables of the title's squares, by layer, once found.
    tables: [Vec<usize>; 5],
    /// How often a square could not be read.
    refused: HashMap<Key, (usize, u8)>,
    file: Option<File>,
    /// Changes with every square that comes in.
    pub revision: u64,
}
const MAGIC: &[u8; 16] = b"shapes 1.0.2.1 1";
impl Shapes {
    /// Takes in what was kept, and keeps to the same file from now on.
    pub fn open(path: &Path) -> std::io::Result<Self> {
        let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        let mut all = Vec::new();
        file.read_to_end(&mut all)?;
        let mut shapes = Self::default();
        let good = if all.starts_with(MAGIC) { MAGIC.len() + shapes.load(&all[MAGIC.len()..]) } else { 0 };
        // What was cut off in the middle goes.
        file.set_len(good as u64)?;
        file.seek(std::io::SeekFrom::End(0))?;
        if good == 0 {
            file.write_all(MAGIC)?;
        }
        shapes.file = Some(file);
        Ok(shapes)
    }
    /// How much of it was whole.
    fn load(&mut self, all: &[u8]) -> usize {
        let mut at = 0;
        while let Some((key, n)) = u32_at(all, at).zip(u32_at(all, at + 4)) {
            let (layer, index) = ((key >> 16) as u8, (key & 0xffff) as usize);
            let Some(shapes) = all.get(at + 8..at + 8 + n as usize).and_then(unpack) else { break };
            if usize::from(layer) >= LAYERS.len() || index >= SQUARES {
                break;
            }
            // 0.2.0 kept some as empty that weren't loaded yet: those are read again.
            if !shapes.is_empty() {
                self.insert(layer, index, shapes);
            }
            at += 8 + n as usize;
        }
        at
    }
    fn insert(&mut self, layer: u8, index: usize, shapes: Vec<Shape>) {
        self.squares.insert((layer, index as u16), Arc::new(square(layer, index, shapes)));
        self.revision += 1;
    }
    /// How many squares of each layer there are.
    pub fn counts(&self) -> [usize; 5] {
        std::array::from_fn(|l| self.squares.keys().filter(|k| usize::from(k.0) == l).count())
    }
    pub fn has(&self, layer: u8, index: usize) -> bool {
        self.squares.contains_key(&(layer, index as u16))
    }
    /// The squares in a part of the world, the lowest layer first.
    pub fn within(&self, area: Area) -> Vec<Arc<Square>> {
        let mut found: Vec<_> = self.squares.iter().filter(|(_, s)| s.area[0] < area[2] && s.area[2] > area[0] && s.area[1] < area[3] && s.area[3] > area[1]).collect();
        found.sort_by_key(|(k, _)| **k);
        found.into_iter().map(|(_, s)| s.clone()).collect()
    }
    /// The squares the title has now that aren't known yet.
    pub fn look(&mut self, read: Read, base: usize) -> Vec<(u8, usize, usize)> {
        self.find(read, base);
        let mut new = Vec::new();
        for (l, table) in self.tables.iter().enumerate() {
            for (i, at) in table.iter().enumerate() {
                let key = (l as u8, i as u16);
                if self.squares.contains_key(&key) {
                    continue;
                }
                let Some(there) = bytes(read, at + 0x30, 8).and_then(|b| ptr(&b, 0)) else { continue };
                // The same thing isn't tried for ever; when it is loaded anew it is another.
                let tired = self.refused.get(&key).is_some_and(|(at, n)| *at == there && *n >= 5);
                if !tired && bytes(read, there, 8).and_then(|b| ptr(&b, 0)) == Some(base + READY) {
                    new.push((key.0, i, there));
                }
            }
        }
        new
    }
    fn find(&mut self, read: Read, base: usize) -> Option<()> {
        let map = bytes(read, ptr(&bytes(read, base + MAP, 8)?, 0)?, 0x140)?;
        for bucket in 0..(u32_at(&map, 0x128)? as usize).min(64) {
            let group = bytes(read, ptr(&map, 0x130)? + bucket * 0x310, 0x310)?;
            for e in (0..15).filter(|e| group[*e] < 0x80) {
                let at = 0x10 + e * 0x30;
                let Some(layer) = LAYERS.iter().position(|l| Some(*l) == u32_at(&group, at)) else { continue };
                if usize::from(u16_at(&group, at + 0x10)?) == SQUARES {
                    self.tables[layer] = list(read, ptr(&group, at + 8)?, SQUARES)?;
                }
            }
        }
        Some(())
    }
    /// Whether what was read is good; it is kept then. `read` is as in `look`, `there` from it.
    pub fn take(&mut self, layer: u8, index: usize, there: usize, shapes: Option<Vec<Shape>>) -> bool {
        let Some(shapes) = shapes.filter(|s| !s.is_empty()) else {
            let r = self.refused.entry((layer, index as u16)).or_default();
            *r = (there, if r.0 == there { r.1 + 1 } else { 1 });
            return false;
        };
        if let Some(file) = &mut self.file {
            let packed = pack(&shapes);
            let mut out = Vec::with_capacity(packed.len() + 8);
            out.extend((u32::from(layer) << 16 | index as u32).to_le_bytes());
            out.extend((packed.len() as u32).to_le_bytes());
            out.extend(packed);
            if file.write_all(&out).is_err() {
                // No room: go on without keeping any more.
                self.file = None;
            }
        }
        self.insert(layer, index, shapes);
        true
    }
    /// Where the title keeps a square's address, to see it is still there after reading.
    pub fn table(&self, layer: u8, index: usize) -> Option<usize> {
        self.tables[usize::from(layer)].get(index).map(|t| t + 0x30)
    }
}
/// Reads a square, without holding anything up. `None` if it went away or isn't as it should be.
pub fn fetch(read: Read, holder: usize, there: usize, index: usize) -> Option<Vec<Shape>> {
    let shapes = gather(read, there, index)?;
    (ptr(&bytes(read, holder, 8)?, 0) == Some(there)).then_some(shapes)
}

fn pack(shapes: &[Shape]) -> Vec<u8> {
    let mut out = Vec::new();
    for s in shapes {
        out.extend((s.corners.len() as u32).to_le_bytes());
        out.extend((s.faces.len() as u32).to_le_bytes());
        for c in &s.corners {
            out.extend([c.x, c.y, c.z].iter().flat_map(|v| v.to_le_bytes()));
        }
        for (f, code) in &s.faces {
            out.extend(f.iter().chain([code]).flat_map(|v| v.to_le_bytes()));
        }
    }
    out
}
fn unpack(mut b: &[u8]) -> Option<Vec<Shape>> {
    let mut shapes = Vec::new();
    while !b.is_empty() {
        let (n, m) = (u32_at(b, 0)? as usize, u32_at(b, 4)? as usize);
        let (corners, faces) = (b.get(8..8 + n * 6)?, b.get(8 + n * 6..8 + n * 6 + m * 8)?);
        let v = |b: &[u8], i: usize| u16::from_le_bytes([b[i * 2], b[i * 2 + 1]]);
        let corners: Vec<Corner> = corners.chunks_exact(6).map(|c| Corner { x: v(c, 0) as i16, y: v(c, 1) as i16, z: v(c, 2) as i16 }).collect();
        let faces: Vec<_> = faces.chunks_exact(8).map(|f| ([v(f, 0), v(f, 1), v(f, 2)], v(f, 3))).collect();
        if faces.iter().any(|(f, _)| f.iter().any(|i| usize::from(*i) >= n)) {
            return None;
        }
        shapes.push(Shape { corners, faces });
        b = &b[8 + n * 6 + m * 8..];
    }
    Some(shapes)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A square of land or whatever, from x to x and y to y in metres from the middle.
    pub fn flat(a: [f32; 4], z: f32, code: u16) -> Shape {
        let c = |x: f32, y: f32| Corner { x: (x / UNIT) as i16, y: (y / UNIT) as i16, z: (z / UNIT) as i16 };
        Shape { corners: vec![c(a[0], a[1]), c(a[2], a[1]), c(a[2], a[3]), c(a[0], a[3])], faces: vec![([0, 1, 2], code), ([0, 2, 3], code)] }
    }
    /// A shape as the title packs it: a unit triangle and one standing on edge.
    fn packed(axis: u32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let mut points = vec![0u8; 0x80];
        points[..4].copy_from_slice(&0x4042u32.to_le_bytes());
        for (at, v) in [(0x60, 100f32), (0x64, 200.), (0x68, 5.), (0x70, 0.001), (0x74, 0.001), (0x78, 0.01)] {
            points[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        points[0x6c] = axis as u8;
        for (a, c, d) in [(0u32, 0u32, 0u32), (70_000, 0, 0), (0, 80_000, 0), (0, 0, 900)] {
            let (a, c, d) = (a.to_le_bytes(), c.to_le_bytes(), d.to_le_bytes());
            points.extend([c[0], a[0], a[1], a[2], c[1], c[2], d[0], d[1]]);
        }
        let first = points.len() as u32;
        points.extend([0; 32]);
        points.extend([0x28, 5, 0, 0x28].repeat(4));
        let mut parts = vec![0x80u8; 0x80];
        for (i, v) in [(4, first), (24, first + 16), (25, first + 32)] {
            parts[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        // Two clusters: the second's corners start at index 3.
        let mut faces = Vec::new();
        for v in [0x8000_0002u32, 2, 6, 0, 0, 0, 0, 0, 3 | 1 << 16, 0, 0, 1 << 7 | 2 << 14, 1 << 7 | 2 << 14] {
            faces.extend(v.to_le_bytes());
        }
        for i in [0u16, 1, 2, 0, 1, 3] {
            faces.extend(i.to_le_bytes());
        }
        (points, faces, parts)
    }
    #[test]
    fn a_packed_shape_is_unpacked_and_its_walls_left_out() {
        let (p, f, o) = packed(2);
        let s = decode(&p, &f, &o, [100., 200.]).unwrap();
        assert_eq!(s.faces, [([0, 1, 2], 0x2805)]);
        assert_eq!(s.corners[1], Corner { x: 70 * 16, y: 0, z: 80 });
        assert_eq!(s.corners[2], Corner { x: 0, y: 80 * 16, z: 80 });
        // With another axis the shortest, the second face is the one lying flat.
        let (p, f, o) = packed(1);
        let s = decode(&p, &f, &o, [200., 5.]).unwrap();
        assert_eq!(s.corners.len(), 0, "{s:?}");
        for cut in 0..f.len() {
            decode(&p, &f[..cut], &o, [0.; 2]);
        }
        for cut in 0..p.len() {
            assert!(decode(&p[..cut], &f, &o, [0.; 2]).is_none());
        }
        let mut wild = f.clone();
        for i in 0..wild.len() {
            wild[i] ^= 0xff;
            decode(&p, &wild, &o, [0.; 2]);
            wild[i] ^= 0xff;
        }
    }
    /// A square copied out of the running title: layer and lengths, then each shape as packed.
    pub fn copied(path: &str, index: usize) -> Vec<Arc<Square>> {
        let file = std::fs::read(path).unwrap();
        let (mut b, mut layers) = (&file[..], vec![Vec::new(); 5]);
        while !b.is_empty() {
            let n: [usize; 4] = std::array::from_fn(|i| u32_at(b, i * 4).unwrap() as usize);
            let (p, rest) = b[16..].split_at(n[1]);
            let (f, rest) = rest.split_at(n[2]);
            let (o, rest) = rest.split_at(n[3]);
            layers[n[0]].push(decode(p, f, o, middle(index)).unwrap());
            b = rest;
        }
        layers.into_iter().enumerate().map(|(l, s)| Arc::new(square(l as u8, index, s))).collect()
    }
    #[test]
    fn empty_ones_kept_before_are_forgotten() {
        let whole = pack(&[Shape { corners: vec![Corner { x: 0, y: 0, z: 0 }; 3], faces: vec![([0, 1, 2], 5)] }]);
        let mut all = Vec::new();
        for (index, b) in [(285u32, &[][..]), (286, &whole[..])] {
            all.extend((3 << 16 | index).to_le_bytes());
            all.extend((b.len() as u32).to_le_bytes());
            all.extend(b);
        }
        let mut s = Shapes::default();
        assert_eq!(s.load(&all), all.len());
        assert!(!s.has(BUILDINGS, 285) && s.has(BUILDINGS, 286));
    }
    #[test]
    fn squares_are_where_the_title_has_them() {
        assert_eq!(place(267), [1024., 0., 2048., 1024.]);
        assert_eq!(place(0), [-14336., 12288., -13312., 13312.]);
    }
    #[test]
    fn what_is_known_is_kept_and_a_cut_file_mended() {
        let path = std::env::temp_dir().join(format!("phone-maps-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let shape = flat([-10., -20., 30., 40.], 2., 0x2805);
        let mut s = Shapes::open(&path).unwrap();
        assert!(s.take(LAND, 267, 1, Some(vec![shape.clone()])));
        assert!(!s.take(LAND, 268, 1, None));
        assert!(!s.take(LAND, 269, 1, Some(vec![])) && !s.has(LAND, 269), "nothing there is not known yet");
        assert!(s.take(BUILDINGS, 267, 1, Some(vec![shape.clone(), shape.clone()])));
        drop(s);
        let whole = std::fs::read(&path).unwrap();
        for cut in [whole.len(), whole.len() - 1, 20, 3, 0] {
            std::fs::write(&path, &whole[..cut]).unwrap();
            let mut s = Shapes::open(&path).unwrap();
            let there = usize::from(cut > 20) + usize::from(cut == whole.len());
            assert_eq!(s.counts().iter().sum::<usize>(), there);
            s.take(WATER, 1, 1, Some(vec![shape.clone()]));
            drop(s);
            let s = Shapes::open(&path).unwrap();
            assert_eq!(s.counts().iter().sum::<usize>(), there + 1);
            if there > 0 {
                let found = s.within([1550., 500., 1551., 501.]);
                assert_eq!((found.len(), &found[0].shapes[0], found[0].area), (there, &shape, [1526., 492., 1566., 552.]));
            }
        }
        std::fs::remove_file(&path).unwrap();
    }
    #[test]
    fn strange_memory_is_refused() {
        // Every address leads back to itself.
        let read = |at: usize, out: &mut [u8]| {
            for (i, b) in out.iter_mut().enumerate() {
                *b = ((at & !7) as u64 | 0x10000).to_le_bytes()[i % 8];
            }
            out.len() < 1 << 20
        };
        let mut s = Shapes::default();
        assert!(s.look(&read, 0x140000000).is_empty());
        assert!(fetch(&read, 0x20000, 0x20000, 3).is_none_or(|s| s.is_empty()));
        assert!(s.look(&|_, _| false, 0x140000000).is_empty());
    }
}
