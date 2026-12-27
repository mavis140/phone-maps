//! What the map is drawn from: the title's road network, ground heights and undiscovered areas.
//! The layout of the road data is from VISE's notes for 1.0.2.1 (docs/re-deep/
//! zones-pathfind-scripts-1.0.2.1.json, MIT). Everything read is checked before it is used.
use std::collections::HashMap;

pub const REGIONS: usize = 4800;
const NODE: usize = 0x34;
const LINK: usize = 0x20;
/// Metres to a side of one cell of undiscovered area, near and from farther off.
pub const FOG: [f32; 4] = [8., 32., 128., 256.];
/// How often a place still hidden is asked about again.
const ASK_AGAIN_MS: u64 = 3000;

/// Reads the title's memory: false if it isn't there.
pub type Read<'a> = &'a dyn Fn(usize, &mut [u8]) -> bool;

pub struct Region {
    pub nodes: Vec<u8>,
    pub links: Vec<u8>,
    /// Left, bottom, right, top.
    bounds: [f32; 4],
}
fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}
impl Region {
    /// `None` if this isn't region `index` of the road network.
    pub fn new(index: usize, nodes: Vec<u8>, links: Vec<u8>) -> Option<Self> {
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        if nodes.is_empty() || nodes.len() % NODE != 0 || links.len() % LINK != 0 {
            return None;
        }
        for n in nodes.chunks_exact(NODE) {
            let (x, y) = (f32_at(n, 0), f32_at(n, 4));
            // NaN fails too.
            let near = x.abs() < 50_000. && y.abs() < 50_000.;
            if !near || u16_at(n, 0x14) as usize != index || links_of(n)?.end * LINK > links.len() {
                return None;
            }
            bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x), bounds[3].max(y)];
        }
        Some(Self { nodes, links, bounds })
    }
    fn node(&self, i: usize) -> Option<&[u8]> {
        self.nodes.get(i * NODE..(i + 1) * NODE)
    }
}
/// The links that start at a node.
fn links_of(node: &[u8]) -> Option<std::ops::Range<usize>> {
    let (first, count) = (u16_at(node, 0x26) as i16, node[0x2c] as usize);
    if count == 0 {
        return Some(0..0);
    }
    let first = usize::try_from(first).ok()?;
    Some(first..first + count)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Road {
    pub a: [f32; 2],
    pub b: [f32; 2],
    /// Half its width in metres.
    pub half: f32,
    pub small: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum Fog {
    Seen,
    Hidden(u64),
}
#[derive(Default)]
pub struct World {
    pub regions: HashMap<u16, Region>,
    at: HashMap<u16, usize>,
    queue: Vec<(u16, usize)>,
    fog: [HashMap<(i32, i32), Fog>; 4],
    /// Changes with anything that shows.
    pub revision: u64,
    /// Changes with the roads known.
    pub roads: u64,
}
/// A rectangle of the world: left, bottom, right, top, in metres.
pub type Area = [f32; 4];
/// A rectangle of cells, `value(column, row)` from the bottom left.
pub struct Grid {
    pub left: i32,
    pub bottom: i32,
    pub columns: usize,
    pub size: f32,
    pub values: Vec<f32>,
}
impl Grid {
    /// Smoothly between the middles of the cells.
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x / self.size - 0.5 - self.left as f32, y / self.size - 0.5 - self.bottom as f32);
        let rows = self.values.len() / self.columns;
        let v = |c: f32, r: f32| {
            let c = (c.max(0.) as usize).min(self.columns - 1);
            self.values[(r.max(0.) as usize).min(rows - 1) * self.columns + c]
        };
        let (c, r) = (x.floor(), y.floor());
        let (u, w) = (x - c, y - r);
        (v(c, r) * (1. - u) + v(c + 1., r) * u) * (1. - w) + (v(c, r + 1.) * (1. - u) + v(c + 1., r + 1.) * u) * w
    }
}
fn cells(area: Area, size: f32) -> (std::ops::Range<i32>, std::ops::Range<i32>) {
    let cell = |v: f32| (v / size).floor() as i32;
    (cell(area[0]) - 1..cell(area[2]) + 2, cell(area[1]) - 1..cell(area[3]) + 2)
}

