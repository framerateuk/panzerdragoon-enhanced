//! What the game draws in a frame, in its order: textured quads, polygons, fades. Corners are in its 640x400 picture.

use crate::between::{Way, part};
use crate::get;
use crate::gpu::*;
pub use crate::world::Corner;
use crate::world::*;
use std::collections::HashMap;

/// `tex`: place in `pixels`, width, height (and one more dot around it).
pub struct Piece {
    pub at: [Corner; 4],
    /// Of the background, whose tiles go on in the next one: the corners in the game's picture.
    pub tile: Option<[[i16; 2]; 4]>,
    /// The address of its texture.
    pub from: usize,
    /// The command that drew it (0: the background or the display), its place in the view, and whose face it is.
    pub command: usize,
    pub space: Option<Space>,
    pub face: Option<Whose>,
    pub way: Way,
    uv: [[f32; 2]; 4],
    pub tex: (usize, u32, u32),
    pub flags: u32,
    /// A flat sprite, not part of a model or the ground.
    pub sprite: bool,
    /// Of the surface below the horizon.
    pub ground: bool,
    /// Which tile of the plane it is.
    plane: Option<usize>,
    pub colour: [u32; 2],
    /// Of the display: -1 stands at the picture's left edge, 1 at its right.
    side: f32,
}

impl Piece {
    /// The same in another step's picture.
    pub fn again(&self, way: Way) -> Piece {
        Piece { way, face: None, space: None, plane: None, ..*self }
    }
}

#[derive(Default)]
pub struct Picture {
    pub pieces: Vec<Piece>,
    pub plane: crate::plane::Plane,
    /// Begun since it was last shown.
    pub fresh: bool,
    pixels: Vec<u16>,
    /// Textures already taken this frame, by address and size.
    known: HashMap<(usize, u32, u32), usize>,
}

/// A point of the game's picture.
pub fn place(x: f32, y: f32) -> Corner {
    [x / 320.0 - 1.0, 1.0 - y / 200.0, 0.0, 1.0]
}

/// A flat quad from one side of the game's picture to the other, on to the sides of one `wide` times as wide.
fn widened(at: [Corner; 4], wide: f32) -> [Corner; 4] {
    let ends = |a: Corner, b: Corner| a[3] == 1.0 && b[3] == 1.0 && a[0].min(b[0]) <= -0.99 && a[0].max(b[0]) >= 0.99;
    if wide <= 1.0 || !ends(at[0], at[1]) || !ends(at[3], at[2]) {
        return at;
    }
    let on = |from: Corner, to: Corner| [0, 1, 2, 3].map(|i| to[i] + (to[i] - from[i]) * (wide - 1.0));
    [on(at[1], at[0]), on(at[0], at[1]), on(at[3], at[2]), on(at[2], at[3])]
}

/// The energy bars and the radar are the only things this close to the eye; where they stand says which it is.
fn side(at: &[Corner; 4]) -> f32 {
    let near = |c: usize| c != 0 && crate::state().world.depth.get(&c).is_some_and(|z| *z <= 32.0);
    if !near(unsafe { COMMAND }) || at.iter().any(|c| c[3] != 1.0) {
        return 0.0;
    }
    let dots = at.map(|c| [(c[0] + 1.0) * 320.0, (1.0 - c[1]) * 200.0]);
    let within = |l: f32, t: f32, r: f32, b: f32| dots.iter().all(|p| p[0] >= l && p[0] <= r && p[1] >= t && p[1] <= b);
    if within(40.0, 335.0, 350.0, 385.0) {
        -1.0
    } else if within(380.0, 0.0, 630.0, 220.0) || within(350.0, 335.0, 600.0, 385.0) {
        1.0
    } else {
        0.0
    }
}

fn packed(c: [u8; 3]) -> u32 {
    u32::from_le_bytes([c[0], c[1], c[2], 255])
}

