//! As much of DirectDraw 1 as the game uses: 16-bit (5-6-5) surfaces in memory, a flip that shows the picture.

use std::ffi::c_void;
use windows::Win32::Foundation::HWND;

type Ptr = *mut c_void;
const OK: i32 = 0;
const NOT_SUPPORTED: i32 = 0x80004001u32 as i32;
const NO_ATTACHED: i32 = 0x887600ffu32 as i32;

const CAPS_PRIMARY: u32 = 0x200;

#[repr(C)]
pub struct Surface {
    vt: *const c_void,
    refs: u32,
    caps: u32,
    pub w: u32,
    pub h: u32,
    pub pixels: &'static mut [u16],
    key: Option<u16>,
    /// The pixels with room on both sides: the game may draw a little outside its screen.
    #[allow(dead_code)]
    memory: Vec<u16>,
    back: *mut Surface,
}

#[repr(C)]
struct Object {
    vt: *const c_void,
    refs: u32,
}

static mut HWND_: HWND = HWND(std::ptr::null_mut());
static mut FULL: bool = false;
static mut MODE: (u32, u32) = (640, 480);
static mut BACK: *mut Surface = std::ptr::null_mut();

/// The surface the game draws its picture on.
pub fn back() -> Option<&'static mut Surface> {
    unsafe { BACK.as_mut() }
}

unsafe fn u32_at(p: Ptr, off: usize) -> u32 {
    ((p as usize + off) as *const u32).read_unaligned()
}
unsafe fn set(p: Ptr, off: usize, v: u32) {
    ((p as usize + off) as *mut u32).write_unaligned(v)
}

unsafe fn describe(d: Ptr, w: u32, h: u32, pixels: u32, caps: u32) {
    for i in (4..0x6c).step_by(4) {
        set(d, i, 0);
    }
    set(d, 4, 0x100f); // caps, height, width, pitch, pixel format
    set(d, 8, h);
    set(d, 0xc, w);
    set(d, 0x10, w * 2);
    set(d, 0x24, pixels);
    format(d, 0x48);
    set(d, 0x68, caps);
}

/// The pixel format at `at`: 16 bits, 5-6-5.
unsafe fn format(d: Ptr, at: usize) {
    for (i, v) in [32, 0x40, 0, 16, 0xf800, 0x7e0, 0x1f, 0].into_iter().enumerate() {
        set(d, at + i * 4, v);
    }
}

const ROOM: usize = 0x10000;

fn surface(w: u32, h: u32, caps: u32) -> *mut Surface {
    let size = (w * h) as usize;
    let mut memory = vec![0u16; size + 2 * ROOM];
    let pixels = unsafe { std::slice::from_raw_parts_mut(memory.as_mut_ptr().add(ROOM), size) };
    let vt = (&raw const SURFACE).cast();
    Box::into_raw(Box::new(Surface { vt, refs: 1, caps, w, h, pixels, key: None, memory, back: std::ptr::null_mut() }))
}

// Every method that is not listed: a stub that takes the right number of arguments (they clean the stack).
macro_rules! stubs {
    ($($name:ident($($a:ident),*);)*) => { $(unsafe extern "system" fn $name($($a: usize),*) -> i32 { $(let _ = $a;)* NOT_SUPPORTED })* };
}
stubs! { no1(a); no2(a, b); no3(a, b, c); no4(a, b, c, d); no5(a, b, c, d, e); no6(a, b, c, d, e, f); }
macro_rules! f { ($x:expr) => { $x as *const () }; }
#[repr(transparent)]
struct Table<const N: usize>([*const (); N]);
unsafe impl<const N: usize> Sync for Table<N> {}

unsafe extern "system" fn add_ref(o: *mut Object) -> u32 {
    (*o).refs += 1;
    (*o).refs
}
unsafe extern "system" fn release(o: *mut Object) -> u32 {
    (*o).refs -= 1;
    let left = (*o).refs;
    if left == 0 {
        drop(Box::from_raw(o));
    }
    left
}

// IDirectDraw