impl World {
    /// Looks at which regions of the road network the title has loaded. `table` is where their
    /// addresses are.
    pub fn look(&mut self, read: Read, table: usize) -> usize {
        let mut bytes = vec![0; REGIONS * 8];
        if !read(table, &mut bytes) {
            return 0;
        }
        let mut there = 0;
        for (i, b) in bytes.chunks_exact(8).enumerate() {
            let at = u64::from_le_bytes(b.try_into().unwrap_or_default()) as usize;
            let i = i as u16;
            if at == 0 {
                self.at.remove(&i);
                continue;
            }
            there += 1;
            if self.at.insert(i, at) != Some(at) {
                self.queue.push((i, at));
            }
        }
        there
    }
    /// Reads a few of the regions found. How many were good, and how many weren't.
    pub fn read(&mut self, read: Read, most: usize) -> (usize, usize) {
        let (mut good, mut bad) = (0, 0);
        for _ in 0..most {
            let Some((i, at)) = self.queue.pop() else { break };
            match region(read, i as usize, at) {
                Some(r) => {
                    good += 1;
                    if self.regions.get(&i).is_none_or(|o| o.nodes != r.nodes || o.links != r.links) {
                        self.regions.insert(i, r);
                        self.roads += 1;
                        self.revision += 1;
                    }
                }
                None => bad += 1,
            }
        }
        (good, bad)
    }
    pub fn waiting(&self) -> bool {
        !self.queue.is_empty()
    }
    /// Asks about places in `area` not known to be discovered, at most `most`. `level` is the size in `FOG`.
    pub fn ask(&mut self, area: Area, level: usize, now: u64, most: usize, seen: &dyn Fn(f32, f32) -> Option<bool>) {
        let (mut left, size) = (most, FOG[level]);
        let (cs, rs) = cells(area, size);
        for r in rs {
            for c in cs.clone() {
                let known = self.fog[level].get(&(c, r)).copied();
                let due = match known {
                    None => true,
                    Some(Fog::Seen) => false,
                    Some(Fog::Hidden(at)) => now.saturating_sub(at) >= ASK_AGAIN_MS,
                };
                if !due {
                    continue;
                }
                if left == 0 {
                    return;
                }
                left -= 1;
                let Some(seen) = seen((c as f32 + 0.5) * size, (r as f32 + 0.5) * size) else { return };
                let fog = if seen { Fog::Seen } else { Fog::Hidden(now) };
                if known.is_none() || seen {
                    self.revision += 1;
                }
                self.fog[level].insert((c, r), fog);
            }
        }
    }
    /// Another save may have seen other places.
    pub fn forget_fog(&mut self) {
        self.fog.iter_mut().for_each(HashMap::clear);
        self.revision += 1;
    }
    /// 1 where the player has been, 0 where not or not known. What isn't known yet at this size is
    /// taken from the others.
    pub fn seen(&self, area: Area, level: usize) -> Grid {
        self.grid(area, FOG[level], |(c, r)| {
            let at = [(c as f32 + 0.5) * FOG[level], (r as f32 + 0.5) * FOG[level]];
            let fog = (level..FOG.len()).chain((0..level).rev()).find_map(|l| {
                self.fog[l].get(&((at[0] / FOG[l]).floor() as i32, (at[1] / FOG[l]).floor() as i32))
            });
            if fog == Some(&Fog::Seen) { 1. } else { 0. }
        })
    }
    fn grid(&self, area: Area, size: f32, value: impl Fn((i32, i32)) -> f32) -> Grid {
        let (cs, rs) = cells(area, size);
        let values = rs.clone().flat_map(|r| cs.clone().map(move |c| (c, r))).map(value).collect();
        Grid { left: cs.start, bottom: rs.start, columns: cs.len(), size, values }
    }
    /// The roads in and just around `area`.
    pub fn roads(&self, area: Area) -> Vec<Road> {
        const REACH: f32 = 300.;
        let mut out = Vec::new();
        for r in self.regions.values() {
            let b = r.bounds;
            if b[2] < area[0] - REACH || b[0] > area[2] + REACH || b[3] < area[1] - REACH || b[1] > area[3] + REACH {
                continue;
            }
            for (i, n) in r.nodes.chunks_exact(NODE).enumerate() {
                let Some(links) = links_of(n) else { continue };
                for l in links.filter_map(|l| r.links.get(l * LINK..(l + 1) * LINK)) {
                    let target = u32_at(l, 4);
                    let own = u32::from(u16_at(n, 0x14)) | (i as u32) << 16;
                    let Some(to) = self.regions.get(&(target as u16)).and_then(|r| r.node((target >> 16) as usize)) else { continue };
                    // Roads known from both ends are drawn once.
                    let back = links_of(to).is_some_and(|mut ls| {
                        let r = &self.regions[&(target as u16)];
                        ls.any(|l| r.links.get(l * LINK..(l + 1) * LINK).is_some_and(|l| u32_at(l, 4) == own))
                    });
                    if back && target < own {
                        continue;
                    }
                    let (a, b) = ([f32_at(n, 0), f32_at(n, 4)], [f32_at(to, 0), f32_at(to, 4)]);
                    let long = (a[0] - b[0]).hypot(a[1] - b[1]);
                    // The boats' network: every node the title itself gave as one has this flag.
                    let afloat = |n: &[u8]| u32_at(n, 0xc) & 8 != 0;
                    if !(0.1..=REACH).contains(&long) || afloat(n) || afloat(to) {
                        continue;
                    }
                    let lanes = f32::from(l[0x1a].min(8)) + f32::from(l[0x1b].min(8));
                    let lane = f32_at(l, 8);
                    let lane = if (1.0..=8.).contains(&lane) { lane } else { 4. };
                    // By speed limit in m/s: alleys and car parks have 4 to 7, streets 11 and more.
                    let speed = half_float(u16_at(n, 0x24)).min(half_float(u16_at(to, 0x24)));
                    out.push(Road { a, b, half: (lanes.max(1.) * lane * 0.5).clamp(2.5, 16.), small: speed < 8. });
                }
            }
        }
        out
    }
    /// The roads as a file: they are kept, as the title only holds those it needs.
    pub fn save(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for (i, r) in &self.regions {
            for v in [u32::from(*i), r.nodes.len() as u32, r.links.len() as u32] {
                out.extend(v.to_le_bytes());
            }
            out.extend(&r.nodes);
            out.extend(&r.links);
        }
        out
    }
    /// Takes in a saved file; the first thing wrong with it ends it.
    pub fn load(&mut self, file: &[u8]) {
        let Some(mut b) = file.strip_prefix(MAGIC) else { return };
        while b.len() >= 12 {
            let (i, n, l) = (u32_at(b, 0) as usize, u32_at(b, 4) as usize, u32_at(b, 8) as usize);
            let (Some(nodes), Some(links)) = (b.get(12..12 + n), b.get(12 + n..12 + n + l)) else { return };
            let Some(r) = Region::new(i, nodes.to_vec(), links.to_vec()).filter(|_| i < REGIONS) else { return };
            self.regions.insert(i as u16, r);
            b = &b[12 + n + l..];
        }
        self.revision += 1;
    }
}
const MAGIC: &[u8] = b"roads 1.0.2.1 1\n";

