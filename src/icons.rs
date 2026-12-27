// SPDX-License-Identifier: GPL-3.0-or-later
//! The icons of the title's own map: which there are, where, in which colours, and their pictures.
//! Everything is read from memory through a guarded reader; nothing here calls the title.
//!
//! Layouts are those of 1.0.2.1, checked in the running title on 2026-12-27. The order of a tile's
//! blocks is SW_4KB_S of AMD's addrlib (Copyright (C) 2007-2026 Advanced Micro Devices, Inc., MIT),
//! and the BC7 tables are the format's own; both as written down in PengVIn's source (GPL-3.0).
use std::collections::HashMap;

/// Reads memory; false if any of it can't be read.
pub type Read<'a> = &'a dyn Fn(usize, &mut [u8]) -> bool;

// --- Which icons there are ---

/// Points to the pool of icons.
const POOL: usize = 0x7bc6828;
const STRIDE: usize = 0x150;
/// Places are within this many metres of the middle; the compass points are beyond it.
const WORLD: f32 = 20000.;

/// The plate an icon stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    /// None: the picture lies on its place, with an edge of its own.
    Bare,
    /// A rounded square: shops, activities.
    Square,
    /// An octagon: gangs, pawnshops, jewellers.
    Octagon,
    /// A circle: missions.
    Circle,
}

/// How much of an icon is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Full,
    /// A small square in the colour of the plate.
    Small,
    Hidden,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    /// The title's handle of the blip.
    pub id: u32,
    /// The picture: a hash for [`Art`].
    pub sprite: u32,
    /// In metres, east and north.
    pub at: [f32; 2],
    pub plate: [u8; 3],
    pub glyph: [u8; 3],
    pub on_plate: bool,
    pub shape: Plate,
    pub style: u32,
    pub category: u32,
    pub scale: f32,
    /// Icons of a higher layer lie over the others.
    pub layer: u8,
    /// Below this zoom it is the small square, and below the second it isn't shown. The title's own
    /// numbers, on its own scale: see [`Icon::look`].
    pub small_below: f32,
    pub hidden_below: f32,
}

impl Icon {
    /// The look at a zoom on the title's scale. How that scale follows from pixels a metre isn't
    /// known; the map's flat view as it opens is somewhere from 0.1 to 0.4 ([`FLAT`]), and closer
    /// up, where the food places have their pictures, it is from 0.4 to 0.5.
    pub fn look(&self, zoom: f32) -> Look {
        if zoom < self.hidden_below {
            Look::Hidden
        } else if zoom < self.small_below {
            Look::Small
        } else {
            Look::Full
        }
    }
}

/// A zoom that gives every icon the look it has in the map's flat view.
pub const FLAT: f32 = 0.25;

/// The icons, in the order to draw them.
#[derive(Debug, Default, PartialEq)]
pub struct Icons {
    pub icons: Vec<Icon>,
    /// Ids of blips without a place in memory (things that aren't in the world at the moment).
    pub unplaced: Vec<u32>,
}

fn bytes<const N: usize>(read: Read, at: usize) -> Option<[u8; N]> {
    let mut b = [0; N];
    (at > 0xffff && at.checked_add(N)? < 1 << 47 && read(at, &mut b)).then_some(b)
}
fn many(read: Read, at: usize, len: usize) -> Option<Vec<u8>> {
    let mut b = vec![0; len];
    (at > 0xffff && at.checked_add(len)? < 1 << 47 && read(at, &mut b)).then_some(b)
}
fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn u64_at(b: &[u8], at: usize) -> usize {
    u32_at(b, at) as usize | (u32_at(b, at + 4) as usize) << 32
}
fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

/// Every icon the map would show, wherever the map stands. Places not discovered yet are included.
/// None if the pool isn't there or looks strange.
pub fn read(read: Read, base: usize) -> Option<Icons> {
    let pool = u64_at(&bytes::<8>(read, base.checked_add(POOL)?)?, 0);
    let head = bytes::<0x38>(read, pool)?;
    let (blips, room) = (u64_at(&head, 0), u32_at(&head, 0xc) as usize);
    let (flags, mask) = (u64_at(&head, 0x28), u32_at(&head, 0x30));
    if u32_at(&head, 8) as usize != STRIDE || room > 20000 || mask == 0 {
        return None;
    }
    let flags = many(read, flags, room * 4)?;
    let mut found = Icons::default();
    let mut rules = HashMap::new();
    for slot in 0..room {
        let flag = u32_at(&flags, slot * 4);
        if flag & mask != mask || flag >> 31 != 0 {
            continue;
        }
        let Some(b) = bytes::<STRIDE>(read, blips.wrapping_add(slot * STRIDE)) else { continue };
        let id = u32_at(&b, 0x140);
        let category = u32_at(&b, 0x110);
        // Category 0: patterns the title copies its icons from. -88: never in this kind of view.
        let never = u32_at(&b, 0x8c) as i32 == -88 && u32_at(&b, 0x90) as i32 == -88;
        if id != (slot as u32) << 8 | flag >> 24
            || b[0x114] & 1 == 0
            || b[0x14a] != 0
            || category == 0
            || never
        {
            continue;
        }
        let Some(picture) = bytes::<12>(read, u64_at(&b, 0x128)) else { continue };
        let sprite = u32_at(&picture, 8);
        let from = [f32_at(&b, 0xd0), f32_at(&b, 0xd4)];
        let beside = offset(read, base, u64_at(&b, 0xb0)).unwrap_or_default();
        let at = [from[0] + beside[0], from[1] + beside[1]];
        // The compass points and you have no picture in the pack, or a place out of the world.
        if sprite == 0 || !at.iter().all(|v| v.abs() < WORLD) {
            continue;
        }
        if from == [0.; 2] {
            found.unplaced.push(id);
            continue;
        }
        let shape = match bytes::<0x58>(read, u64_at(&b, 0xe0)).map(|d| u32_at(&d, 0x54)) {
            Some(SQUARE) => Plate::Square,
            Some(OCTAGON) => Plate::Octagon,
            Some(CIRCLE) => Plate::Circle,
            _ => Plate::Bare,
        };
        let rule = u64_at(&b, 0x138);
        let (small_below, hidden_below) =
            *rules.entry(rule).or_insert_with(|| zoom_rule(read, rule).unwrap_or((0., 0.)));
        let scale = f32_at(&b, 0xe8);
        found.icons.push(Icon {
            id,
            sprite,
            at,
            plate: [b[0xf4], b[0xf5], b[0xf6]],
            glyph: [b[0xf0], b[0xf1], b[0xf2]],
            on_plate: shape != Plate::Bare,
            shape,
            style: u32_at(&b, 0x88),
            category,
            scale: if (0.1..=10.).contains(&scale) { scale } else { 1. },
            layer: b[0x119],
            small_below,
            hidden_below,
        });
    }
    // Low layers first, and in a layer from north to south.
    found.icons.sort_by(|a, b| a.layer.cmp(&b.layer).then(b.at[1].total_cmp(&a.at[1])));
    Some(found)
}

