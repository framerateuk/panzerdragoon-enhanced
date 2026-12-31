//! The 3D behind a stage's faces. Each stage DLL has the same routines at its own addresses: found by their first bytes.
//! They round every corner to whole pixels before a face is drawn; here the corners are kept as they were.

use crate::between::{Camera, Model};
use crate::{get, log, put};
use std::collections::HashMap;
use windows::Win32::System::Memory::*;

#[derive(Clone, Copy, Default)]
struct Vertex {
    /// In view space: x right, y up, z forward.
    at: [f32; 3],
    /// Where the game puts it.
    screen: [i16; 2],
}

/// A corner for the picture: homogeneous, -1..1 over the game's 640x400.
pub type Corner = [f32; 4];
pub type Whose = (usize, [usize; 4], usize);
/// Corners in view space, and the scale from there to the picture.
pub type Space = ([[f32; 3]; 4], [f32; 2]);

pub struct World {
    /// By the place the game writes the vertex to (`slot`), which is kept beside it.
    vertices: Vec<(usize, [f32; 3])>,
    /// Corners of a face, by the address of its drawing command; and which model's, its corners' numbers, its own address.
    faces: HashMap<usize, ([Vertex; 4], Option<Whose>)>,
    /// The models as the game goes through them, and all of the list being drawn.
    building: Vec<Model>,
    pub models: Vec<Model>,
    /// The last model has faces already: the next corner is another one's.
    filled: bool,
    /// A list is complete: the next corner begins a new one.
    built: bool,
    /// How far away a command's thing is, for those of the list that are sorted by it.
    pub depth: HashMap<usize, f32>,
    /// Where the stage counts them, and their list.
    sorted: [usize; 2],
    /// Where the stage keeps its view's limits: left, right, the furthest a corner may be left and right.
    limits: [usize; 4],
    /// Bytes of its code for the sky: the game's, and those for all the tiles there are across.
    sky: Vec<(usize, u8, u8)>,
    /// Where the stage keeps the picture's scale (x, y).
    zoom: [usize; 2],
    /// For test runs: faces drawn from their 3D corners, and those that did not fit.
    pub count: [u32; 3],
    /// For test runs: the frame's faces in view space.
    pub told: Vec<(usize, [[f32; 3]; 4], [[i16; 2]; 4])>,
}

/// The command being drawn (0: none, the background or the display).
pub static mut COMMAND: usize = 0;
/// The surface below the horizon is being drawn: 32x32 tiles the game paints anew every frame, row by row, from one 256x256 picture
/// repeated over a plane.
/// 0: no; 1; 2: painted from right to left.
pub static mut GROUND: u8 = 0;
/// Where the stage keeps the rows of such a tile, and the address of the picture.
pub static mut PLANE: [usize; 2] = [0; 2];
/// Where the stage keeps its camera: from its view to the world, nine factors (16.16) and its place.
pub static mut CAMERA: usize = 0;
/// Nearer than this nothing is drawn.
pub const NEAR: f32 = 16.0;

fn slot(at: usize) -> usize {
    at >> 2 & 0x7fff
}

impl Default for World {
    fn default() -> World {
        World { vertices: vec![(0, [0.0; 3]); 0x8000], faces: HashMap::new(), building: vec![], models: vec![], filled: true, built: true, depth: HashMap::new(), sorted: [0; 2], limits: [0; 4], sky: vec![], zoom: [0; 2], count: [0; 3], told: vec![] }
    }
}

