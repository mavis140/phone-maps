//! The map as pictures: squares of 256 pixels at every nearness, drawn once and kept a while, so
//! moving, turning and zooming only has to look them up.
use crate::{
    draw::{self, Rgb},
    nav::View,
    shapes::{self, Square, UNIT},
    world::{Area, Road},
};
use std::{collections::HashMap, sync::Arc};

/// Pixels to a side; one more lies around them, for smooth seams.
pub const SIDE: usize = 256;
const ROW: usize = SIDE + 2;
/// Drawn this much larger, then made smaller, for smooth edges.
const FINE: usize = 2;
const WIDE: usize = ROW * FINE;
/// The nearest and farthest: a pixel is 2^level metres.
const LEVELS: std::ops::RangeInclusive<i32> = -2..=5;
/// Pictures kept, a quarter of a megabyte each.
const KEPT: usize = 180;

/// Level, column and row; rows go north.
pub type Id = (i32, i32, i32);
pub type Picture = Arc<Vec<[u8; 4]>>;
fn pixel(level: i32) -> f32 {
    2f32.powi(level)
}
/// What a picture shows, without its edge.
pub fn area(id: Id) -> Area {
    let s = SIDE as f32 * pixel(id.0);
    [id.1 as f32 * s, id.2 as f32 * s, (id.1 + 1) as f32 * s, (id.2 + 1) as f32 * s]
}
fn touch(a: Area, b: Area) -> bool {
    a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]
}

