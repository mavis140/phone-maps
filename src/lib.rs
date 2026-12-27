// SPDX-License-Identifier: GPL-3.0-or-later
//! Maps: the title's own map, flat, as an app on the in-title phone. Its shapes, icons, colours and
//! routes are read from the running title; places you haven't discovered stay hidden.
mod draw;
mod icons;
mod keys;
mod mosaic;
mod nav;
mod shapes;
mod world;

use draw::Canvas;
use icons::{Art, Icon, Look};
use keys::{Do, Keys};
use mosaic::Mosaic;
use nav::{Act, Camera, Colours, Route, View};
use pengvin_mod::{
    Host, LogLevel, NativeMod,
    input::Pad,
    config::ConfigId,
    phone::{App, Listing, PRESS_BACK, PhoneApp},
};
use shapes::Shapes;
use std::{
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use world::World;

// --- Settings ---
/// Pictures a second while the app is open.
const FRAMES: u32 = 30;
/// Distances in miles and feet, or else in kilometres and metres.
const MILES: bool = true;
/// How large the icons are, in pixels of the phone's 512.
const ICON_SIZE: f32 = 34.;

/// The build all of this is known for.
const TIMESTAMP: u32 = 1794606036;
const IMAGE_SIZE: u32 = 0x0b06d000;
/// The road network, and in it the table of its regions (VISE's notes, 1.0.2.1).
const PATHS: usize = 0xa9e88c0;
const TABLE: usize = 0xc30;
/// The keeper of the discovered places, and in it a table of the zones it has them under. Read from
/// the title's own code; it calls every place of a zone it doesn't have discovered.
const FOW: usize = 0x7bc7ea8;
const ZONES: usize = 0x120;

const OWN: [&str; 7] = [
    "PLAYER::PLAYER_PED_ID",
    "ENTITY::DOES_ENTITY_EXIST",
    "ENTITY::GET_ENTITY_COORDS",
    "ENTITY::GET_ENTITY_HEADING",
    "PATH::GET_APPROX_HEIGHT_FOR_POINT",
    "MAP::_IS_LOCATION_REVEALED_IN_FOW_AREA",
    "PED::IS_PED_IN_ANY_VEHICLE",
];
const PED: usize = 0;
const EXISTS: usize = 1;
const COORDS: usize = 2;
const HEADING: usize = 3;
const HEIGHT: usize = 4;
const SEEN: usize = 5;
const IN_VEHICLE: usize = 6;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
static HOST: OnceLock<Host> = OnceLock::new();
fn log(line: &str) {
    if let Some(host) = HOST.get() {
        host.log(LogLevel::Info, line);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Player {
    at: [f32; 2],
    /// Radians, 0 is north, turning left is up.
    heading: f32,
    driving: bool,
}
/// The title's functions, only for its script thread. Signatures from VISE's verified lists.
pub struct Title {
    host: Host,
    natives: Vec<(&'static str, u64)>,
}
fn pair(a: f32, b: f32) -> u64 {
    u64::from(a.to_bits()) | u64::from(b.to_bits()) << 32
}
impl Title {
    fn new(host: Host) -> Result<Self, String> {
        let mut natives = Vec::new();
        for name in OWN.into_iter().chain(nav::NAMES) {
            natives.push((name, host.natives().resolve(name).filter(|h| host.natives().exists(*h)).ok_or(format!("the title has no {name}"))?));
        }
        Ok(Self { host, natives })
    }
    fn invoke(&self, hash: u64, args: &[u64]) -> Option<[u64; 4]> {
        let mut out = [0; 4];
        // SAFETY: the arguments are the function's own; `out` is as long as said.
        unsafe { (self.host.raw().natives.invoke)(hash, args.as_ptr(), args.len(), out.as_mut_ptr(), 4) }.then_some(out)
    }
    fn call(&self, which: usize, args: &[u64]) -> Option<[u64; 4]> {
        self.invoke(self.natives[which].1, args)
    }
    fn by_name(&self, name: &str, args: &[u64]) -> Option<[u64; 4]> {
        self.invoke(self.natives.iter().find(|n| n.0 == name)?.1, args)
    }
    fn float(&self, which: usize, args: &[u64]) -> Option<f32> {
        self.call(which, args).map(|v| f32::from_bits(v[0] as u32)).filter(|v| v.is_finite())
    }
    fn player(&self) -> Option<Player> {
        let p = self.call(PED, &[])?;
        let ped = [p[0], p[1]];
        if ped == [0; 2] || self.call(EXISTS, &ped)?[0] & 255 == 0 {
            return None;
        }
        let v = self.call(COORDS, &[ped[0], ped[1], 1])?;
        let at = [v[0] as u32, (v[0] >> 32) as u32].map(f32::from_bits);
        let driving = self.call(IN_VEHICLE, &[ped[0], ped[1], 0, 0, 0]).is_some_and(|v| v[0] & 255 != 0);
        at.iter().all(|v| v.is_finite()).then_some(Player { at, heading: self.float(HEADING, &ped)?, driving })
    }
    fn height(&self, x: f32, y: f32) -> Option<f32> {
        self.float(HEIGHT, &[u64::from(x.to_bits()), u64::from(y.to_bits())])
    }
    /// Whether the player has discovered a place, as the title's own map has it.
    fn seen(&self, zone: u32, x: f32, y: f32) -> Option<bool> {
        self.call(SEEN, &[pair(x, y), 0, u64::from(zone)]).map(|v| v[0] & 255 != 0)
    }
    fn read(&self, at: usize, out: &mut [u8]) -> bool {
        at != 0 && self.host.memory().read(at, out)
    }
    fn word(&self, at: usize) -> usize {
        let mut b = [0; 8];
        if self.read(at, &mut b) { u64::from_le_bytes(b) as usize } else { 0 }
    }
    /// The zones the title keeps discovered places for.
    fn zones(&self) -> Vec<u32> {
        let keeper = self.word(self.host.title_base() + FOW);
        let (table, count) = (self.word(keeper.wrapping_add(ZONES)), self.word(keeper.wrapping_add(ZONES + 8)) as u32);
        let mut zones = Vec::new();
        if keeper == 0 || table == 0 {
            return zones;
        }
        for i in 0..count.min(64) as usize {
            let mut entry = self.word(table + i * 8);
            for _ in 0..16 {
                if entry == 0 {
                    break;
                }
                zones.push(self.word(entry) as u32);
                entry = self.word(entry + 0x10);
            }
        }
        zones
    }
}


/// What the title's script thread and memory say, for the drawing.
#[derive(Default)]
struct Known {
    waypoint: Option<[f32; 2]>,
    colours: Colours,
    /// Which GPS slots have a route, a bit each.
    slots: u32,
    routes: Vec<Route>,
    icons: Vec<Icon>,
    /// Icons on the screen now, for the crosshair.
    shown: Vec<(u32, [f32; 2])>,
    /// Changes with any of it.
    revision: u64,
}
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// The app's id while it has the phone's screen, or 0.
    open: AtomicU32,
    player: Mutex<Option<Player>>,
    camera: Mutex<Camera>,
    keys: Mutex<Keys>,
    /// The setting that turns the wheel round.
    reverse: OnceLock<ConfigId>,
    world: Mutex<World>,
    shapes: Mutex<Shapes>,
    pictures: Mutex<Mosaic>,
    art: Mutex<Art>,
    known: Mutex<Known>,
    /// For the script thread to do.
    todo: Mutex<Vec<Act>>,
    bell: (Mutex<()>, Condvar),
}
impl Shared {
    fn ring(&self) {
        self.bell.1.notify_all();
    }
    /// Until something happens, or `most`.
    fn wait(&self, most: Duration) {
        let quiet = lock(&self.bell.0);
        drop(self.bell.1.wait_timeout(quiet, most));
    }
    fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire) != 0
    }
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    /// Enter, A or a click.
    fn accept(&self) {
        let known = lock(&self.known);
        let act = lock(&self.camera).accept(&known.shown, known.waypoint);
        drop(known);
        if act != Act::None {
            lock(&self.todo).push(act);
        }
    }
    /// A key or button of the map's went down or up.
    fn act(&self, act: Do, down: bool, pad: bool) {
        match act {
            Do::Move(i) => lock(&self.camera).go(i, pad, down),
            Do::Zoom(i) => lock(&self.camera).hold_zoom(i, down),
            _ if !down => {}
            Do::Step => lock(&self.camera).step_zoom(),
            Do::Waypoint => self.accept(),
            Do::Centre => {
                let player = *lock(&self.player);
                if let Some(p) = player {
                    lock(&self.camera).recentre(p.at);
                }
            }
        }
    }
}
struct Maps(Arc<Shared>, OnceLock<u32>);
impl App for Maps {
    fn opened(&self) {
        if let Some(host) = HOST.get() {
            lock(&self.0.keys).refresh(*host);
        }
        lock(&self.0.camera).reset();
        self.0.open.store(self.1.get().copied().unwrap_or(0), Ordering::Release);
        self.0.ring();
    }
    fn press(&self, press: u32, _: bool) -> bool {
        // Back closes it. The rest reaches the map as keys, as the player has them set.
        press != PRESS_BACK
    }
    fn wheel(&self, notches: i32) {
        let reverse = HOST.get().zip(self.0.reverse.get()).is_some_and(|(h, id)| h.config().get_bool(*id));
        lock(&self.0.camera).wheel(if reverse { -notches } else { notches });
    }
    fn rotated(&self, landscape: bool) {
        lock(&self.0.camera).rotated(landscape);
        self.0.ring();
    }
    fn closed(&self, _: u32) {
        self.0.open.store(0, Ordering::Release);
        lock(&self.0.camera).reset();
        lock(&self.0.keys).let_go();
    }
}

/// Everything done on the title's script thread.
struct Ticks {
    title: Title,
    shared: Arc<Shared>,
    table: Option<usize>,
    looked: Option<Instant>,
    asked: Option<Instant>,
    coloured: Option<Instant>,
    started: Instant,
    zone: Option<u32>,
    zone_asked: Option<Instant>,
}
/// The size of the cells of undiscovered area for a view, in `world::FOG`.
fn fog(view: &View) -> usize {
    [1., 4., 9.].iter().position(|m| view.metres_per_pixel <= *m).unwrap_or(3)
}
fn due(last: &mut Option<Instant>, every: u64) -> bool {
    let due = last.is_none_or(|l| l.elapsed() > Duration::from_millis(every));
    if due {
        *last = Some(Instant::now());
    }
    due
}
impl Ticks {
    fn tick(&mut self, ready: bool) {
        let t = &self.title;
        let Some(player) = ready.then(|| t.player()).flatten() else {
            if lock(&self.shared.player).take().is_some() {
                // Loading, maybe another save.
                lock(&self.shared.world).forget_fog();
                lock(&self.shared.todo).clear();
                self.zone = None;
            }
            return;
        };
        let at = player.at;
        *lock(&self.shared.player) = Some(player);
        let open = self.shared.is_open();
        let invoke = |name: &str, args: &[u64]| t.by_name(name, args);
        let todo = std::mem::take(&mut *lock(&self.shared.todo));
        let acted = !todo.is_empty();
        for act in todo {
            let z = if let Act::Set([x, y], _) = act { t.height(x, y).filter(|h| *h > -100.).unwrap_or(0.) } else { 0. };
            nav::act(&invoke, act, z);
        }
        if open && (acted || due(&mut self.asked, 200)) {
            let (waypoint, slots) = (nav::waypoint(&invoke), nav::slots(&invoke));
            let colours = due(&mut self.coloured, 2000).then(|| nav::colours(&invoke));
            let mut k = lock(&self.shared.known);
            let colours = colours.unwrap_or(k.colours);
            if (waypoint, slots, colours) != (k.waypoint, k.slots, k.colours) {
                (k.waypoint, k.slots, k.colours) = (waypoint, slots, colours);
                k.revision += 1;
            }
        }
        let read = |at: usize, out: &mut [u8]| t.read(at, out);
        // The drawing thread has it for a moment now and then: the next tick will do.
        let Ok(mut w) = self.shared.world.try_lock() else { return };
        if due(&mut self.looked, 2000) {
            // The network's address is kept there, or the network itself is.
            let place = t.host.title_base() + PATHS;
            let tables = match self.table {
                Some(table) => vec![table],
                None => vec![t.word(place).wrapping_add(TABLE), place + TABLE],
            };
            for table in tables {
                let there = w.look(&read, table);
                let (good, _) = w.read(&read, 8);
                if self.table.is_none() && good > 0 {
                    self.table = Some(table);
                    log(&format!("the road network: {there} regions loaded"));
                    break;
                }
            }
        } else if self.table.is_some() && w.waiting() {
            w.read(&read, 8);
        }
        if self.zone.is_none() && due(&mut self.zone_asked, 5000) {
            let zones = t.zones();
            self.zone = zones.iter().copied().find(|z| t.seen(*z, at[0], at[1]) == Some(true));
            let zones: Vec<String> = zones.iter().map(|z| format!("{z:08x}")).collect();
            log(&format!("discovered places: zone {:08x?} of {}", self.zone, zones.join(", ")));
        }
        let mut view = lock(&self.shared.camera).view();
        if !open {
            view.middle = at;
        }
        let zone = self.zone;
        w.ask(mosaic::around(&view), fog(&view), self.started.elapsed().as_millis() as u64, if open { 600 } else { 40 }, &|x, y| {
            // Without the title's word only what is right around you is shown.
            zone.map_or(Some((x - at[0]).hypot(y - at[1]) < 250.), |z| t.seen(z, x, y))
        });
    }
}

/// Keeps what is read from the title's memory: the map's shapes, the icons, the routes.
fn gather(host: Host, shared: &Shared) {
    let folder = PathBuf::from(host.data_dir());
    let (roads, art) = (folder.join("roads.bin"), folder.join("icons.bin"));
    if let Ok(saved) = std::fs::read(&roads) {
        lock(&shared.world).load(&saved);
    }
    if let Ok(saved) = std::fs::read(&art) {
        *lock(&shared.art) = Art::restore(&saved);
    }
    match Shapes::open(&folder.join("shapes.bin")) {
        Ok(s) => {
            log(&format!("the map as kept: {:?} squares of water, land, roads, buildings and places", s.counts()));
            *lock(&shared.shapes) = s;
        }
        Err(e) => log(&format!("the map can't be kept on disk: {e}")),
    }
    let put = |file: &PathBuf, bytes: Vec<u8>| {
        let part = file.with_extension("part");
        if let Err(e) = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, file)) {
            log(&format!("{} can't be saved: {e}", file.display()));
        }
    };
    let read = |at: usize, out: &mut [u8]| at != 0 && host.memory().read(at, out);
    let base = host.title_base();
    let (mut looked, mut saved, mut said) = (None, Some(Instant::now()), Instant::now());
    let mut kept = lock(&shared.world).roads;
    let mut told = [0; 5];
    let mut refused = 0;
    while !shared.stopping() {
        let player = *lock(&shared.player);
        let Some(player) = player else {
            shared.wait(Duration::from_millis(300));
            continue;
        };
        if due(&mut looked, 1500) {
            let new = lock(&shared.shapes).look(&read, base);
            for (layer, index, there) in new {
                if shared.stopping() {
                    break;
                }
                let Some(holder) = lock(&shared.shapes).table(layer, index) else { continue };
                let found = shapes::fetch(&read, holder, there, index);
                if lock(&shared.shapes).take(layer, index, there, found) {
                    lock(&shared.pictures).changed(shapes::place(index).grown(200.));
                } else {
                    refused += 1;
                }
                // The title keeps its pace.
                std::thread::sleep(Duration::from_millis(1));
            }
            let counts = lock(&shared.shapes).counts();
            if counts != told && (said.elapsed() > Duration::from_secs(20) || told == [0; 5]) {
                (told, said) = (counts, Instant::now());
                log(&format!("squares known: {counts:?}; {refused} refused"));
            }
        }
        if shared.is_open() {
            if let Some(found) = icons::read(&read, base) {
                let mut art = lock(&shared.art);
                if art.load(&read, base, found.icons.iter().map(|i| i.sprite)) > 0 {
                    let bytes = art.save();
                    drop(art);
                    put(&folder.join("icons.bin"), bytes);
                } else {
                    drop(art);
                }
                let mut k = lock(&shared.known);
                k.icons = found.icons;
                k.revision += 1;
            }
            let (slots, waypoint) = {
                let k = lock(&shared.known);
                (k.slots, k.waypoint)
            };
            let routes = if slots == 0 { Vec::new() } else { nav::read_routes(&read, base, slots, player.at, waypoint) };
            let mut k = lock(&shared.known);
            if !(routes.is_empty() && k.routes.is_empty()) {
                k.routes = routes;
                k.revision += 1;
            }
        }
        if due(&mut saved, 60_000) && !shared.is_open() {
            let w = lock(&shared.world);
            if w.roads != kept {
                kept = w.roads;
                let bytes = w.save();
                drop(w);
                put(&roads, bytes);
            }
        }
        std::thread::sleep(Duration::from_millis(if shared.is_open() { 250 } else { 400 }));
    }
    let w = lock(&shared.world);
    if w.roads != kept {
        let bytes = w.save();
        drop(w);
        put(&roads, bytes);
    }
}
trait Grown {
    fn grown(self, by: f32) -> Self;
}
impl Grown for world::Area {
    fn grown(self, by: f32) -> Self {
        [self[0] - by, self[1] - by, self[2] + by, self[3] + by]
    }
}

