//! `ddraw.dll` for Panzer Dragoon (Sega PC, 1996): the game's 16-bit screen, and what it draws done anew at the display's own size.
//! F10 or Select: our menu; F5 to F8, the game's own options, open it as well. Ctrl+F6: the original picture / the Modern Renderer.
#![allow(unsafe_op_in_unsafe_fn, static_mut_refs, non_snake_case, clippy::missing_safety_doc)]

mod between;
mod clock;
mod crt_menu;
mod dd;
mod episodes;
mod film;
mod gpu;
mod indeo;
mod indeo_tables;
mod menu;
mod music;
mod overlay;
mod pad;
mod picture;
mod pixel_font;
mod plane;
mod settings;
mod world;

use std::ffi::c_void;
use std::io::Write;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub fn log(text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("panzer.log") {
        let _ = writeln!(f, "{text}");
    }
}

pub unsafe fn get<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}
pub unsafe fn put<T>(at: usize, v: T) {
    unsafe { (at as *mut T).write_unaligned(v) }
}

/// What a test run does at a frame (`PANZER_TEST`, `,`-separated; s20: 20 frames into the stage, Enter is pressed until then):
/// `120:shot:a.bmp`, `310:key:28:20` (hexadecimal key, held 20 frames), `400:modern:0`, `420:set:name=1`, `500:dump:a.txt`, `600:quit`.
struct Step {
    frame: u32,
    in_stage: bool,
    what: String,
    arg: String,
    more: u32,
}

pub struct State {
    pub picture: picture::Picture,
    pub world: world::World,
    gpu: Option<gpu::Gpu>,
    frame: gpu::Frame,
    set: settings::Settings,
    crt: crt_menu::Crt,
    /// This frame is drawn by the Modern Renderer.
    now: bool,
    /// The last step's picture and the way to it.
    step: between::Step,
    clock: clock::Clock,
    /// How often of late the game's water was found where the camera says it is (0 to 10); this time.
    fits: (i32, i32),
    real: Option<i32>,
    /// What the game drew on its screen by hand, with one more dot around it; empty: nothing.
    own: Vec<u16>,
    own_wide: u32,
    /// For test runs: names of a step's pictures at four parts of its way.
    parts: Option<String>,
    /// Our window over the game's.
    window: HWND,
    size: (u32, u32),
    /// The picture's width when it is 400 high.
    across: f32,
    /// The ripples' clock, in seconds.
    water: f32,
    last_shown: std::time::Instant,
    menu: overlay::Menu,
    cheats: menu::Cheats,
    /// The mouse in the menu, once it was moved.
    mouse: Option<(i32, i32)>,
    last: std::time::Instant,
    shown: u32,
    in_stage: u32,
    steps: Vec<Step>,
    testing: bool,
    /// This is the PANZERDG.EXE the functions taken over belong to.
    usable: bool,
}

static mut STATE: Option<State> = None;

pub fn state() -> &'static mut State {
    unsafe { STATE.as_mut().unwrap() }
}

/// The window over its whole monitor.
pub unsafe fn cover(hwnd: HWND) {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    let r = mi.rcMonitor;
    let _ = SetMenu(hwnd, None);
    let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
}

/// The game's picture in its 640x480 screen.
const TOP: u32 = 40;
const SIZE: (u32, u32) = (640, 400);
/// Stands on the screen where the game itself draws nothing.
pub const KEY: u16 = 0xf81f;
/// The stage or screen the game is in (`435924`), the program's own state (`435904`).
const STAGE: usize = 0x435924;

impl State {
    /// How far the game is to look to either side of the picture's middle (its own: 320).
    pub fn half(&self) -> i32 {
        if self.wide() && self.now { (self.across / 2.0).ceil() as i32 } else { 320 }
    }
    /// (the game's own surface below the horizon is not wider)
    fn wide(&self) -> bool {
        self.usable && self.set.wide != 0 && self.set.modern != 0 && self.set.plane != 0
    }

    /// The game clears its screen: a new frame. Returns the colour to clear with.
    pub fn begin(&mut self, colour: u16) -> u16 {
        if !self.now {
            return colour;
        }
        self.picture.start(colour);
        KEY
    }

    /// The game shows a frame.
    pub unsafe fn show(&mut self, hwnd: HWND, screen: &dd::Surface) {
        let shot = self.test_steps(hwnd);
        self.take_step(screen);
        self.clock.next_step(get::<u32>(0x43593c).clamp(1, 10) as f64 * 16.0);
        if let Some(name) = self.parts.take() {
            log(&format!("{name}: moves {}; {}", self.step.moves(), self.step.told));
            for i in 0..4 {
                self.present(hwnd, Some(format!("{name}{i}.bmp")), i as f64 / 3.0);
            }
        }
        let t = if self.smooth() && shot.is_none() { self.clock.part() } else { 1.0 };
        self.present(hwnd, shot, t);
        self.clock.tick();
        if GAME_WINDOW != hwnd {
            GAME_WINDOW = hwnd;
            GAME_PROC = SetWindowLongA(hwnd, GWL_WNDPROC, window_proc as *const () as i32);
            self.use_settings();
            pad::start(hwnd);
        }
        if std::mem::take(&mut COMPARE) {
            self.set.modern = (self.set.modern == 0) as i32;
            self.set.save();
        }
        self.our_menu(hwnd);
        if self.usable {
            episodes::cheats(self.cheats.invincible, self.cheats.fast, OLD_CHEATS);
            OLD_CHEATS = (self.cheats.invincible, self.cheats.fast);
            episodes::step();
            if self.shown % 8 == 0 {
                music::effects(self.set.effects);
            }
        }
        self.now = self.usable && self.set.modern != 0;
    }

