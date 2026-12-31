//! Indeo 4 (`IV41`), the format of the CD's films: neither Windows since Vista nor Proton can play it. Only what these films use: every
//! frame is whole. After FFmpeg's decoder, libavcodec/indeo4.c, ivi.c and ivi_dsp.c, Copyright (c) 2009-2011 Maxim Poliakovski, GNU
//! Lesser General Public License 2.1 or later; rewritten in Rust and cut down to whole frames, 2026.

use crate::indeo_tables::*;

type Result<T> = std::result::Result<T, &'static str>;

/// Bits, the lowest of a byte first.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn one(&mut self) -> bool {
        let b = self.data.get(self.at >> 3).is_some_and(|b| b >> (self.at & 7) & 1 != 0);
        self.at += 1;
        b
    }
    fn get(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, i| v | (self.one() as u32) << i)
    }
    fn align(&mut self) {
        self.at = (self.at + 7) & !7;
    }
    fn past_end(&self) -> bool {
        self.at > self.data.len() * 8
    }
    /// A code: as many ones as its row's number, a nought (not in the last row), then the row's bits, highest first.
    fn code(&mut self, rows: &[u8]) -> u32 {
        let (mut row, mut first) = (0, 0u32);
        while row + 1 < rows.len() && self.one() {
            first += 1 << rows[row];
            row += 1;
        }
        first + (0..rows[row]).fold(0, |v, _| v << 1 | self.one() as u32)
    }
    fn signed(&mut self, rows: &[u8]) -> i32 {
        sign(self.code(rows))
    }
    fn codes(&mut self, coded: bool, known: &[&'static [u8]; 8]) -> Result<Vec<u8>> {
        let which = if coded { self.get(3) as usize } else { 7 };
        if !coded || which != 7 {
            return Ok(known[which].to_vec());
        }
        let n = self.get(4);
        if n == 0 { Err("an empty code table") } else { Ok((0..n).map(|_| self.get(4) as u8).collect()) }
    }
}

fn sign(v: u32) -> i32 {
    if v & 1 != 0 { (v >> 1) as i32 + 1 } else { -((v >> 1) as i32) }
}

fn haar8(s: [i32; 8]) -> [i32; 8] {
    let fly = |a: i32, b: i32| ((a + b) >> 1, (a - b) >> 1);
    let [s1, s5, s3, s7, s2, s4, s6, s8] = s;
    let (t1, t5) = fly(s1 * 2, s5 * 2);
    let ((t1, t3), (t5, t7)) = (fly(t1, s3), fly(t5, s7));
    let ((a, b), (c, d), (e, f), (g, h)) = (fly(t1, s2), fly(t3, s4), fly(t5, s6), fly(t7, s8));
    [a, b, c, d, e, f, g, h]
}
fn haar4([s1, s3, s5, s7]: [i32; 4]) -> [i32; 4] {
    let fly = |a: i32, b: i32| ((a + b) >> 1, (a - b) >> 1);
    let (t0, t1) = fly(s1, s3);
    let ((a, b), (c, d)) = (fly(t0, s5), fly(t1, s7));
    [a, b, c, d]
}
fn reflect(a: i32, b: i32) -> (i32, i32) {
    (((a + b * 2 + 2) >> 2) + a, ((a * 2 - b + 2) >> 2) - b)
}
fn slant8([s1, s4, s8, s5, s2, s6, s3, s7]: [i32; 8]) -> [i32; 8] {
    let fly = |a: i32, b: i32| (a + b, a - b);
    let (t4, t5) = (s5 + ((s4 * 4 - s5 + 4) >> 3), s4 + ((-s4 - s5 * 4 + 4) >> 3));
    let ((t1, t5), (t2, t6), (t7, t3), (t4, t8)) = (fly(s1, t5), fly(s2, s6), fly(s7, s3), fly(t4, s8));
    let ((t1, t2), (t4, t3), (t5, t6), (t8, t7)) = (fly(t1, t2), reflect(t4, t3), fly(t5, t6), reflect(t8, t7));
    let ((t1, t4), (t2, t3), (t5, t8), (t6, t7)) = (fly(t1, t4), fly(t2, t3), fly(t5, t8), fly(t6, t7));
    [t1, t2, t3, t4, t5, t6, t7, t8]
}
fn slant4([s1, s4, s2, s3]: [i32; 4]) -> [i32; 4] {
    let ((t1, t2), (t4, t3)) = ((s1 + s2, s1 - s2), reflect(s4, s3));
    [t1 + t4, t2 + t3, t2 - t3, t1 - t4]
}