fn region(read: Read, index: usize, at: usize) -> Option<Region> {
    let mut head = [0; 0x18];
    read(at, &mut head).then_some(())?;
    let ptr = |o: usize| u64::from_le_bytes(head[o..o + 8].try_into().unwrap_or_default()) as usize;
    let mut nodes = vec![0; u16_at(&head, 8) as usize * NODE];
    read(ptr(0), &mut nodes).then_some(())?;
    let mut count = 0;
    for n in nodes.chunks_exact(NODE) {
        count = count.max(links_of(n)?.end);
    }
    let mut links = vec![0; count * LINK];
    (count == 0 || read(ptr(0x10), &mut links)).then_some(())?;
    Region::new(index, nodes, links)
}
fn half_float(v: u16) -> f32 {
    let (e, m) = (i32::from(v >> 10 & 31), f32::from(v & 1023));
    let value = if e == 0 { m / 1024. * 2f32.powi(-14) } else { (1. + m / 1024.) * 2f32.powi(e - 15) };
    if v >> 15 == 1 { -value } else { value }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A node of region `region`, its links and where they lead: `(node id, lanes each way)`.
    pub struct Node(pub [f32; 3], pub Vec<(u32, u8)>);
    pub fn make(index: usize, list: &[Node]) -> Region {
        let (mut nodes, mut links) = (Vec::new(), Vec::new());
        for Node(at, to) in list {
            let mut n = [0; NODE];
            for (i, v) in at.iter().enumerate() {
                n[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            n[0x14..0x16].copy_from_slice(&(index as u16).to_le_bytes());
            n[0x26..0x28].copy_from_slice(&((links.len() / LINK) as u16).to_le_bytes());
            n[0x2c] = to.len() as u8;
            nodes.extend(n);
            for (target, lanes) in to {
                let mut l = [0; LINK];
                l[4..8].copy_from_slice(&target.to_le_bytes());
                l[8..12].copy_from_slice(&4f32.to_le_bytes());
                (l[0x1a], l[0x1b]) = (*lanes, *lanes);
                links.extend(l);
            }
        }
        Region::new(index, nodes, links).unwrap()
    }
    const ALL: Area = [-1000., -1000., 1000., 1000.];

    #[test]
    fn roads_across_regions_are_found_once_and_kept() {
        let mut w = World::default();
        w.regions.insert(3, make(3, &[Node([0., 0., 5.], vec![(3 | 1 << 16, 1)]), Node([50., 0., 5.], vec![(3, 1), (4, 2)])]));
        assert_eq!(w.roads(ALL).len(), 1, "the other end isn't known yet");
        w.regions.insert(4, make(4, &[Node([50., 80., 5.], vec![])]));
        let roads = w.roads(ALL);
        assert_eq!(roads.len(), 2);
        assert!(roads.contains(&Road { a: [50., 0.], b: [50., 80.], half: 8., small: true }));
        let mut again = World::default();
        again.load(&w.save());
        assert_eq!(again.roads(ALL).len(), 2);
        let file = w.save();
        for cut in 0..file.len() {
            World::default().load(&file[..cut]);
        }
    }
    #[test]
    fn regions_are_read_from_memory_and_strange_ones_refused() {
        let r = make(7, &[Node([1., 2., 3.], vec![(7, 1)])]);
        let mut memory: HashMap<usize, Vec<u8>> = HashMap::new();
        let mut table = vec![0; REGIONS * 8];
        table[7 * 8..7 * 8 + 8].copy_from_slice(&0x2000u64.to_le_bytes());
        table[9 * 8..9 * 8 + 8].copy_from_slice(&0x2000u64.to_le_bytes());
        memory.insert(0x1000, table);
        let mut head = vec![0; 0x18];
        head[..8].copy_from_slice(&0x3000u64.to_le_bytes());
        head[8] = 1;
        head[0x10..].copy_from_slice(&0x4000u64.to_le_bytes());
        memory.extend([(0x2000, head), (0x3000, r.nodes.clone()), (0x4000, r.links.clone())]);
        let read = |at: usize, out: &mut [u8]| memory.get(&at).filter(|m| m.len() == out.len()).map(|m| out.copy_from_slice(m)).is_some();
        let mut w = World::default();
        assert_eq!(w.look(&read, 0x1000), 2);
        assert_eq!(w.read(&read, 10), (1, 1), "region 9 holds 7's nodes");
        assert_eq!((w.regions.len(), w.waiting()), (1, false));
        w.look(&read, 0x1000);
        assert!(!w.waiting(), "not read again where it was");
        assert_eq!(w.look(&read, 0x999), 0);
    }
    #[test]
    fn hidden_places_are_asked_about_again_and_seen_ones_not() {
        use std::cell::Cell;
        let (asked, open) = (Cell::new(0), Cell::new(false));
        let mut w = World::default();
        let mut ask = |now| {
            asked.set(0);
            w.ask([0., 0., 31., 31.], 1, now, 1000, &|_, _| {
                asked.set(asked.get() + 1);
                Some(open.get())
            });
            (asked.get(), w.seen([0., 0., 31., 31.], 1).at(16., 16.))
        };
        assert_eq!(ask(0), (9, 0.));
        assert_eq!(ask(100), (0, 0.));
        open.set(true);
        assert_eq!(ask(3000), (9, 1.));
        assert_eq!(ask(9000), (0, 1.));
    }
    #[test]
    fn half_floats() {
        assert_eq!([0x3c00, 0x4e40, 0xc000, 0].map(half_float), [1., 25., -2., 0.]);
    }
}