    fn smooth(&self) -> bool {
        self.now && self.set.smooth != 0
    }

    /// The step's picture is complete.
    unsafe fn take_step(&mut self, screen: &dd::Surface) {
        if screen.h < TOP + SIZE.1 {
            return;
        }
        let from = (TOP * screen.w) as usize;
        let own = &screen.pixels[from..from + (SIZE.1 * screen.w) as usize];
        self.own.clear();
        self.own_wide = screen.w;
        if !self.now || own.iter().any(|p| *p != KEY) {
            // (the shader wants one more dot around a picture)
            let w = screen.w as usize;
            self.own.resize(w + 2, KEY);
            for row in own.chunks_exact(w) {
                self.own.push(row[0]);
                self.own.extend_from_slice(row);
                self.own.push(row[w - 1]);
            }
            self.own.resize(self.own.len() + w + 2, KEY);
        }
        // (shown again as it is: nothing moves)
        if !self.now || !std::mem::take(&mut self.picture.fresh) {
            self.step.stay();
            return;
        }
        let camera = self.world.camera();
        let new = between::Step { picture: std::mem::take(&mut self.picture), models: self.world.models.clone(), camera, ..Default::default() };
        let old = std::mem::replace(&mut self.step, new);
        self.step.picture.join();
        let real = camera.and_then(|c| self.step.picture.plane.fits(&c, &mut self.fits));
        if real != self.real {
            log(&format!("{}: ground {real:?} at {:.0?}", self.shown, camera.map(|c| c.at)));
        }
        self.real = real;
        if self.set.smooth != 0 {
            self.step.follow(&old);
        }
        // (its room is used again)
        self.picture = old.picture;
    }

    /// The game waits for its next step: the pictures in between.
    unsafe fn wait(&mut self) {
        if !self.smooth() || GAME_WINDOW.is_invalid() {
            return;
        }
        while self.clock.part() < 1.0 {
            self.present(GAME_WINDOW, None, self.clock.part());
            self.clock.tick();
        }
        // one step is due: its clock's ticks (1/60 s, nearly) since the last one, and what was left over (415770)
        put(0x42c624, get::<u32>(0x42c590).wrapping_sub(get::<u32>(0x43593c)));
        put(0x42c620, 0u16);
    }

    /// Hand the settings on to what works by itself.
    fn use_settings(&self) {
        let mut p = pad::pad();
        (p.layout, p.dead, p.look) = (self.set.layout(), self.set.dead_zone as f32 / 100.0, self.set.right != 0);
        music::set(self.set.music);
    }