/// What a band is coded with.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Haar,
    Slant,
    Plain,
}
#[derive(Clone, Copy)]
struct Transform {
    kind: Kind,
    rows: bool,
    columns: bool,
}
impl Transform {
    fn new(id: u32) -> Result<(Transform, usize)> {
        use Kind::*;
        let (kind, rows, columns, size) = match id {
            0 => (Haar, true, true, 8),
            1 => (Haar, true, false, 8),
            2 => (Haar, false, true, 8),
            3 => (Plain, false, false, 8),
            4 => (Slant, true, true, 8),
            5 => (Slant, true, false, 8),
            6 => (Slant, false, true, 8),
            10 => (Haar, true, true, 4),
            11 => (Slant, true, true, 4),
            13 => (Haar, true, false, 4),
            14 => (Haar, false, true, 4),
            15 => (Slant, true, false, 4),
            16 => (Slant, false, true, 4),
            _ => return Err("an unknown transform"),
        };
        Ok((Transform { kind, rows, columns }, size))
    }
    /// The first number of a block goes on from the last one's.
    fn predicted(&self, size: usize) -> bool {
        self.rows == self.columns || (self.kind == Kind::Slant && size == 8)
    }
    fn line(&self, v: &mut [i32; 64], from: usize, step: usize, size: usize) {
        if size == 8 {
            let s = std::array::from_fn(|i| v[from + i * step]);
            let d = if self.kind == Kind::Haar { haar8(s) } else { slant8(s) };
            (0..8).for_each(|i| v[from + i * step] = d[i]);
        } else {
            let s = std::array::from_fn(|i| v[from + i * step]);
            let d = if self.kind == Kind::Haar { haar4(s) } else { slant4(s) };
            (0..4).for_each(|i| v[from + i * step] = d[i]);
        }
    }
    fn back(&self, v: &mut [i32; 64], size: usize) {
        if self.kind == Kind::Haar && self.rows && self.columns {
            for i in 0..size / 2 {
                (0..size / 2).for_each(|r| v[r * size + i] *= 2);
            }
        }
        if self.columns {
            (0..size).for_each(|i| self.line(v, i, size, size));
        }
        if self.rows {
            (0..size).for_each(|i| self.line(v, i * size, 1, size));
        }
        if self.kind == Kind::Slant {
            v[..size * size].iter_mut().for_each(|v| *v = (*v + 1) >> 1);
        }
    }
    /// A block with nothing but its first number.
    fn only(&self, first: i32, size: usize) -> [i32; 64] {
        let mut v = [0; 64];
        match self.kind {
            Kind::Haar => v[..size * size].fill(first >> 3),
            Kind::Plain => v[0] = first,
            Kind::Slant => {
                let dc = (first + 1) >> 1;
                for y in 0..if self.columns || !self.rows { size } else { 1 } {
                    for x in 0..if self.rows || !self.columns { size } else { 1 } {
                        v[y * size + x] = dc;
                    }
                }
            }
        }
        v
    }
}

/// A plane, or a quarter of its detail.
struct Band {
    wide: usize,
    high: usize,
    pitch: usize,
    dots: Vec<i16>,
}

#[derive(Clone, Copy, Default)]
struct Block {
    at: usize,
    coded: u32,
    quant: i32,
}

