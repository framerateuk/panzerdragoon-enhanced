//! The water (or ground) below the horizon. The game paints it into 32x32 tiles, 320 dots across, from one 256x256 picture repeated
//! over a plane in perspective, each row a little higher or lower (a swell). Here its rows are kept, for the shader to draw the
//! picture itself between them at the display's own size. The swell stretches some rows much: seen clearly, that is a smear, so most
//! of it is taken out.

use crate::between::Camera;
use crate::get;
use std::collections::HashMap;

pub const SIZE: usize = 256;
const ROWS: usize = 32;
/// How much of the swell is left.
const SWELL: f64 = 0.3;

type Point = [i16; 2];
/// Texels at the left and right end of a line across a tile.
type Line = [[f32; 2]; 2];

pub struct Tile {
    corners: [Point; 4],
    /// At the middle of each row: texels at its left end, and for one dot more.
    rows: [[[f64; 2]; 2]; ROWS],
}

#[derive(Default)]
pub struct Plane {
    tiles: Vec<Tile>,
    /// The picture (5-6-5).
    pub pixels: Vec<u16>,
}

/// `k` of the way from one to the other.
fn between(a: Line, b: Line, k: f32) -> Line {
    [0, 1].map(|e| [0, 1].map(|i| a[e][i] + (b[e][i] - a[e][i]) * k))
}

impl Plane {
    pub fn start(&mut self) {
        self.tiles.clear();
    }

    /// A tile was painted: `corners` in the game's picture; `rows`: 28h bytes for each of its 32 rows (across: +0, step +4; down: +20h,
    /// step +24h; 8000h a texel), already moved on to the next tile; `way`: 1 or, for the tiles painted from right to left, -1.
    pub unsafe fn tile(&mut self, corners: [Point; 4], rows: usize, picture: usize, way: f64) -> Option<usize> {
        if self.tiles.is_empty() {
            let from: usize = get(picture);
            if from < 0x10000 {
                return None;
            }
            self.pixels.clear();
            self.pixels.extend_from_slice(std::slice::from_raw_parts(from as *const u16, SIZE * SIZE));
        }
        let rows = std::array::from_fn(|r| {
            let e: [i32; 10] = get(rows + r * 0x28);
            // (a row's first dot shows what is at its start: that is half a dot into it)
            let two = [(e[0], e[1]), (e[8], e[9])].map(|(next, step)| (next as f64 / 32768.0, step as f64 * way / 32768.0));
            [two.map(|(next, step)| next - step * 32.5), two.map(|(_, step)| step)]
        });
        self.tiles.push(Tile { corners, rows });
        Some(self.tiles.len() - 1)
    }