    /// While our menu is open the game stays in here; only for another renderer it goes on for one frame.
    unsafe fn our_menu(&mut self, hwnd: HWND) {
        static mut DIFFICULTY: u32 = 1;
        if !self.menu.open {
            let select = pad::pad().opens();
            let asked = std::mem::replace(&mut OPEN_AT, usize::MAX);
            if !(std::mem::take(&mut MENU_KEYS).contains(&0x44) || select || asked != usize::MAX) {
                return;
            }
            DIFFICULTY = if self.usable { get::<u32>(episodes::DIFFICULTY).min(2) } else { 1 };
            self.menu = menu::build(&self.set, &mut self.crt, self.cheats, DIFFICULTY, None);
            self.menu.show_tab(if asked == usize::MAX { menu::GAME } else { asked });
            (self.mouse, MOUSE) = (None, vec![]);
            MENU_OPEN = true;
            pad::pad().set_menu(true);
        }
        let (mut quit, mut ask, mut act) = (false, None, None);
        while self.menu.open && !quit {
            quit = messages();
            let mut codes = std::mem::take(&mut MENU_KEYS);
            let mouse = std::mem::take(&mut MOUSE);
            let mut again = false;
            if let Some(i) = ask {
                // (the next button is for this action)
                let button = pad::pad().asked_button();
                if let Some(b) = button.filter(|b| *b != 0) {
                    let mut l = self.set.layout();
                    pad::assign(&mut l, i, b);
                    self.set.set_layout(l);
                    self.set.save();
                }
                if button.is_some() || codes.contains(&1) || mouse.iter().any(|m| m.1 != 0) {
                    (ask, again) = (None, true);
                }
                codes.clear();
            } else {
                for (at, button) in mouse {
                    self.mouse = Some(at);
                    match button {
                        0 => self.menu.point(self.size, at),
                        b => self.menu.click(self.size, at, b == 2),
                    }
                }
                codes.extend(pad::pad().for_menu());
            }
            for c in codes {
                if c & 0x100 != 0 {
                    self.menu.key(0xe0);
                }
                self.menu.key(c as u8);
            }
            let chosen = menu::apply(&mut self.menu, &mut self.set, &mut self.crt, &mut self.cheats, &mut *(&raw mut DIFFICULTY));
            if let Some(told) = self.crt.live.status.lock().unwrap().take() {
                self.menu.status = told;
            }
            act = chosen.act;
            if chosen.ask.is_some() {
                (ask, again) = (chosen.ask, true);
                pad::pad().set_menu(true);
            }
            self.use_settings();
            music::effects(if self.usable { self.set.effects } else { 100 });
            if (again || chosen.again) && self.menu.open {
                let (tab, row, status) = (self.menu.tab, self.menu.row, std::mem::take(&mut self.menu.status));
                self.menu = menu::build(&self.set, &mut self.crt, self.cheats, DIFFICULTY, ask);
                (self.menu.tab, self.menu.row, self.menu.status) = (tab, row, status);
            }
            if self.menu.open && self.now != (self.usable && self.set.modern != 0) {
                return;
            }
            let shot = self.test_steps(hwnd);
            self.present(hwnd, shot, 1.0);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        self.menu.open = false;
        self.crt.closed();
        // (what closed it is not for the game: keys until they are let go, a second at most; the pad sees to it itself)
        let from = std::time::Instant::now();
        while !quit && from.elapsed().as_millis() < 1000 && [VK_ESCAPE, VK_RETURN, VK_F10, VK_LBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0) {
            quit = messages();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        pad::pad().set_menu(false);
        MENU_OPEN = false;
        MENU_KEYS.clear();
        self.last = std::time::Instant::now();
        match act.filter(|_| self.usable) {
            Some(menu::Act::Go(to)) => {
                // (out of the game's pause, or it would wait there)
                if get::<u8>(0x435904) != 0 {
                    put(0x435904, 0u8);
                    std::mem::transmute::<usize, unsafe extern "C" fn(u32)>(0x416df0)(0);
                }
                episodes::go(to);
            }
            Some(menu::Act::Keys) => {
                CallWindowProcA(std::mem::transmute::<i32, WNDPROC>(GAME_PROC), hwnd, WM_KEYDOWN, WPARAM(VK_F6.0 as usize), LPARAM(1));
            }
            Some(menu::Act::Quit) => drop(PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))),
            None => {}
        }
    }

    /// While a film plays the game shows no frames: its pictures are drawn as they come.
    unsafe fn film(&mut self) {
        let Some((new, frame)) = film::step() else { return };
        let hwnd = HWND(WINDOW as *mut _);
        if !new || hwnd.is_invalid() {
            return;
        }
        let mut shot = None;
        if self.testing {
            self.steps.retain(|s| {
                let now = shot.is_none() && s.what == "film" && s.frame as usize <= frame.number;
                if now {
                    shot = Some(s.arg.clone());
                }
                !now
            });
        }
        self.draw(hwnd, shot, 1.0, Some(frame));
    }