pub struct Picture {
    pub wide: usize,
    pub high: usize,
    /// Brightness, then blue and red at a quarter of the size.
    pub planes: [Vec<u8>; 3],
}

pub fn decode(data: &[u8]) -> Result<Picture> {
    let b = &mut Bits { data, at: 0 };
    if b.get(18) != 0x3fff8 {
        return Err("no Indeo 4 picture");
    }
    if b.get(3) != 0 {
        return Err("a frame that builds on another");
    }
    b.get(1);
    if b.one() {
        return Err("a bad header");
    }
    if b.one() {
        b.get(24);
    }
    if b.one() {
        b.get(32);
    }
    let (wide, high) = match b.get(3) {
        7 => {
            let h = b.get(16) as usize;
            (b.get(16) as usize, h)
        }
        n => [(640, 480), (320, 240), (160, 120), (704, 480), (352, 240), (352, 288), (176, 144)][n as usize],
    };
    if wide == 0 || high == 0 || wide > 2048 || high > 2048 {
        return Err("a bad size");
    }
    let mut tile = (wide, high);
    if b.one() {
        let size = |n: u32, all: usize| if n == 15 { all } else { (n as usize + 1) << 5 };
        tile.1 = size(b.get(4), high);
        tile.0 = size(b.get(4), wide);
    }
    if b.get(2) != 0 {
        return Err("an unknown colour format");
    }
    let bands = |b: &mut Bits| match b.get(2) {
        3 => Ok(1),
        2 if (0..4).all(|_| b.get(2) == 3) => Ok(4),
        _ => Err("an unknown division"),
    };
    let luma = bands(b)?;
    if bands(b)? != 1 {
        return Err("an unknown division");
    }
    if b.one() {
        b.get(20);
    }
    if b.one() {
        b.get(8);
    }
    let coded = b.one();
    let mb_codes = b.codes(coded, &MB_CODES)?;
    let coded = b.one();
    let block_codes = b.codes(coded, &BLOCK_CODES)?;
    if b.one() {
        b.get(3);
    }
    b.one();
    let in_q = b.one();
    b.get(5);
    if b.one() {
        b.get(3);
    }
    if b.one() {
        b.get(16);
    }
    while b.one() {
        b.get(8);
        if b.past_end() {
            return Err("cut off");
        }
    }
    b.one();
    b.align();
    // (quality of each macroblock of the first band, by tile: others may take it over)
    let mut first: Vec<Vec<i32>> = vec![];
    let mut planes: [Vec<Band>; 3] = Default::default();
    for plane in 0..3 {
        let (pw, ph) = if plane == 0 { (wide, high) } else { (wide.div_ceil(4), high.div_ceil(4)) };
        let mut t = if plane == 0 { tile } else { (tile.0.div_ceil(4), tile.1.div_ceil(4)) };
        let count = if plane == 0 { luma } else { 1 };
        let (bw, bh) = if count == 1 { (pw, ph) } else { (pw.div_ceil(2), ph.div_ceil(2)) };
        if count != 1 {
            t = (t.0 / 2, t.1 / 2);
        }
        for n in 0..count {
            let pitch = bw.next_multiple_of(16);
            let mut band = Band { wide: bw, high: bh, pitch, dots: vec![0; pitch * bh.next_multiple_of(16)] };
            read_band(b, &mut band, (plane, n), t, in_q, &mb_codes, &block_codes, &mut first)?;
            planes[plane].push(band);
        }
    }
    let out = |bands: &[Band], w: usize, h: usize| -> Vec<u8> {
        let dot = |v: i32| (v + 128).clamp(0, 255) as u8;
        if let [one] = bands {
            return (0..h).flat_map(|y| one.dots[y * one.pitch..][..w].iter().map(|v| dot(*v as i32))).collect();
        }
        let mut all = vec![0; w * h];
        for y in 0..h {
            for x in 0..w {
                let [a, b, c, d] = [0, 1, 2, 3].map(|n| bands[n].dots[y / 2 * bands[n].pitch + x / 2] as i32);
                let v = match (y & 1, x & 1) {
                    (0, 0) => a + b + c + d,
                    (0, _) => a + b - c - d,
                    (_, 0) => a - b + c - d,
                    _ => a - b - c + d,
                };
                all[y * w + x] = dot((v + 2) >> 2);
            }
        }
        all
    };
    let (cw, ch) = (wide.div_ceil(4), high.div_ceil(4));
    Ok(Picture { wide, high, planes: [out(&planes[0], wide, high), out(&planes[2], cw, ch), out(&planes[1], cw, ch)] })
}

