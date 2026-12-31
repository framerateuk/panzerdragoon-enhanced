//! Smooth motion. The game makes about 20 steps a second; between them the way from the last step's picture to this one's is shown.
//! What belongs together in the two is found here, once a step: models and sprites in the order the game made them in, a model's
//! faces by their address, its corners by their number. They go straight from place to place in the world, seen by a camera that is
//! on its way as well.

use crate::picture::{Corner, Piece};
use std::collections::HashMap;

pub type Place = [f64; 3];

#[derive(Clone, Copy)]
pub struct Camera {
    /// To the world: the ways of the view's x (right), y (up), z (forward).
    pub way: [Place; 3],
    pub at: Place,
    pub zoom: [f64; 2],
}

fn mix(a: Place, b: Place, t: f64) -> Place {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn dot(a: Place, b: Place) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn far(a: Place, b: Place) -> f64 {
    let d: Place = std::array::from_fn(|i| a[i] - b[i]);
    dot(d, d).sqrt()
}
fn unit(a: Place) -> Place {
    let l = dot(a, a).sqrt().max(1e-9);
    a.map(|v| v / l)
}

impl Camera {
    pub const NONE: Camera = Camera { way: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], at: [0.0; 3], zoom: [320.0, 298.0] };
    pub fn between(a: &Camera, b: &Camera, t: f64) -> Camera {
        let z = unit(mix(a.way[2], b.way[2], t));
        let y = mix(a.way[1], b.way[1], t);
        let y = unit(std::array::from_fn(|i| y[i] - z[i] * dot(y, z)));
        let x = mix(a.way[0], b.way[0], t);
        let x = unit(std::array::from_fn(|i| x[i] - z[i] * dot(x, z) - y[i] * dot(x, y)));
        Camera { way: [x, y, z], at: mix(a.at, b.at, t), zoom: [0, 1].map(|i| a.zoom[i] + (b.zoom[i] - a.zoom[i]) * t) }
    }
    fn world(&self, v: [f32; 3]) -> Place {
        std::array::from_fn(|i| self.at[i] + (0..3).map(|k| self.way[k][i] * v[k] as f64).sum::<f64>())
    }
    fn view(&self, p: Place) -> Place {
        let d = std::array::from_fn(|i| p[i] - self.at[i]);
        self.way.map(|w| dot(w, d))
    }
    /// It jumped: another scene.
    fn cut(a: &Camera, b: &Camera) -> bool {
        dot(a.way[2], b.way[2]) < 0.85 || dot(a.way[1], b.way[1]) < 0.75 || far(a.at, b.at) > 6000.0
    }
}

/// A model as the game drew it once: its corners in view space, by number.
#[derive(Default, Clone)]
pub struct Model {
    /// The address of its first corner's data.
    pub from: usize,
    pub base: usize,
    pub corners: Vec<[f32; 3]>,
}
impl Model {
    fn middle(&self) -> [f32; 3] {
        let n = self.corners.len().max(1) as f32;
        std::array::from_fn(|i| self.corners.iter().map(|c| c[i]).sum::<f32>() / n)
    }
}

/// Where a piece comes from.
#[derive(Clone, Copy, Default)]
pub enum Way {
    /// It stands still in the picture.
    #[default]
    Still,
    Flat([Corner; 4]),
    /// In the world: then and now; the picture's scale then and now; Some: only while it faces this way.
    World([Place; 4], [Place; 4], [[f32; 2]; 2], Option<bool>),
    /// A fade: its colours then.
    Colour([u32; 2]),
}

/// A step's picture, and all that is needed for those before it.
#[derive(Default)]
pub struct Step {
    pub picture: crate::picture::Picture,
    pub models: Vec<Model>,
    pub camera: Option<Camera>,
    /// The last one's; None: nothing is known, or another scene.
    pub before: Option<Camera>,
    /// Pieces of the last step's that this one lacks: after which of its pieces they come (0: ahead of all).
    pub gone: Vec<(usize, Piece)>,
    pub told: String,
}