/// Icons of a place (pawnshops, gangs) can stand a little beside its middle: how far. Whatever
/// carries the icon says so with a function of its own, and in all kinds but one it says 0.
fn offset(read: Read, base: usize, carrier: usize) -> Option<[f32; 2]> {
    const BESIDE: usize = 0x6286b0;
    let c = bytes::<16>(read, carrier)?;
    let function = u64_at(&bytes::<8>(read, u64_at(&c, 0).checked_add(0x30)?)?, 0);
    let by = [f32_at(&c, 8), f32_at(&c, 12)];
    (function == base.checked_add(BESIDE)? && by.iter().all(|v| v.abs() < 2000.)).then_some(by)
}

const SQUARE: u32 = name_hash("blip_location_bg");
const OCTAGON: u32 = name_hash("blip_gang_bg");
const CIRCLE: u32 = name_hash("blip_mission_bg");

/// Where an icon becomes the small square, and where it goes.
fn zoom_rule(read: Read, at: usize) -> Option<(f32, f32)> {
    let step = bytes::<12>(read, u64_at(&bytes::<8>(read, at)?, 0))?;
    let (small, hidden) = (f32_at(&step, 4), f32_at(&step, 8));
    (u32_at(&step, 0) != 0 && (0. ..=1.).contains(&small) && (0. ..=small).contains(&hidden))
        .then_some((small, hidden))
}

