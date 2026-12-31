//! The CD music and the volumes. The game plays tracks through MCI (4147b0 on); here the CD is the folder `Music`
//! (`Track02.flac` on), played through waveOut. The sounds are DirectSound buffers (42b2f0, how many: 42b2f4).

use crate::{get, log, put};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageA;

const RATE: u64 = 44100;
/// Frames in a buffer, buffers waiting: a quarter of a second.
const FRAMES: usize = 2205;
const BUFFERS: usize = 5;
/// The game's flags of its music: 1 repeat, 4 the next track starts once it is told that this one was stopped.
const FLAGS: usize = 0x435bac;

/// Percent.
static VOLUME: AtomicU32 = AtomicU32::new(100);
static PLAYING: AtomicBool = AtomicBool::new(false);
/// Track, and the frame in it that is heard.
static TRACK: AtomicU32 = AtomicU32::new(0);
static AT: AtomicU32 = AtomicU32::new(0);
/// The window to be told of a track's end.
static TELL: AtomicIsize = AtomicIsize::new(0);
static PLAYER: Mutex<Option<Sender<Option<Song>>>> = Mutex::new(None);

struct Song {
    track: u32,
    from: u64,
}

/// None: silence.
fn order(song: Option<Song>) {
    PLAYING.store(song.is_some(), Relaxed);
    if let Some(s) = &song {
        TRACK.store(s.track, Relaxed);
        AT.store(s.from as u32, Relaxed);
    }
    let mut player = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    let to = player.get_or_insert_with(|| {
        let (to, orders) = channel();
        std::thread::spawn(move || play(orders));
        to
    });
    let _ = to.send(song);
}

/// MM_MCINOTIFY; 1: ended, 4: stopped.
fn tell(why: usize) {
    unsafe {
        let _ = PostMessageA(Some(HWND(TELL.load(Relaxed) as *mut _)), 0x3b9, WPARAM(why), LPARAM(1));
    }
}
pub fn about() -> String {
    format!("track {} at {:.1} s{}", TRACK.load(Relaxed), AT.load(Relaxed) as f32 / RATE as f32, if PLAYING.load(Relaxed) { "" } else { " (stopped)" })
}

/// mciSendCommandA. Times are track, minute, second, frame (1/75 s), a byte each.
unsafe extern "system" fn command(_device: u32, what: u32, flags: u32, more: usize) -> u32 {
    match what {
        // MCI_OPEN: the device's number
        0x803 => put(more + 4, 1u32),
        // MCI_PLAY from (4): always one track
        0x806 if flags & 4 != 0 => {
            let [track, m, s, f] = get::<[u8; 4]>(more + 4).map(u64::from);
            if flags & 1 != 0 {
                TELL.store(get::<isize>(more), Relaxed);
            }
            log(&format!("music: track {track}"));
            order(Some(Song { track: track as u32, from: ((m * 60 + s) * 75 + f) * RATE / 75 }));
        }
        // MCI_CLOSE, MCI_STOP, MCI_PAUSE
        0x804 | 0x808 | 0x809 => {
            order(None);
            if get::<u32>(FLAGS) & 4 != 0 {
                tell(4);
            }
        }
        // MCI_STATUS: 1 length (nothing hangs on it), 2 where a track begins or it is, 3 how many tracks,
        // 4 whether it plays, 8 which track
        0x814 => {
            let t = AT.load(Relaxed) as u64 * 75 / RATE;
            put(more + 4, match get::<u32>(more + 8) {
                2 if flags & 0x10 != 0 => get::<u32>(more + 12),
                2 => u32::from_le_bytes([TRACK.load(Relaxed) as u8, (t / 4500) as u8, (t / 75 % 60) as u8, (t % 75) as u8]),
                3 => 16,
                // (the current track)
                8 => TRACK.load(Relaxed),
                4 => 525 + PLAYING.load(Relaxed) as u32,
                _ => 0,
            });
        }
        _ => {}
    }
    0
}

/// In place of the game's own mciSendCommandA, if the music is there.
pub unsafe fn install() {
    if std::path::Path::new("Music/Track02.flac").exists() {
        put(0x50f4a0, command as *const () as usize);
    } else {
        log("music: no Music/Track02.flac, left to the game");
    }
}

/// The volume from our menu, in percent.
pub fn set(v: i32) {
    VOLUME.store(v.clamp(0, 100) as u32, Relaxed);
}

/// The sounds' volume, in percent (each stage loads its own: set again and again).
pub unsafe fn effects(v: i32) {
    let (list, n) = (get::<usize>(0x42b2f0), get::<usize>(0x42b2f4));
    if list == 0 || n > 1000 {
        return;
    }
    let level = if v <= 0 { -10000 } else { (2000.0 * (v as f32 / 100.0).log10()) as i32 };
    for i in 0..n {
        let buffer = get::<usize>(list + i * 4);
        if buffer != 0 {
            // IDirectSoundBuffer::SetVolume
            std::mem::transmute::<usize, unsafe extern "system" fn(usize, i32) -> i32>(get(get::<usize>(buffer) + 0x3c))(buffer, level);
        }
    }
}