impl Picture {
    /// Everything in one 5-6-5 colour.
    pub fn start(&mut self, colour: u16) {
        self.fresh = true;
        self.pieces.clear();
        self.pixels.clear();
        self.known.clear();
        self.plane.start();
        crate::state().world.told.clear();
        let c = colour as u32;
        let c = [(c >> 11) * 255 / 31, (c >> 5 & 63) * 255 / 63, (c & 31) * 255 / 31].map(|v| v as u8);
        self.rectangle([0.0, 0.0, 640.0, 400.0], c, 0);
    }

    /// A quad in the game's picture, or in 3D if it is a face of a model.
    fn corners(quad: usize) -> ([Corner; 4], Option<Space>, Option<Whose>) {
        unsafe {
            let flat = get::<[[i16; 2]; 4]>(quad);
            let w = &mut crate::state().world;
            match w.corners(&flat) {
                Some((at, space, whose)) => (at, Some(space), whose),
                None => {
                    let at = flat.map(|[x, y]| place(x as f32, y as f32));
                    (at, w.space(&at), None)
                }
            }
        }
    }

    /// `tile`: it gets its own copy, as its border depends on the tiles beside it.
    fn texture(&mut self, tex: usize, tile: bool) -> (usize, u32, u32) {
        let (from, w, h) = unsafe { (get::<usize>(tex), get::<i16>(tex + 4).max(0) as u32, get::<i16>(tex + 6).max(0) as u32) };
        let n = (w * h) as usize;
        if from < 0x10000 || n == 0 {
            return (0, 0, 0);
        }
        let now = unsafe { std::slice::from_raw_parts(from as *const u16, n) };
        let (w0, h0) = (w as usize, h as usize);
        let wide = w0 + 2;
        if let Some(at) = self.known.get(&(from, w, h)).filter(|_| !tile) {
            // (some are drawn over and over in one place)
            if (0..h0).all(|y| self.pixels[*at + (y + 1) * wide + 1..][..w0] == now[y * w0..][..w0]) {
                return (*at, w, h);
            }
        }
        let at = self.pixels.len();
        for y in 0..h0 + 2 {
            let row = &now[y.saturating_sub(1).min(h0 - 1) * w0..][..w0];
            self.pixels.push(row[0]);
            self.pixels.extend_from_slice(row);
            self.pixels.push(row[w0 - 1]);
        }
        if !tile {
            self.known.insert((from, w, h), at);
        }
        (at, w, h)
    }

    /// A texture of another picture's.
    pub fn borrow(&mut self, other: &Picture, (at, w, h): (usize, u32, u32)) -> usize {
        let new = self.pixels.len();
        self.pixels.extend_from_slice(&other.pixels[at..at + if w == 0 { 0 } else { ((w + 2) * (h + 2)) as usize }]);
        new
    }

    /// The dots along a tile's edge from corner `k` to the next, and those just outside it.
    fn edge(p: &Piece, k: usize, corners: bool) -> impl Iterator<Item = (usize, usize)> + use<> {
        let (at, w, h) = (p.tex.0, p.tex.1 as i32, p.tex.2 as i32);
        let (a, b) = (p.uv[k], p.uv[(k + 1) & 3]);
        let (dx, dy) = ((b[0] - a[0]).signum() * (a[0] != b[0]) as i32 as f32, (b[1] - a[1]).signum() * (a[1] != b[1]) as i32 as f32);
        let first = (if a[0] > 0.0 { w - 1 } else { 0 }, if a[1] > 0.0 { h - 1 } else { 0 });
        let out = if dx != 0.0 { (0, if a[1] > 0.0 { 1 } else { -1 }) } else { (if a[0] > 0.0 { 1 } else { -1 }, 0) };
        let n = if dx != 0.0 { w } else { h };
        // (the second time with the border's corners, which by then have their neighbours' dots beside them)
        let (from, to) = if corners { (-1, n + 1) } else { (0, n) };
        let place = move |x: i32, y: i32| at + ((y + 1) * (w + 2) + x + 1) as usize;
        (from..to).map(move |i| {
            let (x, y) = (first.0 + dx as i32 * i, first.1 + dy as i32 * i);
            (place(x, y), place(x + out.0, y + out.1))
        })
    }