#[allow(clippy::too_many_arguments)]
fn read_band(b: &mut Bits, band: &mut Band, (plane, n): (usize, usize), tile: (usize, usize), in_q: bool, mb_codes: &[u8], block_codes: &[u8], first: &mut Vec<Vec<i32>>) -> Result<()> {
    if b.get(2) as usize != plane || b.get(4) as usize != n {
        return Err("a band out of order");
    }
    if b.one() {
        return Err("an empty band");
    }
    if b.one() {
        b.get(16);
    }
    if b.get(2) >= 2 {
        return Err("a bad band");
    }
    if b.one() {
        b.get(16);
    }
    let sizes = b.get(2);
    if sizes == 3 {
        return Err("a bad block size");
    }
    let (mb, size) = (16usize >> sizes, 8usize >> (sizes >> 1));
    b.one();
    let same_quant = b.one();
    let quant = b.get(5) as i32;
    b.one(); // (whole frames always say how they are coded)
    let (transform, block) = Transform::new(b.get(5))?;
    if block != size {
        return Err("a transform of another size");
    }
    let scan = b.get(4) as usize;
    let scan: &[u8] = match (size, scan) {
        (8, 0..5) => &SCAN_8[scan],
        (4, 5..10) => &SCAN_4[scan - 5],
        _ => return Err("an unknown order"),
    };
    let table = *QUANT_AT.get(b.get(5) as usize).ok_or("an unknown quality table")? as usize;
    let base: &[u16] = match size {
        8 => &QUANT_8[table],
        _ => QUANT_4.get(table).ok_or("a quality table of another size")?,
    };
    let own = if b.one() { Some(b.codes(true, &BLOCK_CODES)?) } else { None };
    let codes = own.as_deref().unwrap_or(block_codes);
    let map = if b.one() { b.get(3) as usize } else { 8 };
    let ([mut end, mut escape], mut runs, mut values) = (RUN_SPECIAL[map], RUNS[map], VALUES[map]);
    if b.one() {
        for _ in 0..b.get(8) {
            let (i, k) = (b.get(8) as u8, b.get(8) as u8);
            runs.swap(i as usize, k as usize);
            values.swap(i as usize, k as usize);
            for s in [&mut end, &mut escape] {
                if *s == i || *s == k {
                    *s ^= i ^ k;
                }
            }
        }
    }
    b.align();
    let each = if mb != size { 4 } else { 1 };
    let mut number = 0;
    for ty in (0..band.high).step_by(tile.1.max(1)) {
        for tx in (0..band.wide).step_by(tile.0.max(1)) {
            let start = b.at;
            if b.one() {
                return Err("an empty tile");
            }
            let mut length = 0;
            if b.one() {
                length = b.get(8);
                if length == 255 {
                    length = b.get(24);
                }
            }
            b.align();
            let mut blocks = vec![];
            for y in (ty..(ty + tile.1).min(band.high)).step_by(mb) {
                for x in (tx..(tx + tile.0).min(band.wide)).step_by(mb) {
                    if b.one() {
                        return Err("an empty block");
                    }
                    let coded = b.get(each);
                    let mut change = 0;
                    if same_quant {
                        change = first.get(number).and_then(|f| f.get(blocks.len())).copied().unwrap_or(0);
                    } else if coded != 0 || (plane == 0 && n == 0 && in_q) {
                        change = b.signed(mb_codes);
                    }
                    blocks.push(Block { at: y * band.pitch + x, coded, quant: change });
                }
            }
            b.align();
            if plane == 0 && n == 0 {
                first.push(blocks.iter().map(|b| b.quant).collect());
            }
            let mut dc = 0;
            for m in &blocks {
                let q = (quant + m.quant).clamp(0, 31) as u32;
                for i in 0..each as usize {
                    let at = m.at + (i & 1) * size + (i >> 1) * size * band.pitch;
                    let v = if m.coded >> i & 1 != 0 {
                        let mut v = [0i32; 64];
                        let mut pos = -1i32;
                        loop {
                            let s = b.code(codes);
                            if s == end as u32 {
                                break;
                            }
                            let (run, mut value) = if s == escape as u32 {
                                let run = b.code(codes) as i32 + 1;
                                let low = b.code(codes);
                                (run, sign(b.code(codes) << 6 | low))
                            } else {
                                (*runs.get(s as usize).ok_or("a bad code")? as i32, values[s as usize] as i32)
                            };
                            pos += run;
                            if pos < 0 || pos as usize >= size * size || b.past_end() {
                                return Err("a bad block");
                            }
                            let to = scan[pos as usize] as usize;
                            let q = (base[to] as u32 * q >> 9) as i32;
                            if q > 1 {
                                value = value * q + value.signum() * (((q ^ 1) - 1) >> 1);
                            }
                            v[to] = value;
                        }
                        if transform.predicted(size) {
                            dc += v[0];
                            v[0] = dc;
                        }
                        transform.back(&mut v, size);
                        v
                    } else {
                        transform.only(dc, size)
                    };
                    for y in 0..size {
                        for x in 0..size {
                            if let Some(d) = band.dots.get_mut(at + y * band.pitch + x) {
                                *d = v[y * size + x] as i16;
                            }
                        }
                    }
                }
            }
            b.align();
            if (b.at - start) >> 3 != length as usize {
                return Err("a tile of another length");
            }
            number += 1;
        }
    }
    b.align();
    Ok(())
}

