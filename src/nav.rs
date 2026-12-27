//! Finding your way: the view and its controls, the waypoint, the title's routes, and drawing them.
//!
//! The route's place in the title's memory follows GPS HUD by garuspl (MIT).

use crate::draw::Canvas;

/// The phone's screen, upright; on its side it is the other way round.
pub const SHORT: f32 = 512.;
pub const LONG: f32 = 1024.;
/// Metres to a pixel, nearest and farthest, and as the app opens.
pub const NEAREST: f32 = 0.25;
pub const FARTHEST: f32 = 12.;
const OPENS_AT: f32 = 0.8;
/// What one wheel notch makes of it.
const NOTCH: f32 = 1.25;
/// Where Tab and Y go through.
const LEVELS: [f32; 4] = [0.5, 1.2, 3.5, 10.];
/// West, south, east, north: where the title has any ground (from the survey).
const BOUNDS: [f32; 4] = [-10_500., -9_000., 8_000., 10_500.];
/// Pixels a second the map moves by with an arrow held.
const PAN: f32 = 620.;
/// What a short tap of an arrow moves it by.
const TAP: f32 = 34.;
/// While driving the player is this much below the middle, upright and on its side.
const AHEAD: f32 = 230.;
const AHEAD_WIDE: f32 = 120.;
/// How much nearer or farther a held key makes it in a second, and after how long it goes on.
const ZOOM: f32 = 4.;
const HOLD: f32 = 0.25;
/// How near the crosshair something has to be, in pixels.
const NEAR: f32 = 26.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// What is in the middle of the screen, where the crosshair is.
    pub middle: [f32; 2],
    pub metres_per_pixel: f32,
    /// The heading that is up: radians, 0 is north, turning left is up.
    pub turn: f32,
    pub follow: bool,
    /// The phone is on its side.
    pub wide: bool,
}
impl View {
    /// The screen's width and height.
    pub fn size(self) -> [f32; 2] {
        if self.wide { [LONG, SHORT] } else { [SHORT, LONG] }
    }
    pub fn to_screen(self, at: [f32; 2]) -> [f32; 2] {
        let (s, c) = self.turn.sin_cos();
        let (x, y) = (at[0] - self.middle[0], at[1] - self.middle[1]);
        let [w, h] = self.size();
        [w / 2. + (x * c + y * s) / self.metres_per_pixel, h / 2. - (y * c - x * s) / self.metres_per_pixel]
    }
    pub fn to_world(self, at: [f32; 2]) -> [f32; 2] {
        let [w, h] = self.size();
        let d = self.across([at[0] - w / 2., at[1] - h / 2.]);
        [self.middle[0] + d[0], self.middle[1] + d[1]]
    }
    /// Pixels on the screen as metres in the world.
    fn across(self, d: [f32; 2]) -> [f32; 2] {
        let (s, c) = self.turn.sin_cos();
        let (right, up) = (d[0] * self.metres_per_pixel, -d[1] * self.metres_per_pixel);
        [right * c - up * s, right * s + up * c]
    }
}

/// What the player asked for with Enter or a click.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    None,
    /// A waypoint there; the id of the icon it is on, if any.
    Set([f32; 2], Option<u32>),
    Clear,
}
/// What became of the mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mouse {
    /// Neither the title nor the phone may see it.
    pub taken: bool,
    /// The left button was clicked without dragging: as Enter.
    pub click: bool,
}