    /// Draw and show the step's picture as the settings say, `t` of the way to it from the last one's.
    unsafe fn present(&mut self, hwnd: HWND, shot: Option<String>, t: f64) {
        self.draw(hwnd, shot, t, None);
    }
    unsafe fn draw(&mut self, hwnd: HWND, shot: Option<String>, t: f64, film: Option<film::Frame>) {
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let window = (r.right.max(0) as u32, r.bottom.max(0) as u32);
        if window.0 < 8 || window.1 < 8 || (self.own_wide == 0 && film.is_none()) {
            return;
        }
        if self.window.is_invalid() || !IsWindow(Some(self.window)).as_bool() {
            self.gpu = None;
            self.window = CreateWindowExW(WS_EX_NOPARENTNOTIFY, w!("STATIC"), w!(""), WS_CHILD | WS_DISABLED, 0, 0, r.right, r.bottom, Some(hwnd), None, None, None).unwrap_or_default();
        }
        if self.gpu.is_none() {
            match gpu::Gpu::new(self.window, window, self.crt.live.clone()) {
                Ok(g) => self.gpu = Some(g),
                Err(e) => return log(&format!("Direct3D 11: {e}")),
            }
            log(&format!("picture {}x{}", window.0, window.1));
        }
        let (sw, sh) = (window.0 as f32, window.1 as f32);
        self.across = if self.wide() && self.now && film.is_none() { (SIZE.1 as f32 * sw / sh).clamp(SIZE.0 as f32, 1600.0) } else { SIZE.0 as f32 };
        let shape = self.across / SIZE.1 as f32;
        let (pw, ph) = if sw / sh > shape { ((sh * shape).round(), sh) } else { (sw, (sw / shape).round()) };
        let part = [((sw - pw) / 2.0).round(), ((sh - ph) / 2.0).round(), pw, ph];
        // (for a CRT filter: the picture alone, at the size of its lines)
        let small = self.gpu.as_mut().unwrap().crt.input_size((pw as u32, ph as u32));
        let (size, drawn) = small.map_or((window, part), |s| (s, [0.0, 0.0, s.0 as f32, s.1 as f32]));
        if let Some(key) = self.crt.hold_key() {
            let held = GetForegroundWindow() == hwnd && GetAsyncKeyState(MapVirtualKeyW(key, MAPVK_VSC_TO_VK_EX) as i32) < 0;
            self.crt.live.hold.store(held, std::sync::atomic::Ordering::Relaxed);
        }
        let t = if self.smooth() && self.step.moves() { t.clamp(0.0, 1.0) } else { 1.0 };
        let f = &mut self.frame;
        f.wide = self.across / SIZE.0 as f32;
        // (Episode 1 flies over water)
        let ripples = if self.set.ripples != 0 && get::<u32>(STAGE) == 0x8d { 1.0 } else { 0.0 };
        if !self.menu.open {
            self.water += self.last_shown.elapsed().as_secs_f32().min(0.1);
        }
        self.last_shown = std::time::Instant::now();
        let plane = self.now && self.set.plane != 0;
        let mut head = [0.0; gpu::HEAD];
        head[..6].copy_from_slice(&[drawn[0] + drawn[2] * (0.5 - 0.5 / f.wide), drawn[1], drawn[3] / SIZE.1 as f32, (self.set.mesh != 0) as i32 as f32, ripples, self.water]);
        let camera = self.step.camera(t).filter(|_| film.is_none());
        let surface = camera.filter(|_| plane).zip(self.real).map(|(c, fine)| plane::Plane::surface(&c, fine == 4));
        if let Some(s) = &surface {
            head[8..20].copy_from_slice(s);
        }
        f.start(head);
        let mut over = gpu::SHARP;
        if let Some(film) = &film {
            let at = f.deep(film.pixels);
            f.flat([1.0, 1.0], [0.0, 0.0, film.wide as f32, film.high as f32], [at, film.wide, film.high, gpu::DEEP]);
        } else if self.now {
            self.step.picture.draw(f, &self.set, plane, surface.is_some(), &self.step.gone, &camera.unwrap_or(between::Camera::NONE), t);
            over |= gpu::KEYED;
        }
        if !self.own.is_empty() && film.is_none() {
            let at = f.picture(&self.own);
            f.flat([1.0, 1.0], [0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32], [at, self.own_wide, SIZE.1, over]);
        }
        while f.data.len() % 4 != 0 {
            f.data.push(0);
        }
        self.size = window;
        let over_it = self.menu.open.then(|| overlay::paint(&self.menu, window.0, window.1));
        let hand = self.menu.open.then(overlay::pointer);
        let look = gpu::Look { window, size, part: drawn, filtered: small.map(|_| part.map(|v| v as u32)), samples: self.set.samples.clamp(1, 8) as u32, menu: over_it.as_ref().map(|(c, scale)| (c.w as u32, c.h as u32, &c.px[..], *scale)), plane: plane.then_some(&self.step.picture.plane.pixels[..]), pointer: self.mouse.zip(hand.as_ref()).map(|(at, c)| (at, c.w as u32, c.h as u32, &c.px[..], overlay::ui_scale(window.1))), label: None };
        if let Err(e) = self.gpu.as_mut().unwrap().show(&self.frame, &look, shot.as_deref()) {
            log(&format!("show: {e}"));
            self.gpu = None;
        }
        if !IsWindowVisible(self.window).as_bool() {
            let _ = SetWindowPos(self.window, Some(HWND_TOP), 0, 0, r.right, r.bottom, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    /// What a test run has to do at this frame; the picture it wants of it.
    unsafe fn test_steps(&mut self, hwnd: HWND) -> Option<String> {
        self.shown += 1;
        self.last = std::time::Instant::now();
        if !self.testing {
            return None;
        }
        let stage = get::<u32>(STAGE);
        if (0x8c..=0x94).contains(&stage) || self.in_stage > 0 {
            self.in_stage += 1;
        }
        TEST_KEYS[13] = self.in_stage == 0 && self.shown % 20 < 4;
        if self.shown % 60 == 0 {
            log(&format!("{}: stage {stage:x}, state {:x}, {} pieces, {:?} in 3D / other / unknown", self.shown, get::<u8>(0x435904), self.picture.pieces.len(), self.world.count));
            self.world.count = [0; 3];
            log(&format!("  {}; {}", self.clock.told(), self.step.told));
        }
        let mut shot = None;
        let (shown, stage) = (self.shown, self.in_stage);
        let due = |s: &Step| s.what != "film" && s.frame <= if s.in_stage { stage } else { shown } && (!s.in_stage || stage > 0);
        for s in self.steps.iter().filter(|s| due(s)) {
            match s.what.as_str() {
                "shot" => shot = Some(s.arg.clone()),
                "dump" => drop(std::fs::write(&s.arg, self.picture.tell())),
                "geo" => drop(std::fs::write(&s.arg, self.world.tell() + &self.picture.plane.tell())),
                "modern" => self.set.modern = s.more as i32,
                "set" => {
                    if let Some((k, v)) = s.arg.split_once('=') {
                        self.set.set(k, v.parse().unwrap_or(0));
                    }
                }
                "crt" => self.crt.test(&s.arg),
                "parts" => self.parts = Some(s.arg.clone()),
                "mem" => log(&format!("{} s{}: stage {:x} page {:x}{}; {}, {}", self.shown, self.in_stage, get::<u32>(STAGE), get::<u8>(0x435904), if s.more != 0 { format!(" {}", episodes::tell()) } else { String::new() }, music::about(), music::sounds())),
                // (buttons, held 3 frames)
                "pad" => pad::pad().test = Some((s.more as u16, [0.0; 4])),
                "stick" => pad::pad().test = Some((0, [s.more >> 24 & 255, s.more >> 16 & 255, s.more >> 8 & 255, s.more & 255].map(|v| v as u8 as i8 as f32 / 127.0))),
                "go" => episodes::go(if s.more > 8 { episodes::Go::Title } else { episodes::Go::Episode(s.more, 1) }),
                "cheat" => self.cheats = menu::Cheats { invincible: s.more & 1 != 0, fast: s.more & 2 != 0 },
                "menu" => MENU_KEYS.push(s.more as u16),
                // (a key as Windows sends it: its code, and its scancode above)
                "post" => {
                    let (key, l) = (s.more as usize & 255, ((s.more >> 8) << 16 | 1) as isize);
                    let _ = PostMessageW(Some(hwnd), if key == 0x79 { WM_SYSKEYDOWN } else { WM_KEYDOWN }, WPARAM(key), LPARAM(l));
                }
                "down" => TEST_KEYS[s.more as usize & 255] = true,
                "up" => TEST_KEYS[s.more as usize & 255] = false,
                _ => drop(PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))),
            }
        }
        self.steps.retain(|s| !due(s));
        shot
    }
}

static mut GAME_WINDOW: HWND = HWND(std::ptr::null_mut());
static mut GAME_PROC: i32 = 0;
static mut OLD_CHEATS: (bool, bool) = (false, false);
/// The tab of our menu the game's own key asked for.
static mut OPEN_AT: usize = usize::MAX;
static mut MENU_OPEN: bool = false;
/// Ctrl+F6 was pressed.
static mut COMPARE: bool = false;
static mut CTRL: bool = false;
/// Scancodes for our menu (100h: extended).
static mut MENU_KEYS: Vec<u16> = Vec::new();
/// The mouse for our menu: place in the window, 0 moved, 1 left, 2 right button pressed.
static mut MOUSE: Vec<((i32, i32), u8)> = Vec::new();

/// The window's messages while the game waits. True: the game is to end.
unsafe fn messages() -> bool {
    let mut m = MSG::default();
    while PeekMessageA(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
        if m.message == WM_QUIT {
            PostQuitMessage(m.wParam.0 as i32);
            return true;
        }
        DispatchMessageA(&m);
    }
    false
}

/// The window's messages, before the game's own: takes our keys out.
/// The game's window.
static mut WINDOW: usize = 0;
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    WINDOW = hwnd.0 as usize;
    if msg == WM_TIMER {
        state().film();
    }
    let key = VIRTUAL_KEY(w.0 as u16);
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    // (several test runs go on side by side, not only the one in front)
    if state().testing && [WM_ACTIVATE, WM_ACTIVATEAPP, WM_KILLFOCUS].contains(&msg) {
        return LRESULT(0);
    }
    if msg == WM_KILLFOCUS {
        CTRL = false;
    } else if down || msg == WM_KEYUP || msg == WM_SYSKEYUP {
        if key == VK_CONTROL {
            CTRL = down;
        }
        let first = l.0 & 1 << 30 == 0;
        if key == VK_F10 || MENU_OPEN && down && key != VK_F4 {
            let code = (l.0 >> 16 & 0xff) as u16 | (l.0 >> 24 & 1) as u16 * 0x100;
            // (held: only the arrows repeat)
            if down && (first || [0x148, 0x150, 0x14b, 0x14d].contains(&code)) {
                MENU_KEYS.push(code);
            }
            return LRESULT(0);
        }
        // The game's own options: our menu, unless its page is open already (its key closes it).
        let own = match key {
            _ if CTRL || !(0x74..=0x77).contains(&key.0) || (0x74..=0x77).contains(&get::<u8>(0x435904)) => None,
            VK_F7 => Some(menu::GRAPHICS),
            VK_F8 => Some(menu::AUDIO),
            _ => Some(menu::CONTROLS),
        };
        if let Some(tab) = own.filter(|_| state().usable) {
            if down && first {
                OPEN_AT = tab;
            }
            return LRESULT(0);
        }
        if CTRL && key == VK_F6 {
            COMPARE |= down && first;
            return LRESULT(0);
        }
    }
    if MENU_OPEN {
        match msg {
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                let at = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
                MOUSE.push((at, if msg == WM_LBUTTONDOWN { 1 } else if msg == WM_RBUTTONDOWN { 2 } else { 0 }));
                return LRESULT(0);
            }
            // (we draw our own)
            WM_SETCURSOR => {
                SetCursor(None);
                return LRESULT(1);
            }
            _ => {}
        }
    }
    CallWindowProcA(std::mem::transmute::<i32, WNDPROC>(GAME_PROC), hwnd, msg, w, l)
}