/// Draws the squares of the map the screen asks for.
fn fill(shared: &Shared) {
    let mut slowest = Duration::from_millis(60);
    while !shared.stopping() {
        let Some(id) = lock(&shared.pictures).next() else {
            shared.wait(Duration::from_millis(30));
            continue;
        };
        let begun = Instant::now();
        let area = mosaic::area(id);
        let shapes = lock(&shared.shapes);
        let squares = shapes.within(area.grown(4.));
        // Where the title's own roads haven't been seen yet, the network has to do.
        let without: Vec<world::Area> = (0..shapes::SQUARES)
            .filter(|i| {
                let p = shapes::place(*i);
                p[0] < area[2] && p[2] > area[0] && p[1] < area[3] && p[3] > area[1] && !shapes.has(shapes::ROADS, *i)
            })
            .map(shapes::place)
            .collect();
        drop(shapes);
        let mut roads = Vec::new();
        if !without.is_empty() {
            roads = lock(&shared.world).roads(area);
            roads.retain(|r| {
                let m = [(r.a[0] + r.b[0]) / 2., (r.a[1] + r.b[1]) / 2.];
                without.iter().any(|w| m[0] >= w[0] && m[0] < w[2] && m[1] >= w[1] && m[1] < w[3])
            });
        }
        let picture = mosaic::paint(id, &squares, &roads);
        lock(&shared.pictures).put(id, picture, false);
        if begun.elapsed() > slowest {
            slowest = begun.elapsed();
            log(&format!("a square of level {} took {} ms", id.0, slowest.as_millis()));
        }
    }
}