    /// Tiles side by side: what lies outside one is the next one's edge, so that no seam is seen.
    pub fn join(&mut self) {
        let mut edges: HashMap<[[i16; 2]; 2], Vec<(usize, usize)>> = HashMap::new();
        for (i, p) in self.pieces.iter().enumerate() {
            let Some(c) = p.tile else { continue };
            for k in 0..4 {
                let (a, b) = (c[k], c[(k + 1) & 3]);
                edges.entry(if a < b { [a, b] } else { [b, a] }).or_default().push((i, k));
            }
        }
        for (corners, both) in [false, true].into_iter().flat_map(|c| edges.values().map(move |e| (c, e))).filter(|(_, e)| e.len() == 2 && e[0].0 != e[1].0) {
            let [one, two] = [both[0], both[1]].map(|(i, k)| (&self.pieces[i], k));
            let from = |(p, k): (&Piece, usize)| p.tile.unwrap()[k];
            let a: Vec<_> = Self::edge(one.0, one.1, corners).collect();
            let mut b: Vec<_> = Self::edge(two.0, two.1, corners).collect();
            if from(one) != from(two) {
                b.reverse();
            }
            if a.len() == b.len() {
                for ((a, a_out), (b, b_out)) in a.into_iter().zip(b) {
                    self.pixels[a_out] = self.pixels[b];
                    self.pixels[b_out] = self.pixels[a];
                }
            }
        }
    }

    /// 406ce0. Bits of `flip`: left-right, upside down; `kind`: 0 its own size (twice), 1 any size, 2 any shape; 4: every other pixel; 40h, 80h.
    pub fn textured(&mut self, quad: usize, tex: usize, flip: u32, kind: u32) {
        let flat = unsafe { get::<[[i16; 2]; 4]>(quad) };
        let (mut at, mut space, face) = if kind & 3 == 2 { Self::corners(quad) } else { (flat.map(|[x, y]| place(x as f32, y as f32)), None, None) };
        let mut flags = HOLES;
        let tile = kind & 3 == 2 && unsafe { COMMAND } == 0;
        // (the sky's whole grid comes in a wide picture)
        let half = crate::state().half() + 100;
        if tile && (flat.iter().all(|p| (p[0] as i32) < 320 - half) || flat.iter().all(|p| p[0] as i32 > 320 + half)) {
            return;
        }
        let t = self.texture(tex, tile);
        if t.1 == 0 {
            return;
        }
        let (w, h) = (t.1 as f32, t.2 as f32);
        match kind & 3 {
            2 => {
                flags |= match kind & 0xc0 {
                    0x40 => RED,
                    0x80 => PALE,
                    0xc0 => RED | PALE,
                    _ if kind & 4 != 0 => MESH,
                    _ => 0,
                };
                if kind & 0xc4 == 0 && unsafe { get::<i16>(tex + 8) } == 0 {
                    flags &= !HOLES;
                }
            }
            1 => {
                // (its last row and column belong to it: without them there are lines between the SEGA logo's pieces)
                let c = flat.map(|p| p.map(f32::from));
                let far = [0, 1].map(|i| c.iter().map(|p| p[i]).fold(f32::MIN, f32::max));
                at = c.map(|[x, y]| place(if x == far[0] { x + 1.0 } else { x }, if y == far[1] { y + 1.0 } else { y }));
            }
            _ => {
                let [[l, t], _, [r, b], _] = flat.map(|p| p.map(f32::from));
                let r = l + if r < l { -2.0 * w } else { 2.0 * w };
                let b = t + if b < t { -2.0 * h } else { 2.0 * h };
                at = [place(l, t), place(r, t), place(r, b), place(l, b)];
            }
        }
        if kind & 3 != 2 {
            space = unsafe { crate::state().world.space(&at) };
        }
        let (l, r) = if flip & 1 != 0 { (w, 0.0) } else { (0.0, w) };
        let (u, d) = if flip & 2 != 0 { (h, 0.0) } else { (0.0, h) };
        let tile = tile.then_some(flat);
        self.pieces.push(Piece { at, tile, from: unsafe { get(tex) }, command: unsafe { COMMAND }, space, face, way: Way::Still, uv: [[l, u], [r, u], [r, d], [l, d]], tex: t, flags, sprite: kind & 3 != 2, ground: unsafe { GROUND } != 0, plane: None, colour: [0; 2], side: side(&at) });
    }

