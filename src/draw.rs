//! The colours of the map, and the screen put together: the map, what isn't discovered, and you.
use crate::{
    mosaic::Near,
    nav::View,
    shapes,
    world::Grid,
};

/// A picture for the phone: rows of RGBA.
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

pub type Rgb = [f32; 3];
/// The title's own map, measured from screenshots of its 2D view, and made lighter as the phone's screen
/// shows a picture at a bit over half its brightness.
const fn lit(c: Rgb) -> Rgb {
    [c[0] * 1.4, c[1] * 1.4, c[2] * 1.4]
}
pub const ROAD: Rgb = lit([165., 165., 173.]);
/// Alleys and car parks.
pub const PATH: Rgb = lit([155., 155., 164.]);
const PARK: Rgb = lit([102., 146., 127.]);
const DEEP: Rgb = lit([66., 146., 173.]);
const HIDDEN: Rgb = lit([28., 37., 58.]);
const DISC: Rgb = [48.; 3];
const ARROW: Rgb = [225.; 3];
/// The icon's.
const WATER: Rgb = lit([66., 147., 173.]);
const FAST: Rgb = [253., 214., 122.];
const BLUE: Rgb = [66., 133., 244.];

/// The title's colour codes, by layer. Those marked weren't in any screenshot and are a guess.
pub fn colour(layer: u8, code: u16) -> Rgb {
    match (layer, code) {
        (shapes::WATER, 0x0a00) => lit([94., 158., 182.]),
        (shapes::WATER, 0x1400) => lit([86., 157., 181.]),
        (shapes::WATER, 0x1e00) => lit([64., 144., 171.]),
        (shapes::WATER, _) => DEEP,
        (shapes::LAND, 0x0005 | 0x0003) => PARK,
        (shapes::LAND, 0x1e05) => lit([174., 163., 130.]),
        // Guesses: lighter green, wild land, bare ground.
        (shapes::LAND, 0x0a05) => lit([116., 150., 130.]),
        (shapes::LAND, 0x1405) => lit([118., 143., 122.]),
        (shapes::LAND, 0x3205) => lit([158., 153., 138.]),
        (shapes::LAND, _) => lit([146., 151., 158.]),
        (shapes::ROADS, 0x1428) => PATH,
        (shapes::ROADS, 0x2800) => lit([171., 162., 141.]),
        (shapes::ROADS, 0x001e) => lit([169., 171., 169.]),
        (shapes::ROADS, _) => ROAD,
        // What the title draws darker: the places of note, one by one.
        (_, 0x1405) => lit([114., 133., 161.]),
        (_, 0x3c05) => lit([155., 165., 180.]),
        // The park's own: a guess, by the codes of water and road.
        (_, 0x0a00) => lit([94., 158., 182.]),
        (_, 0x2800) => lit([146., 151., 158.]),
        _ => lit([133., 150., 172.]),
    }
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
/// The map as the view has it, everything that lies on it still to come.
pub fn screen(view: &View, near: &Near, seen: &Grid) -> Canvas {
    const PARTS: usize = 4;
    let [w, h] = view.size().map(|v| v as usize);
    let mut out = vec![255; w * h * 4];
    let corner = view.to_world([0.5, 0.5]);
    let (right, down) = (view.to_world([1.5, 0.5]), view.to_world([0.5, 1.5]));
    let step = |to: [f32; 2]| [to[0] - corner[0], to[1] - corner[1]];
    let (right, down) = (step(right), step(down));
    std::thread::scope(|s| {
        for (part, rows) in out.chunks_mut(w * 4 * h / PARTS).enumerate() {
            s.spawn(move || {
                for (i, p) in rows.chunks_exact_mut(4).enumerate() {
                    let (x, y) = ((i % w) as f32, (i / w + part * h / PARTS) as f32);
                    let at = [corner[0] + right[0] * x + down[0] * y, corner[1] + right[1] * x + down[1] * y];
                    let known = near.at(at[0], at[1]).unwrap_or(HIDDEN);
                    let clear = seen.at(at[0], at[1]);
                    let clear = clear * clear * (3. - 2. * clear);
                    // What is hidden can still just be made out.
                    let c = mix(HIDDEN, known, 0.06 + 0.94 * clear);
                    for k in 0..3 {
                        p[k] = (c[k] + 0.5) as u8;
                    }
                }
            });
        }
    });
    Canvas { w, h, px: out }
}
/// You: a disc with an arrow; `turn` is how far left of up it points.
pub fn marker(canvas: &mut Canvas, at: [f32; 2], turn: f32) {
    let (w, h, target) = (canvas.w, canvas.h, &mut canvas.px);
    let ahead = [-turn.sin(), -turn.cos()];
    let span = |v: f32, most: usize| (v - 20.).max(0.) as usize..((v + 21.).max(0.) as usize).min(most);
    for y in span(at[1], h) {
        for x in span(at[0], w) {
            let (dx, dy) = (x as f32 + 0.5 - at[0], y as f32 + 0.5 - at[1]);
            let far = dx.hypot(dy);
            let i = (y * w + x) * 4;
            let mut p = [target[i], target[i + 1], target[i + 2]].map(f32::from);
            let disc = |r: f32| (r - far + 0.5).clamp(0., 1.);
            p = mix(p, [0.; 3], disc(17.));
            p = mix(p, DISC, disc(15.));
            // An arrow head with a notch, pointing where you look.
            let along = dx * ahead[0] + dy * ahead[1];
            let aside = (dx * ahead[1] - dy * ahead[0]).abs();
            let inside = ((10. - along) * 0.4 - aside * 0.92).min((along + 7.) - (7. - aside).max(0.) * 0.45);
            p = mix(p, ARROW, (inside + 0.5).clamp(0., 1.));
            for k in 0..3 {
                target[i + k] = (p[k] + 0.5) as u8;
            }
        }
    }
}
/// A line with round ends and soft sides, in a picture `wide` pixels wide.
pub fn line(pixels: &mut [Rgb], wide: usize, a: [f32; 2], b: [f32; 2], half: f32, colour: Rgb) {
    let reach = half + 1.;
    let span = |a: f32, b: f32, most: usize| (a.min(b) - reach).max(0.) as usize..((a.max(b) + reach).max(0.) as usize + 1).min(most);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = (dx * dx + dy * dy).max(1e-6);
    for y in span(a[1], b[1], pixels.len() / wide) {
        for x in span(a[0], b[0], wide) {
            let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
            let t = ((px * dx + py * dy) / long).clamp(0., 1.);
            let cover = (half - (px - t * dx).hypot(py - t * dy) + 0.5).clamp(0., 1.);
            if cover > 0. {
                let p = &mut pixels[y * wide + x];
                *p = mix(*p, colour, cover);
            }
        }
    }
}

/// The app's picture on the home screen: two roads, water and the dot, in a disc.
pub const ICON: usize = 192;
pub fn icon() -> Vec<u8> {
    let half = ICON as f32 / 2.;
    let mut out = Vec::with_capacity(ICON * ICON * 4);
    for i in 0..ICON * ICON {
        let (x, y) = ((i % ICON) as f32 + 0.5, (i / ICON) as f32 + 0.5);
        let road = |d: f32, w: f32| (w - d.abs() + 0.5).clamp(0., 1.);
        let mut p = mix([196., 226., 190.], WATER, (((x - 128.) * 0.8 + (y - 122.) * 0.6) + 0.5).clamp(0., 1.));
        p = mix(p, ROAD, road(x * 0.38 + y * 0.925 - 142., 11.));
        p = mix(p, FAST, road(x * 0.8 - y * 0.6 - 12., 13.));
        let far = (x - half).hypot(y - half);
        p = mix(p, [255.; 3], (32.5 - far).clamp(0., 1.));
        p = mix(p, BLUE, (24.5 - far).clamp(0., 1.));
        out.extend(p.map(|v| (v + 0.5) as u8));
        out.push(((half - 0.5 - far).clamp(0., 1.) * 255.) as u8);
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn picture(path: &str, w: usize, h: usize, rgba: &[u8]) {
        let mut out = format!("P7\nWIDTH {w}\nHEIGHT {h}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
        out.extend(rgba);
        std::fs::write(path, out).unwrap();
    }
    #[test]
    fn the_arrow_points_where_you_look() {
        let light = |turn: f32, x: usize, y: usize| {
            let mut t = Canvas { w: 512, h: 1024, px: vec![0; 512 * 1024 * 4] };
            marker(&mut t, [256., 512.], turn);
            t.px[(y * 512 + x) * 4] > 150
        };
        let quarter = std::f32::consts::FRAC_PI_2;
        assert!(light(0., 256, 512 - 7) && !light(0., 256, 512 + 7), "up");
        assert!(light(quarter, 256 - 7, 512) && !light(quarter, 256 + 7, 512), "a quarter turn left");
        // Off the screen, or nowhere.
        for at in [[-900., 5.], [511., 1023.], [f32::NAN, 4.], [1e30, 0.]] {
            marker(&mut Canvas { w: 1024, h: 512, px: vec![0; 512 * 1024 * 4] }, at, 1.);
        }
    }
    #[test]
    fn a_strange_road_is_harmless() {
        let mut pixels = vec![ROAD; 300 * 200];
        for p in [[f32::NAN; 2], [1e30, -1e30], [-5000., 3.]] {
            line(&mut pixels, 300, p, [4., 4.], 5., ROAD);
        }
    }
}