/// Which way round four corners go.
fn facing(c: &[Corner; 4]) -> f64 {
    let v = |i: usize| [c[i][0] as f64, c[i][1] as f64, c[i][3] as f64];
    let three = |a: Place, b: Place, c: Place| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    three(v(0), v(1), v(2)) + three(v(0), v(2), v(3))
}

/// Something the game made: a model, a sprite, or a thing of the display.
struct Thing {
    /// The command that draws it (its first).
    order: usize,
    model: Option<usize>,
    /// What it is, for those that are no models.
    kind: u32,
    view: [f32; 3],
    world: Place,
    /// Of the display: `view` is a place in the picture, in dots.
    flat: bool,
    size: f32,
    pieces: Vec<usize>,
}

impl Step {
    fn things(&self) -> Vec<Thing> {
        let camera = self.camera.unwrap_or(Camera::NONE);
        let mut models: HashMap<usize, usize> = HashMap::new();
        let mut all: Vec<Thing> = vec![];
        for (i, p) in self.picture.pieces.iter().enumerate() {
            if p.command == 0 {
                continue;
            }
            if let Some((m, ..)) = p.face {
                let at = *models.entry(m).or_insert_with(|| {
                    let view = self.models[m].middle();
                    all.push(Thing { order: p.command, model: Some(m), kind: 0, view, world: camera.world(view), flat: false, size: 0.0, pieces: vec![] });
                    all.len() - 1
                });
                all[at].order = all[at].order.min(p.command);
                all[at].pieces.push(i);
            } else if let Some(t) = all.last_mut().filter(|t| t.model.is_none() && t.order == p.command) {
                t.pieces.push(i);
            } else {
                let kind = p.flags | (p.sprite as u32) << 16;
                let middle = |c: [[f32; 3]; 4]| std::array::from_fn(|k| c.iter().map(|c| c[k]).sum::<f32>() / 4.0);
                let long = |c: &[[f32; 3]; 4]| (c[0][0] - c[2][0]).hypot(c[0][1] - c[2][1]);
                all.push(match &p.space {
                    Some((v, _)) => Thing { order: p.command, model: None, kind, view: middle(*v), world: camera.world(middle(*v)), flat: false, size: long(v), pieces: vec![i] },
                    None => {
                        let c = p.at.map(|c| [c[0] * 320.0, c[1] * 200.0, 0.0]);
                        Thing { order: p.command, model: None, kind, view: middle(c), world: [0.0; 3], flat: true, size: long(&c), pieces: vec![i] }
                    }
                });
            }
        }
        all.sort_by_key(|t| t.order);
        all
    }

    /// How unlike two things are; from 1.2 on they are not the same.
    fn unlike(&self, a: &Thing, old: &Step, b: &Thing) -> f32 {
        const NO: f32 = 9.0;
        let d = far(a.view.map(f64::from), b.view.map(f64::from));
        match (a.model, b.model) {
            (Some(m), Some(n)) => {
                let (m, n) = (&self.models[m], &old.models[n]);
                if m.from != n.from && m.corners.len() != n.corners.len() {
                    return NO;
                }
                // (it stands in the world or goes with the camera, more or less)
                (d.min(far(a.world, b.world)) / (2500.0 + 0.08 * a.view[2] as f64)) as f32 + if m.from == n.from { 0.0 } else { 0.4 }
            }
            (None, None) if a.flat == b.flat && a.kind == b.kind && a.pieces.len() == b.pieces.len() => {
                let size = (a.size.max(0.5) / b.size.max(0.5)).ln().abs() * 0.4;
                size + if a.flat { d as f32 / 90.0 } else { (d.min(far(a.world, b.world)) / (900.0 + 0.05 * a.view[2] as f64)) as f32 }
            }
            _ => NO,
        }
    }