    fn plain(&mut self, at: [Corner; 4], colour: [u32; 2], flags: u32) {
        self.solid((at, unsafe { crate::state().world.space(&at) }, None), colour, flags);
    }
    fn solid(&mut self, (at, space, face): ([Corner; 4], Option<Space>, Option<Whose>), colour: [u32; 2], flags: u32) {
        self.pieces.push(Piece { at, tile: None, from: 0, command: unsafe { COMMAND }, space, face, way: Way::Still, uv: [[0.0; 2]; 4], tex: (0, 0, 0), flags, sprite: false, ground: false, plane: None, colour, side: side(&at) });
    }
    pub fn polygon(&mut self, quad: usize, colour: [u8; 3]) {
        self.solid(Self::corners(quad), [packed(colour), 0], SOLID);
    }
    pub fn outline(&mut self, quad: usize, colour: [u8; 3]) {
        let c = unsafe { get::<[[i16; 2]; 4]>(quad) }.map(|p| p.map(f32::from));
        for i in 0..4 {
            self.line(c[i], c[(i + 1) & 3], colour);
        }
    }
    /// As wide as the game's: one of its double pixels.
    fn line(&mut self, a: [f32; 2], b: [f32; 2], colour: [u8; 3]) {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let long = x.hypot(y).max(0.001);
        let (x, y) = if long < 0.01 { (1.0, 0.0) } else { (x / long, y / long) };
        // (its pixels lie right of and below the corner)
        let p = |c: [f32; 2], along: f32, side: f32| place(c[0] + 1.0 + x * along - y * side, c[1] + 0.5 + y * along + x * side);
        self.plain([p(a, -0.5, 0.75), p(b, 0.5, 0.75), p(b, 0.5, -0.75), p(a, -0.5, -0.75)], [packed(colour), 0], SOLID);
    }
    pub fn rectangle(&mut self, [l, t, r, b]: [f32; 4], colour: [u8; 3], more: u32) {
        self.plain([place(l, t), place(r, t), place(r, b), place(l, b)], [packed(colour), 0], SOLID | more);
    }
    /// Levels 0 (black) to 16 (as it is) to 31 (white).
    pub fn fade(&mut self, levels: [f32; 3]) {
        let keep = levels.map(|l| if l <= 16.0 { l / 16.0 } else { (31.0 - l) / 15.0 });
        let add = [0, 1, 2].map(|i| if levels[i] <= 16.0 { 0.0 } else { 1.0 - keep[i] });
        let c = |v: [f32; 3]| packed(v.map(|v| (v * 255.0).round() as u8));
        self.plain([place(0.0, 0.0), place(640.0, 0.0), place(640.0, 400.0), place(0.0, 400.0)], [c(keep), c(add)], FADE);
    }

    /// The last piece is this tile of the water or ground.
    pub fn of_plane(&mut self, tile: Option<usize>) {
        if let Some(p) = self.pieces.last_mut() {
            p.plane = tile;
        }
    }