/// One picture for the phone. Puts the icons it shows into `known`.
fn compose(shared: &Shared, view: &View, player: Player, near: &mosaic::Near) -> Canvas {
    let level = fog(view);
    let size = world::FOG[level];
    let seen = lock(&shared.world).seen(mosaic::around(view).grown(size), level);
    let mut out = draw::screen(view, near, &seen);
    let mut k = lock(&shared.known);
    for r in &mut k.routes {
        r.go_on(player.at);
    }
    for r in &k.routes {
        nav::draw_route(&mut out, view, r, &k.colours);
    }
    // The title's zoom: its flat view as it opens has 2.35 pixels to a metre.
    let zoom = icons::FLAT / 2.35 / view.metres_per_pixel;
    let [w, h] = view.size();
    let mut shown = Vec::new();
    let art = lock(&shared.art);
    for icon in &k.icons {
        let at = view.to_screen(icon.at);
        let off = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let inside = at[0] > -ICON_SIZE && at[0] < w + ICON_SIZE && at[1] > -ICON_SIZE && at[1] < h + 2. * ICON_SIZE;
        let bare = icon.shape == icons::Plate::Bare;
        // Your own car while you are in it is where your arrow is, and the waypoint has its pin.
        let twice = bare && (player.driving && off(icon.at, player.at) < 6. || k.waypoint.is_some_and(|w| off(icon.at, w) < 2.));
        let look = icon.look(zoom);
        if !inside || twice || look == Look::Hidden || seen.at(icon.at[0], icon.at[1]) < 0.5 {
            continue;
        }
        let known = art.get(icon.sprite);
        match look {
            Look::Full => icons::draw(&mut out, at, icon, known, ICON_SIZE),
            _ => icons::draw_small(&mut out, at, icon, ICON_SIZE),
        }
        shown.push((icon.id, icon.at));
    }
    drop(art);
    if let Some(at) = k.waypoint {
        nav::draw_waypoint(&mut out, view, at, &k.colours);
    }
    draw::marker(&mut out, view.to_screen(player.at), player.heading - view.turn);
    if !view.follow {
        let on = nav::pick(&shown, view, 26.).is_some();
        nav::draw_crosshair(&mut out, on);
    }
    if let Some(r) = k.routes.iter().min_by_key(|r| r.kind != nav::Kind::Waypoint) {
        nav::draw_strip(&mut out, r, &k.colours, MILES);
    }
    k.shown = shown;
    out
}
/// Draws while the app is open.
fn work(host: Host, shared: &Shared) {
    let mut last = Instant::now();
    let mut shown = None;
    let mut slowest = Duration::from_millis(30);
    while !shared.stopping() {
        let id = shared.open.load(Ordering::Acquire);
        let player = *lock(&shared.player);
        let Some(player) = player.filter(|_| id != 0) else {
            shown = None;
            if let Some(p) = player {
                // The surroundings are ready for when it is opened.
                let mut view = lock(&shared.camera).view();
                (view.middle, view.turn) = (p.at, if p.driving { p.heading } else { 0. });
                lock(&shared.pictures).near(&view);
            }
            shared.wait(Duration::from_millis(500));
            last = Instant::now();
            continue;
        };
        let begun = Instant::now();
        let view = lock(&shared.camera).tick(last.elapsed().as_secs_f32(), player.at, player.heading, player.driving);
        last = begun;
        let mut pictures = lock(&shared.pictures);
        let near = pictures.near(&view);
        let now = (id, view, player, pictures.revision, lock(&shared.world).revision, lock(&shared.known).revision);
        drop(pictures);
        if !near.whole {
            shared.ring();
        }
        if shown != Some(now) {
            let picture = compose(shared, &view, player, &near);
            // Turned meanwhile: this one is the wrong way round.
            if lock(&shared.camera).view().wide == view.wide {
                host.phone().paint(id, &picture.px);
                shown = Some(now);
            }
        }
        if begun.elapsed() > slowest {
            slowest = begun.elapsed();
            log(&format!("a picture took {} ms", slowest.as_millis()));
        }
        std::thread::sleep(Duration::from_secs(1).div_f32(FRAMES as f32).saturating_sub(begun.elapsed()).max(Duration::from_millis(2)));
    }
}