impl World {
    /// The camera (view: x right, y up, z forward; to the world: the way of each, y up), its place, and the picture's zoom.
    pub fn camera(&self) -> Option<Camera> {
        unsafe {
            if CAMERA == 0 || self.zoom[0] == 0 {
                return None;
            }
            let m: [i32; 12] = get(CAMERA);
            let way = [0, 1, 2].map(|r| [0, 1, 2].map(|i| m[r * 3 + i] as f64 / 65536.0));
            if way.iter().any(|w| (w.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() > 0.02) {
                return None;
            }
            Some(Camera { way, at: [m[9], m[10], m[11]].map(f64::from), zoom: self.zoom.map(|z| get::<i16>(z) as f64) })
        }
    }

    pub fn tell(&self) -> String {
        let z = unsafe { self.zoom.map(|z| get::<i16>(z)) };
        let mut t = format!("zoom {} {} camera {:?}\n", z[0], z[1], self.camera().map(|c| (c.way, c.at)));
        for (c, v, q) in &self.told {
            t += &format!("face {c:x} {v:?} {q:?}\n");
        }
        t
    }

    /// The current command's thing in view space, its corners in the picture being these.
    pub unsafe fn space(&self, at: &[Corner; 4]) -> Option<Space> {
        let z = *self.depth.get(&COMMAND).filter(|z| **z > 32.0)?;
        let zoom = self.zoom.map(|z| get::<i16>(z) as f32);
        let s = [zoom[0] / 320.0, zoom[1] / 200.0];
        (s[0] > 0.0 && s[1] > 0.0 && at.iter().all(|c| c[3] == 1.0)).then(|| (at.map(|[x, y, ..]| [x * z / s[0], y * z / s[1], z]), s))
    }

    /// The quad (corners in the game's picture) of the current command, from its 3D corners.
    pub unsafe fn corners(&mut self, quad: &[[i16; 2]; 4]) -> Option<([Corner; 4], Space, Option<Whose>)> {
        if COMMAND == 0 || self.zoom[0] == 0 {
            return None;
        }
        let Some((face, whose)) = self.faces.get(&COMMAND) else {
            self.count[2] += 1;
            return None;
        };
        let command: [[i16; 2]; 4] = get(COMMAND + 0x10);
        let mut left = [true; 4];
        let mut found = [Vertex::default(); 4];
        let mut numbers = [0; 4];
        for ((to, number), c) in found.iter_mut().zip(&mut numbers).zip(&command) {
            // (the command may begin at any corner)
            let Some(i) = (0..4).find(|i| left[*i] && face[*i].screen == [c[0], c[1].wrapping_neg()]) else {
                self.count[1] += 1;
                if self.count[1] == 1 {
                    log(&format!("command {:x} {command:?} quad {quad:?} is not face {:?}", get::<u16>(COMMAND), face.map(|v| (v.screen, v.at))));
                }
                return None;
            };
            left[i] = false;
            *to = face[i];
            *number = i;
        }
        // (from the middle of the picture; it may be mirrored)
        let side = |axis: usize, middle: i32| {
            [1i32, -1].into_iter().find(|s| (0..4).all(|i| (quad[i][axis] as i32 - middle - s * command[i][axis] as i32).abs() <= 1))
        };
        let (Some(sx), Some(sy)) = (side(0, 320), side(1, 200)) else {
            self.count[1] += 1;
            return None;
        };
        let zoom = self.zoom.map(|z| get::<i16>(z) as f32);
        self.count[0] += 1;
        self.told.push((COMMAND, found.map(|v| v.at), *quad));
        let scale = [zoom[0] / 320.0 * sx as f32, zoom[1] / 200.0 * sy as f32];
        let at = found.map(|v| {
            let [x, y, z] = v.at;
            [x * scale[0], y * scale[1], z - NEAR, z]
        });
        Some((at, (found.map(|v| v.at), scale), whose.map(|(m, c, f)| (m, numbers.map(|n| c[n]), f))))
    }
}

/// `matrix`: nine factors and the way, as the game's own routine takes them.
unsafe extern "C" fn vertex(from: usize, to: usize, matrix: usize) {
    let v = get::<[i16; 3]>(from).map(|v| v as f32);
    let m: [f32; 12] = get(matrix);
    let at = std::array::from_fn(|i| v[0] * m[i] + v[1] * m[3 + i] + v[2] * m[6 + i] + m[9 + i]);
    let w = &mut crate::state().world;
    w.vertices[slot(to)] = (to, at);
    if w.built {
        w.built = false;
        w.building.clear();
        w.faces.clear();
        w.filled = true;
    }
    if std::mem::take(&mut w.filled) {
        w.building.push(Model { from, base: to, corners: vec![] });
    }
    let m = w.building.last_mut().unwrap();
    let n = to.wrapping_sub(m.base) / 0x14;
    if n < 4096 {
        if m.corners.len() <= n {
            m.corners.resize(n + 1, [0.0; 3]);
        }
        m.corners[n] = at;
    }
}

/// A face (1Ah bytes, its corners' numbers from +12h) is about to be made into a drawing command.
unsafe extern "C" fn face(command: usize, vertices: usize, face: usize) {
    let w = &mut crate::state().world;
    let mut corners = [Vertex::default(); 4];
    for (i, c) in corners.iter_mut().enumerate() {
        let at = vertices + get::<i16>(face + 0x12 + i * 2) as usize * 0x14;
        let (known, v) = w.vertices[slot(at)];
        if known != at {
            w.faces.remove(&command);
            return;
        }
        *c = Vertex { at: v, screen: get(at + 0xc) };
    }
    w.filled = true;
    let whose = w.building.last().filter(|m| m.base == vertices).map(|_| (w.building.len() - 1, std::array::from_fn(|i| get::<i16>(face + 0x12 + i * 2) as usize), face));
    w.faces.insert(command, (corners, whose));
}

/// The stage is about to make its list, and has set its view's limits: as far to the sides as the picture goes.
unsafe extern "C" fn limits() {
    let s = crate::state();
    let half = s.half();
    let wide = half > 320;
    let [left, right, far_left, far_right] = s.world.limits;
    put(left, -half as i16);
    put(right, half as i16);
    put(far_left, (-256 - half) as i16);
    put(far_right, (256 + half) as i16);
    for (at, old, new) in &s.world.sky {
        let b = if wide { *new } else { *old };
        if get::<u8>(*at) != b {
            put(*at, b);
        }
    }
}

/// The stage has made its list of commands and is about to sort it.
unsafe extern "C" fn sort() {
    let w = &mut crate::state().world;
    let [count, list] = w.sorted;
    // (10h bytes each: how far away / 16 at +4, the command at +8)
    w.depth = (0..get::<u16>(count) as usize).map(|i| list + i * 0x10).map(|e| (get::<usize>(e + 8), get::<i16>(e + 4) as f32 * 16.0)).collect();
    w.models = std::mem::take(&mut w.building);
    if w.built {
        // (nothing with corners in it)
        w.models.clear();
        w.faces.clear();
    }
    w.built = true;
}

fn code(bytes: &[&[u8]]) -> usize {
    unsafe {
        let at = VirtualAlloc(None, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
        let mut n = at;
        for b in bytes {
            std::ptr::copy_nonoverlapping(b.as_ptr(), n as *mut u8, b.len());
            n += b.len();
        }
        at
    }
}

unsafe fn relative(at: usize, to: usize) {
    put(at, to.wrapping_sub(at + 4));
}

/// `before` runs ahead of the routine at `at` (`len`: its first whole instructions), with the values `push` pushes (`args` of them).
unsafe fn watch(at: usize, len: usize, push: &[u8], args: u8, before: usize) {
    // pushad; push..; call before; add esp, 4 * args; popad; the first instructions; jmp on
    let first = std::slice::from_raw_parts(at as *const u8, len).to_vec();
    let c = code(&[&[0x60], push, &[0xe8, 0, 0, 0, 0, 0x83, 0xc4, args * 4, 0x61], &first, &[0xe9, 0, 0, 0, 0]]);
    let call = c + 1 + push.len() + 1;
    relative(call, before);
    relative(call + 4 + 4 + len + 1, at + len);
    put(at, 0xe9u8);
    relative(at + 1, c);
}

/// The places in `text` that begin with `what` (None: any byte).
fn find(text: &[u8], what: &[Option<u8>]) -> Vec<usize> {
    let first = what[0].unwrap();
    (0..text.len().saturating_sub(what.len())).filter(|i| text[*i] == first && what.iter().zip(&text[*i..]).all(|(w, t)| w.is_none_or(|w| w == *t))).collect()
}
fn pattern(text: &str) -> Vec<Option<u8>> {
    text.split_whitespace().map(|b| u8::from_str_radix(b, 16).ok()).collect()
}

/// The stage is unloaded: nothing of it is there any more.
pub unsafe fn detach() {
    (COMMAND, GROUND, PLANE, CAMERA) = (0, 0, [0; 2], 0);
    let world = &mut crate::state().world;
    world.zoom = [0; 2];
    world.sky.clear();
    world.faces.clear();
    world.depth.clear();
    (world.building, world.models, world.built) = (vec![], vec![], true);
}

/// A stage DLL was loaded at `base`.
pub unsafe fn attach(base: usize) {
    let pe = base + get::<u32>(base + 0x3c) as usize;
    let section = pe + 24 + get::<u16>(pe + 20) as usize;
    let (at, len) = (base + get::<u32>(section + 12) as usize, get::<u32>(section + 8) as usize);
    let mut was = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(at as *const _, len, PAGE_EXECUTE_READWRITE, &mut was).is_err() {
        return;
    }
    let text = std::slice::from_raw_parts(at as *const u8, len).to_vec();
    let places = |p: &str| find(&text, &pattern(p)).into_iter().map(|i| at + i).collect::<Vec<_>>();
    // (eight numbers put into places, then 320 into three)
    let setter = places("66 c7 05 .. .. .. .. c0 fe 66 c7 05 .. .. .. .. 38 ff 66 c7 05 .. .. .. .. c8 00 66 c7 05 .. .. .. .. c0 fd 66 c7 05 .. .. .. .. 40 02");
    // The sky's grid is 32 tiles across; the PC version leaves out eight at both sides, and those off its 640 dots.
    let sky = [
        ("66 8b 50 1c 89 5c 24 24 c7 44 24 14 00 00 00 00 c7 44 24 18 00 00 00 00 83 ea 07", &[(26, 0xff)][..]),
        ("66 8b 50 1c 0f bf c1 83 ea 07 3b d0", &[(9, 0xff)]),
        ("83 c7 40 a1 .. .. .. .. 33 c9 66 ff 44 24 12 83 c6 40", &[(2, 0), (17, 0)]),
        ("66 83 fa c0 89 6c 24 14 7c 28 66 83 fb e0 7c 22 0f bf 05 .. .. .. .. 0f bf ea 83 c0 40 3b c5 7c 11", &[(8, 0x90), (9, 0x90), (31, 0x90), (32, 0x90)]),
        ("66 8b 47 1c 66 bd 08 00", &[(6, 0)]),
        ("25 ff ff 00 00 83 e8 08 83 f8 08 0f 8e", &[(7, 0)]),
        ("66 8b 47 1c 8b cd 83 e8 08 81 e1 ff ff 00 00 3b c1", &[(8, 0)]),
    ].map(|(p, new)| (places(p), new));
    let calls = places("83 .. 0f 8b 04 .. 85 c0 74 .. 56 ff d0 83 c4 04");
    let vertices = places("53 56 57 8b 74 24 10 8b 7c 24 14 8b 5c 24 18 df 06 df 46 02 df 46 04 d9 ca d9 5b 30");
    let ground = places("6a 02 8d 4c 24 10 57 50 51 ff 15");
    let projection = places("56 57 0f bf 0d .. .. .. .. 8b 74 24 0c 0f bf 3d");
    let writers = [
        (6, places("53 56 8b 5c 24 14 57 8b 7c 24 10 55 8b 03 66 0b 07 8d 77 12 66 89 01")),
        (5, places("53 56 57 8b f1 55 8b fa 8b 4c 24 14 66 8b 01 8d 59 12 66 89 06")),
        (6, places("53 56 8b 5c 24 0c 57 8b 74 24 18 55 8d 7b 12 8b 06 66 0b 03 66 89 01")),
        (8, places("53 56 57 55 8b 7c 24 14 66 8b 07 8d 77 12 66 89 01 66 8b 5f 02 66 89 59 08")),
        (6, places("53 56 8b 5c 24 14 57 8b 7c 24 10 55 8b 2b 8b 44 24 20 66 0b 2f 8d 77 12")),
        (5, places("8b 44 24 04 53 56 57 66 8b 38 55 66 89 39 8d 70 12")),
    ];
    log(&format!("  {} command calls, {} vertex, {} projection, {:?} face routines, {} ground", calls.len(), vertices.len(), projection.len(), writers.each_ref().map(|w| w.1.len()), ground.len()));
    let camera = places("56 68 .. .. .. .. e8 .. .. .. .. 8b 74 24 0c 83 c4 04 66 8b 86 6e 01 00 00");
    // (its call that keeps the last one: push to; push from)
    CAMERA = camera.first().map(|a| a + 0x7e).filter(|a| get::<u8>(*a) == 0x68 && get::<u8>(a + 5) == 0x68).map_or(0, |a| get(a + 6));
    let painters = places("bb .. .. .. .. be .. .. .. .. 56 a1 .. .. .. .. 53 83 c6 28 50 83 c3 40");
    PLANE = if painters.len() == 2 && ground.len() == 2 { [get(painters[0] + 6), get(painters[0] + 12)] } else { [0; 2] };
    for (i, at) in ground.into_iter().enumerate() {
        // (its call through the exe's table, the arguments already there: mov [GROUND], 1 or 2; jmp to ours)
        let flag = (&raw mut GROUND as usize).to_le_bytes();
        let c = code(&[&[0xc6, 0x05], &flag, &[i as u8 + 1, 0xe9, 0, 0, 0, 0]]);
        relative(c + 8, crate::ground as *const () as usize);
        put(at + 9, [0xe8u8, 0, 0, 0, 0, 0x90]);
        relative(at + 10, c);
    }
    if calls.len() != 4 || vertices.is_empty() || projection.len() != 1 {
        return;
    }
    let world = &mut crate::state().world;
    if let (&[at], true) = (&setter[..], sky.iter().all(|s| s.0.len() == 1)) {
        world.limits = [at + 3, at + 80, at + 30, at + 39].map(|a| get(a));
        world.sky = sky.iter().flat_map(|(at, new)| new.iter().map(|(i, b)| (at[0] + i, get(at[0] + i), *b))).collect();
        // (its end: jmp to: pushad; call; popad; ret)
        let c = code(&[&[0x60, 0xe8, 0, 0, 0, 0, 0x61, 0xc3]]);
        relative(c + 2, limits as *const () as usize);
        put(at + 98, 0xe9u8);
        relative(at + 99, c);
    } else {
        log("  no wide view");
    }
    world.faces.clear();
    world.zoom = [get(projection[0] + 5), get(projection[0] + 16)];
    for call in calls {
        // mov [COMMAND], esi; push esi; call eax; add esp, 4; mov [COMMAND], 0; ret
        let now = (&raw mut COMMAND as usize).to_le_bytes();
        let c = code(&[&[0x89, 0x35], &now, &[0x56, 0xff, 0xd0, 0x83, 0xc4, 4, 0xc7, 0x05], &now, &[0, 0, 0, 0, 0xc3]]);
        let at = call + 10;
        put(at, [0xe8u8, 0, 0, 0, 0, 0x90]);
        relative(at + 1, c);
    }
    let sorter = places("81 ec 00 01 00 00 53 56 57 33 f6 66 8b 35 .. .. .. .. 85 f6 0f 84");
    if let [at] = sorter[..] {
        // (push the list: its first argument for the counting)
        if get::<u8>(at + 0x35) == 0x68 {
            world.sorted = [get(at + 0xe), get(at + 0x36)];
            watch(at, 6, &[], 0, sort as *const () as usize);
        }
    }
    log(&format!("  sorted list {:x?}", world.sorted));
    // push [esp+2Ch] three times: the routine's own three arguments
    watch(vertices[0], 7, &[0xff, 0x74, 0x24, 0x2c, 0xff, 0x74, 0x24, 0x2c, 0xff, 0x74, 0x24, 0x2c], 3, vertex as *const () as usize);
    for (len, places) in writers {
        for at in places {
            // push [esp+24h]; push edx; push ecx
            watch(at, len, &[0xff, 0x74, 0x24, 0x24, 0x52, 0x51], 3, face as *const () as usize);
        }
    }
}