// The game's drawing functions taken over (stdcall, called by its stage DLLs through the table at 435900).

static mut OLD: [usize; 8] = [0; 8];
type F2 = unsafe extern "system" fn(usize, u32) -> u32;

unsafe extern "system" fn textured(quad: usize, tex: usize, flip: u32, kind: u32) -> u32 {
    let s = state();
    if !s.now {
        return std::mem::transmute::<usize, unsafe extern "system" fn(usize, usize, u32, u32) -> u32>(OLD[0])(quad, tex, flip, kind);
    }
    s.picture.textured(quad, tex, flip, kind);
    1
}
/// The same, for the tiles of the surface below the horizon.
pub unsafe extern "system" fn ground(quad: usize, tex: usize, flip: u32, kind: u32) -> u32 {
    let s = state();
    let r = textured(quad, tex, flip, kind);
    if s.now && world::PLANE[0] != 0 {
        let tile = s.picture.plane.tile(get(quad), world::PLANE[0], world::PLANE[1], if world::GROUND == 2 { -1.0 } else { 1.0 });
        s.picture.of_plane(tile);
    }
    world::GROUND = 0;
    r
}
/// A 5-5-5 colour as the picture's.
fn from_555(c: u32) -> [u8; 3] {
    [10, 5, 0].map(|at| (((c >> at) & 31) * 255 / 31) as u8)
}
fn from_565(c: u32) -> [u8; 3] {
    [((c >> 11 & 31) * 255 / 31) as u8, ((c >> 5 & 63) * 255 / 63) as u8, ((c & 31) * 255 / 31) as u8]
}
unsafe extern "system" fn polygon(quad: usize, colour: u32) -> u32 {
    let s = state();
    if !s.now {
        return std::mem::transmute::<usize, F2>(OLD[1])(quad, colour);
    }
    s.picture.polygon(quad, from_555(colour));
    1
}
unsafe extern "system" fn outline(quad: usize, colour: u32) -> u32 {
    let s = state();
    if !s.now {
        return std::mem::transmute::<usize, F2>(OLD[2])(quad, colour);
    }
    s.picture.outline(quad, from_555(colour));
    1
}
unsafe extern "system" fn polygon_2(quad: usize, colour: u32) -> u32 {
    let s = state();
    if !s.now {
        return std::mem::transmute::<usize, F2>(OLD[3])(quad, colour);
    }
    s.picture.polygon(quad, from_555(colour));
    1
}
unsafe extern "system" fn polygon_24(quad: usize, colour: u32) -> u32 {
    let s = state();
    if !s.now {
        return std::mem::transmute::<usize, F2>(OLD[4])(quad, colour);
    }
    s.picture.polygon(quad, [16, 8, 0].map(|at| (colour >> at) as u8));
    1
}
unsafe extern "system" fn clear(w: u32, h: u32, colour: u32) -> u32 {
    let s = state();
    if !s.now {
        return std::mem::transmute::<usize, unsafe extern "system" fn(u32, u32, u32) -> u32>(OLD[5])(w, h, colour);
    }
    let c = (colour & 0x7fe0) << 1 | colour & 31;
    s.picture.start(c as u16);
    // (the next frame begins with it, too)
    put(0x4ba254, c);
    put(0x4ba25c, c);
    1
}
unsafe extern "system" fn rectangle(rect: usize, colour: u32) -> u32 {
    let s = state();
    if !s.now {
        return std::mem::transmute::<usize, F2>(OLD[6])(rect, colour);
    }
    let [l, t, r, b] = get::<[i16; 4]>(rect).map(f32::from);
    s.picture.rectangle([l, t, r, b], from_555(colour), 0);
    1
}
/// 401c50: the whole picture so far darker or brighter; three levels, 16.16-like (0: as it is, -1000000h: black, F00000h: white).
unsafe extern "system" fn fade(levels: usize, more: u32) -> u32 {
    let s = state();
    if !s.now {
        return std::mem::transmute::<usize, F2>(OLD[7])(levels, more);
    }
    let fine = get::<[i32; 3]>(levels).map(|v| (v as f32 / 1048576.0 + 16.0).clamp(0.0, 31.0));
    let [a, b, c] = get::<[i32; 3]>(levels).map(|v| v.wrapping_add(0x1000000) >> 20);
    let mixed = get::<u16>(levels + 0x1e) != 0;
    let all = [0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32];
    let p = &mut s.picture;
    if a == b && b == c && [0, 16, 31].contains(&a) || a != b || b != c {
        let game = get::<u8>(0x435904) > 1;
        let (colour, mesh) = match (a == b, b == c) {
            (true, true) if a == 16 && game => ([0; 3], true),
            (true, true) if a == 16 => return 1,
            (true, true) => ([if a == 0 { 0 } else { 255 }; 3], false),
            (false, _) if game => if mixed { (from_565(0x1800), true) } else { (from_555(0x6000), false) },
            (false, _) => if mixed { (from_565(0xc000), true) } else { (from_555(0xc000), false) },
            (true, false) if game => (from_565(if mixed { 15 } else { 7 }), true),
            (true, false) => (from_565(if mixed { 15 } else { 31 }), true),
        };
        p.rectangle(all, colour, if mesh { gpu::MESH } else { 0 });
    } else {
        p.fade(fine);
    }
    1
}