impl Picture {
    /// Red, green and blue in the low three bytes, with one more dot around it.
    pub fn colours(&self) -> Vec<u32> {
        let (w, h) = (self.wide, self.high);
        let (cw, ch) = (w.div_ceil(4), h.div_ceil(4));
        // (a quarter of the size: smooth in between)
        let colour = |p: usize, x: usize, y: usize| {
            let place = |v: usize, n: usize| {
                let at = ((v as f32 + 0.5) / 4.0 - 0.5).clamp(0.0, n as f32 - 1.0);
                (at as usize, (at as usize + 1).min(n - 1), at.fract())
            };
            let ((x0, x1, fx), (y0, y1, fy)) = (place(x, cw), place(y, ch));
            let get = |x: usize, y: usize| self.planes[p][y * cw + x] as f32;
            let (a, b) = (get(x0, y0) + (get(x1, y0) - get(x0, y0)) * fx, get(x0, y1) + (get(x1, y1) - get(x0, y1)) * fx);
            a + (b - a) * fy - 128.0
        };
        let mut all = Vec::with_capacity((w + 2) * (h + 2));
        for y in 0..h + 2 {
            for x in 0..w + 2 {
                let (x, y) = (x.clamp(1, w) - 1, y.clamp(1, h) - 1);
                let (l, u, v) = ((self.planes[0][y * w + x] as f32 - 16.0) * 1.164, colour(1, x, y), colour(2, x, y));
                let [r, g, b] = [l + 1.596 * v, l - 0.392 * u - 0.813 * v, l + 2.017 * u].map(|c| (c + 0.5).clamp(0.0, 255.0) as u32);
                all.push(r | g << 8 | b << 16);
            }
        }
        all
    }
}