    /// Pairs of things (this step's, the last one's), in the order the game made them in.
    fn pairs(&self, new: &[Thing], old: &Step, before: &[Thing]) -> Vec<(usize, usize)> {
        const GAP: f32 = 0.6;
        let (n, m) = (new.len(), before.len());
        if n * m > 1_000_000 {
            return vec![];
        }
        let wide = m + 1;
        let mut cost = vec![0.0f32; (n + 1) * wide];
        let mut how = vec![0u8; (n + 1) * wide];
        for j in 1..=m {
            (cost[j], how[j]) = (j as f32 * GAP, 2);
        }
        for i in 1..=n {
            (cost[i * wide], how[i * wide]) = (i as f32 * GAP, 1);
            for j in 1..=m {
                let pair = cost[(i - 1) * wide + j - 1] + self.unlike(&new[i - 1], old, &before[j - 1]);
                let (a, b) = (cost[(i - 1) * wide + j] + GAP, cost[i * wide + j - 1] + GAP);
                (cost[i * wide + j], how[i * wide + j]) = if pair < a.min(b) { (pair, 0) } else if a <= b { (a, 1) } else { (b, 2) };
            }
        }
        let (mut i, mut j) = (n, m);
        let mut out = vec![];
        while i > 0 || j > 0 {
            match how[i * wide + j] {
                0 => {
                    (i, j) = (i - 1, j - 1);
                    out.push((i, j));
                }
                1 => i -= 1,
                _ => j -= 1,
            }
        }
        out
    }