/// 413d30: the keys held, as the Saturn pad's buttons (the same in every mode of the game's); the controller with them.
static mut OLD_KEYS: usize = 0;
unsafe extern "C" fn buttons() -> u32 {
    let keys = std::mem::transmute::<usize, unsafe extern "C" fn() -> u32>(OLD_KEYS)();
    let playing = get::<u8>(0x435904) == 0 && episodes::now().is_some();
    keys | pad::pad().for_game(playing)
}
/// FindWindowA in test runs: several may run at once.
unsafe extern "system" fn no_other(_: usize, _: usize) -> usize {
    0
}
/// 41577e, in the loop that waits for the next step: ours first.
unsafe extern "C" fn waiting() {
    state().wait();
}
/// joyGetNumDevs: none, the game's own joystick reading stays off.
unsafe extern "system" fn no_joysticks() -> u32 {
    0
}

/// `at` jumps to `to`; the result runs the old function (`len`: its whole first instructions).
unsafe fn take(at: usize, len: usize, to: usize) -> usize {
    let old = VirtualAlloc(None, 32, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
    std::ptr::copy_nonoverlapping(at as *const u8, old as *mut u8, len);
    let jump = |from: usize, to: usize| {
        put(from, 0xe9u8);
        put(from + 1, to.wrapping_sub(from + 5));
    };
    jump(old + len, at + len);
    jump(at, to);
    old
}

unsafe fn install() -> bool {
    let base = GetModuleHandleW(None).map_or(0, |m| m.0 as usize);
    // (its first whole instructions, and what they are)
    let expect: [(usize, &[u8], usize); 8] = [
        (0x406ce0, &[0x8a, 0x44, 0x24, 0x10, 0x83, 0xec, 0x7c], textured as *const () as usize),
        (0x406a70, &[0x53, 0xa1, 0x24, 0x62, 0x43, 0], polygon as *const () as usize),
        (0x406ad0, &[0x83, 0xec, 0x10, 0xa1, 0x24, 0x62, 0x43, 0], outline as *const () as usize),
        (0x406bd0, &[0x53, 0xa1, 0x24, 0x62, 0x43, 0], polygon_2 as *const () as usize),
        (0x406c40, &[0x8b, 0x44, 0x24, 0x08, 0x53], polygon_24 as *const () as usize),
        (0x407890, &[0x53, 0xa1, 0x24, 0x62, 0x43, 0], clear as *const () as usize),
        (0x4078f0, &[0xa1, 0x24, 0x62, 0x43, 0], rectangle as *const () as usize),
        (0x401c50, &[0x55, 0x33, 0xd2, 0x8b, 0xec], fade as *const () as usize),
    ];
    if base != 0x400000 || expect.iter().any(|(at, b, _)| std::slice::from_raw_parts(*at as *const u8, b.len()) != *b) {
        log("not the PANZERDG.EXE this is made for: its own picture only");
        return false;
    }
    let mut was = PAGE_PROTECTION_FLAGS(0);
    let _ = VirtualProtect(0x401000 as *const c_void, 0x23000, PAGE_EXECUTE_READWRITE, &mut was);
    for (i, (at, b, to)) in expect.into_iter().enumerate() {
        OLD[i] = take(at, b.len(), to);
    }
    true
}

/// The keys a test run holds down.
static mut TEST_KEYS: [bool; 256] = [false; 256];
unsafe extern "system" fn game_key(k: i32) -> i16 {
    let s = state();
    // (a film: no frames are shown; Enter now and then ends it)
    s.film();
    let film = if s.steps.iter().any(|s| s.what == "film") { 0 } else { s.last.elapsed().as_millis() };
    let down = if !s.testing { GetAsyncKeyState(k) < 0 } else if film > 9000 { k == 13 && film / 200 % 3 == 0 } else { TEST_KEYS[k as usize & 255] };
    if down { -0x7fff } else { 0 }
}

static mut ATTACHED: usize = 0;
/// LoadLibraryA, for the game: a stage, the title, or the DLL that plays films.
unsafe extern "system" fn load(name: *const u8) -> *mut c_void {
    let m = LoadLibraryA(windows::core::PCSTR(name)).map_or(std::ptr::null_mut(), |m| m.0);
    let text = std::ffi::CStr::from_ptr(name.cast()).to_string_lossy().to_uppercase();
    log(&format!("{}: {text} at {:x}", state().shown, m as usize));
    if !m.is_null() {
        if text.ends_with("PANZ_AVI.DLL") {
            film::attach(m as usize);
        } else {
            world::attach(m as usize);
        }
        ATTACHED = m as usize;
    }
    m
}

/// FreeLibrary, for the game.
unsafe extern "system" fn unload(m: HMODULE) -> i32 {
    if ATTACHED == m.0 as usize {
        world::detach();
        state().fits = (0, 0);
    }
    FreeLibrary(m).is_ok() as i32
}

/// A crash leaves its place in the log.
unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
    let (r, c) = (&*(*info).ExceptionRecord, &*(*info).ContextRecord);
    let mut calls = String::new();
    for i in 0..400usize {
        let v = get::<usize>(c.Esp as usize + i * 4);
        if (0x401000..0x424000).contains(&v) || (0x10001000..0x10060000).contains(&v) {
            calls += &format!(" {v:x}");
        }
        if calls.len() > 300 {
            break;
        }
    }
    log(&format!(
        "crash {:x} at {:x} (our DLL at {:x}), address {:x}; eax {:x} ebx {:x} ecx {:x} edx {:x} esi {:x} edi {:x}; stack{calls}",
        r.ExceptionCode.0, r.ExceptionAddress as usize, SELF, r.ExceptionInformation[1], c.Eax, c.Ebx, c.Ecx, c.Edx, c.Esi, c.Edi
    ));
    0
}
static mut SELF: usize = 0;