/// The title's hash of a (lower case) name.
pub const fn name_hash(name: &str) -> u32 {
    let (name, mut h, mut i) = (name.as_bytes(), 0u32, 0);
    while i < name.len() {
        h = h.wrapping_add(name[i] as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

// --- Their pictures ---

/// The store of texture packs, and the hash of the map icons' pack in it.
const STORE: usize = 0xab42e88;
const PACK: u64 = 0x6d1cc0f2d54799bb;
const BC7: u8 = 98;
/// A tile is 64 by 64 pixels.
const TILE: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// The pictures of the icons. [`Art::load`] takes what is missing from memory (a few milliseconds
/// for all of the map; fine on another thread); [`Art::get`] only looks.
#[derive(Default)]
pub struct Art {
    /// The pixels as they are in memory (a tile each) and decoded.
    pictures: HashMap<u32, (Vec<u8>, Picture)>,
}

impl Art {
    pub fn get(&self, sprite: u32) -> Option<&Picture> {
        self.pictures.get(&sprite).map(|p| &p.1)
    }

    /// Loads those of `wanted` it doesn't have yet, and says how many it got. They are only in
    /// memory while the title has the pack loaded, so try again later if some are missing.
    pub fn load(
        &mut self,
        read: Read,
        base: usize,
        wanted: impl IntoIterator<Item = u32>,
    ) -> usize {
        let mut missing: Vec<u32> =
            wanted.into_iter().filter(|s| *s != 0 && !self.pictures.contains_key(s)).collect();
        missing.sort_unstable();
        missing.dedup();
        if missing.is_empty() {
            return 0;
        }
        let Some(places) = places(read, base) else { return 0 };
        let before = self.pictures.len();
        for sprite in missing {
            if let Some(tile) = places.get(&sprite).and_then(|&at| many(read, at, TILE)) {
                self.add(sprite, tile);
            }
        }
        self.pictures.len() - before
    }

    fn add(&mut self, sprite: u32, tile: Vec<u8>) {
        if let Some(picture) = decode(&tile) {
            self.pictures.insert(sprite, (tile, picture));
        }
    }

    /// All pictures as bytes, 4 KB each.
    pub fn save(&self) -> Vec<u8> {
        let mut out = b"ICONS001".to_vec();
        let mut all: Vec<_> = self.pictures.iter().collect();
        all.sort_unstable_by_key(|p| p.0);
        for (sprite, (tile, _)) in all {
            out.extend(sprite.to_le_bytes());
            out.extend(tile);
        }
        out
    }

    /// The pictures of [`Art::save`]; none if the bytes are something else.
    pub fn restore(saved: &[u8]) -> Self {
        let mut art = Self::default();
        if let Some(rest) = saved.strip_prefix(b"ICONS001") {
            for one in rest.as_chunks::<{ 4 + TILE }>().0.iter().take(4096) {
                art.add(u32_at(one, 0), one[4..].to_vec());
            }
        }
        art
    }
}

/// Where each 64 by 64 picture of the pack is.
///
/// The textures themselves don't say: PengVIn puts numbers of its own there. But the pack knows its
/// memory pages, and the pictures lie in them without gaps, the largest first and otherwise by name
/// from z to a.
fn places(read: Read, base: usize) -> Option<HashMap<u32, usize>> {
    let pack = pack(read, base)?;
    let head = bytes::<0x40>(read, pack)?;
    let count = u16_at(&head, 0x28) as usize;
    if count == 0 || count > 8192 || u16_at(&head, 0x38) as usize != count {
        return None;
    }
    let hashes = many(read, u64_at(&head, 0x20), count * 4)?;
    let textures = many(read, u64_at(&head, 0x30), count * 8)?;
    let mut all = Vec::with_capacity(count);
    for i in 0..count {
        let t = bytes::<0x40>(read, u64_at(&textures, i * 8))?;
        // One that can't be read or named would move all after it, so it is all or nothing.
        let size = (u16_at(&t, 0xc) & 0xfff) as usize * u32_at(&t, 8) as usize;
        if size == 0 || !size.is_multiple_of(TILE) || size > 1 << 24 || t[0x3f] != BC7 {
            return None;
        }
        let name = bytes::<64>(read, u64_at(&t, 0x30))?;
        let name = name[8..].split(|&c| c == 0).next()?.to_vec();
        let hash = u32_at(&hashes, i * 4);
        if name_hash(std::str::from_utf8(&name).ok()?) != hash {
            return None;
        }
        let icon = size == TILE && [u16_at(&t, 0x38), u16_at(&t, 0x3a)] == [64, 64];
        all.push((size, name, hash, icon));
    }
    all.sort_unstable_by(|a, b| (b.0, &b.1).cmp(&(a.0, &a.1)));
    let pages = pages(read, u64_at(&head, 8), all.iter().map(|t| t.0).sum())?;
    let mut places = HashMap::new();
    let mut from = 0;
    for (size, _, hash, icon) in all {
        if icon {
            // Tiles never cross from one stretch of pages to the next: both are whole 4 KB.
            let mut offset = from;
            for &(at, len) in &pages {
                if offset < len {
                    places.insert(hash, at + offset);
                    break;
                }
                offset -= len;
            }
        }
        from += size;
    }
    Some(places)
}

/// Finds the pack in the store by its hash.
fn pack(read: Read, base: usize) -> Option<usize> {
    let store = bytes::<0xa0>(read, base.checked_add(STORE)?)?;
    let buckets = u32_at(&store, 0x98);
    if buckets == 0 {
        return None;
    }
    let bucket = (PACK % u64::from(buckets)) as usize;
    let mut next = u32_at(&bytes::<4>(read, u64_at(&store, 0x90).checked_add(bucket * 4)?)?, 0);
    for _ in 0..64 {
        if next == u32::MAX {
            return None;
        }
        let entry = bytes::<16>(read, u64_at(&store, 0x80).checked_add(next as usize * 16)?)?;
        if u64_at(&entry, 0) as u64 == PACK {
            let slot = (u32_at(&entry, 8) & 0x3f_ffff) as usize;
            let slot = u64_at(&store, 0x38).checked_add(slot * u32_at(&store, 0x40) as usize)?;
            return Some(u64_at(&bytes::<8>(read, slot)?, 0)).filter(|&p| p != 0);
        }
        next = u32_at(&entry, 12);
    }
    None
}

/// The stretches of memory (address, length) that hold a pack's pixels, `total` bytes in all.
///
/// The map lists 64 KB pages (address, with their number in the low bits) and with each a rest of
/// 4 KB pages (their number in the top byte): first those of the structures, then of the pixels.
fn pages(read: Read, map: usize, total: usize) -> Option<Vec<(usize, usize)>> {
    let map = bytes::<0x90>(read, map)?;
    let entries: Vec<[(usize, usize); 2]> = (1..9)
        .map(|i| (u64_at(&map, i * 16), u64_at(&map, i * 16 + 8)))
        .map(|(large, small)| {
            let mask = 0xffff_ffff_f000;
            [(large & mask & !0xffff, (large & 0xffff) << 16), (small & mask, (small >> 56) << 12)]
        })
        .collect();
    // The number of entries of each kind isn't understood, so take those that add up exactly.
    (1..entries.len()).find_map(|from| {
        let mut sum = 0;
        for to in from..entries.len() {
            sum += entries[to][0].1 + entries[to][1].1;
            if sum >= total {
                let run = entries[from..=to].iter().flatten().copied().filter(|p| p.1 > 0);
                return (sum == total).then(|| run.collect());
            }
        }
        None
    })
}

/// A tile as a picture; None if its bytes aren't BC7.
fn decode(tile: &[u8]) -> Option<Picture> {
    let mut rgba = vec![0; 64 * 64 * 4];
    for by in 0..16 {
        for bx in 0..16 {
            let bit = |v: usize, from: usize, to: usize| (v >> from & 1) << to;
            // y0 y1 x0 x1 y2 x2 y3 x3, from the lowest bit up.
            let at = bit(by, 0, 0) | bit(by, 1, 1) | bit(bx, 0, 2) | bit(bx, 1, 3);
            let at = at | bit(by, 2, 4) | bit(bx, 2, 5) | bit(by, 3, 6) | bit(bx, 3, 7);
            let texels = decode_block(tile.get(at * 16..at * 16 + 16)?.try_into().ok()?)?;
            for (i, texel) in texels.iter().enumerate() {
                let to = ((by * 4 + i / 4) * 64 + bx * 4 + i % 4) * 4;
                rgba[to..to + 4].copy_from_slice(texel);
            }
        }
    }
    Some(Picture { w: 64, h: 64, rgba })
}

/// Which texels belong to the second of two parts, one bit each.
const PARTS2: [u16; 64] = [
    0xcccc, 0x8888, 0xeeee, 0xecc8, 0xc880, 0xfeec, 0xfec8, 0xec80, 0xc800, 0xffec, 0xfe80, 0xe800,
    0xffe8, 0xff00, 0xfff0, 0xf000, 0xf710, 0x008e, 0x7100, 0x08ce, 0x008c, 0x7310, 0x3100, 0x8cce,
    0x088c, 0x3110, 0x6666, 0x366c, 0x17e8, 0x0ff0, 0x718e, 0x399c, 0xaaaa, 0xf0f0, 0x5a5a, 0x33cc,
    0x3c3c, 0x55aa, 0x9696, 0xa55a, 0x73ce, 0x13c8, 0x324c, 0x3bdc, 0x6996, 0xc33c, 0x9966, 0x0660,
    0x0272, 0x04e4, 0x4e40, 0x2720, 0xc936, 0x936c, 0x39c6, 0x639c, 0x9336, 0x9cc6, 0x817e, 0xe718,
    0xccf0, 0x0fcc, 0x7744, 0xee22,
];
/// Which of three parts a texel belongs to, two bits each.
const PARTS3: [u32; 64] = [
    0xaa685050, 0x6a5a5040, 0x5a5a4200, 0x5450a0a8, 0xa5a50000, 0xa0a05050, 0x5555a0a0, 0x5a5a5050,
    0xaa550000, 0xaa555500, 0xaaaa5500, 0x90909090, 0x94949494, 0xa4a4a4a4, 0xa9a59450, 0x2a0a4250,
    0xa5945040, 0x0a425054, 0xa5a5a500, 0x55a0a0a0, 0xa8a85454, 0x6a6a4040, 0xa4a45000, 0x1a1a0500,
    0x0050a4a4, 0xaaa59090, 0x14696914, 0x69691400, 0xa08585a0, 0xaa821414, 0x50a4a450, 0x6a5a0200,
    0xa9a58000, 0x5090a0a8, 0xa8a09050, 0x24242424, 0x00aa5500, 0x24924924, 0x24499224, 0x50a50a50,
    0x500aa550, 0xaaaa4444, 0x66660000, 0xa5a0a5a0, 0x50a050a0, 0x69286928, 0x44aaaa44, 0x66666600,
    0xaa444444, 0x54a854a8, 0x95809580, 0x96969600, 0xa85454a8, 0x80959580, 0xaa141414, 0x96960000,
    0xaaaa1414, 0xa05050a0, 0xa0a5a5a0, 0x96000000, 0x40804080, 0xa9a8a9a8, 0xaaaaaa44, 0x2a4a5254,
];
/// The texel of the second of two parts whose index is a bit short.
const SHORT2: [u8; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 2, 8, 2, 2, 8, 8, 15, 2, 8,
    2, 2, 8, 8, 2, 2, 15, 15, 6, 8, 2, 8, 15, 15, 2, 8, 2, 2, 2, 15, 15, 6, 6, 2, 6, 8, 15, 15, 2,
    2, 15, 15, 15, 15, 15, 2, 2, 15,
];
/// The same for the second and third of three parts.
const SHORT3: [[u8; 64]; 2] = [
    [
        3, 3, 15, 15, 8, 3, 15, 15, 8, 8, 6, 6, 6, 5, 3, 3, 3, 3, 8, 15, 3, 3, 6, 10, 5, 8, 8, 6,
        8, 5, 15, 15, 8, 15, 3, 5, 6, 10, 8, 15, 15, 3, 15, 5, 15, 15, 15, 15, 3, 15, 5, 5, 5, 8,
        5, 10, 5, 10, 8, 13, 15, 12, 3, 3,
    ],
    [
        15, 8, 8, 3, 15, 15, 3, 8, 15, 15, 15, 15, 15, 15, 15, 8, 15, 8, 15, 3, 15, 8, 15, 8, 3,
        15, 6, 10, 15, 15, 10, 8, 15, 3, 15, 10, 10, 8, 9, 10, 6, 15, 8, 15, 3, 6, 6, 8, 15, 3, 15,
        15, 15, 15, 15, 15, 15, 15, 15, 15, 3, 15, 15, 8,
    ],
];

/// Each mode: parts, bits of the partition, of the rotation, of the index choice, of a colour, of
/// alpha, low bits (1 for each end, 2 for each part), bits of an index and of the second one.
const MODES: [[u8; 9]; 8] = [
    [3, 4, 0, 0, 4, 0, 1, 3, 0],
    [2, 6, 0, 0, 6, 0, 2, 3, 0],
    [3, 6, 0, 0, 5, 0, 0, 2, 0],
    [2, 6, 0, 0, 7, 0, 1, 2, 0],
    [1, 0, 2, 1, 5, 6, 0, 2, 3],
    [1, 0, 2, 0, 7, 8, 0, 2, 2],
    [1, 0, 0, 0, 7, 7, 1, 4, 0],
    [2, 6, 0, 0, 5, 5, 1, 2, 0],
];

/// The 16 texels of a BC7 block; None for the mode that doesn't exist.
fn decode_block(block: [u8; 16]) -> Option<[[u8; 4]; 16]> {
    let mode = block[0].trailing_zeros();
    let [parts, partition, rotation, choice, colour, alpha, low, index, index2] =
        *MODES.get(mode as usize)?;
    let mut bits = u128::from_le_bytes(block) >> (mode + 1);
    let mut take = |n: u8| {
        let v = bits as u32 & ((1 << n) - 1);
        bits >>= n;
        v
    };
    let (partition, rotation, swapped) =
        (take(partition) as usize, take(rotation) as usize, take(choice) == 1);
    let ends = parts as usize * 2;
    let mut end = [[255u32; 4]; 6];
    for channel in 0..4 {
        let n = if channel < 3 { colour } else { alpha };
        if n > 0 {
            end[..ends].iter_mut().for_each(|e| e[channel] = take(n));
        }
    }
    let mut lows = [0; 6];
    for i in 0..ends {
        lows[i] = match low {
            1 => take(1),
            2 if i % 2 == 0 => take(1),
            2 => lows[i - 1],
            _ => 0,
        };
    }
    for (e, low_bit) in end[..ends].iter_mut().zip(lows) {
        for (channel, v) in e.iter_mut().enumerate() {
            let mut n = if channel < 3 { colour } else { alpha };
            if n == 0 {
                continue;
            }
            if low > 0 {
                *v = *v << 1 | low_bit;
                n += 1;
            }
            *v <<= 8 - n;
            *v |= *v >> n;
        }
    }
    let part = |i: usize| match parts {
        2 => (PARTS2[partition] >> i & 1) as usize,
        3 => (PARTS3[partition] >> (2 * i) & 3) as usize,
        _ => 0,
    };
    let short = |i: usize| {
        i == 0
            || parts == 2 && SHORT2[partition] as usize == i
            || parts == 3 && SHORT3.iter().any(|s| s[partition] as usize == i)
    };
    let first: [u32; 16] = std::array::from_fn(|i| take(index - u8::from(short(i))));
    let second: [u32; 16] = std::array::from_fn(|i| match index2 {
        0 => 0,
        n => take(n - u8::from(i == 0)),
    });
    let weight = |i: u32, bits: u8| match bits {
        2 => [0, 21, 43, 64][i as usize],
        3 => [0, 9, 18, 27, 37, 46, 55, 64][i as usize],
        _ => [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64][i as usize],
    };
    Some(std::array::from_fn(|i| {
        let one = weight(first[i], index);
        let other = if index2 == 0 { one } else { weight(second[i], index2) };
        let (rgb, a) = if swapped { (other, one) } else { (one, other) };
        let (from, to) = (end[part(i) * 2], end[part(i) * 2 + 1]);
        let mut texel: [u8; 4] = std::array::from_fn(|c| {
            let w = if c < 3 { rgb } else { a };
            ((from[c] * (64 - w) + to[c] * w + 32) >> 6) as u8
        });
        if rotation > 0 {
            texel.swap(rotation - 1, 3);
        }
        texel
    }))
}

// --- Drawing ---

use crate::draw::Canvas;
#[cfg(test)]
const W: usize = 512;
#[cfg(test)]
const H: usize = 1024;
/// The title's plates are 66 texels wide in a picture drawn at half its size, so 33 pixels on a
/// screen of 1440 lines; everything below is in those texels, from the middle of the plate.
const WIDE: f32 = 66.;
/// The tip of the plate's tail, which is on the place itself.
const TIP: f32 = 45.5;

/// A colour of the title as the phone needs it: as the map shows it on the screen (measured), and
/// lightened like the rest of the map.
fn lit(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| ((10. + 0.76 * v) * 1.4).min(255.))
}

fn blend(target: &mut Canvas, x: usize, y: usize, colour: [f32; 3], a: f32) {
    if let Some(p) = target.px.get_mut((y * target.w + x) * 4..(y * target.w + x) * 4 + 4) {
        for (to, from) in p.iter_mut().zip(colour) {
            *to = (*to as f32 + (from - *to as f32) * a).round() as u8;
        }
        p[3] = p[3].max((a * 255.) as u8);
    }
}

/// Distance to the edge of a plate with its tail, below 0 inside.
fn plate_edge(shape: Plate, x: f32, y: f32) -> f32 {
    let ax = x.abs();
    let rounded = |half: f32, r: f32| {
        let (qx, qy) = (ax - half + r, y.abs() - half + r);
        qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - r
    };
    let body = match shape {
        Plate::Circle => x.hypot(y) - 33.5,
        Plate::Octagon => {
            rounded(33., 3.).max((ax + y.abs() - 48.5) * std::f32::consts::FRAC_1_SQRT_2)
        }
        _ => rounded(33., 16.),
    };
    let tail = ((ax + y - TIP) * std::f32::consts::FRAC_1_SQRT_2).max(20. - y);
    body.min(tail)
}

/// Calls `paint` for the pixels of the screen around a place, with their texel from there.
fn around([w, h]: [usize; 2], at: [f32; 2], texel: f32, reach: f32, mut paint: impl FnMut(usize, usize, f32, f32)) {
    let span = |v: f32, end: usize| {
        let (from, to) = (v - reach * texel - 1., v + reach * texel + 2.);
        (from.clamp(0., end as f32) as usize, to.clamp(0., end as f32) as usize)
    };
    let ((x0, x1), (y0, y1)) = (span(at[0], w), span(at[1], h));
    for y in y0..y1 {
        for x in x0..x1 {
            paint(x, y, (x as f32 + 0.5 - at[0]) / texel, (y as f32 + 0.5 - at[1]) / texel);
        }
    }
}

fn usable(target: &Canvas, at: [f32; 2], size: f32) -> bool {
    target.px.len() == target.w * target.h * 4 && at.iter().all(|v| v.is_finite()) && size > 0. && size <= 512.
}

/// Draws an icon whole on the screen. `at` is its place on the screen: the tip of
/// the plate, or the middle of an icon without one. `size` is the width of a plate in pixels.
pub fn draw(target: &mut Canvas, at: [f32; 2], icon: &Icon, picture: Option<&Picture>, size: f32) {
    let size = size * icon.scale;
    if !usable(target, at, size) {
        return;
    }
    let texel = size / WIDE;
    let fill = icon.plate.map(f32::from);
    let mut middle = at;
    if icon.on_plate {
        middle[1] -= TIP * texel;
        around([target.w, target.h], middle, texel, TIP + 2., |x, y, u, v| {
            let edge = plate_edge(icon.shape, u, v);
            let inside = |d: f32| (0.5 - (edge + d) * texel).clamp(0., 1.);
            // A dark edge, a light one, and the face a little darker, but not at the tail.
            let face = inside(6.) * (0.5 - (v - 27.) * texel).clamp(0., 1.);
            let shade = inside(3.2) * (1. - 0.1 * face);
            blend(target, x, y, lit(fill.map(|c| c * shade)), inside(0.));
        });
    }
    let Some(picture) = picture.filter(|p| p.w > 0 && p.h > 0 && p.rgba.len() == p.w * p.h * 4)
    else {
        // No picture: a dot on the plate, or a round marker.
        let (r, edge) = if icon.on_plate { (10., 0.) } else { (18., 3.2) };
        let dot = if icon.on_plate { icon.glyph.map(f32::from) } else { fill };
        around([target.w, target.h], middle, texel, r + 1., |x, y, u, v| {
            let inside = |r: f32| (0.5 + (r - u.hypot(v)) * texel).clamp(0., 1.);
            blend(target, x, y, lit(dot.map(|c| c * inside(r - edge))), inside(r));
        });
        return;
    };
    let tint = icon.glyph.map(|c| f32::from(c) / 255.);
    let half = picture.w.max(picture.h) as f32 / 2.;
    around([target.w, target.h], middle, texel, half.min(64.), |x, y, u, v| {
        // Four looks a pixel, each between four texels.
        let mut sum = [0.; 4];
        for (dx, dy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
            let u = u + dx / texel + picture.w as f32 / 2.;
            let v = v + dy / texel + picture.h as f32 / 2.;
            sample(picture, u, v, &mut sum);
        }
        if sum[3] > 0. {
            let colour = std::array::from_fn(|c| sum[c] / sum[3] * tint[c]);
            blend(target, x, y, lit(colour), (sum[3] / (4. * 255.)).min(1.));
        }
    });
}

/// Adds the colour (times its alpha) at a point of a picture.
fn sample(p: &Picture, u: f32, v: f32, sum: &mut [f32; 4]) {
    let (u, v) = (u - 0.5, v - 0.5);
    let (x, y) = (u.floor(), v.floor());
    for (i, j) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
        let (px, py) = (x + i, y + j);
        if px < 0. || py < 0. || px >= p.w as f32 || py >= p.h as f32 {
            continue;
        }
        let part = (1. - (u - px).abs()) * (1. - (v - py).abs());
        let t = &p.rgba[(py as usize * p.w + px as usize) * 4..][..4];
        let a = part * f32::from(t[3]);
        (0..3).for_each(|c| sum[c] += a * f32::from(t[c]));
        sum[3] += a;
    }
}

/// Draws the small square an icon is from further away; `at` and `size` as for [`draw`]. Like the
/// title's, it hangs above the place as a plate of half the size would (measured).
pub fn draw_small(target: &mut Canvas, at: [f32; 2], icon: &Icon, size: f32) {
    let size = size * icon.scale;
    if !usable(target, at, size) {
        return;
    }
    let texel = size / WIDE;
    let mut middle = at;
    if icon.on_plate {
        middle[1] -= TIP / 2. * texel;
    }
    around([target.w, target.h], middle, texel, 14., |x, y, u, v| {
        let (qx, qy) = (u.abs() - 7.5, v.abs() - 7.5);
        let edge = qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - 5.;
        let inside = |d: f32| (0.5 - (edge + d) * texel).clamp(0., 1.);
        blend(target, x, y, lit(icon.plate.map(|c| f32::from(c) * 0.9 * inside(2.))), inside(0.));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, collections::BTreeMap};

    /// Memory made of pieces.
    #[derive(Default)]
    struct Memory(BTreeMap<usize, Vec<u8>>);

    impl Memory {
        fn put(&mut self, at: usize, b: &[u8]) {
            self.0.insert(at, b.to_vec());
        }
        /// Copies what it can; pieces may follow each other.
        fn read(&self, at: usize, out: &mut [u8]) -> bool {
            let mut done = 0;
            while done < out.len() {
                let here = at + done;
                let Some((start, piece)) = self.0.range(..=here).next_back() else { return false };
                let Some(rest) = piece.get(here - start..).filter(|r| !r.is_empty()) else {
                    return false;
                };
                let n = rest.len().min(out.len() - done);
                out[done..done + n].copy_from_slice(&rest[..n]);
                done += n;
            }
            true
        }
    }

    const BASE: usize = 0x1_4000_0000;
    const BLIPS: usize = 0x20_0000;

    fn set(b: &mut [u8], at: usize, v: &[u8]) {
        b[at..at + v.len()].copy_from_slice(v);
    }

    /// A pool with one icon in slot 5, changed by `change`.
    fn pool(change: impl Fn(&mut [u8])) -> Memory {
        let mut m = Memory::default();
        m.put(BASE + POOL, &0x10_0000usize.to_le_bytes());
        let mut head = [0; 0x38];
        set(&mut head, 0, &BLIPS.to_le_bytes());
        set(&mut head, 8, &(STRIDE as u32).to_le_bytes());
        set(&mut head, 0xc, &8u32.to_le_bytes());
        set(&mut head, 0x28, &0x11_0000usize.to_le_bytes());
        set(&mut head, 0x30, &0xff_ffffu32.to_le_bytes());
        m.put(0x10_0000, &head);
        let mut flags = [0; 32];
        set(&mut flags, 20, &0x01ff_ffffu32.to_le_bytes());
        m.put(0x11_0000, &flags);
        let mut b = vec![0; STRIDE];
        set(&mut b, 0x8c, &(-5i32).to_le_bytes());
        set(&mut b, 0xd0, &1569.4f32.to_le_bytes());
        set(&mut b, 0xd4, &229.8f32.to_le_bytes());
        set(&mut b, 0xe0, &0x12_0000usize.to_le_bytes());
        set(&mut b, 0xe8, &1f32.to_le_bytes());
        set(&mut b, 0xf0, &0xff11_1111u32.to_le_bytes());
        set(&mut b, 0xf4, &0xffd5_daffu32.to_le_bytes());
        set(&mut b, 0x110, &0x3ddb_bb72u32.to_le_bytes());
        set(&mut b, 0x114, &0x1893u32.to_le_bytes());
        set(&mut b, 0x128, &0x13_0000usize.to_le_bytes());
        set(&mut b, 0x138, &0x14_0000usize.to_le_bytes());
        set(&mut b, 0x140, &0x501u32.to_le_bytes());
        change(&mut b);
        m.put(BLIPS, &vec![0; STRIDE * 5]);
        m.put(BLIPS + STRIDE * 5, &b);
        let mut drawn = [0; 0x58];
        set(&mut drawn, 0x54, &SQUARE.to_le_bytes());
        m.put(0x12_0000, &drawn);
        let mut picture = [0; 12];
        set(&mut picture, 8, &0x3b82_b0c7u32.to_le_bytes());
        m.put(0x13_0000, &picture);
        m.put(0x14_0000, &0x15_0000usize.to_le_bytes());
        let mut rule = [1; 12];
        set(&mut rule, 4, &0.4f32.to_le_bytes());
        set(&mut rule, 8, &0.1f32.to_le_bytes());
        m.put(0x15_0000, &rule);
        m
    }

    fn icons(m: &Memory) -> Option<Icons> {
        read(&|at, out| m.read(at, out), BASE)
    }

    #[test]
    fn an_icon_is_read_with_its_place_colours_and_zoom_rule() {
        let found = icons(&pool(|_| {})).unwrap();
        let [icon] = &found.icons[..] else { panic!("{found:?}") };
        assert_eq!((icon.id, icon.sprite, icon.at), (0x501, 0x3b82b0c7, [1569.4, 229.8]));
        assert_eq!((icon.plate, icon.glyph), ([255, 218, 213], [17; 3]));
        assert_eq!((icon.shape, icon.on_plate), (Plate::Square, true));
        let looks = [0.05, FLAT, 0.45].map(|z| icon.look(z));
        assert_eq!(looks, [Look::Hidden, Look::Small, Look::Full]);
    }

    #[test]
    fn an_icon_beside_its_place_is_put_there() {
        let mut m = pool(|b| set(b, 0xb0, &0x16_0000usize.to_le_bytes()));
        let mut carrier = [0; 16];
        set(&mut carrier, 0, &0x17_0000usize.to_le_bytes());
        set(&mut carrier, 8, &6f32.to_le_bytes());
        set(&mut carrier, 12, &(-0.5f32).to_le_bytes());
        m.put(0x16_0000, &carrier);
        m.put(0x17_0030, &(BASE + 0x6286b0).to_le_bytes());
        let at = icons(&m).unwrap().icons[0].at;
        assert_eq!(at, [1575.4, 229.3]);
        m.put(0x17_0030, &(BASE + 0x5266ee0).to_le_bytes());
        assert_eq!(icons(&m).unwrap().icons[0].at, [1569.4, 229.8]);
    }

    #[test]
    fn what_the_map_does_not_show_is_left_out() {
        let none = |change: &dyn Fn(&mut [u8])| icons(&pool(change)).unwrap().icons.is_empty();
        assert!(!none(&|_| {}));
        assert!(none(&|b| b[0x14a] = 1), "removed");
        assert!(none(&|b| b[0x114] = 0x92), "not published");
        assert!(none(&|b| set(b, 0x110, &[0; 4])), "a pattern");
        assert!(none(&|b| set(b, 0x140, &0x502u32.to_le_bytes())), "another's slot");
        assert!(none(&|b| set(b, 0xd4, &50000f32.to_le_bytes())), "a compass point");
        assert!(none(&|b| set(b, 0xd0, &f32::NAN.to_le_bytes())), "nowhere");
        let lost = icons(&pool(|b| set(b, 0xd0, &[0; 8]))).unwrap();
        assert_eq!((lost.icons.len(), lost.unplaced), (0, vec![0x501]));
    }

    #[test]
    fn nonsense_in_memory_is_harmless() {
        assert!(icons(&Memory::default()).is_none());
        let state = Cell::new(1u64);
        for round in 0..3000 {
            let reads = Cell::new(0);
            let noise = |_: usize, out: &mut [u8]| {
                reads.set(reads.get() + 1);
                for b in out.iter_mut() {
                    let s = state.get().wrapping_mul(6364136223846793005).wrapping_add(1442695);
                    state.set(s);
                    // Small values too, so that counts and addresses get past the checks.
                    *b = if s >> 40 & 3 < round % 4 { 0 } else { (s >> 33) as u8 };
                }
                true
            };
            let _ = read(&noise, BASE);
            let _ = Art::default().load(&noise, BASE, [1, 2, 3]);
            assert!(reads.get() < 200_000);
        }
        assert_eq!(Art::restore(b"ICONS001 not really").pictures.len(), 0);
        assert_eq!(Art::restore(&[7; 9000]).pictures.len(), 0);
    }

    #[test]
    fn names_hash_like_the_title_does() {
        assert_eq!(name_hash("blip_store_clothes"), 0x3b82b0c7);
        assert_eq!(name_hash("blip_store_food"), 0x881d1193);
    }

    #[test]
    fn blocks_of_one_colour_decode_in_every_mode() {
        for mode in 0..8 {
            // Every end and low bit set: white in all modes, whatever the indices.
            let mut bits = u128::MAX << (mode + 1) | 1 << mode;
            if mode == 4 || mode == 5 {
                bits &= !(3 << (mode + 1)); // no rotation
            }
            assert_eq!(decode_block(bits.to_le_bytes()), Some([[255; 4]; 16]), "mode {mode}");
        }
        assert_eq!(decode_block([0; 16]), None);
    }

    #[test]
    fn a_mode_6_block_runs_from_one_end_to_the_other() {
        // Black and clear to white and solid; the indices count up from 0 to 15.
        let mut bits = 1u128 << 6;
        for channel in 0..4 {
            bits |= 127 << (7 + channel * 14 + 7);
        }
        bits |= 1 << 64;
        let mut at = 65;
        for i in 0..16u128 {
            bits |= i << at;
            at += if i == 0 { 3 } else { 4 };
        }
        let texels = decode_block(bits.to_le_bytes()).unwrap();
        assert_eq!((texels[0], texels[15]), ([0; 4], [255; 4]));
        assert!(texels.windows(2).all(|t| t[0][0] < t[1][0] && t[1][0] == t[1][3]));
    }

    #[test]
    fn pictures_survive_being_saved() {
        let mut art = Art::default();
        art.add(7, [&[0x40u8; 1][..], &[0xa5; 15]].concat().repeat(256));
        let again = Art::restore(&art.save());
        assert!(again.get(7).is_some() && again.get(7) == art.get(7) && again.get(8).is_none());
    }

    #[test]
    fn the_pixel_pages_are_those_that_add_up() {
        let mut m = Memory::default();
        // As in the running title: 2 large and 14 small pages, then 0x51 and 11.
        let words = [0, 0x202, 0x8000_0002_2b5e_0002, 0x0eef_0002_2466_0000];
        let words = [&words[..], &[0x8000_0002_3e00_0051, 0x0b00_0002_2463_5000]].concat();
        let map: Vec<u8> = words.iter().flat_map(|w: &u64| w.to_le_bytes()).collect();
        m.put(0x10_0000, &[map, vec![0; 0x60]].concat());
        let found = pages(&|at, out| m.read(at, out), 0x10_0000, 0x51b000);
        assert_eq!(found, Some(vec![(0x2_3e00_0000, 0x51_0000), (0x2_2463_5000, 0xb000)]));
        assert_eq!(pages(&|at, out| m.read(at, out), 0x10_0000, 0x51a000), None);
    }

    fn shirt() -> Icon {
        icons(&pool(|_| {})).unwrap().icons.remove(0)
    }

    #[test]
    fn a_pin_points_at_its_place() {
        let mut screen = Canvas { w: W, h: H, px: [40, 60, 90, 255].repeat(W * H) };
        draw(&mut screen, [256., 500.], &shirt(), None, 40.);
        let at = |x: usize, y: usize| screen.px[(y * W + x) * 4];
        assert_eq!(at(256, 503), 40, "nothing below the tip");
        assert!(at(256, 482) > 200, "the plate");
        assert!(at(256, 472) < 60, "the dot");
        assert!(at(236, 472) < 30, "the dark edge");
        assert_eq!(at(233, 472), 40, "nothing beside it");
    }

    #[test]
    fn drawing_anywhere_is_harmless() {
        let mut screen = Canvas { w: W, h: H, px: vec![0; W * H * 4] };
        for at in [[-9., -9.], [511.9, 1023.9], [1e30, 5.], [f32::NAN, 5.], [600., 1100.]] {
            for size in [0., 0.01, 40., 1e9, f32::NAN] {
                draw(&mut screen, at, &shirt(), None, size);
                draw_small(&mut screen, at, &shirt(), size);
            }
        }
        draw(&mut Canvas { w: W, h: H, px: vec![0; 16] }, [1., 1.], &shirt(), None, 40.);
    }

    /// Works on memory saved from the running title: ICONS_DUMP is a file of "address hex" lines,
    /// ICONS_OUT a folder for the pictures.
    #[test]
    #[ignore]
    fn drawing() {
        let mut m = Memory::default();
        for line in std::fs::read_to_string(std::env::var("ICONS_DUMP").unwrap()).unwrap().lines() {
            let Some((at, hex)) = line.split_once(' ') else { continue };
            if hex != "bad" {
                let b: Vec<u8> = (0..hex.len() / 2)
                    .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
                    .collect();
                m.put(usize::from_str_radix(at, 16).unwrap(), &b);
            }
        }
        let read_it = |at: usize, out: &mut [u8]| m.read(at, out);
        let found = read(&read_it, BASE).unwrap();
        let mut art = Art::default();
        let started = std::time::Instant::now();
        let loaded = art.load(&read_it, BASE, found.icons.iter().map(|i| i.sprite));
        println!("{loaded} pictures in {:?}", started.elapsed());
        let without = found.icons.iter().filter(|i| art.get(i.sprite).is_none()).count();
        println!("{} icons, {without} without a picture", found.icons.len());
        println!("unplaced: {:x?}", found.unplaced);
        assert_eq!(art.save(), Art::restore(&art.save()).save());
        let out = std::path::PathBuf::from(std::env::var("ICONS_OUT").unwrap());
        let save = |name: &str, screen: &[u8]| {
            let head = format!(
                "P7\nWIDTH {W}\nHEIGHT {H}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n"
            );
            std::fs::write(out.join(name), [head.as_bytes(), screen].concat()).unwrap();
        };
        // Every picture once.
        let mut sheet = Canvas { w: W, h: H, px: [150, 154, 163, 255].repeat(W * H) };
        let mut seen: Vec<&Icon> = Vec::new();
        for icon in &found.icons {
            if !seen.iter().any(|s| s.sprite == icon.sprite && s.shape == icon.shape) {
                seen.push(icon);
            }
        }
        seen.sort_by_key(|i| (i.category, i.sprite));
        for (n, icon) in seen.iter().enumerate() {
            let at = [32. + (n % 8) as f32 * 64., 60. + (n / 8) as f32 * 64.];
            let at = if icon.on_plate { at } else { [at[0], at[1] - 25.] };
            draw(&mut sheet, at, icon, art.get(icon.sprite), 44.);
        }
        save("contact.pam", &sheet.px);
        // The mall as the flat map shows it: 2.35 pixels a metre, plates of 33 pixels.
        let mut mall = Canvas { w: W, h: H, px: [150, 154, 163, 255].repeat(W * H) };
        for icon in &found.icons {
            let at = [256. + (icon.at[0] - 1628.4) * 2.353, 512. - (icon.at[1] - 132.3) * 2.353];
            match icon.look(FLAT) {
                Look::Full => draw(&mut mall, at, icon, art.get(icon.sprite), 33.),
                Look::Small => draw_small(&mut mall, at, icon, 33.),
                Look::Hidden => {}
            }
        }
        save("mall.pam", &mall.px);
    }
}