static DRAW: Table<23> = Table([
    f!(no3), f!(add_ref), f!(release), f!(no1), f!(create_clipper), f!(create_palette), f!(create_surface), f!(no3), f!(enum_modes), f!(no5),
    f!(ok1), f!(ok3), f!(no2), f!(no3), f!(no2), f!(no2), f!(no2), f!(no2), f!(no2), f!(ok1), f!(set_level), f!(set_mode), f!(ok3),
]);
unsafe extern "system" fn ok1(_: usize) -> i32 { OK }
unsafe extern "system" fn ok2(_: usize, _: usize) -> i32 { OK }
unsafe extern "system" fn ok3(_: usize, _: usize, _: usize) -> i32 { OK }

unsafe extern "system" fn create_clipper(_: Ptr, _: u32, out: *mut Ptr, _: Ptr) -> i32 {
    *out = Box::into_raw(Box::new(Object { vt: (&raw const CLIPPER).cast(), refs: 1 })).cast();
    OK
}
unsafe extern "system" fn create_palette(_: Ptr, _: u32, entries: Ptr, out: *mut Ptr, _: Ptr) -> i32 {
    let _ = entries;
    *out = Box::into_raw(Box::new(Object { vt: (&raw const PALETTE_VT).cast(), refs: 1 })).cast();
    OK
}
unsafe extern "system" fn create_surface(_: Ptr, desc: Ptr, out: *mut *mut Surface, _: Ptr) -> i32 {
    let (flags, caps) = (u32_at(desc, 4), u32_at(desc, 0x68));
    if caps & CAPS_PRIMARY != 0 {
        let s = surface(MODE.0, MODE.1, caps);
        if flags & 0x20 != 0 {
            (*s).back = surface(MODE.0, MODE.1, 4);
            BACK = (*s).back;
        }
        *out = s;
        return OK;
    }
    let (w, h) = (u32_at(desc, 0xc), u32_at(desc, 8));
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return 0x80070057u32 as i32;
    }
    *out = surface(w, h, caps);
    OK
}
type ModeFn = unsafe extern "system" fn(Ptr, Ptr) -> i32;
unsafe extern "system" fn enum_modes(_: Ptr, _: u32, _: Ptr, ctx: Ptr, f: ModeFn) -> i32 {
    let mut d = [0u32; 27];
    d[0] = 0x6c;
    // (640x480 only: the 3D is drawn at the screen's own size anyway)
    describe(d.as_mut_ptr().cast(), 640, 480, 0, 0);
    f(d.as_mut_ptr().cast(), ctx);
    OK
}
unsafe extern "system" fn set_level(_: Ptr, hwnd: HWND, flags: u32) -> i32 {
    HWND_ = hwnd;
    FULL = flags & 0x10 != 0;
    OK
}
unsafe extern "system" fn set_mode(_: Ptr, w: u32, h: u32, _: u32) -> i32 {
    MODE = (w, h);
    crate::cover(HWND_);
    OK
}

// IDirectDrawSurface

static SURFACE: Table<36> = Table([
    f!(no3), f!(add_ref), f!(surface_release), f!(ok2), f!(no2), f!(blt), f!(no4), f!(blt_fast), f!(ok3), f!(no3), f!(no4), f!(flip), f!(attached), f!(ok2),
    f!(no2), f!(no2), f!(no3), f!(no2), f!(ok2), f!(no3), f!(no2), f!(get_format), f!(get_desc), f!(no3), f!(ok1), f!(lock), f!(no2), f!(ok1), f!(ok2), f!(set_key),
    f!(no3), f!(ok2), f!(ok2), f!(no6), f!(no2), f!(no3),
]);

