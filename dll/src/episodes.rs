//! Starting an episode from our menu, as the game's own hidden episode select does: a stage's main function gives 4 back,
//! and the game goes to the stage in its state (`435924`; 415c17). 1: to the title.

use crate::{STAGE, get, log, put};

/// The running stage's functions the program calls: each frame; before it goes (it writes its state back in there).
const MAIN: usize = 0x435780;
const END: usize = 0x435764;
const FIRST: u32 = 0x8c;
const TITLE: u32 = 0x9b;
/// Its introduction ("EPISODE 1") runs, no stage yet.
const COMING: usize = 0x42c47c;

/// Seen by the stages: no harm done to the dragon; the game a half faster (the hidden "Wizard Mode").
pub const INVINCIBLE: usize = 0x435968;
const FAST: usize = 0x435a08;
/// 1/60 s a step.
const TICKS: usize = 0x43593c;
/// 0 easy, 1 normal, 2 hard.
pub const DIFFICULTY: usize = 0x435930;
const CREDITS: usize = 0x43592c;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go {
    Title,
    /// Episode, difficulty.
    Episode(u32, u32),
}
static mut ASKED: Option<Go> = None;
static mut OLD_END: usize = 0;

/// The episode that is played.
pub fn now() -> Option<u32> {
    let s = unsafe { get::<u32>(STAGE) };
    (FIRST..FIRST + 8).contains(&s).then(|| s - FIRST)
}
pub fn at_title() -> bool {
    unsafe { get::<u32>(STAGE) == TITLE }
}
/// A replay or one of the title's demonstrations: their switches are not the player's.
fn shown_only() -> bool {
    unsafe { get::<u32>(0x435b08) != 0 || get::<u32>(0x435ab4) != 0 }
}

pub fn go(to: Go) {
    unsafe { ASKED = Some(to) };
}

unsafe extern "C" fn leave() -> u32 {
    if matches!(ASKED, Some(Go::Title)) {
        ASKED = None;
        return 1;
    }
    4
}
unsafe extern "C" fn end() {
    if OLD_END != 0 {
        std::mem::transmute::<usize, unsafe extern "C" fn()>(OLD_END)();
    }
    if let Some(Go::Episode(n, difficulty)) = ASKED.take() {
        // As the title leaves it for a new game, and the credits by difficulty (4173ec).
        for (at, v) in [(0x435934, u32::MAX), (0x435938, 1), (0x435948, 1), (0x435954, 1)] {
            put(at, v);
        }
        for at in [0x435940, 0x435944, 0x43594c, 0x435950, 0x435958, 0x43595c, 0x435960, 0x435964, 0x435974, 0x435978, 0x43597c, 0x43591c, 0x435920, 0x435980, 0x435984, 0x435988, 0x435b08] {
            put(at, 0u32);
        }
        put(DIFFICULTY, difficulty);
        put(CREDITS, [5u32, 3, 0][difficulty.min(2) as usize]);
        put(STAGE, FIRST + n);
        // (Episode 0 sets 2 itself as it starts, R0 1000e466; it has no replay)
        put(TICKS, if n == 0 || get::<u32>(FAST) != 0 { 2u32 } else { 3 });
        if n == 0 {
            put(0x435b04, 0u32);
        }
        log(&format!("episode {n}, difficulty {difficulty}"));
    }
}

/// Every frame shown.
pub unsafe fn step() {
    if ASKED.is_none() || get::<u32>(COMING) != 0 || get::<u32>(0x42c4a0) != 0x20 || get::<usize>(MAIN) == leave as *const () as usize {
        return;
    }
    OLD_END = get(END);
    put(END, end as *const () as usize);
    put(MAIN, leave as *const () as usize);
}

/// The cheats, as long as they are on (`old`: as they were a moment ago).
pub unsafe fn cheats(invincible: bool, fast: bool, old: (bool, bool)) {
    if shown_only() || now().is_none() {
        return;
    }
    if invincible || old.0 {
        put(INVINCIBLE, invincible as u32);
    }
    if fast || old.1 {
        put(FAST, fast as u32);
        put(TICKS, if fast || now() == Some(0) { 2u32 } else { 3 });
    }
}

/// For test runs: the state the stages hand on.
pub fn tell() -> String {
    (0..28).map(|i| 0x43591c + i * 4).map(|at| format!("{at:x} {:x}", unsafe { get::<u32>(at) })).collect::<Vec<_>>().join(", ")
}