struct PhoneMaps {
    shared: Arc<Shared>,
    ticks: Mutex<Option<Ticks>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}
impl NativeMod for PhoneMaps {
    const HAS_KEY_LISTENER: bool = true;
    const HAS_MOUSE_LISTENER: bool = true;
    const HAS_GAMEPAD_LISTENER: bool = true;
    fn init(host: Host) -> Result<Self, String> {
        if host.title_timestamp() != TIMESTAMP || host.title_image_size() != IMAGE_SIZE {
            return Err("this is not title build 1.0.2.1, the only one Maps knows; it stays off".into());
        }
        let _ = HOST.set(host);
        let title = Title::new(host)?;
        let shared = Arc::new(Shared::default());
        let app = Arc::new(Maps(shared.clone(), OnceLock::new()));
        let icon = draw::icon();
        let side = draw::ICON as u32;
        let listing = Listing { key: "maps", name: "Maps", icon: Some((side, side, &icon)), flags: PhoneApp::ROTATES, ..Listing::default() };
        *lock(&shared.keys) = Keys::register(host);
        let about = "Scrolling up zooms out, and down zooms in.";
        if let Some(id) = host.config().register_bool("reverse-scroll", "Reverse scroll wheel", about, false, None, 0) {
            let _ = shared.reverse.set(id);
        }
        let id = host.phone().add(&listing, app.clone()).ok_or("the phone takes no apps")?;
        let _ = app.1.set(id);
        let this = Self {
            shared: shared.clone(),
            ticks: Mutex::new(Some(Ticks {
                title,
                shared: shared.clone(),
                table: None,
                looked: None,
                asked: None,
                coloured: None,
                started: Instant::now(),
                zone: None,
                zone_asked: None,
            })),
            threads: Mutex::default(),
        };
        type Job = Box<dyn Fn(&Shared) + Send>;
        let jobs: [(&str, Job); 4] =
            [("draw", Box::new(move |s| work(host, s))), ("read", Box::new(move |s| gather(host, s))), ("fill", Box::new(fill)), ("fill", Box::new(fill))];
        for (name, job) in jobs {
            let shared = shared.clone();
            let thread = std::thread::Builder::new().name(format!("phone-maps-{name}")).spawn(move || {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&shared))).is_err() {
                    log("part of the map stopped working; it is back when the title is started again");
                }
            });
            match thread {
                Ok(t) => lock(&this.threads).push(t),
                Err(e) => {
                    this.shutdown();
                    return Err(format!("its threads didn't start: {e}"));
                }
            }
        }
        Ok(this)
    }
    fn tick(&self, _: u32, _: f64, player: bool) {
        if let Some(t) = lock(&self.ticks).as_mut() {
            let ready = player && t.title.host.natives().script_thread() != 0;
            t.tick(ready);
        }
    }
    fn on_key(&self, vk: u8, down: bool, repeats: u16, modifiers: u8) -> bool {
        let (taken, act) = lock(&self.shared.keys).key(vk, down, repeats, modifiers, self.shared.is_open());
        if let Some((act, down)) = act {
            self.shared.act(act, down, false);
        }
        taken
    }
    fn on_mouse(&self, buttons: u8, dx: i32, dy: i32, _: i32) -> bool {
        if !self.shared.is_open() {
            return false;
        }
        let mouse = lock(&self.shared.camera).mouse(buttons, dx, dy);
        if mouse.click {
            self.shared.accept();
        }
        mouse.taken
    }
    fn on_gamepad(&self, slot: u32, connected: bool, pad: &mut Pad) -> u32 {
        let (mask, acts) = lock(&self.shared.keys).pad(slot, if connected { pad.buttons } else { 0 }, self.shared.is_open());
        for (act, down) in acts {
            self.shared.act(act, down, true);
        }
        mask
    }
    fn shutdown(&self) {
        lock(&self.ticks).take();
        self.shared.stop.store(true, Ordering::Release);
        self.shared.ring();
        for thread in std::mem::take(&mut *lock(&self.threads)) {
            let _ = thread.join();
        }
    }
}
pengvin_mod::declare_mod!(PhoneMaps);