/// The view and what moves it. Fed from the input thread, asked by the drawing one.
#[derive(Clone, Debug)]
pub struct Camera {
    view: View,
    zoom: f32,
    /// Left, up, right, down: held on the keyboard, and on a controller.
    keys: [bool; 4],
    pad: [bool; 4],
    /// Nearer, farther: held, and for how long.
    zooms: [bool; 2],
    zoomed: f32,
    speed: [f32; 2],
    /// Pixels it still has to go.
    owed: [f32; 2],
    /// How far it is from where following has it, in metres.
    gap: [f32; 2],
    /// 1 while driving.
    ahead: f32,
    placed: bool,
    button: bool,
    dragged: f32,
}
impl Default for Camera {
    fn default() -> Self {
        let view = View { middle: [0.; 2], metres_per_pixel: OPENS_AT, turn: 0., follow: true, wide: false };
        Self {
            view,
            zoom: OPENS_AT,
            keys: [false; 4],
            pad: [false; 4],
            zooms: [false; 2],
            zoomed: 0.,
            speed: [0.; 2],
            owed: [0.; 2],
            gap: [0.; 2],
            ahead: 0.,
            placed: false,
            button: false,
            dragged: 0.,
        }
    }
}
impl Camera {
    pub fn view(&self) -> View {
        self.view
    }
    /// The app was opened or closed: it follows the player, and nothing is held. The zoom stays, and which way round it is.
    pub fn reset(&mut self) {
        *self = Self { zoom: self.zoom, view: View { metres_per_pixel: self.zoom, wide: self.view.wide, ..Self::default().view }, ..Self::default() };
    }
    /// The phone was turned.
    pub fn rotated(&mut self, wide: bool) {
        self.view.wide = wide;
    }
    /// Left, up, right or down is held now, on the keyboard or a `pad`, or isn't any more.
    pub fn go(&mut self, i: usize, pad: bool, down: bool) {
        let keys = if pad { &mut self.pad } else { &mut self.keys };
        if !std::mem::replace(&mut keys[i], down) && down {
            self.tap(i);
        }
    }
    /// The key for nearer (0) or farther (1) is held now, or isn't any more.
    pub fn hold_zoom(&mut self, i: usize, down: bool) {
        self.zooms[i] = down;
        self.zoomed = 0.;
        if down {
            self.wheel(if i == 0 { 1 } else { -1 });
        }
    }
    fn tap(&mut self, i: usize) {
        let d = [[-TAP, 0.], [0., -TAP], [TAP, 0.], [0., TAP]][i];
        self.owed = [self.owed[0] + d[0], self.owed[1] + d[1]];
        self.view.follow = false;
    }
    /// The mouse (`NativeMod::on_mouse`), only while the app is open: buttons held and how far it moved.
    pub fn mouse(&mut self, buttons: u8, dx: i32, dy: i32) -> Mouse {
        let down = buttons & 1 != 0;
        if !down {
            let click = std::mem::take(&mut self.button) && self.dragged < 8.;
            return Mouse { taken: false, click };
        }
        if !std::mem::replace(&mut self.button, true) {
            self.dragged = 0.;
        }
        let d = [dx.clamp(-2000, 2000) as f32, dy.clamp(-2000, 2000) as f32];
        self.dragged += d[0].hypot(d[1]);
        if self.dragged >= 8. {
            // The map goes with the hand.
            self.view.follow = false;
            self.shift([-d[0], -d[1]]);
        }
        Mouse { taken: true, click: false }
    }
    /// Wheel notches, up is nearer.
    pub fn wheel(&mut self, notches: i32) {
        self.zoom = (self.zoom * NOTCH.powi(-notches.clamp(-20, 20))).clamp(NEAREST, FARTHEST);
    }
    /// The next of a few distances, from far to near again.
    pub fn step_zoom(&mut self) {
        self.zoom = LEVELS.into_iter().find(|l| *l > self.zoom * 1.1).unwrap_or(LEVELS[0]);
    }
    /// Follows the player again.
    pub fn recentre(&mut self, player: [f32; 2]) {
        if !self.view.follow {
            self.view.follow = true;
            (self.owed, self.speed) = ([0.; 2], [0.; 2]);
            let to = self.place(player);
            self.gap = [self.view.middle[0] - to[0], self.view.middle[1] - to[1]];
        }
    }
    /// What Enter does: a waypoint at the crosshair or the icon by it, or the one there goes. None
    /// while following, as the crosshair is not up then.
    pub fn accept(&self, icons: &[(u32, [f32; 2])], waypoint: Option<[f32; 2]>) -> Act {
        if self.view.follow {
            return Act::None;
        }
        if waypoint.is_some_and(|w| from_middle(&self.view, w) < NEAR) {
            return Act::Clear;
        }
        match pick(icons, &self.view, NEAR) {
            Some((id, at)) => Act::Set(at, Some(id)),
            None => Act::Set(self.view.middle, None),
        }
    }
    fn shift(&mut self, pixels: [f32; 2]) {
        let d = self.view.across(pixels);
        for i in 0..2 {
            self.view.middle[i] = (self.view.middle[i] + d[i]).clamp(BOUNDS[i], BOUNDS[i + 2]);
        }
    }
    /// The middle that has the player where they belong.
    fn place(&self, player: [f32; 2]) -> [f32; 2] {
        let d = self.view.across([0., -if self.view.wide { AHEAD_WIDE } else { AHEAD } * self.ahead]);
        [player[0] + d[0], player[1] + d[1]]
    }
    /// A moment later. `heading` as the title has it: radians, 0 is north, turning left is up.
    pub fn tick(&mut self, dt: f32, player: [f32; 2], heading: f32, driving: bool) -> View {
        let dt = if dt.is_finite() { dt.clamp(0., 0.1) } else { 0. };
        let near = |rate: f32| 1. - (-rate * dt).exp();
        if self.zooms[0] != self.zooms[1] {
            self.zoomed += dt;
            if self.zoomed > HOLD {
                self.zoom = (self.zoom * ZOOM.powf(if self.zooms[0] { -dt } else { dt })).clamp(NEAREST, FARTHEST);
            }
        }
        let v = &mut self.view;
        v.metres_per_pixel = (v.metres_per_pixel.ln() + (self.zoom.ln() - v.metres_per_pixel.ln()) * near(12.)).exp().clamp(NEAREST, FARTHEST);
        let held = |i: usize| f32::from(self.keys[i] || self.pad[i]);
        let mut to = [held(2) - held(0), held(3) - held(1)];
        let long = to[0].hypot(to[1]).max(1.);
        to = to.map(|t| t / long * PAN);
        let mut go = [0.; 2];
        for i in 0..2 {
            self.speed[i] += (to[i] - self.speed[i]) * near(14.);
            let part = self.owed[i] * near(18.);
            self.owed[i] -= part;
            go[i] = part + self.speed[i] * dt;
        }
        if !player.iter().all(|p| p.is_finite()) || !heading.is_finite() {
            return self.view;
        }
        if !self.placed {
            // There at once as it opens.
            self.placed = true;
            self.ahead = f32::from(driving);
            self.view.turn = if driving { heading } else { 0. };
        }
        if self.view.follow {
            self.ahead += (f32::from(driving) - self.ahead) * near(4.);
            let v = &mut self.view;
            v.turn = short(v.turn + short(if driving { heading } else { 0. } - v.turn) * near(5.));
            let far = v.metres_per_pixel * 3. * LONG;
            for g in &mut self.gap {
                // From very far off it doesn't fly across the whole map.
                *g = g.clamp(-far, far) * (1. - near(9.));
            }
            let to = self.place(player);
            self.view.middle = [to[0] + self.gap[0], to[1] + self.gap[1]];
        } else {
            self.shift(go);
        }
        self.view
    }
}
/// An angle as it is the shortest way round.
fn short(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}
fn from_middle(view: &View, at: [f32; 2]) -> f32 {
    let p = view.to_screen(at);
    (p[0] - view.size()[0] / 2.).hypot(p[1] - view.size()[1] / 2.)
}
/// The icon nearest the crosshair, at most `reach` pixels off.
pub fn pick(icons: &[(u32, [f32; 2])], view: &View, reach: f32) -> Option<(u32, [f32; 2])> {
    icons.iter().map(|i| (from_middle(view, i.1), i)).filter(|i| i.0 <= reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|i| *i.1)
}

// --- The title's functions; all of this only on its script thread ---

/// Calls one of `NAMES` by its name with these cells.
pub type Invoke<'a> = &'a dyn Fn(&str, &[u64]) -> Option<[u64; 4]>;
pub const SET: &str = "HUD::_SET_NEW_WAYPOINT_AT_COORD";
pub const OFF: &str = "MAP::SET_WAYPOINT_OFF";
pub const ACTIVE: &str = "MAP::IS_WAYPOINT_ACTIVE";
pub const WHERE: &str = "MAP::_GET_WAYPOINT_COORDS";
pub const HAS_ROUTE: &str = "PATH::_HAS_ROUTE_IN_GPS_SLOT";
pub const COLOUR: &str = "HUD::_GET_COLOR_FROM_NAME";
/// Signatures: `f32,f32,f32,i32->`, `->`, `->b`, `->v3`, `i32->b`, `u32,i32*,i32*,i32*,i32*->`.
pub const NAMES: [&str; 6] = [SET, OFF, ACTIVE, WHERE, HAS_ROUTE, COLOUR];