    /// Every tile's rows with less of the swell. What a row shows is `eye` + (a way that depends on the column) * its distance, and the
    /// length of its step across goes with that distance; without a swell 1 / distance is a straight line down the picture.
    fn rows(&self) -> Vec<[Line; ROWS]> {
        let as_is = |t: &Tile, k: &[f64; ROWS], eye: [f64; 2]| -> [Line; ROWS] {
            std::array::from_fn(|r| {
                let [at, step] = t.rows[r];
                [0.0, 32.0].map(|dots| [0, 1].map(|i| (eye[i] + (at[i] + step[i] * dots - eye[i]) * k[r]) as f32))
            })
        };
        let plain = || self.tiles.iter().map(|t| as_is(t, &[1.0; ROWS], [0.0; 2])).collect();
        let Some(first) = self.tiles.first() else { return vec![] };
        // the picture's directions across and down the rows, in dots
        let c = first.corners.map(|p| p.map(f64::from));
        let unit = |a: [f64; 2], b: [f64; 2]| {
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let long = x.hypot(y).max(1.0);
            [x / long, y / long]
        };
        let (across, down) = (unit(c[0], c[1]), unit(c[0], c[3]));
        let along = |p: [f64; 2], d: [f64; 2]| ((p[0] - c[0][0]) * d[0] + (p[1] - c[0][1]) * d[1]) / 2.0;
        // (y, distance, what is seen at column 0)
        let mut seen: Vec<[(f64, f64, [f64; 2]); ROWS]> = vec![];
        for t in &self.tiles {
            let at = t.corners[0].map(f64::from);
            // (tiles painted to the left are mirrored)
            let to_right = if (t.corners[1][0] as f64 - at[0]) * across[0] + (t.corners[1][1] as f64 - at[1]) * across[1] < 0.0 { -1.0 } else { 1.0 };
            let (x, y) = (along(at, across), along(at, down));
            seen.push(std::array::from_fn(|r| {
                let [p, step] = t.rows[r];
                (y + r as f64 + 0.5, step[0].hypot(step[1]), [0, 1].map(|i| p[i] - x * to_right * step[i]))
            }));
        }
        // a straight line through (x, y) with weights: where it is at 0, and its slope
        let line = |points: &mut dyn Iterator<Item = (f64, f64, f64)>| {
            let (mut n, mut sx, mut sy, mut xx, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (x, y, w) in points {
                n += w;
                sx += w * x;
                sy += w * y;
                xx += w * x * x;
                xy += w * x * y;
            }
            let slope = (n * xy - sx * sy) / (n * xx - sx * sx);
            ((sy - slope * sx) / n, slope)
        };
        let all = || seen.iter().flatten().filter(|s| s.1 > 1e-6);
        let eye = [0, 1].map(|i| line(&mut all().map(|(_, d, p)| (*d, p[i], 1.0 / (d * d)))).0);
        let (at_0, slope) = line(&mut all().map(|(y, d, _)| (*y, 1.0 / d, 1.0)));
        if !(eye[0].is_finite() && eye[1].is_finite() && at_0.is_finite() && slope.is_finite()) {
            return plain();
        }
        self.tiles.iter().zip(&seen).map(|(t, s)| {
            let k = s.map(|(y, d, _)| {
                // (at the horizon, where the line comes to nothing: as the game has it)
                let flat = at_0 + slope * y;
                let swell = 1.0 / (flat * d);
                if flat > 0.0 && (0.8..1.25).contains(&swell) { 1.0 + (swell - 1.0) * (1.0 - SWELL) } else { 1.0 }
            });
            as_is(t, &k, eye)
        }).collect()
    }

    /// The surface where the buildings stand on it. The game's own is not quite there: its horizon is up to 5 rows off, it tilts a little
    /// more than the camera, only slides where the view turns, and in Episode 1 its texels are four times too fine for the speed they
    /// pass at.
    /// For the shader: from a place in the picture (from its middle, in its dots) to texels: across (3 numbers and one to add), down,
    /// depth. The picture has a texel every 128 units of the world, at height 0. `fine`: four times finer ones are laid over it.
    pub fn surface(Camera { way, at, zoom }: &Camera, fine: bool) -> [f32; 12] {
        let at = [at[0], at[1].max(1.0), at[2]];
        // the way of a place's ray: x / zoom * right - y / zoom * up + forward
        let ray = |i: usize, by: f64| [way[0][i] / zoom[0] * by, -way[1][i] / zoom[1] * by, way[2][i] * by].map(|v| v as f32);
        let (u, v, d) = (ray(0, 1.0 / 128.0), ray(2, 1.0 / 128.0), ray(1, -1.0 / at[1]));
        let add = [at[0], at[2]].map(|v| (v / 128.0).rem_euclid(256.0) as f32);
        [u[0], u[1], u[2], add[0], v[0], v[1], v[2], add[1], d[0], d[1], d[2], fine as i32 as f32]
    }

    /// Whether the game's own is where the camera says: how many times too fine its texels are (1 or 4, the same for a whole
    /// episode). `known`: that, and for how many more steps it is believed (from high up the game's own is too rough to measure, and
    /// in a cut it is a step behind).
    pub fn fits(&self, Camera { way, at, .. }: &Camera, known: &mut (i32, i32)) -> Option<i32> {
        // (how high the game's own plane is under the camera)
        let high = self.distances().map(|line| 34.7 * way[1][1].hypot(way[0][1]) / line);
        let fine = high.and_then(|high| [1, 4].into_iter().find(|fine| (high * 4.0 / *fine as f64 / at[1] - 1.0).abs() < 0.3));
        match fine {
            Some(fine) if fine == known.0 || known.0 == 0 => *known = (fine, 20),
            _ => known.1 = (known.1 - 1).max(0),
        }
        (at[1] > 1.0 && known.1 > 0).then_some(known.0)
    }

    /// How much 1 / (a dot's width in texels) grows from one of the game's rows to the next.
    fn distances(&self) -> Option<f64> {
        let (mut n, mut sx, mut sy, mut xx, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let first = self.tiles.first()?;
        let [a, _, _, d] = first.corners.map(|p| p.map(f64::from));
        let long = (d[0] - a[0]).hypot(d[1] - a[1]).max(1.0);
        for t in &self.tiles {
            let y0 = ((t.corners[0][0] as f64 - a[0]) * (d[0] - a[0]) + (t.corners[0][1] as f64 - a[1]) * (d[1] - a[1])) / long / 2.0;
            for (r, [_, step]) in t.rows.iter().enumerate() {
                let wide = step[0].hypot(step[1]);
                if wide > 1e-6 {
                    let (x, y) = (y0 + r as f64, 1.0 / wide);
                    n += 1.0;
                    sx += x;
                    sy += y;
                    xx += x * x;
                    xy += x * y;
                }
            }
        }
        let slope = (n * xy - sx * sy) / (n * xx - sx * sx);
        (slope.is_finite() && slope > 0.0).then_some(slope)
    }

    /// For test runs: the rows as the game has them, and ours.
    pub fn tell(&self) -> String {
        let ours = self.rows();
        let mut t = String::new();
        for (tile, ours) in self.tiles.iter().zip(&ours) {
            for r in 0..ROWS {
                t += &format!("row {:?} {r} {:?} {:?}\n", tile.corners, tile.rows[r], ours[r]);
            }
        }
        t
    }

    /// For each tile strips from top to bottom: how far down each begins (0 to 1), and what is there.
    pub fn strips(&self) -> Vec<Vec<(f32, Line)>> {
        let rows = self.rows();
        let above: HashMap<[Point; 2], &[Line; ROWS]> = self.tiles.iter().zip(&rows).map(|(t, l)| ([t.corners[3], t.corners[2]], l)).collect();
        let below: HashMap<[Point; 2], &[Line; ROWS]> = self.tiles.iter().zip(&rows).map(|(t, l)| ([t.corners[0], t.corners[1]], l)).collect();
        self.tiles.iter().zip(&rows).map(|(t, rows)| {
            let c = t.corners;
            // (the edge lies between two tiles' rows)
            let top = above.get(&[c[0], c[1]]).map_or_else(|| between(rows[0], rows[1], -0.5), |o| between(o[ROWS - 1], rows[0], 0.5));
            let bottom = below.get(&[c[3], c[2]]).map_or_else(|| between(rows[ROWS - 1], rows[ROWS - 2], -0.5), |o| between(rows[ROWS - 1], o[0], 0.5));
            let mut all = vec![(0.0, top)];
            all.extend(rows.iter().enumerate().map(|(r, l)| ((r as f32 + 0.5) / ROWS as f32, *l)));
            all.push((1.0, bottom));
            all
        }).collect()
    }
}