    /// Finds where everything in this step's picture comes from.
    pub fn follow(&mut self, old: &Step) {
        self.gone.clear();
        self.before = None;
        let (now, then) = match (self.camera, old.camera) {
            (Some(a), Some(b)) if !Camera::cut(&b, &a) => (a, b),
            (None, None) => (Camera::NONE, Camera::NONE),
            _ => return,
        };
        self.before = Some(then);
        let (new, before) = (self.things(), old.things());
        let pairs = self.pairs(&new, old, &before);
        // each piece's way, by its number; and the old pieces that go on in it
        let mut ways: Vec<Way> = self.picture.pieces.iter().map(|p| match &p.space {
            Some((v, s)) => {
                let w = v.map(|v| now.world(v));
                Way::World(w, w, [*s, *s], None)
            }
            None => Way::Still,
        }).collect();
        let mut goes_on: HashMap<usize, usize> = HashMap::new();
        let mut gone: Vec<(usize, Piece)> = vec![];
        let mut count = [new.len(), before.len(), pairs.len(), 0, 0];
        for (a, b) in &pairs {
            let (a, b) = (&new[*a], &before[*b]);
            if let (Some(m), Some(n)) = (a.model, b.model) {
                let (model, was) = (&self.models[m], &old.models[n]);
                let shift = model.from.wrapping_sub(was.from);
                // (a drawing command may begin at any corner)
                let key = |face: usize, mut corners: [usize; 4]| {
                    corners.sort();
                    (if shift == 0 { face } else { 0 }, corners)
                };
                let mut faces: HashMap<_, usize> = b.pieces.iter().filter_map(|i| old.picture.pieces[*i].face.map(|f| (key(f.2, f.1), *i))).collect();
                for i in &a.pieces {
                    let p = &self.picture.pieces[*i];
                    let (Some((_, corners, face)), Some((v, s))) = (p.face, &p.space) else { continue };
                    let Some(c) = corners.iter().map(|c| was.corners.get(*c).copied()).collect::<Option<Vec<_>>>() else { continue };
                    let known = faces.remove(&key(face, corners));
                    let facing = known.is_none().then(|| facing(&p.at) > 0.0);
                    ways[*i] = Way::World(std::array::from_fn(|k| then.world(c[k])), v.map(|v| now.world(v)), [known.map_or(*s, |k| old.picture.pieces[k].space.as_ref().map_or(*s, |s| s.1)), *s], facing);
                    if let Some(k) = known {
                        goes_on.insert(k, *i);
                    }
                }
                // faces no longer seen, which still were on the way
                for i in faces.into_values() {
                    let p = &old.picture.pieces[i];
                    let (Some((_, corners, _)), Some((v, s))) = (p.face, &p.space) else { continue };
                    let Some(c) = corners.iter().map(|c| model.corners.get(*c).copied()).collect::<Option<Vec<_>>>() else { continue };
                    gone.push((i, p.again(Way::World(v.map(|v| then.world(v)), std::array::from_fn(|k| now.world(c[k])), [*s, *s], Some(facing(&p.at) > 0.0)))));
                    count[3] += 1;
                }
                continue;
            }
            for (i, k) in a.pieces.iter().zip(&b.pieces) {
                let (p, q) = (&self.picture.pieces[*i], &old.picture.pieces[*k]);
                ways[*i] = match (&p.space, &q.space) {
                    (Some((v, s)), Some((w, r))) => Way::World(w.map(|v| then.world(v)), v.map(|v| now.world(v)), [*r, *s], None),
                    _ => Way::Flat(q.at),
                };
                goes_on.insert(*k, *i);
            }
        }
        // things that went out of the picture as the camera moved on
        let mut left = vec![true; before.len()];
        pairs.iter().for_each(|p| left[p.1] = false);
        for t in before.iter().zip(&left).filter(|(t, l)| **l && !t.flat).map(|t| t.0) {
            let v = now.view(t.world);
            let edge = |i: usize| (v[i] * now.zoom[i]).abs() / v[2].max(1.0) / [crate::state().half() as f64, 200.0][i];
            if v[2] > 100.0 && edge(0) < 0.9 && edge(1) < 0.9 {
                continue;
            }
            for i in &t.pieces {
                let p = &old.picture.pieces[*i];
                if let Some((v, s)) = &p.space {
                    let w = v.map(|v| then.world(v));
                    gone.push((*i, p.again(Way::World(w, w, [*s, *s], None))));
                    count[4] += 1;
                }
            }
        }
        let sky = self.sky(old, &mut ways, &mut goes_on, &mut gone);
        let fades = |s: &Step| s.picture.pieces.iter().enumerate().filter(|p| p.1.flags & crate::gpu::FADE != 0).map(|p| p.0).collect::<Vec<_>>();
        let (a, b) = (fades(self), fades(old));
        if a.len() == b.len() {
            for (i, k) in a.into_iter().zip(b) {
                ways[i] = Way::Colour(old.picture.pieces[k].colour);
            }
        }
        for (p, w) in self.picture.pieces.iter_mut().zip(ways) {
            p.way = w;
        }
        // an old piece comes after the one it came after
        let mut place = vec![0; old.picture.pieces.len()];
        let mut last = 0;
        for (i, to) in place.iter_mut().enumerate() {
            if let Some(n) = goes_on.get(&i) {
                last = n + 1;
            }
            *to = last;
        }
        gone.sort_by_key(|g| g.0);
        let mut textures = HashMap::new();
        for (i, mut p) in gone {
            p.tex.0 = *textures.entry(p.tex.0).or_insert_with(|| self.picture.borrow(&old.picture, p.tex));
            self.gone.push((place[i], p));
        }
        self.gone.sort_by_key(|g| g.0);
        self.told = format!("{} things, {} before, {} pairs; {} faces and {} pieces gone, {} fixed; {sky}", count[0], count[1], count[2], count[3], count[4], self.picture.pieces.iter().filter(|p| matches!(p.way, Way::Still)).count());
    }