/// Sets or clears the player's waypoint; `z` is the ground's height there.
pub fn act(invoke: Invoke, act: Act, z: f32) {
    match act {
        Act::None => {}
        // Three numbers of their own, not a packed place. The last is 0, as in Notes and VISE.
        Act::Set([x, y], _) if x.is_finite() && y.is_finite() => {
            let z = if z.is_finite() { z } else { 0. };
            invoke(SET, &[x, y, z].map(|v| u64::from(v.to_bits())).into_iter().chain([0]).collect::<Vec<_>>());
        }
        Act::Set(..) => {}
        Act::Clear => {
            invoke(OFF, &[]);
        }
    }
}
/// The player's waypoint, whether it was set here or on the title's own map.
pub fn waypoint(invoke: Invoke) -> Option<[f32; 2]> {
    if invoke(ACTIVE, &[])?[0] & 255 == 0 {
        return None;
    }
    let v = invoke(WHERE, &[])?[0];
    let at = [f32::from_bits(v as u32), f32::from_bits((v >> 32) as u32)];
    (sane(at) && at != [0.; 2]).then_some(at)
}
/// Which GPS slots have a route now, a bit each; all if the title doesn't say.
pub fn slots(invoke: Invoke) -> u32 {
    (0..4).map(|i| u32::from(invoke(HAS_ROUTE, &[i]).is_none_or(|v| v[0] & 255 != 0)) << i).sum()
}
/// The title's colours for its routes, as it has them now: they change with its colour-blind setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub waypoint: [f32; 3],
    pub mission: [f32; 3],
}
impl Default for Colours {
    fn default() -> Self {
        // As the running title has them without that setting.
        Self { waypoint: [34., 232., 205.], mission: [255., 116., 166.] }
    }
}
pub fn colours(invoke: Invoke) -> Colours {
    let ask = |name: u32| {
        let mut out = [[-1i32; 4]; 4];
        let at = std::array::from_fn::<_, 4, _>(|i| (&raw mut out[i]) as u64);
        invoke(COLOUR, &[u64::from(name), at[0], at[1], at[2], at[3]])?;
        // Written by the title through the addresses above.
        let rgb: [i32; 3] = std::array::from_fn(|i| unsafe { std::ptr::read_volatile(&raw const out[i][0]) });
        (rgb.iter().all(|v| (0..256).contains(v)) && rgb != [0; 3]).then(|| rgb.map(|v| v as f32))
    };
    let own = Colours::default();
    Colours { waypoint: ask(joaat("COLOR_WAYPOINT")).unwrap_or(own.waypoint), mission: ask(joaat("COLOR_OBJECTIVE")).unwrap_or(own.mission) }
}
const fn joaat(name: &str) -> u32 {
    let (b, mut h, mut i) = (name.as_bytes(), 0u32, 0);
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

// --- Routes ---

const MANAGER: usize = 0x7bc_7e88;
const SLOT: usize = 0x2fb90;
/// At most; the title says how many there are (4 in 1.0.2.1), and what is behind them is not theirs.
const SLOTS: usize = 8;
const POINTS: usize = 0xa0;
const MOST: usize = (0x2f990 - 0x90) / 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Waypoint,
    Mission,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    /// The title's own: 3 is keeping to a side, others turn.
    pub code: u32,
    pub right: bool,
    /// Metres from the player along the route.
    pub far: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub slot: usize,
    pub kind: Kind,
    /// From the player on.
    pub points: Vec<[f32; 2]>,
    /// Metres left.
    pub left: f32,
    pub turn: Option<Turn>,
}
pub type Read<'a> = &'a dyn Fn(usize, &mut [u8]) -> bool;

fn sane(p: [f32; 2]) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() < 30_000.)
}
fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn word(read: Read, at: usize) -> Option<usize> {
    let mut b = [0; 8];
    (at != 0 && read(at, &mut b)).then(|| u64::from_le_bytes(b) as usize)
}
fn u32s(b: &[u8]) -> impl Iterator<Item = u32> + '_ {
    b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}