unsafe fn start() {
    SetUnhandledExceptionFilter(Some(crashed));
    let _ = std::fs::remove_file("panzer.log");
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let mut steps = Vec::new();
    for s in std::env::var("PANZER_TEST").unwrap_or_default().split(',') {
        let p: Vec<&str> = s.split(':').collect();
        if p.len() < 2 {
            continue;
        }
        let in_stage = p[0].starts_with('s');
        let frame = p[0].trim_start_matches('s').parse().unwrap_or(0);
        let arg = p.get(2).unwrap_or(&"").to_string();
        let more = u32::from_str_radix(&arg, 16).unwrap_or(0);
        if p[1] == "pad" || p[1] == "stick" {
            steps.push(Step { frame: frame + 3, in_stage, what: "pad".into(), arg: "0".into(), more: 0 });
        }
        if p[1] == "key" {
            let held: u32 = p.get(3).and_then(|n| n.parse().ok()).unwrap_or(3);
            steps.push(Step { frame, in_stage, what: "down".into(), arg: arg.clone(), more });
            steps.push(Step { frame: frame + held, in_stage, what: "up".into(), arg, more });
        } else {
            steps.push(Step { frame, in_stage, what: p[1].into(), arg, more });
        }
    }
    STATE = Some(State {
        picture: Default::default(),
        world: Default::default(),
        gpu: None,
        frame: Default::default(),
        set: settings::Settings::load(),
        crt: crt_menu::Crt::load(),
        now: false,
        step: Default::default(),
        clock: clock::Clock::new(),
        fits: (0, 0),
        real: None,
        own: vec![],
        own_wide: 0,
        parts: None,
        window: HWND::default(),
        size: (0, 0),
        across: 640.0,
        water: 0.0,
        last_shown: std::time::Instant::now(),
        menu: overlay::Menu::new(vec![]),
        cheats: Default::default(),
        mouse: None,
        last: std::time::Instant::now(),
        shown: 0,
        in_stage: 0,
        testing: !steps.is_empty(),
        steps,
        usable: false,
    });
    let ok = install();
    state().usable = ok;
    if ok {
        let mut was = PAGE_PROTECTION_FLAGS(0);
        let _ = VirtualProtect(0x50f000 as *const c_void, 0x1000, PAGE_READWRITE, &mut was);
        put(0x50f478, game_key as *const () as usize); // GetAsyncKeyState
        put(0x50f2f4, load as *const () as usize); // LoadLibraryA
        put(0x50f2e8, unload as *const () as usize); // FreeLibrary
        if std::env::var("PANZER_TEST").is_ok() {
            put(0x50f3d8, no_other as *const () as usize); // FindWindowA
        }
        put(0x50f4ac, no_joysticks as *const () as usize); // joyGetNumDevs
        if std::slice::from_raw_parts(0x413d30 as *const u8, 5) == [0x53, 0x56, 0x57, 0x33, 0xf6] {
            OLD_KEYS = take(0x413d30, 5, buttons as *const () as usize);
        }
        // call 423eb0: pushad; call waiting; popad; jmp 423eb0
        if get::<u8>(0x41577e) == 0xe8 && get::<usize>(0x41577f).wrapping_add(0x415783) == 0x423eb0 {
            let c = VirtualAlloc(None, 32, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
            put(c, [0x60u8, 0xe8, 0, 0, 0, 0, 0x61, 0xe9]);
            put(c + 2, (waiting as *const () as usize).wrapping_sub(c + 6));
            put(c + 8, 0x423eb0usize.wrapping_sub(c + 12));
            put(0x41577f, c.wrapping_sub(0x415783));
        }
        music::install();
    }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DllMain(me: HINSTANCE, why: u32, _: *mut c_void) -> i32 {
    if why == 1 {
        SELF = me.0 as usize;
        start();
    }
    1
}
