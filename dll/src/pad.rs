//! The controller (XInput), read by a thread of its own: the game asks 20 times a second, a quick press would be missed.
use crate::{episodes, get, log};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, PostMessageA, WM_SYSKEYDOWN};
use windows::core::{s, w};

const UP: u16 = 1;
const DOWN: u16 = 2;
const LEFT: u16 = 4;
const RIGHT: u16 = 8;
const START: u16 = 0x10;
const BACK: u16 = 0x20;
const L3: u16 = 0x40;
const R3: u16 = 0x80;
const LB: u16 = 0x100;
const RB: u16 = 0x200;
const A: u16 = 0x1000;
const B: u16 = 0x2000;
const X: u16 = 0x4000;
const Y: u16 = 0x8000;
// Not buttons of XInput's: the triggers.
const LT: u16 = 0x400;
const RT: u16 = 0x800;

/// What the buttons can do, and the Saturn button (as the game has them, 413d30) that does it.
pub const ACTIONS: [(&str, u32); 6] = [("Fire", 4), ("Look left", 0x800), ("Look right", 0x8000), ("View 1", 0x4000), ("View 2", 0x2000), ("View 3", 0x1000)];
pub type Layout = [u16; 6];
pub const SCHEMES: [(&str, Layout, &str); 2] = [
    ("Standard", [A | RT, LB, RB, X, Y, B], "A or RT fires, LB and RB look round, X, Y and B are the three views."),
    ("Two fire buttons", [A | B, LB, RB, X, Y, LT], "As in the older Deck version: A and B fire, X and Y are the first two views, LT the third."),
];
/// The game's title and own pages: the buttons as they are.
const DIRECT: [(u16, u32); 6] = [(A, 4), (B, 1), (X, 0x4000), (Y, 0x2000), (LB, 0x800), (RB, 0x8000)];
const SATURN_START: u32 = 8;

const NAMES: [(u16, &str); 10] = [(A, "A"), (B, "B"), (X, "X"), (Y, "Y"), (LB, "LB"), (RB, "RB"), (LT, "LT"), (RT, "RT"), (L3, "Left stick press"), (R3, "Right stick press")];
pub fn names(buttons: u16) -> String {
    let all: Vec<&str> = NAMES.iter().filter(|n| buttons & n.0 != 0).map(|n| n.1).collect();
    if all.is_empty() { "None".into() } else { all.join(", ") }
}
/// `button` now does `action`; what it did before gets the old buttons, if it has no other.
pub fn assign(l: &mut Layout, action: usize, button: u16) {
    let old = l[action] & !button;
    l[action] = button;
    for (i, b) in l.iter_mut().enumerate() {
        if i != action && *b & button != 0 {
            *b &= !button;
            if *b == 0 {
                *b = old;
            }
        }
    }
}

pub struct Pad {
    hwnd: isize,
    held: u16,
    /// Pressed since last asked.
    pressed: u16,
    /// Left x, y, right x, y.
    stick: [f32; 4],
    /// Buttons held since before our menu opened or closed: not seen until let go.
    block: u16,
    /// Select was pressed.
    open: bool,
    /// Our menu is open: nothing is for the game.
    menu: bool,
    pub layout: Layout,
    /// Part of the stick's way that counts as rest; the right stick looks round.
    pub dead: f32,
    pub look: bool,
    /// Direction in our menu, and when it counts again.
    jump: u16,
    repeat: Option<Instant>,
    pub test: Option<(u16, [f32; 4])>,
}
static PAD: Mutex<Pad> = Mutex::new(Pad { hwnd: 0, held: 0, pressed: 0, stick: [0.0; 4], block: 0, open: false, menu: false, layout: SCHEMES[0].1, dead: 0.3, look: true, jump: 0, repeat: None, test: None });

pub fn pad() -> std::sync::MutexGuard<'static, Pad> {
    PAD.lock().unwrap_or_else(|e| e.into_inner())
}