/// For test runs: how many sound buffers there are, and their volumes (1/100 dB).
pub unsafe fn sounds() -> String {
    let (list, n) = (get::<usize>(0x42b2f0), get::<usize>(0x42b2f4));
    let mut all = Vec::new();
    for i in 0..if list == 0 { 0 } else { n.min(1000) } {
        let (buffer, mut v) = (get::<usize>(list + i * 4), 1);
        if buffer != 0 {
            // IDirectSoundBuffer::GetVolume
            std::mem::transmute::<usize, unsafe extern "system" fn(usize, *mut i32) -> i32>(get(get::<usize>(buffer) + 0x18))(buffer, &mut v);
            all.push(v);
        }
    }
    let count = all.len();
    all.dedup();
    format!("{count} sounds at {all:?}")
}

/// A track being read.
struct Samples {
    reader: claxon::FlacReader<std::fs::File>,
    block: Option<claxon::Block>,
    taken: u32,
    /// Frames read.
    at: u64,
}
impl Samples {
    fn open(track: u32, from: u64) -> Option<Samples> {
        let file = format!("Music/Track{track:02}.flac");
        let reader = match claxon::FlacReader::open(&file) {
            Ok(r) if r.streaminfo().channels == 2 && r.streaminfo().bits_per_sample == 16 => r,
            _ => {
                log(&format!("music: {file} is missing or no 16-bit stereo"));
                return None;
            }
        };
        let mut s = Samples { reader, block: None, taken: 0, at: 0 };
        // (FLAC has to be read up to there)
        while s.at < from && s.next().is_some() {}
        Some(s)
    }
    fn next(&mut self) -> Option<[i32; 2]> {
        while self.block.as_ref().is_none_or(|b| self.taken >= b.duration()) {
            let old = self.block.take().map_or_else(Vec::new, |b| b.into_buffer());
            self.block = Some(self.reader.blocks().read_next_or_eof(old).ok().flatten()?);
            self.taken = 0;
        }
        let b = self.block.as_ref()?;
        self.taken += 1;
        self.at += 1;
        Some([0, 1].map(|c| b.sample(c, self.taken - 1)))
    }
}

struct Buffer {
    data: Box<[i16; FRAMES * 2]>,
    head: Box<WAVEHDR>,
    used: bool,
    /// The track's frame after it.
    after: u64,
}

/// The thread that plays.
fn play(orders: Receiver<Option<Song>>) {
    let format = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
    let mut out = HWAVEOUT::default();
    let r = unsafe { waveOutOpen(Some(&mut out), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) };
    if r != 0 {
        log(&format!("music: no sound output ({r})"));
        return;
    }
    let size = size_of::<WAVEHDR>() as u32;
    let mut buffers: Vec<Buffer> = (0..BUFFERS).map(|_| Buffer { data: Box::new([0; FRAMES * 2]), head: Default::default(), used: false, after: 0 }).collect();
    for b in &mut buffers {
        b.head.lpData = windows::core::PSTR(b.data.as_mut_ptr().cast());
        b.head.dwBufferLength = (FRAMES * 4) as u32;
        unsafe { waveOutPrepareHeader(out, &mut *b.head, size) };
    }
    let mut song: Option<(Song, Samples)> = None;
    let mut ended = false;
    let volume = || VOLUME.load(Relaxed) as f32 / 100.0;
    let mut gain = 0.0f32;
    loop {
        let order = if song.is_some() { orders.recv_timeout(Duration::from_millis(10)) } else { orders.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match order {
            Ok(order) => {
                unsafe { waveOutReset(out) };
                buffers.iter_mut().for_each(|b| b.used = false);
                song = order.and_then(|s| {
                    let from = Samples::open(s.track, s.from)?;
                    Some((s, from))
                });
                (ended, gain) = (false, volume());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some((s, samples)) = &mut song else { continue };
        for b in &mut buffers {
            if b.used && b.head.dwFlags & WHDR_DONE != 0 {
                b.used = false;
                AT.store(b.after as u32, Relaxed);
            }
            if b.used || ended {
                continue;
            }
            let volume = volume();
            for f in b.data.chunks_exact_mut(2) {
                let v = match samples.next() {
                    // (from the start, without a gap)
                    None if !ended && unsafe { get::<u32>(FLAGS) } & 1 != 0 => {
                        if let Some(new) = Samples::open(s.track, 0) {
                            *samples = new;
                            log(&format!("music: track {} again", s.track));
                        }
                        samples.next()
                    }
                    v => v,
                };
                ended |= v.is_none();
                // (no steps to be heard when the slider moves)
                gain += (volume - gain) * 0.002;
                for (to, v) in f.iter_mut().zip(v.unwrap_or_default()) {
                    *to = (v as f32 * gain) as i16;
                }
            }
            b.after = samples.at;
            b.used = true;
            unsafe { waveOutWrite(out, &mut *b.head, size) };
        }
        if ended && buffers.iter().all(|b| !b.used) {
            song = None;
            PLAYING.store(false, Relaxed);
            tell(1);
        }
    }
}