/// Draws one. `roads` are for the squares of the world the title's own roads aren't known for.
pub fn paint(id: Id, squares: &[Arc<Square>], roads: &[Road]) -> Vec<[u8; 4]> {
    let fine = pixel(id.0) / FINE as f32;
    let a = area(id);
    let (left, top) = (a[0] - fine * FINE as f32, a[3] + fine * FINE as f32);
    // What is seen, as a number for its colour, and how high it is.
    let mut seen = vec![(0u16, f32::MIN); WIDE * WIDE];
    let mut colours: Vec<(Rgb, bool)> = vec![(draw::colour(shapes::WATER, 0x2800), false)];
    let mut numbers = HashMap::new();
    for s in squares {
        // The title draws roads over the land they lie on.
        let lift = if s.layer == shapes::ROADS { 0.6 } else { 0. };
        for shape in &s.shapes {
            let corners: Vec<[f32; 3]> = shape
                .corners
                .iter()
                .map(|c| [(s.middle[0] + f32::from(c.x) * UNIT - left) / fine, (top - s.middle[1] - f32::from(c.y) * UNIT) / fine, f32::from(c.z) * UNIT + lift])
                .collect();
            for (f, code) in &shape.faces {
                let n = *numbers.entry((s.layer, *code)).or_insert_with(|| {
                    colours.push((draw::colour(s.layer, *code), s.layer >= shapes::BUILDINGS));
                    colours.len() as u16 - 1
                });
                face(&mut seen, f.map(|c| corners[usize::from(c)]), n);
            }
        }
    }
    let mut lines: Vec<Rgb> = Vec::new();
    if !roads.is_empty() {
        lines = seen.iter().map(|s| colours[usize::from(s.0)].0).collect();
        for (small, colour) in [(true, draw::PATH), (false, draw::ROAD)] {
            for r in roads.iter().filter(|r| r.small == small) {
                let place = |p: [f32; 2]| [(p[0] - left) / fine, (top - p[1]) / fine];
                draw::line(&mut lines, WIDE, place(r.a), place(r.b), (r.half / fine).max(1.), colour);
            }
        }
    }
    let fine_at = |i: usize| -> Rgb {
        let (n, z) = seen[i];
        let (mut c, building) = colours[usize::from(n)];
        if !lines.is_empty() {
            c = lines[i];
        }
        if building {
            // The title's thin line where a roof ends or steps down.
            let edge = |j: usize| seen.get(j).is_some_and(|s| s.1 < z - 1.5);
            if (i % WIDE + 1 < WIDE && edge(i + 1)) || edge(i + WIDE) {
                c = c.map(|v| v * 0.86);
            }
        }
        c
    };
    let mut out = Vec::with_capacity(ROW * ROW);
    for y in 0..ROW {
        for x in 0..ROW {
            let mut sum = [0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let c = fine_at((y * FINE + dy) * WIDE + x * FINE + dx);
                sum = std::array::from_fn(|i| sum[i] + c[i]);
            }
            let [r, g, b] = sum.map(|v| (v / 4. + 0.5) as u8);
            out.push([r, g, b, 255]);
        }
    }
    out
}
/// Fills a triangle where nothing higher is.
fn face(seen: &mut [(u16, f32)], c: [[f32; 3]; 3], n: u16) {
    let most = |i: usize| c.iter().map(|p| p[i]).fold(f32::MIN, f32::max);
    let least = |i: usize| c.iter().map(|p| p[i]).fold(f32::MAX, f32::min);
    let wide = WIDE as f32;
    if most(0) < 0. || most(1) < 0. || least(0) >= wide || least(1) >= wide {
        return;
    }
    let turn = (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[1][1] - c[0][1]) * (c[2][0] - c[0][0]);
    if turn.abs() < 1e-6 {
        return;
    }
    let slope = |i: usize| ((c[1][2] - c[0][2]) * (c[2][i] - c[0][i]) - (c[2][2] - c[0][2]) * (c[1][i] - c[0][i])) / turn;
    let (zx, zy) = (slope(1), -slope(0));
    for y in (least(1) - 0.5).ceil().max(0.) as usize..((most(1) - 0.5).floor() + 1.).clamp(0., wide) as usize {
        let py = y as f32 + 0.5;
        // Where the row crosses the sides.
        let (mut from, mut to) = (f32::MAX, f32::MIN);
        for i in 0..3 {
            let (a, b) = (c[i], c[(i + 1) % 3]);
            if (a[1] <= py) != (b[1] <= py) {
                let x = a[0] + (py - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                (from, to) = (from.min(x), to.max(x));
            }
        }
        let (from, to) = ((from - 0.5).ceil().max(0.), ((to - 0.5).ceil()).clamp(0., wide));
        for x in from as usize..to.max(from) as usize {
            let z = c[0][2] + (x as f32 + 0.5 - c[0][0]) * zx + (py - c[0][1]) * zy;
            let s = &mut seen[y * WIDE + x];
            if z >= s.1 - 0.02 {
                *s = (n, z);
            }
        }
    }
}

struct Kept {
    picture: Picture,
    stale: bool,
    used: u64,
}
#[derive(Default)]
pub struct Mosaic {
    kept: HashMap<Id, Kept>,
    wanted: Vec<Id>,
    doing: Vec<Id>,
    now: u64,
    /// Changes with every picture that comes in.
    pub revision: u64,
}
/// The pictures under a view, ready to be looked up from.
pub struct Near {
    left: i32,
    bottom: i32,
    columns: usize,
    /// Metres to a pixel.
    pixel: f32,
    /// The picture, how much coarser it is, and where in it this one's corner is.
    cells: Vec<Option<(Picture, f32, [f32; 2])>>,
    /// Whether all are there, as near as they should be.
    pub whole: bool,
}
impl Near {
    pub fn at(&self, x: f32, y: f32) -> Option<Rgb> {
        let (u, v) = (x / self.pixel / SIDE as f32 - self.left as f32, y / self.pixel / SIDE as f32 - self.bottom as f32);
        let (c, r) = (u.floor(), v.floor());
        if c < 0. || r < 0. || c as usize >= self.columns {
            return None;
        }
        let (picture, scale, corner) = self.cells.get(r as usize * self.columns + c as usize)?.as_ref()?;
        let side = SIDE as f32;
        // From the left, and from the top; the edge is one pixel.
        let px = corner[0] + (u - c) * side * scale + 0.5;
        let py = side - (corner[1] + (v - r) * side * scale) + 0.5;
        let (ix, iy) = ((px as usize).min(ROW - 2), (py as usize).min(ROW - 2));
        let (fx, fy) = (px - ix as f32, py - iy as f32);
        let p = |x: usize, y: usize| picture[y * ROW + x];
        let (a, b, c, d) = (p(ix, iy), p(ix + 1, iy), p(ix, iy + 1), p(ix + 1, iy + 1));
        Some(std::array::from_fn(|i| {
            let (a, b, c, d) = (f32::from(a[i]), f32::from(b[i]), f32::from(c[i]), f32::from(d[i]));
            let (t, u) = (a + (b - a) * fx, c + (d - c) * fx);
            t + (u - t) * fy
        }))
    }
}
/// The part of the world a view shows, turned as it is.
pub fn around(view: &View) -> Area {
    let mut a = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let [w, h] = view.size();
    for c in [[0., 0.], [w, 0.], [0., h], [w, h]] {
        let p = view.to_world(c);
        a = [a[0].min(p[0]), a[1].min(p[1]), a[2].max(p[0]), a[3].max(p[1])];
    }
    a
}
impl Mosaic {
    /// The pictures for a view; those missing are asked for, and something coarser stands in.
    pub fn near(&mut self, view: &View) -> Near {
        self.now += 1;
        let level = ((view.metres_per_pixel.log2() + 0.2).floor() as i32).clamp(*LEVELS.start(), *LEVELS.end());
        let (a, side) = (around(view), SIDE as f32 * pixel(level));
        let cell = |v: f32| (v / side).floor() as i32;
        let (cs, rs) = (cell(a[0])..cell(a[2]) + 1, cell(a[1])..cell(a[3]) + 1);
        let mut cells = Vec::new();
        self.wanted.clear();
        let mut whole = true;
        for r in rs.clone() {
            for c in cs.clone() {
                let mut found = None;
                for up in 0..=(LEVELS.end() - level) {
                    let id = (level + up, c >> up, r >> up);
                    let Some(k) = self.kept.get_mut(&id) else {
                        if up == 0 {
                            self.wanted.push(id);
                        }
                        continue;
                    };
                    k.used = self.now;
                    if k.stale {
                        self.wanted.push(id);
                    }
                    let scale = 1. / (1 << up) as f32;
                    let inside = |v: i32| (v - ((v >> up) << up)) as f32 * scale * SIDE as f32;
                    found = Some((k.picture.clone(), scale, [inside(c), inside(r)]));
                    whole &= up == 0 && !k.stale;
                    break;
                }
                whole &= found.is_some();
                cells.push(found);
            }
        }
        // With nothing at all, first something coarse for everywhere.
        if cells.iter().any(Option::is_none) && level + 3 <= *LEVELS.end() {
            for r in rs.start >> 3..=(rs.end - 1) >> 3 {
                for c in cs.start >> 3..=(cs.end - 1) >> 3 {
                    let id = (level + 3, c, r);
                    if !self.kept.contains_key(&id) {
                        self.wanted.push(id);
                    }
                }
            }
        }
        let [x, y] = view.middle;
        self.wanted.sort_by_key(|id| {
            let a = area(*id);
            // The last is the first to be done.
            (id.0, std::cmp::Reverse((((a[0] + a[2]) / 2. - x).hypot((a[1] + a[3]) / 2. - y)) as i64))
        });
        self.wanted.dedup();
        Near { left: cs.start, bottom: rs.start, columns: cs.len(), pixel: pixel(level), cells, whole }
    }
    /// The next to draw.
    pub fn next(&mut self) -> Option<Id> {
        let doing = &self.doing;
        let i = self.wanted.iter().rposition(|id| !doing.contains(id))?;
        let id = self.wanted.remove(i);
        if let Some(k) = self.kept.get_mut(&id) {
            // What changes while it is drawn makes it stale again.
            k.stale = false;
        }
        self.doing.push(id);
        Some(id)
    }
    pub fn put(&mut self, id: Id, picture: Vec<[u8; 4]>, stale: bool) {
        self.doing.retain(|d| *d != id);
        self.kept.insert(id, Kept { picture: Arc::new(picture), stale, used: self.now });
        self.revision += 1;
        if self.kept.len() > KEPT {
            let mut ages: Vec<u64> = self.kept.values().map(|k| k.used).collect();
            ages.sort_unstable();
            let old = ages[KEPT / 4];
            let now = self.now;
            self.kept.retain(|_, k| k.used > old || k.used + 2 > now);
        }
    }
    /// Something new is known about a part of the world.
    pub fn changed(&mut self, part: Area) {
        for (id, k) in &mut self.kept {
            k.stale |= touch(area(*id), part);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::tests::flat;

    fn land(a: [f32; 4]) -> Arc<Square> {
        let middle = [512., 512.];
        Arc::new(Square { layer: shapes::LAND, middle, area: a, shapes: vec![flat([a[0] - 512., a[1] - 512., a[2] - 512., a[3] - 512.], 2., 0x2805)] })
    }
    fn view(middle: [f32; 2], metres_per_pixel: f32) -> View {
        View { middle, metres_per_pixel, turn: 0., follow: true, wide: false }
    }
    fn shown(c: Rgb) -> [u8; 4] {
        let [r, g, b] = c.map(|v| (v + 0.5) as u8);
        [r, g, b, 255]
    }
    #[test]
    fn what_is_higher_covers_what_is_lower_whatever_the_order() {
        let building = |z: f32| Arc::new(Square { layer: shapes::BUILDINGS, middle: [512.; 2], area: [0., 0., 200., 200.], shapes: vec![flat([-400., -400., -300., -300.], z, 5)] });
        for squares in [[land([0., 0., 256., 256.]), building(9.)], [building(9.), land([0., 0., 256., 256.])]] {
            let p = paint((0, 0, 0), &squares, &[]);
            let at = |x: usize, y: usize| p[(SIDE - y) * ROW + x + 1];
            assert_eq!(at(150, 150), shown(draw::colour(shapes::BUILDINGS, 5)));
            assert_eq!(at(50, 50), shown(draw::colour(shapes::LAND, 0x2805)));
        }
        let p = paint((0, 0, 0), &[land([0., 0., 256., 256.]), building(-9.)], &[]);
        assert_eq!(p[(SIDE - 150) * ROW + 151], shown(draw::colour(shapes::LAND, 0x2805)), "under the ground");
        let road = Road { a: [0., 128.], b: [256., 128.], half: 8., small: false };
        let p = paint((0, 0, 0), &[land([0., 0., 256., 256.])], &[road]);
        assert_eq!(p[(SIDE - 128) * ROW + 40], shown(draw::ROAD));
    }
    #[test]
    fn the_pictures_come_and_coarser_ones_stand_in() {
        let mut m = Mosaic::default();
        let v = view([250., 300.], 1.);
        assert!(!m.near(&v).whole);
        let mut drawn = 0;
        let world = land([0., 0., 1024., 1024.]);
        let first = m.next().unwrap();
        assert_eq!(first.0, 3, "a coarse one first");
        m.put(first, paint(first, std::slice::from_ref(&world), &[]), false);
        while let Some(id) = {
            m.near(&v);
            m.next()
        } {
            m.put(id, paint(id, std::slice::from_ref(&world), &[]), false);
            drawn += 1;
            assert!(drawn < 60);
        }
        let near = m.near(&v);
        assert!(near.whole);
        let land = draw::colour(shapes::LAND, 0x2805);
        for (x, y, is_land) in [(300., 300., true), (256., 256., true), (256.5, 511.9, true), (60., 400., true), (-3., 400., false), (300., -4., false)] {
            let c = near.at(x, y).unwrap();
            assert_eq!((c[0] - land[0]).abs() < 1.5, is_land, "{x} {y} {c:?}");
        }
        // Nearer: the same picture stands in, in the same place.
        let near = m.near(&view([20., 300.], 0.25));
        assert!(!near.whole);
        assert!((near.at(6., 300.).unwrap()[0] - land[0]).abs() < 1.5);
        assert!((near.at(-6., 300.).unwrap()[0] - land[0]).abs() > 1.5);
        m.changed([500., 500., 501., 501.]);
        assert!(!m.near(&v).whole, "something new there");
    }
    #[test]
    #[ignore = "for looking at: MAPS=<folder with tile267.raw>"]
    fn map_drawing() {
        let dir = std::env::var("MAPS").unwrap();
        let squares = shapes::tests::copied(&format!("{dir}/tile267.raw"), 267);
        let mut m = Mosaic::default();
        for (name, middle, mpp, turn) in [("near", [1629., 200.], 0.43, 0.), ("mid", [1629., 200.], 0.8, 0.5), ("far", [1536., 512.], 2., 0.)] {
            let v = View { middle, metres_per_pixel: mpp, turn, follow: false, wide: false };
            let begun = std::time::Instant::now();
            let mut n = 0;
            while let Some(id) = {
                m.near(&v);
                m.next()
            } {
                m.put(id, paint(id, &squares, &[]), false);
                n += 1;
            }
            let drawn = begun.elapsed();
            let near = m.near(&v);
            let mut w = crate::world::World::default();
            w.ask(around(&v), 0, 0, 1 << 20, &|x, _| Some(x > 1430.));
            let begun = std::time::Instant::now();
            let out = draw::screen(&v, &near, &w.seen(around(&v), 0));
            println!("{name}: {n} squares in {drawn:?}, the screen in {:?}", begun.elapsed());
            draw::tests::picture(&format!("{dir}/{name}.pam"), out.w, out.h, &out.px);
        }
    }
    #[test]
    fn only_so_many_are_kept_and_never_those_in_use() {
        let mut m = Mosaic::default();
        let one = vec![[0; 4]; ROW * ROW];
        for i in 0..600 {
            let v = view([i as f32 * 300., 0.], 1.);
            m.near(&v);
            while let Some(id) = m.next() {
                m.put(id, one.clone(), false);
            }
            assert!(m.kept.len() <= KEPT + 1);
            m.near(&v);
            assert!(m.wanted.iter().all(|id| id.0 == 3) || m.near(&v).whole);
        }
    }
    #[test]
    fn strange_corners_are_harmless() {
        let mut seen = vec![(0, 0.); WIDE * WIDE];
        for v in [f32::NAN, f32::INFINITY, 1e30, -1e30] {
            face(&mut seen, [[v, 1., 1.], [4., v, 1.], [9., 90., v]], 1);
            face(&mut seen, [[-5., v, 1.], [4., 700., 1.], [900., 90., 1.]], 1);
        }
    }
}