    /// `gone`: pieces of the last step's to be shown on the way to this one, of which `t` is gone.
    /// `plane`: the surface below the horizon is drawn from its own picture, not from the tiles.
    pub fn draw(&self, f: &mut Frame, set: &crate::settings::Settings, plane: bool, real: bool, gone: &[(usize, Piece)], camera: &crate::between::Camera, t: f64) {
        let strips = if plane && !real { self.plane.strips() } else { vec![] };
        let all = f.picture(&self.pixels);
        let mut first = true;
        let gone = if t < 1.0 { gone } else { &[] };
        let mut next = 0;
        // (each with the old ones that come ahead of it)
        let order = (0..=self.pieces.len()).flat_map(|i| {
            let n = gone[next..].iter().take_while(|g| g.0 <= i).count();
            next += n;
            gone[next - n..next].iter().map(|g| &g.1).chain(self.pieces.get(i))
        });
        for p in order {
            let Some((at, colour)) = part(p, camera, t) else { continue };
            // (a picture as large as the screen, as the title's, is no scenery: always as it was drawn)
            let sharp = if (if p.tex.1 >= 320 && p.tex.2 >= 200 { 0 } else if p.sprite { set.smooth_sprites } else if p.ground { set.smooth_water } else { set.smooth_world }) == 0 { SHARP } else { 0 };
            let info = if p.tex.1 == 0 { [colour[0], colour[1], 0, p.flags] } else { [all + p.tex.0 as u32 * 2, p.tex.1, p.tex.2, p.flags | sharp] };
            if p.plane.is_some() && real {
                // (all below the horizon, wherever the game's tiles end; and what they cover above it)
                if std::mem::take(&mut first) {
                    let all = widened([place(0.0, 0.0), place(640.0, 0.0), place(640.0, 400.0), place(0.0, 400.0)], f.wide);
                    f.quad(all, p.uv, [0, 0, 0, crate::gpu::PLANE | crate::gpu::REAL | crate::gpu::BELOW | sharp]);
                }
                // (its rows on to the sides of a wide picture)
                let at = if f.wide > 1.0 && at.iter().all(|c| c[3] == 1.0) {
                    let on = |a: Corner, b: Corner, k: f32| -> Corner { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k) };
                    [on(at[0], at[1], -30.0), on(at[0], at[1], 31.0), on(at[3], at[2], 31.0), on(at[3], at[2], -30.0)]
                } else {
                    at
                };
                f.quad(at, p.uv, [0, 0, 0, crate::gpu::PLANE | crate::gpu::REAL | sharp]);
                continue;
            }
            if let Some(tile) = p.plane.filter(|_| plane) {
                let [a, b, c, d] = at;
                let down = |from: Corner, to: Corner, k: f32| -> Corner { std::array::from_fn(|i| from[i] + (to[i] - from[i]) * k) };
                for s in strips[tile].windows(2) {
                    let [(k0, l0), (k1, l1)] = [s[0], s[1]];
                    f.quad([down(a, d, k0), down(b, c, k0), down(b, c, k1), down(a, d, k1)], [l0[0], l0[1], l1[1], l1[0]], [0, 0, 0, crate::gpu::PLANE | sharp]);
                }
                continue;
            }
            // (what covers the game's picture covers a wide one)
            let at = if p.tex.1 <= 1 { widened(at, f.wide) } else { at };
            let aside = if set.display != 0 { p.side * (f.wide - 1.0) } else { 0.0 };
            let at = at.map(|c| [c[0] + aside * c[3], c[1], c[2], c[3]]);
            f.quad(at, p.uv, info);
        }
    }

    fn sum(&self, (at, w, h): (usize, u32, u32)) -> u32 {
        let wide = w as usize + 2;
        (0..h as usize).flat_map(|y| &self.pixels[at + (y + 1) * wide + 1..][..w as usize]).fold(0u32, |s, p| s.wrapping_mul(31).wrapping_add(*p as u32))
    }

    /// For test runs.
    pub fn tell(&self) -> String {
        self.pieces.iter().map(|p| format!("c{:x} k{:x} z{:?} {:?} tex {:?} sum {:x} flags {:x} sprite {} ground {} colour {:x?}\n", p.command, if p.command != 0 { unsafe { get::<u32>(p.command) } } else { 0 }, crate::state().world.depth.get(&p.command), p.at.map(|[x, y, _, w]| [(x / w + 1.0) * 320.0, (1.0 - y / w) * 200.0, w]), p.tex, self.sum(p.tex), p.flags, p.sprite, p.ground, p.colour)).collect()
    }
}