/// The routes in the title's GPS slots, of those `slots` has a bit for. A few times a second is
/// enough: between, `Route::go_on` takes off what was driven.
pub fn read_routes(read: Read, base: usize, slots: u32, player: [f32; 2], waypoint: Option<[f32; 2]>) -> Vec<Route> {
    let list = word(read, base.wrapping_add(MANAGER)).map_or(0, |m| m.wrapping_add(0x30));
    let (first, many) = (word(read, list).unwrap_or(0), word(read, list.wrapping_add(8)).unwrap_or(0) & 0xffff);
    if first == 0 || !sane(player) {
        return Vec::new();
    }
    (0..many.min(SLOTS)).filter(|i| slots >> i & 1 != 0).filter_map(|i| route(read, first.wrapping_add(i * SLOT), i, player, waypoint)).collect()
}
fn route(read: Read, at: usize, slot: usize, player: [f32; 2], waypoint: Option<[f32; 2]>) -> Option<Route> {
    let mut head = [0; 0x90];
    read(at, &mut head).then_some(())?;
    let head: Vec<u32> = u32s(&head).collect();
    let count = head[4] as usize;
    if !(2..=MOST).contains(&count) {
        return None;
    }
    let mut raw = vec![0; count * 16];
    read(at.wrapping_add(POINTS), &mut raw).then_some(())?;
    // `of[i]` is where the title's point i went, as points on top of each other become one.
    let (mut points, mut of): (Vec<[f32; 2]>, Vec<usize>) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for p in raw.chunks_exact(16) {
        let mut v = u32s(p).map(f32::from_bits);
        let p = [v.next()?, v.next()?];
        // One point that can't be: it is being written, or isn't a route.
        sane(p).then_some(())?;
        if points.last().is_none_or(|l| apart(*l, p) >= 0.05) {
            points.push(p);
        }
        of.push(points.len() - 1);
    }
    let (a, b) = (*points.first()?, *points.last()?);
    if points.len() < 2 {
        return None;
    }
    let ends = |w: [f32; 2]| apart(a, w).min(apart(b, w));
    let kind = if waypoint.is_some_and(|w| ends(w) < 250.) { Kind::Waypoint } else { Kind::Mission };
    // Slot 0 is the player's own: with no waypoint near, what is in it is old.
    if slot == 0 && kind == Kind::Mission && waypoint.is_none() {
        return None;
    }
    let mut turns = Vec::new();
    let (cap, live, list) = (head[0x20], head[0x21], head[0x22] as usize | (head[0x23] as usize) << 32);
    if list != 0 && cap <= 64 && live <= cap && live > 0 {
        let mut b = vec![0; live as usize * 16];
        if read(list, &mut b) {
            for t in b.chunks_exact(16) {
                let t: Vec<u32> = u32s(t).collect();
                if let (2, 1 | 2, Some(i)) = (t[1], t[3], of.get(t[0] as usize))
                    && !matches!(t[2], 0 | 7)
                {
                    // 1 is right, 2 left: checked against a live route's own bends.
                    turns.push((*i, t[2], t[3] == 1));
                }
            }
        }
    }
    let (from_a, from_b) = (apart(a, player), apart(b, player));
    let back = from_a > from_b && waypoint.filter(|_| kind == Kind::Waypoint).is_none_or(|w| apart(b, w) > apart(a, w));
    if back {
        let last = points.len() - 1;
        points.reverse();
        for t in &mut turns {
            // Driven the other way its sides are swapped too.
            (t.0, t.2) = (last - t.0, !t.2);
        }
    }
    let mut along = vec![0.; points.len()];
    for i in 1..points.len() {
        along[i] = along[i - 1] + apart(points[i - 1], points[i]);
    }
    let whole = *along.last()?;
    let (i, t, off) = nearest(&points, player);
    let start = if off < 150. { along[i] + (along[i + 1] - along[i]) * t } else { 0. };
    let turn = turns.into_iter().filter(|t| along[t.0] > start + 3.).min_by_key(|t| t.0);
    let turn = turn.map(|(i, code, right)| Turn { code, right, far: along[i] - start });
    if off < 150. {
        points = cut(&points, i, t);
    }
    Some(Route { slot, kind, points, left: whole - start, turn })
}
/// The place on a line nearest `at`: its piece, how far along that, and how far off.
fn nearest(points: &[[f32; 2]], at: [f32; 2]) -> (usize, f32, f32) {
    let mut best = (0, 0., f32::MAX);
    for (i, w) in points.windows(2).enumerate() {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let t = (((at[0] - w[0][0]) * d[0] + (at[1] - w[0][1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-6)).clamp(0., 1.);
        let off = apart([w[0][0] + d[0] * t, w[0][1] + d[1] * t], at);
        if off < best.2 {
            best = (i, t, off);
        }
    }
    best
}
/// The line from piece `i`, `t` along it, on.
fn cut(points: &[[f32; 2]], i: usize, t: f32) -> Vec<[f32; 2]> {
    let (a, b) = (points[i], points[i + 1]);
    std::iter::once([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]).chain(points[i + 1..].iter().copied()).collect()
}
impl Route {
    /// Takes off what the player has driven since it was read; looks only just ahead.
    pub fn go_on(&mut self, player: [f32; 2]) {
        let (mut far, mut end) = (0., 1);
        while end < self.points.len() && (end < 2 || far < 120.) {
            far += apart(self.points[end - 1], self.points[end]);
            end += 1;
        }
        if end < 2 || !sane(player) {
            return;
        }
        let (i, t, off) = nearest(&self.points[..end], player);
        if off > 40. {
            return;
        }
        let gone: f32 = self.points[..=i].windows(2).map(|w| apart(w[0], w[1])).sum::<f32>() + apart(self.points[i], self.points[i + 1]) * t;
        self.points = cut(&self.points, i, t);
        self.left = (self.left - gone).max(0.);
        self.turn = self.turn.map(|t| Turn { far: t.far - gone, ..t }).filter(|t| t.far > 0.);
    }
}

// --- Drawing ---

type Rgb = [f32; 3];
/// As in draw.rs: the phone shows a picture at a bit over half its brightness.
fn lit(c: Rgb) -> Rgb {
    c.map(|v| (v * 1.4).min(255.))
}
fn dot(target: &mut Canvas, x: usize, y: usize, c: Rgb, a: f32) {
    if let Some(p) = target.px.get_mut((y * target.w + x) * 4..).and_then(|t| t.get_mut(..3)) {
        for (p, c) in p.iter_mut().zip(c) {
            *p = (f32::from(*p) + (c - f32::from(*p)) * a + 0.5) as u8;
        }
    }
}
/// Every pixel in a box round `at`, with its middle's place from there.
fn around(target: &mut Canvas, at: [f32; 2], reach: f32, mut colour: impl FnMut([f32; 2]) -> Option<(Rgb, f32)>) {
    let span = |c: f32, most: f32| (c - reach).clamp(0., most) as usize..(c + reach + 1.).clamp(0., most) as usize;
    for y in span(at[1], target.h as f32) {
        for x in span(at[0], target.w as f32) {
            if let Some((c, a)) = colour([x as f32 + 0.5 - at[0], y as f32 + 0.5 - at[1]]) {
                dot(target, x, y, c, a.clamp(0., 1.));
            }
        }
    }
}
/// How much of each pixel a line of this half width covers; joints aren't drawn twice.
fn cover(mask: &mut [u8], [w, h]: [usize; 2], line: &[[f32; 2]], half: f32) {
    let (reach, wide, high) = (half + 1., w as f32, h as f32);
    for piece in line.windows(2) {
        let (a, b) = (piece[0], piece[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = (dx * dx + dy * dy).max(1e-6);
        let rows = (a[1].min(b[1]) - reach).clamp(0., high) as usize..(a[1].max(b[1]) + reach + 1.).clamp(0., high) as usize;
        for y in rows {
            // Only the part of the line near this row: long slanted pieces stay cheap.
            let row = y as f32 + 0.5;
            let (mut from, mut to) = (a[0].min(b[0]), a[0].max(b[0]));
            if dy.abs() > 1e-3 {
                let (p, q) = (((row - reach - a[1]) / dy).clamp(0., 1.), ((row + reach - a[1]) / dy).clamp(0., 1.));
                (from, to) = ((a[0] + dx * p).min(a[0] + dx * q), (a[0] + dx * p).max(a[0] + dx * q));
            }
            for x in (from - reach).clamp(0., wide) as usize..(to + reach + 1.).clamp(0., wide) as usize {
                let (px, py) = (x as f32 + 0.5 - a[0], row - a[1]);
                let t = ((px * dx + py * dy) / long).clamp(0., 1.);
                let c = ((half - (px - t * dx).hypot(py - t * dy) + 0.5).clamp(0., 1.) * 255.) as u8;
                if let Some(m) = mask.get_mut(y * w + x) {
                    *m = (*m).max(c);
                }
            }
        }
    }
}
fn lines(target: &mut Canvas, lines: &[Vec<[f32; 2]>], half: f32, colour: Rgb) {
    let mut mask = vec![0u8; target.w * target.h];
    for l in lines {
        cover(&mut mask, [target.w, target.h], l, half);
    }
    for (i, m) in mask.iter().enumerate().filter(|m| *m.1 > 0) {
        dot(target, i % target.w, i / target.w, colour, f32::from(*m) / 255.);
    }
}
/// The route as a thick line with a darker edge.
pub fn draw_route(target: &mut Canvas, view: &View, route: &Route, colours: &Colours) {
    let colour = if route.kind == Kind::Waypoint { colours.waypoint } else { colours.mission };
    let far = 40.;
    let (mut parts, mut now, mut last): (Vec<Vec<[f32; 2]>>, Vec<[f32; 2]>, Option<[f32; 2]>) = Default::default();
    let end = route.points.len().saturating_sub(1);
    for (i, p) in route.points.iter().enumerate() {
        let p = view.to_screen(*p);
        let Some(l) = last else {
            last = Some(p);
            continue;
        };
        // Points closer than a pixel or two add nothing.
        if apart(l, p) < 1.5 && i != end {
            continue;
        }
        let off = |k: usize, most: f32| l[k].max(p[k]) < -far || l[k].min(p[k]) > most + far;
        if off(0, view.size()[0]) || off(1, view.size()[1]) {
            if !now.is_empty() {
                parts.push(std::mem::take(&mut now));
            }
        } else {
            if now.is_empty() {
                now.push(l);
            }
            now.push(p);
        }
        last = Some(p);
    }
    parts.push(now);
    let half = 6.;
    lines(target, &parts, half + 2.2, colour.map(|v| v * 0.45));
    lines(target, &parts, half, lit(colour));
}
/// The waypoint: a pin with its tip there, or a dot at the edge towards it.
pub fn draw_waypoint(target: &mut Canvas, view: &View, at: [f32; 2], colours: &Colours) {
    let p = view.to_screen(at);
    if !p.iter().all(|v| v.is_finite()) {
        return;
    }
    let (colour, edge) = (lit(colours.waypoint), [12.; 3]);
    let margin = 26.;
    let [w, h] = view.size();
    let d = [p[0] - w / 2., p[1] - h / 2.];
    // At the top it stays below the strip.
    let high = h / 2. - if d[1] < 0. { margin + 95. } else { margin };
    let out = (d[0].abs() / (w / 2. - margin)).max(d[1].abs() / high);
    if out > 1. {
        let p = [w / 2. + d[0] / out, h / 2. + d[1] / out];
        around(target, p, 14., |q| {
            let r = q[0].hypot(q[1]);
            (r < 13.).then(|| (if r < 8.5 { colour } else { edge }, 12.5 - r))
        });
        return;
    }
    // A disc and the two lines from its sides to the tip.
    let (round, high) = (17., 36.);
    let slope = f32::asin(round / high).sin_cos();
    around(target, [p[0], p[1] - high * 0.6], high, |q| {
        let (x, y) = (q[0].abs(), q[1] - high * 0.6);
        let disc = round - x.hypot(y + high);
        // Within the cone, up to where it touches the disc.
        let cone = if y > round * round / high - high && y < 0. { (-y * slope.0 - x * slope.1).min(high) } else { f32::MIN };
        let inside = disc.max(cone);
        if inside < -0.5 {
            return None;
        }
        let c = if x.hypot(y + high) < 6. { [235.; 3] } else if inside < 2. { edge } else { colour };
        Some((c, inside + 0.5))
    });
}
/// The title's crosshair, measured from a screenshot: four arcs; bigger when `on` something.
pub fn draw_crosshair(target: &mut Canvas, on: bool) {
    let grow = if on { 4. } else { 0. };
    around(target, [target.w as f32 / 2., target.h as f32 / 2.], 48., |q| {
        let r = q[0].hypot(q[1]);
        let edge = 4.2 - (r - 35. - grow).abs();
        if edge < -0.5 {
            return None;
        }
        // Each arc is 68 degrees of 90, the first from 11 left of up.
        let a = (q[0].atan2(-q[1]).to_degrees() + 11.).rem_euclid(90.);
        let ends = a.min(68. - a).to_radians() * r;
        let inside = edge.min(ends);
        (inside > -0.5).then(|| (if inside > 1.4 { lit([184.; 3]) } else { [70.; 3] }, (inside + 0.5).min(1.)))
    });
}

/// How a distance reads: "250 m", "1.4 km", or "400 ft", "0.6 mi".
pub fn distance(metres: f32, miles: bool) -> String {
    let m = if metres.is_finite() { metres.clamp(0., 99_000.) } else { 0. };
    let long = |v: f32, unit: &str| if v < 9.95 { format!("{v:.1} {unit}") } else { format!("{v:.0} {unit}") };
    match miles {
        false if m < 995. => format!("{:.0} m", (m / 10.).round() * 10.),
        false => long(m / 1000., "km"),
        true if m < 152. => format!("{:.0} ft", (m * 3.2808 / 50.).round() * 50.),
        true => long(m / 1609.34, "mi"),
    }
}
/// A sign as lines in a box one high; how wide it is.
fn sign(c: char) -> (f32, Vec<Vec<[f32; 2]>>) {
    use std::f32::consts::PI;
    // Part of an oval, from and to in half turns, clockwise from the right.
    let oval = |x: f32, y: f32, w: f32, h: f32, a: f32, b: f32| -> Vec<[f32; 2]> {
        (0..=14).map(|i| (a + (b - a) * i as f32 / 14.) * PI).map(|t| [x + w * t.cos(), y + h * t.sin()]).collect()
    };
    let w = 0.5;
    match c {
        '0' => (w, vec![oval(0.25, 0.27, 0.25, 0.27, -1., 0.), oval(0.25, 0.73, 0.25, 0.27, 0., 1.), vec![[0., 0.27], [0., 0.73]], vec![[0.5, 0.27], [0.5, 0.73]]]),
        '1' => (0.26, vec![vec![[0., 0.2], [0.2, 0.], [0.2, 1.]]]),
        '2' => (w, vec![[oval(0.25, 0.26, 0.25, 0.26, -1., 0.15), vec![[0., 1.], [0.5, 1.]]].concat()]),
        '3' => (w, vec![oval(0.24, 0.25, 0.23, 0.25, -0.9, 0.5), oval(0.24, 0.74, 0.26, 0.26, -0.5, 0.9)]),
        '4' => (w, vec![vec![[0.38, 1.], [0.38, 0.], [0., 0.7], [0.5, 0.7]]]),
        '5' => (w, vec![[vec![[0.46, 0.], [0.05, 0.], [0.02, 0.46]], oval(0.24, 0.69, 0.26, 0.31, -0.7, 0.85)].concat()]),
        '6' => (w, vec![oval(0.25, 0.7, 0.25, 0.3, 0., 2.), [vec![[0.4, 0.]], oval(0.25, 0.7, 0.25, 0.3, -0.75, -1.)].concat()]),
        '7' => (w, vec![vec![[0., 0.], [0.5, 0.], [0.16, 1.]]]),
        '8' => (w, vec![oval(0.25, 0.24, 0.22, 0.24, 0., 2.), oval(0.25, 0.74, 0.25, 0.26, 0., 2.)]),
        '9' => (w, vec![oval(0.25, 0.3, 0.25, 0.3, 0., 2.), [vec![[0.1, 1.]], oval(0.25, 0.3, 0.25, 0.3, 0.25, 0.)].concat()]),
        '.' => (0.04, vec![vec![[0.02, 0.98], [0.02, 1.]]]),
        'm' => (0.72, vec![vec![[0., 0.42], [0., 1.]], [oval(0.18, 0.6, 0.18, 0.18, -1., 0.), vec![[0.36, 1.]]].concat(), [oval(0.54, 0.6, 0.18, 0.18, -1., 0.), vec![[0.72, 1.]]].concat()]),
        'k' => (0.4, vec![vec![[0., 0.], [0., 1.]], vec![[0.36, 0.44], [0.02, 0.74]], vec![[0.13, 0.66], [0.4, 1.]]]),
        'i' => (0.04, vec![vec![[0.02, 0.42], [0.02, 1.]], vec![[0.02, 0.16], [0.02, 0.18]]]),
        'f' => (0.32, vec![[vec![[0.32, 0.]], oval(0.27, 0.18, 0.15, 0.18, -0.6, -1.), vec![[0.12, 1.]]].concat(), vec![[0., 0.42], [0.3, 0.42]]]),
        't' => (0.32, vec![[vec![[0.12, 0.16]], oval(0.27, 0.84, 0.15, 0.16, 1., 0.5)].concat(), vec![[0., 0.42], [0.3, 0.42]]]),
        _ => (0.12, Vec::new()),
    }
}
/// Writes with those signs, `high` pixels high, from the left; where it ends.
pub fn write(target: &mut Canvas, text: &str, at: [f32; 2], high: f32, half: f32, colour: [f32; 3]) -> f32 {
    let (mut x, mut all) = (at[0], Vec::new());
    for c in text.chars().take(24) {
        let (wide, parts) = sign(c);
        all.extend(parts.into_iter().map(|p| p.into_iter().map(|q| [x + q[0] * high, at[1] + q[1] * high]).collect::<Vec<_>>()));
        x += (wide + 0.24) * high;
    }
    lines(target, &all, half, colour);
    x - 0.24 * high
}
/// The strip at the top: the next turn and how far it is, and at the right what is left in all. On
/// the phone's side it takes only the corner, as there is little height.
pub fn draw_strip(target: &mut Canvas, route: &Route, colours: &Colours, miles: bool) {
    const HIGH: f32 = 92.;
    let wide = if target.w > target.h { 440 } else { target.w };
    let ground = lit([28., 31., 46.]);
    for y in 0..HIGH as usize + 3 {
        for x in 0..wide {
            if y < HIGH as usize {
                dot(target, x, y, ground, 0.94);
            } else {
                dot(target, x, y, lit(if route.kind == Kind::Waypoint { colours.waypoint } else { colours.mission }), 1.);
            }
        }
    }
    let white = [250.; 3];
    // Straight on, or bent to the side; keeping to a side bends less.
    let (mut shaft, mut tip, way) = match route.turn {
        Some(t) => {
            let side = if t.right { 1. } else { -1. };
            if t.code == 3 {
                (vec![[0., 24.], [0., 6.], [side * 13., -11.]], [side * 17., -16.], [side * 0.62, -0.78])
            } else {
                (vec![[-side * 11., 24.], [-side * 11., -4.], [-side * 6., -9.], [side * 10., -9.]], [side * 17., -9.], [side, 0.])
            }
        }
        None => (vec![[0., 24.], [0., -14.]], [0., -22.], [0., -1.]),
    };
    let put = |p: [f32; 2]| [p[0] + 52., p[1] + HIGH / 2.];
    shaft.iter_mut().for_each(|p| *p = put(*p));
    tip = put(tip);
    let head = [0.8f32, -0.8].map(|a| {
        let (s, c) = a.sin_cos();
        [tip[0] - (way[0] * c - way[1] * s) * 16., tip[1] - (way[0] * s + way[1] * c) * 16.]
    });
    lines(target, &[shaft, vec![head[0], tip, head[1]]], 3.6, white);
    let far = route.turn.map_or(route.left, |t| t.far);
    write(target, &distance(far, miles), [100., 30.], 32., 2.7, white);
    if route.turn.is_some() {
        let text = distance(route.left, miles);
        let long = text.chars().map(|c| (sign(c).0 + 0.24) * 21.).sum::<f32>() - 0.24 * 21.;
        write(target, &text, [wide as f32 - 28. - long, 36.], 21., 1.8, [190.; 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, f32::consts::PI};

    fn close(a: [f32; 2], b: [f32; 2], by: f32) {
        assert!(apart(a, b) < by, "{a:?} is not {b:?}");
    }
    fn run(c: &mut Camera, seconds: f32, player: [f32; 2], heading: f32, driving: bool) -> View {
        for _ in 0..(seconds * 60.) as usize {
            c.tick(1. / 60., player, heading, driving);
        }
        c.view()
    }
    #[test]
    fn places_go_to_the_screen_and_back() {
        let v = View { middle: [100., 50.], metres_per_pixel: 2., turn: 0., follow: false, wide: false };
        close(v.to_screen([100., 150.]), [256., 462.], 1e-3);
        close(v.to_screen([200., 50.]), [306., 512.], 1e-3);
        // Heading west, west is up and north is right.
        let v = View { turn: PI / 2., ..v };
        close(v.to_screen([0., 50.]), [256., 462.], 1e-3);
        close(v.to_screen([100., 150.]), [306., 512.], 1e-3);
        for p in [[0., 0.], [511., 1000.], [37., 600.]] {
            close(v.to_screen(v.to_world(p)), p, 0.01);
        }
    }
    #[test]
    fn it_follows_and_turns_with_you_only_while_driving() {
        let mut c = Camera::default();
        let v = c.tick(0.016, [500., 600.], 1., false);
        assert_eq!((v.middle, v.turn, v.follow), ([500., 600.], 0., true), "on foot north is up");
        let v = run(&mut c, 3., [500., 600.], 1., true);
        assert!((v.turn - 1.).abs() < 0.01);
        close(v.to_screen([500., 600.]), [256., 512. + AHEAD], 1.);
        let v = run(&mut c, 3., [500., 600.], 1., false);
        assert!(v.turn.abs() < 0.01);
        close(v.to_screen([500., 600.]), [256., 512.], 1.);
        // Opened in a car it is that way round at once.
        let v = Camera::default().tick(0.016, [0., 0.], -2., true);
        close(v.to_screen([0., 0.]), [256., 512. + AHEAD], 1.);
    }
    #[test]
    fn it_turns_the_short_way_round() {
        let mut c = Camera::default();
        c.tick(0.016, [0.; 2], 3., true);
        for _ in 0..200 {
            let v = c.tick(0.016, [0.; 2], -3., true);
            assert!(v.turn.abs() > 2.9, "not by way of north");
        }
        assert!((short(c.view().turn) + 3.).abs() < 0.02);
    }
    #[test]
    fn arrows_move_it_until_it_is_recentred() {
        let mut c = Camera::default();
        c.tick(0.016, [0.; 2], 0., false);
        c.go(2, false, true);
        let v = run(&mut c, 1., [0.; 2], 0., false);
        assert!(!v.follow && v.middle[0] > 400. * v.metres_per_pixel && v.middle[1].abs() < 0.01, "right is east: {v:?}");
        c.go(2, false, false);
        let still = run(&mut c, 1., [0.; 2], 0., false).middle;
        close(run(&mut c, 1., [900.; 2], 0., false).middle, still, 0.1);
        c.recentre([0.; 2]);
        let first = c.tick(0.016, [0.; 2], 0., false).middle;
        assert!(first[0] > still[0] * 0.5, "it slides back");
        close(run(&mut c, 2., [0.; 2], 0., false).middle, [0.; 2], 0.5);
        // A short tap that no tick saw held still moves it.
        c.go(1, true, true);
        c.go(1, true, false);
        let v = run(&mut c, 1., [0.; 2], 0., false);
        assert!((v.middle[1] / v.metres_per_pixel - TAP).abs() < 1.);
    }
    #[test]
    fn the_mouse_drags_or_clicks() {
        let mut c = Camera::default();
        c.tick(0.016, [0.; 2], 0., false);
        assert_eq!(c.mouse(0, 50, 50), Mouse::default(), "without the button it is the title's");
        assert!(c.mouse(1, 1, 1).taken && c.view().follow);
        assert_eq!(c.mouse(0, 0, 0), Mouse { taken: false, click: true });
        c.mouse(1, 0, 0);
        c.mouse(1, 100, 0);
        let v = c.view();
        close(v.middle, [-100. * v.metres_per_pixel, 0.], 0.01);
        assert_eq!(c.mouse(0, 0, 0), Mouse::default(), "a drag is no click");
    }
    #[test]
    fn zoom_is_smooth_and_has_ends_and_the_map_too() {
        let mut c = Camera::default();
        c.wheel(1);
        let v = c.tick(0.016, [0.; 2], 0., false);
        assert!(v.metres_per_pixel < OPENS_AT && v.metres_per_pixel > OPENS_AT / NOTCH);
        for (n, end) in [(99, NEAREST), (-99, FARTHEST)] {
            for _ in 0..3 {
                c.wheel(n);
            }
            assert!((run(&mut c, 2., [0.; 2], 0., false).metres_per_pixel / end - 1.).abs() < 0.01);
        }
        let mut seen = Vec::new();
        for _ in 0..5 {
            c.step_zoom();
            seen.push(c.zoom);
        }
        assert_eq!(seen, [0.5, 1.2, 3.5, 10., 0.5]);
        c.step_zoom();
        c.go(0, false, true);
        for _ in 0..20 {
            c.wheel(-5);
            run(&mut c, 5., [0.; 2], 0., false);
        }
        assert_eq!(c.view().middle[0], BOUNDS[0]);
        c.reset();
        assert!(c.view().follow && c.zoom == FARTHEST && !c.keys[0]);
        for bad in [f32::NAN, f32::INFINITY] {
            c.tick(bad, [bad; 2], bad, true);
        }
        assert!(sane(c.tick(0.016, [5., 5.], 0., false).middle));
    }
    #[test]
    fn on_its_side_everything_is_where_it_belongs() {
        let mut c = Camera::default();
        c.rotated(true);
        c.reset();
        let v = run(&mut c, 3., [500., 600.], 1., true);
        assert!(v.wide);
        close(v.to_screen([500., 600.]), [512., 256. + AHEAD_WIDE], 1.);
        close(v.to_screen(v.to_world([1000., 20.])), [1000., 20.], 0.01);
        c.mouse(1, 0, -100);
        close(c.view().to_screen(c.view().middle), [512., 256.], 0.01);
        c.rotated(false);
        close(c.view().to_screen(c.view().middle), [256., 512.], 0.01);
    }
    #[test]
    fn a_held_zoom_key_goes_on() {
        let mut c = Camera::default();
        c.hold_zoom(0, true);
        assert!((c.zoom - OPENS_AT / NOTCH).abs() < 1e-3, "a tap is a notch");
        run(&mut c, 0.2, [0.; 2], 0., false);
        assert!((c.zoom - OPENS_AT / NOTCH).abs() < 1e-3);
        run(&mut c, 3., [0.; 2], 0., false);
        assert_eq!(c.zoom, NEAREST);
        c.hold_zoom(0, false);
        c.hold_zoom(1, true);
        run(&mut c, 1.25, [0.; 2], 0., false);
        assert!((c.zoom / (NEAREST * NOTCH * ZOOM) - 1.).abs() < 0.1, "{}", c.zoom);
    }
    #[test]
    fn enter_sets_snaps_and_clears() {
        let mut c = Camera::default();
        c.tick(0.016, [0.; 2], 0., false);
        assert_eq!(c.accept(&[], None), Act::None);
        c.mouse(1, 0, -100);
        c.mouse(0, 0, 0);
        let m = c.view().middle;
        assert_eq!(c.accept(&[(7, [m[0] + 400., m[1]])], None), Act::Set(m, None));
        let icons = [(7, [m[0] + 9., m[1]]), (8, [m[0] + 4., m[1]])];
        assert_eq!(c.accept(&icons, None), Act::Set(icons[1].1, Some(8)));
        assert_eq!(c.accept(&icons, Some(icons[1].1)), Act::Clear);
        let calls = RefCell::new(Vec::new());
        let invoke = |n: &str, a: &[u64]| {
            calls.borrow_mut().push((n.to_string(), a.to_vec()));
            Some([if n == ACTIVE { 0xff01 } else { u64::from(3f32.to_bits()) << 32 | u64::from(2f32.to_bits()) }, 0, 0, 0])
        };
        act(&invoke, Act::Set([1., 2.], None), f32::NAN);
        act(&invoke, Act::Clear, 0.);
        act(&invoke, Act::None, 0.);
        let bits = |v: f32| u64::from(v.to_bits());
        assert_eq!(*calls.borrow(), [(SET.into(), vec![bits(1.), bits(2.), 0, 0]), (OFF.into(), vec![])]);
        assert_eq!(waypoint(&invoke), Some([2., 3.]));
        assert_eq!(waypoint(&|_, _| Some([0; 4])), None);
        assert_eq!(slots(&|_, a| Some([u64::from(a[0] == 1), 0, 0, 0])), 2);
        assert_eq!(slots(&|_, _| None), 0xf);
    }
    #[test]
    fn colours_by_name() {
        assert_eq!((joaat("COLOR_WHITE"), joaat("COLOR_OBJECTIVE"), joaat("COLOR_WAYPOINT")), (0x41dd2eaf, 0x0490deb3, 0x2799c363));
        let c = colours(&|_, a| {
            for (i, v) in [9, 8, 7, 255].into_iter().enumerate() {
                unsafe { *(a[i + 1] as *mut i32) = v };
            }
            Some([0; 4])
        });
        assert_eq!((c.waypoint, c.mission), ([9., 8., 7.], [9., 8., 7.]));
        assert_eq!(colours(&|_, _| Some([0; 4])), Colours::default());
    }

    const BASE: usize = 0x1000_0000;
    /// A title with these routes: points and `(point, code, side)`.
    struct Memory(Vec<(usize, Vec<u8>)>);
    impl Memory {
        fn new(routes: &[(usize, &[[f32; 2]], &[[u32; 3]])]) -> Self {
            let (manager, first) = (0x2000_0000usize, 0x3000_0000usize);
            let mut m = vec![(BASE + MANAGER, manager.to_le_bytes().to_vec()), (manager + 0x30, [first, 0x4_0004].map(usize::to_le_bytes).concat())];
            for (slot, points, turns) in routes {
                let (at, list) = (first + slot * SLOT, 0x5000_0000 + slot * 4096);
                let mut b = vec![0u8; POINTS];
                b[0x10..0x14].copy_from_slice(&(points.len() as u32).to_le_bytes());
                b[0x80..0x84].copy_from_slice(&64u32.to_le_bytes());
                b[0x84..0x88].copy_from_slice(&(turns.len() as u32).to_le_bytes());
                b[0x88..0x90].copy_from_slice(&list.to_le_bytes());
                b.extend(points.iter().flat_map(|p| [p[0], p[1], 4., 0.]).flat_map(f32::to_le_bytes));
                m.push((at, b));
                m.push((list, turns.iter().flat_map(|t| [t[0], 2, t[1], t[2]]).flat_map(u32::to_le_bytes).collect()));
            }
            Self(m)
        }
        fn read(&self, at: usize, out: &mut [u8]) -> bool {
            let Some((from, b)) = self.0.iter().find(|(from, b)| (*from..from + b.len()).contains(&at)) else { return false };
            b.get(at - from..at - from + out.len()).is_some_and(|b| {
                out.copy_from_slice(b);
                true
            })
        }
    }
    const WAY: [[f32; 2]; 6] = [[0., 0.], [0., 100.], [0., 100.], [100., 100.], [100., 300.], [400., 300.]];
    #[test]
    fn routes_are_read_from_where_you_are() {
        let m = Memory::new(&[(0, &WAY, &[[1, 2, 1], [4, 3, 2]]), (1, &[[5., 5.], [5., 900.]], &[])]);
        let read = |at: usize, out: &mut [u8]| m.read(at, out);
        let all = read_routes(&read, BASE, !0, [3., 40.], Some([410., 300.]));
        assert_eq!(all.len(), 2);
        let r = &all[0];
        assert_eq!((r.kind, r.points[0], r.points.len()), (Kind::Waypoint, [0., 40.], 5));
        assert_eq!((r.left, r.turn), (660., Some(Turn { code: 2, right: true, far: 60. })));
        assert_eq!((all[1].kind, all[1].turn), (Kind::Mission, None));
        let mut r = r.clone();
        r.go_on([50., 98.]);
        assert_eq!((r.points[0], r.left, r.turn), ([50., 100.], 550., None));
        // Past the first turn the next one is told.
        let r = &read_routes(&read, BASE, 1, [100., 150.], Some([410., 300.]))[0];
        assert_eq!(r.turn, Some(Turn { code: 3, right: false, far: 150. }));
        // Stored from its end, it is turned round.
        let back: Vec<_> = WAY.into_iter().rev().collect();
        let m = Memory::new(&[(0, &back, &[[1, 2, 2]])]);
        let r = &read_routes(&|at, out: &mut [u8]| m.read(at, out), BASE, 1, [0., 1.], Some([400., 300.]))[0];
        assert_eq!((r.points[0], r.turn), ([0., 1.], Some(Turn { code: 2, right: true, far: 399. })));
        // As the title had it on 2026-12-27: south, then west, which is a right turn.
        let m = Memory::new(&[(0, &[[1456., 204.], [1456., 201.], [1450., 188.], [1416., 179.], [1330., 151.]], &[[2, 2, 1]])]);
        let r = &read_routes(&|at, out: &mut [u8]| m.read(at, out), BASE, 1, [1456., 203.], Some([1330., 151.]))[0];
        assert!(r.turn.is_some_and(|t| t.right));
        // The waypoint is gone, so its old route is; and a slot the title says is empty isn't read.
        assert!(read_routes(&read, BASE, 1, [3., 40.], None).is_empty());
        assert!(read_routes(&read, BASE, 0, [3., 40.], Some([410., 300.])).is_empty());
    }
    #[test]
    fn garbage_is_no_route() {
        let nan: &[[f32; 2]] = &[[0., 0.], [f32::NAN, 3.]];
        let m = Memory::new(&[(0, nan, &[]), (1, &[[1., 1.]; 40], &[[900, 2, 2]]), (2, &WAY, &[[u32::MAX, 2, 2]]), (4, &WAY, &[])]);
        let all = read_routes(&|at, out: &mut [u8]| m.read(at, out), BASE, !0, [0.; 2], None);
        assert_eq!(all.iter().map(|r| (r.slot, r.turn)).collect::<Vec<_>>(), [(2, None)]);
        // Memory that answers everything with noise.
        for seed in 0..60u32 {
            let state = RefCell::new(seed.wrapping_mul(0x9e37_79b9) | 1);
            let noise = |_: usize, out: &mut [u8]| {
                assert!(out.len() <= MOST * 16, "never more than a slot holds");
                for b in out {
                    let mut s = state.borrow_mut();
                    *s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    *b = if seed % 3 == 0 && *s >> 30 != 0 { 0 } else { (*s >> 24) as u8 };
                }
                true
            };
            for mut r in read_routes(&noise, usize::MAX - 5, !0, [1., 1.], Some([2., 2.])) {
                r.go_on([0.; 2]);
            }
        }
    }
    #[test]
    fn strange_things_are_drawn_harmlessly() {
        let mut t = Canvas { w: 512, h: 1024, px: vec![9; 512 * 1024 * 4] };
        let c = Colours::default();
        for mpp in [NEAREST, FARTHEST] {
            let v = View { middle: [0.; 2], metres_per_pixel: mpp, turn: 1., follow: false, wide: false };
            let r = Route { slot: 0, kind: Kind::Waypoint, points: vec![[-3e4, 2.], [3e4, 5.], [0., -3e4]], left: f32::INFINITY, turn: None };
            draw_route(&mut t, &v, &r, &c);
            draw_strip(&mut t, &r, &c, false);
            draw_waypoint(&mut t, &v, [3e4, 3e4], &c);
            draw_waypoint(&mut t, &v, [f32::NAN, 0.], &c);
            draw_route(&mut t, &v, &Route { points: vec![], ..r }, &c);
        }
        // A target too short only loses pixels.
        t.px.truncate(4096);
        draw_crosshair(&mut t, true);
        assert!(t.px.chunks(4).all(|p| p[3] == 9), "the alpha is left");
    }
    #[test]
    fn distances_read_well() {
        let d = |m, miles| distance(m, miles);
        assert_eq!([d(3., false), d(247., false), d(994.9, false), d(1449., false), d(12_400., false)], ["0 m", "250 m", "990 m", "1.4 km", "12 km"]);
        assert_eq!([d(100., true), d(700., true), d(f32::NAN, true)], ["350 ft", "0.4 mi", "0 ft"]);
        assert!("0123456789.mkift".chars().all(|c| !sign(c).1.is_empty()));
    }
    #[test]
    #[ignore = "for looking at: NAV=<folder>"]
    fn navigation_drawing() {
        let dir = std::env::var("NAV").unwrap();
        let ground = || Canvas { w: 512, h: 1024, px: [210u8, 214, 218, 255].repeat(512 * 1024) };
        let c = Colours::default();
        let bend: Vec<[f32; 2]> = (0..60).map(|i| i as f32 / 59. * PI / 2.).map(|a| [220. - 60. * a.cos(), 200. + 60. * a.sin()]).collect();
        let points = [vec![[0., 0.], [0., 120.], [160., 120.], [160., 200.]], bend, vec![[600., 260.]]].concat();
        let turn = Some(Turn { code: 2, right: true, far: 120. });
        let mut r = Route { slot: 0, kind: Kind::Waypoint, points, left: 1430., turn };
        let start = std::time::Instant::now();
        let mut a = ground();
        let v = View { middle: [80., 100.], metres_per_pixel: 0.8, turn: 0., follow: false, wide: false };
        draw_route(&mut a, &v, &r, &c);
        draw_waypoint(&mut a, &v, [220., 260.], &c);
        draw_crosshair(&mut a, false);
        draw_strip(&mut a, &r, &c, false);
        println!("drawn in {:?}", start.elapsed());
        let mut b = ground();
        (r.kind, r.turn) = (Kind::Mission, Some(Turn { code: 3, right: false, far: 640. }));
        let v = View { turn: -0.7, ..v };
        draw_route(&mut b, &v, &r, &c);
        draw_waypoint(&mut b, &v, [900., 900.], &c);
        draw_strip(&mut b, &r, &c, true);
        for (i, line) in ["0123456789", "3.5 km 86 m", "0.7 mi 450 ft"].iter().enumerate() {
            write(&mut b, line, [30., 760. + i as f32 * 70.], 40., 3.2, [40.; 3]);
        }
        let mut w = Canvas { w: 1024, h: 512, px: [210u8, 214, 218, 255].repeat(512 * 1024) };
        let v = View { wide: true, ..v };
        draw_route(&mut w, &v, &r, &c);
        draw_waypoint(&mut w, &v, [900., 900.], &c);
        draw_crosshair(&mut w, true);
        draw_strip(&mut w, &r, &c, true);
        for (name, p) in [("route", a), ("mission", b), ("wide", w)] {
            crate::draw::tests::picture(&format!("{dir}/{name}.pam"), p.w, p.h, &p.px);
        }
    }
}