impl Pad {
    fn take(&mut self) -> u16 {
        std::mem::take(&mut self.pressed) & !self.block
    }
    /// Select was pressed.
    pub fn opens(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }
    pub fn set_menu(&mut self, open: bool) {
        (self.menu, self.open) = (open, false);
        (self.block, self.pressed, self.jump) = (self.held, 0, 0);
    }
    /// What the game gets, in the Saturn pad's buttons.
    pub fn for_game(&mut self, playing: bool) -> u32 {
        if self.menu {
            return 0;
        }
        let now = self.held & !self.block | self.take();
        let mut out = if now & START != 0 { SATURN_START } else { 0 };
        for (b, to) in [(LEFT, 0x40), (RIGHT, 0x80), (UP, 0x10), (DOWN, 0x20)] {
            out |= if now & b != 0 { to } else { 0 };
        }
        let [x, y, look, _] = self.stick;
        // (eight ways, each as wide as the others)
        let far = x.hypot(y);
        if far > self.dead {
            let part = |v: f32| v.abs() > far * 0.3827;
            out |= if part(x) { if x < 0.0 { 0x40 } else { 0x80 } } else { 0 } | if part(y) { if y > 0.0 { 0x10 } else { 0x20 } } else { 0 };
        }
        if !playing {
            return DIRECT.iter().filter(|d| now & d.0 != 0).fold(out, |o, d| o | d.1);
        }
        if self.look && look.abs() > 0.6 {
            out |= if look < 0.0 { 0x800 } else { 0x8000 };
        }
        ACTIONS.iter().zip(self.layout).filter(|(_, b)| now & b != 0).fold(out, |o, (a, _)| o | a.1)
    }
    /// For our menu, as scancodes (100h: extended): what was pressed, or a direction held for a while.
    pub fn for_menu(&mut self) -> Vec<u16> {
        const KEYS: [(u16, u16); 9] = [(UP, 0x148), (DOWN, 0x150), (LEFT, 0x14b), (RIGHT, 0x14d), (A, 0x1c), (B, 1), (BACK, 1), (LB, 0x149), (RB, 0x151)];
        let mut new = self.take() & !(UP | DOWN | LEFT | RIGHT);
        let [x, y, ..] = self.stick;
        let mut way = self.held & !self.block & (UP | DOWN | LEFT | RIGHT);
        if way == 0 && x.hypot(y) > 0.5 {
            way = if y.abs() > x.abs() { if y > 0.0 { UP } else { DOWN } } else if x > 0.0 { RIGHT } else { LEFT };
        }
        let now = Instant::now();
        if way != self.jump || way != 0 && self.repeat.is_some_and(|t| now > t) {
            self.repeat = Some(now + Duration::from_millis(if way != self.jump { 400 } else { 90 }));
            self.jump = way;
            new |= way;
        }
        KEYS.iter().filter(|k| new & k.0 != 0).map(|k| k.1).collect()
    }
    /// For assigning: the button just pressed. Some(0): never mind.
    pub fn asked_button(&mut self) -> Option<u16> {
        let pressed = self.take();
        if pressed & (START | BACK) != 0 { Some(0) } else { NAMES.iter().map(|n| n.0).find(|b| pressed & b != 0) }
    }
}

/// Start in play is F3, the pause, as with the game's own joystick code (414017); it closes the game's other pages as well.
unsafe fn pause(hwnd: isize) {
    // (the game's name for its open page is the key that opened it; 1: paused by itself)
    let key = match get::<u8>(0x435904) {
        0 if episodes::now().is_some() && [0x435ab4, 0x435958, 0x435964].iter().all(|f| get::<u32>(*f) == 0) => 0x72,
        0 => return,
        page @ 0x71..=0x77 => page,
        _ => 0x72,
    };
    let _ = PostMessageA(Some(HWND(hwnd as *mut _)), WM_SYSKEYDOWN, WPARAM(key as usize), LPARAM(0));
}

type GetState = unsafe extern "system" fn(u32, *mut [u8; 16]) -> u32;

pub fn start(hwnd: HWND) {
    if std::mem::replace(&mut pad().hwnd, hwnd.0 as isize) == 0 {
        std::thread::spawn(|| unsafe { run() });
    }
}

unsafe fn run() {
    let module = LoadLibraryW(w!("xinput1_4.dll")).or_else(|_| LoadLibraryW(w!("xinput9_1_0.dll")));
    let state: Option<GetState> = module.ok().and_then(|m| GetProcAddress(m, s!("XInputGetState"))).map(|f| std::mem::transmute(f));
    let mut slot = None;
    let mut look = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(4));
        let mut b = [0u8; 16];
        if let Some(f) = state {
            if slot.is_some_and(|i| f(i, &mut b) != 0) {
                slot = None;
                b = [0; 16];
            }
            // (empty places are slow to ask)
            if slot.is_none() && Instant::now() >= look {
                look = Instant::now() + Duration::from_secs(1);
                slot = (0..4).find(|i| f(*i, &mut b) == 0);
                if let Some(i) = slot {
                    log(&format!("pad {i}"));
                } else {
                    b = [0; 16];
                }
            }
        }
        let axis = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]) as f32 / 32767.0;
        let mut held = u16::from_le_bytes([b[4], b[5]]) & !(LT | RT);
        held |= if b[6] > 60 { LT } else { 0 } | if b[7] > 60 { RT } else { 0 };
        let mut stick = [axis(8), axis(10), axis(12), axis(14)];
        let mut p = pad();
        if GetForegroundWindow().0 as isize != p.hwnd {
            (held, stick) = (0, [0.0; 4]);
        }
        if let Some(t) = p.test {
            (held, stick) = t;
        }
        let new = held & !p.held;
        p.pressed |= new;
        p.open |= new & BACK != 0 && !p.menu;
        if new & START != 0 && !p.menu {
            pause(p.hwnd);
        }
        p.held = held;
        p.block &= held;
        p.stick = stick;
    }
}