unsafe extern "system" fn surface_release(s: *mut Surface) -> u32 {
    (*s).refs -= 1;
    let left = (*s).refs;
    if left == 0 {
        if BACK == s {
            BACK = std::ptr::null_mut();
        }
        if !(*s).back.is_null() {
            surface_release((*s).back);
        }
        drop(Box::from_raw(s));
    }
    left
}
unsafe extern "system" fn attached(s: *mut Surface, _: Ptr, out: *mut *mut Surface) -> i32 {
    if (*s).back.is_null() {
        return NO_ATTACHED;
    }
    (*(*s).back).refs += 1;
    *out = (*s).back;
    OK
}
unsafe extern "system" fn get_desc(s: *mut Surface, d: Ptr) -> i32 {
    describe(d, (*s).w, (*s).h, 0, (*s).caps);
    OK
}
unsafe extern "system" fn lock(s: *mut Surface, _: Ptr, d: Ptr, _: u32, _: Ptr) -> i32 {
    describe(d, (*s).w, (*s).h, (*s).pixels.as_mut_ptr() as u32, (*s).caps);
    OK
}
unsafe extern "system" fn flip(s: *mut Surface, _: Ptr, _: u32) -> i32 {
    if let Some(b) = (*s).back.as_ref() {
        crate::state().show(HWND_, b);
    }
    OK
}
unsafe extern "system" fn blt(d: *mut Surface, to: *const [i32; 4], from: *mut Surface, part: *const [i32; 4], flags: u32, fx: Ptr) -> i32 {
    let d = &mut *d;
    let to = to.as_ref().copied().unwrap_or([0, 0, d.w as i32, d.h as i32]);
    if flags & 0x400 != 0 {
        let to = [to[0].max(0), to[1].max(0), to[2].min(d.w as i32), to[3].min(d.h as i32)];
        let mut colour = u32_at(fx, 0x50) as u16;
        // (the middle, or all of it: the game begins a frame)
        if std::ptr::eq(d, BACK) && to[0] <= 0 && to[2] >= d.w as i32 && to[1] <= 40 && to[3] >= d.h as i32 - 40 {
            colour = crate::state().begin(colour);
        }
        for y in to[1]..to[3] {
            let row = (y as u32 * d.w) as usize;
            if to[0] < to[2] {
                d.pixels[row + to[0] as usize..row + to[2] as usize].fill(colour);
            }
        }
        return OK;
    }
    let Some(s) = from.as_ref() else { return NOT_SUPPORTED };
    let key = if flags & 0x8000 != 0 { s.key } else { None };
    let part = part.as_ref().copied().unwrap_or([0, 0, s.w as i32, s.h as i32]);
    let (tw, th) = (to[2] - to[0], to[3] - to[1]);
    if tw <= 0 || th <= 0 {
        return OK;
    }
    for y in to[1].max(0)..to[3].min(d.h as i32) {
        let sy = part[1] + (y - to[1]) * (part[3] - part[1]) / th;
        if sy < 0 || sy >= s.h as i32 {
            continue;
        }
        for x in to[0].max(0)..to[2].min(d.w as i32) {
            let sx = part[0] + (x - to[0]) * (part[2] - part[0]) / tw;
            if sx >= 0 && sx < s.w as i32 {
                let p = s.pixels[(sy as u32 * s.w + sx as u32) as usize];
                if key != Some(p) {
                    d.pixels[(y as u32 * d.w + x as u32) as usize] = p;
                }
            }
        }
    }
    OK
}

unsafe extern "system" fn blt_fast(d: *mut Surface, x: u32, y: u32, from: *mut Surface, part: *const [i32; 4], flags: u32) -> i32 {
    let Some(s) = from.as_ref() else { return NOT_SUPPORTED };
    let p = part.as_ref().copied().unwrap_or([0, 0, s.w as i32, s.h as i32]);
    let to = [x as i32, y as i32, x as i32 + p[2] - p[0], y as i32 + p[3] - p[1]];
    blt(d, &to, from, &p, if flags & 1 != 0 { 0x8000 } else { 0 }, std::ptr::null_mut())
}
unsafe extern "system" fn get_format(_: *mut Surface, f: Ptr) -> i32 {
    format(f, 0);
    OK
}
unsafe extern "system" fn set_key(s: *mut Surface, flags: u32, key: Ptr) -> i32 {
    if flags & 8 != 0 {
        (*s).key = (!key.is_null()).then(|| u32_at(key, 0) as u16);
    }
    OK
}

// IDirectDrawPalette, IDirectDrawClipper

static PALETTE_VT: Table<7> = Table([f!(no3), f!(add_ref), f!(release), f!(no2), f!(no5), f!(no4), f!(no5)]);
static CLIPPER: Table<9> = Table([f!(no3), f!(add_ref), f!(release), f!(no4), f!(no2), f!(no3), f!(no2), f!(ok3), f!(ok3)]);

#[unsafe(no_mangle)]
unsafe extern "system" fn DirectDrawCreate(_: Ptr, out: *mut Ptr, _: Ptr) -> i32 {
    *out = Box::into_raw(Box::new(Object { vt: (&raw const DRAW).cast(), refs: 1 })).cast();
    OK
}