    /// The sky: a flat picture of tiles that slides and turns. Where it was is found by its tiles' pictures.
    fn sky(&self, old: &Step, ways: &mut [Way], goes_on: &mut HashMap<usize, usize>, gone: &mut Vec<(usize, Piece)>) -> String {
        type P2 = [f64; 2];
        // its first corner, the ways along its rows and down, and its tiles by number
        // (among them is a strip as wide as all of them, along the horizon)
        fn tiles(s: &Step) -> [Vec<usize>; 2] {
            let long = |i: usize| {
                let c = s.picture.pieces[i].tile.unwrap().map(|p| p.map(f64::from));
                (c[1][0] - c[0][0]).hypot(c[1][1] - c[0][1])
            };
            let of: Vec<usize> = s.picture.pieces.iter().enumerate().filter(|p| p.1.tile.is_some() && !p.1.ground).map(|p| p.0).collect();
            let mut all: Vec<f64> = of.iter().map(|i| long(*i)).collect();
            all.sort_by(f64::total_cmp);
            let usual = all.get(all.len() / 2).copied().unwrap_or(0.0);
            let (a, b) = of.into_iter().partition(|i| (long(*i) / usual - 1.0).abs() < 0.2);
            [a, b]
        }
        fn grid(s: &Step, of: Vec<usize>) -> Option<(P2, [P2; 2], Vec<(usize, [i32; 2])>)> {
            let corner = |i: usize, k: usize| s.picture.pieces[i].tile.unwrap()[k].map(f64::from);
            let first = *of.first()?;
            let from = corner(first, 0);
            // (whole dots: the mean of all is exact enough)
            let side = |k: usize| [0, 1].map(|x| of.iter().map(|i| corner(*i, k)[x] - corner(*i, 0)[x]).sum::<f64>() / of.len() as f64);
            let e = [side(1), side(3)];
            let det = e[0][0] * e[1][1] - e[0][1] * e[1][0];
            if det.abs() < 16.0 {
                return None;
            }
            let number = |p: P2| {
                let d = [p[0] - from[0], p[1] - from[1]];
                [(d[0] * e[1][1] - d[1] * e[1][0]) / det, (e[0][0] * d[1] - e[0][1] * d[0]) / det]
            };
            let mut all = vec![];
            for i in of {
                let n = number(corner(i, 0));
                let whole = n.map(|v| v.round());
                if (n[0] - whole[0]).abs() > 0.2 || (n[1] - whole[1]).abs() > 0.2 {
                    return None;
                }
                all.push((i, whole.map(|v| v as i32)));
            }
            Some((from, e, all))
        }
        let ([sky, strips], [sky_0, strips_0]) = (tiles(self), tiles(old));
        if strips.len() == strips_0.len() {
            for (i, k) in strips.into_iter().zip(strips_0) {
                let from = old.picture.pieces[k].at;
                if (0..4).all(|c| (from[c][0] - self.picture.pieces[i].at[c][0]).abs() < 0.8 && (from[c][1] - self.picture.pieces[i].at[c][1]).abs() < 0.8) {
                    ways[i] = Way::Flat(from);
                    goes_on.insert(k, i);
                }
            }
        }
        let (Some((from, e, new)), Some((from_0, e_0, was))) = (grid(self, sky), grid(old, sky_0)) else { return "no sky grid".into() };
        let mut seen = String::new();
        let place = |from: P2, e: [P2; 2], n: [f64; 2]| [0, 1].map(|x| from[x] + e[0][x] * n[0] + e[1][x] * n[1]);
        let before: HashMap<[i32; 2], (usize, usize)> = was.iter().map(|(i, n)| (*n, (*i, old.picture.pieces[*i].from))).collect();
        // (old number = new number + this) as many tiles alike as can be, then as little way as can be
        let mut best: Option<(f64, [i32; 2])> = None;
        let near = {
            // the new first tile's place among the old ones
            let det = e_0[0][0] * e_0[1][1] - e_0[0][1] * e_0[1][0];
            let d = [from[0] - from_0[0], from[1] - from_0[1]];
            [((d[0] * e_0[1][1] - d[1] * e_0[1][0]) / det).round() as i32, ((e_0[0][0] * d[1] - e_0[0][1] * d[0]) / det).round() as i32]
        };
        let middle = place(from, e, { let n = new.len() as f64; [0, 1].map(|x| new.iter().map(|t| t.1[x] as f64).sum::<f64>() / n) });
        for dy in -4..=4 {
            for dx in -4..=4 {
                let by = [near[0] + dx, near[1] + dy];
                let (mut same, mut all) = (0, 0);
                for (i, n) in &new {
                    if let Some((_, tex)) = before.get(&[n[0] + by[0], n[1] + by[1]]) {
                        all += 1;
                        same += (*tex == self.picture.pieces[*i].from) as i32;
                    }
                }
                if all * 3 < new.len() as i32 {
                    continue;
                }
                if dy.abs() < 2 && dx.abs() < 3 { seen += &format!(" {by:?} {same}/{all}"); }
                // how far the middle of the picture goes
                let n = { let n = new.len() as f64; [0, 1].map(|x| new.iter().map(|t| t.1[x] as f64).sum::<f64>() / n + by[x] as f64) };
                let p = place(from_0, e_0, n);
                let score = same as f64 / all as f64 - (p[0] - middle[0]).hypot(p[1] - middle[1]) * 0.0004;
                if same * 10 >= all * 9 && best.is_none_or(|b| score > b.0) {
                    best = Some((score, by));
                }
            }
        }
        let Some((_, by)) = best else { return format!("sky lost: {from:?} {e:?} was {from_0:?} {e_0:?} {seen}") };
        let corners = |from: P2, e: [P2; 2], n: [i32; 2]| -> [Corner; 4] {
            [[0, 0], [1, 0], [1, 1], [0, 1]].map(|c| {
                let p = place(from, e, [0, 1].map(|x| (n[x] + c[x]) as f64));
                crate::picture::place(p[0] as f32, p[1] as f32)
            })
        };
        let mut left: HashMap<[i32; 2], usize> = was.iter().map(|(i, n)| (*n, *i)).collect();
        for (i, n) in &new {
            let o = [n[0] + by[0], n[1] + by[1]];
            ways[*i] = Way::Flat(corners(from_0, e_0, o));
            if let Some(k) = left.remove(&o) {
                goes_on.insert(k, *i);
            }
        }
        for (n, i) in left {
            let mut p = old.picture.pieces[i].again(Way::Flat(old.picture.pieces[i].at));
            p.at = corners(from, e, [n[0] - by[0], n[1] - by[1]]);
            gone.push((i, p));
        }
        format!("sky {by:?} {from:?} was {from_0:?} e {e:?} {e_0:?}")
    }

    /// The same picture is shown again.
    pub fn stay(&mut self) {
        self.before = None;
        self.gone.clear();
    }
    /// Whether there is a way to show from the last step to this one.
    pub fn moves(&self) -> bool {
        self.before.is_some()
    }
    /// The camera a part of the way.
    pub fn camera(&self, t: f64) -> Option<Camera> {
        let now = self.camera?;
        Some(match &self.before {
            Some(b) if t < 1.0 => Camera::between(b, &now, t),
            _ => now,
        })
    }
}

/// A piece's corners and colours a part of the way; None: not to be seen.
pub fn part(p: &Piece, camera: &Camera, t: f64) -> Option<([Corner; 4], [u32; 2])> {
    if t >= 1.0 {
        return Some((p.at, p.colour));
    }
    let k = t as f32;
    Some(match &p.way {
        Way::Still => (p.at, p.colour),
        Way::Flat(from) => (std::array::from_fn(|c| std::array::from_fn(|i| from[c][i] + (p.at[c][i] - from[c][i]) * k)), p.colour),
        Way::World(a, b, s, side) => {
            let s = [0, 1].map(|i| s[0][i] + (s[1][i] - s[0][i]) * k);
            let at: [Corner; 4] = std::array::from_fn(|c| {
                let [x, y, z] = camera.view(mix(a[c], b[c], t)).map(|v| v as f32);
                [x * s[0], y * s[1], z - crate::world::NEAR, z]
            });
            if side.is_some_and(|s| (facing(&at) > 0.0) != s) {
                return None;
            }
            (at, p.colour)
        }
        Way::Colour(from) => (p.at, std::array::from_fn(|i| {
            let (a, b) = (from[i].to_le_bytes(), p.colour[i].to_le_bytes());
            u32::from_le_bytes(std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * k).round() as u8))
        })),
    })
}
