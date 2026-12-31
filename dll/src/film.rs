//! The films. The game's `PANZ_AVI.DLL` hands them to Windows' media player (MCI); here its calls end up with us: the CD's own files
//! are read, decoded (`indeo.rs`) and shown by our renderer, the sound goes through waveOut and is the clock.

use crate::{get, log, put};
use std::io::{Read, Seek, SeekFrom};
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::{MMTIME, TIME_SAMPLES};
use windows::Win32::UI::WindowsAndMessaging::PostMessageA;

/// The number we give a film as a device of MCI's.
const DEVICE: u32 = 2;
/// Buffers of a tenth of a second.
const BUFFERS: usize = 8;

static mut FILM: Option<Film> = None;

/// A part of the file: where, how long.
type Part = (u64, usize);

struct Sound {
    /// 1: plain samples, 2: Microsoft's ADPCM.
    kind: u16,
    channels: usize,
    rate: u32,
    /// Bytes in a block, samples in it (for each channel).
    block: usize,
    samples: usize,
    parts: Vec<Part>,
}

struct Buffer {
    data: Vec<i16>,
    head: Box<WAVEHDR>,
    used: bool,
}
struct Playing {
    out: Option<HWAVEOUT>,
    buffers: Vec<Buffer>,
    /// The frame it began at, the next sample to be read, what was decoded and not yet used.
    from: f64,
    next: u64,
    ready: std::collections::VecDeque<i16>,
    since: Instant,
}

struct Film {
    file: std::fs::File,
    rate: f64,
    frames: Vec<Part>,
    sound: Option<Sound>,
    /// Where it stands while it does not play.
    at: f64,
    playing: Option<Playing>,
    shown: usize,
    picture: Vec<u32>,
    wide: u32,
    high: u32,
    /// The window to be told of the end.
    tell: HWND,
}

fn read(file: &mut std::fs::File, (at, len): Part) -> Vec<u8> {
    let mut d = vec![0; len];
    let ok = file.seek(SeekFrom::Start(at)).and_then(|_| file.read_exact(&mut d));
    if ok.is_err() {
        d.clear();
    }
    d
}

impl Film {
    fn open(name: &str) -> Option<Film> {
        let mut file = std::fs::File::open(name).ok()?;
        let all = file.metadata().ok()?.len();
        let head = read(&mut file, (0, all.min(65536) as usize));
        let find = |what: &[u8], from: usize| head[from.min(head.len())..].windows(4).position(|w| w == what).map(|i| i + from);
        let short = |o: usize| head.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        let long = |o: usize| head.get(o..o + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let movie = find(b"movi", 0)?;
        let (mut rate, mut sound, mut from) = (15.0, None, 0);
        while let Some(s) = find(b"strh", from).filter(|s| *s < movie) {
            let f = find(b"strf", s)? + 8;
            if &head[s + 8..s + 12] == b"vids" {
                rate = long(s + 8 + 24) as f64 / long(s + 8 + 20).max(1) as f64;
            } else if &head[s + 8..s + 12] == b"auds" && matches!((short(f), short(f + 14)), (1, 16) | (2, 4)) {
                let (kind, channels, block) = (short(f), (short(f + 2) as usize).clamp(1, 2), short(f + 12) as usize);
                let samples = if kind == 2 { (short(f + 18) as usize).max(2) } else { 1 };
                sound = Some(Sound { kind, channels, rate: long(f + 4).max(1), block: block.max(channels * 2), samples, parts: vec![] });
            }
            from = f;
        }
        // the list of all parts follows the film
        let after = movie as u64 - 4 + long(movie - 4) as u64 + 4;
        let index = read(&mut file, (after, 8));
        if index.get(..4) != Some(b"idx1") {
            log(&format!("film {name}: no index"));
            return None;
        }
        let index = read(&mut file, (after + 8, u32::from_le_bytes(index[4..8].try_into().unwrap()).min(1 << 24) as usize));
        let mut frames = vec![];
        for e in index.chunks_exact(16) {
            let n = |o: usize| u32::from_le_bytes(e[o..o + 4].try_into().unwrap());
            let part = (movie as u64 + n(8) as u64 + 8, n(12) as usize);
            match &e[2..4] {
                b"dc" | b"db" => frames.push(part),
                b"wb" => sound.iter_mut().for_each(|s| s.parts.push(part)),
                _ => {}
            }
        }
        log(&format!("film {name}: {} frames, {rate} a second", frames.len()));
        let rate = if rate > 0.0 { rate } else { 15.0 };
        (!frames.is_empty()).then_some(Film { file, rate, frames, sound, at: 0.0, playing: None, shown: usize::MAX, picture: vec![], wide: 0, high: 0, tell: HWND::default() })
    }

    /// The block of sound with this sample in it, from there on.
    fn samples(&mut self, next: u64) -> Option<Vec<i16>> {
        let s = self.sound.as_ref()?;
        // (plain sound: a tenth of a second at a time)
        let (bytes, samples) = if s.kind == 2 { (s.block, s.samples) } else { (s.block * (s.rate as usize / 10), s.rate as usize / 10) };
        let mut at = (next / samples as u64) as usize * bytes;
        let skip = (next % samples as u64) as usize * s.channels;
        let mut data = Vec::with_capacity(bytes);
        for (from, len) in &s.parts {
            if at >= *len {
                at -= len;
                continue;
            }
            let n = (len - at).min(bytes - data.len());
            data.extend(read(&mut self.file, (from + at as u64, n)));
            at = 0;
            if data.len() == bytes {
                break;
            }
        }
        let mut all = if s.kind == 2 { adpcm(&data, s.channels, s.samples) } else { data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect() };
        all.drain(..skip.min(all.len()));
        (!all.is_empty()).then_some(all)
    }

    /// Samples of sound at a frame, and the other way round.
    fn sound_rate(&self) -> f64 {
        self.sound.as_ref().map_or(22050, |s| s.rate) as f64 / self.rate
    }

    unsafe fn play(&mut self) {
        if self.playing.is_some() {
            return;
        }
        let next = (self.at * self.sound_rate()) as u64;
        let mut p = Playing { out: None, buffers: vec![], from: self.at, next, ready: Default::default(), since: Instant::now() };
        if let Some(s) = &self.sound {
            let frame = s.channels as u16 * 2;
            let format = WAVEFORMATEX { wFormatTag: 1, nChannels: s.channels as u16, nSamplesPerSec: s.rate, nAvgBytesPerSec: s.rate * frame as u32, nBlockAlign: frame, wBitsPerSample: 16, cbSize: 0 };
            let mut out = HWAVEOUT::default();
            if waveOutOpen(Some(&mut out), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) == 0 {
                p.out = Some(out);
                for _ in 0..BUFFERS {
                    let mut data = vec![0i16; s.rate as usize / 10 * s.channels];
                    let mut head = Box::new(WAVEHDR { lpData: windows::core::PSTR(data.as_mut_ptr().cast()), dwBufferLength: data.len() as u32 * 2, ..Default::default() });
                    waveOutPrepareHeader(out, &mut *head, size_of::<WAVEHDR>() as u32);
                    p.buffers.push(Buffer { data, head, used: false });
                }
            } else {
                log("film: no sound output");
            }
        }
        self.playing = Some(p);
        self.fill();
    }

    /// Sound for the buffers that are through.
    unsafe fn fill(&mut self) {
        let Some(mut p) = self.playing.take() else { return };
        if let Some(out) = p.out {
            let gain = crate::state().set.music.clamp(0, 100);
            for b in &mut p.buffers {
                if b.used && b.head.dwFlags & WHDR_DONE == 0 {
                    continue;
                }
                while p.ready.len() < b.data.len() {
                    let Some(more) = self.samples(p.next) else { break };
                    p.next += (more.len() / self.sound.as_ref().map_or(1, |s| s.channels)) as u64;
                    p.ready.extend(more);
                }
                // (silence after its end: the clock goes on)
                b.data.iter_mut().for_each(|d| *d = (p.ready.pop_front().unwrap_or(0) as i32 * gain / 100) as i16);
                b.used = true;
                waveOutWrite(out, &mut *b.head, size_of::<WAVEHDR>() as u32);
            }
        }
        self.playing = Some(p);
    }

    /// The frame it is at.
    unsafe fn now(&self) -> f64 {
        let Some(p) = &self.playing else { return self.at };
        let mut t = MMTIME { wType: TIME_SAMPLES, ..Default::default() };
        match p.out {
            Some(out) if waveOutGetPosition(out, &mut t, size_of::<MMTIME>() as u32) == 0 && t.wType == TIME_SAMPLES => p.from + t.u.sample as f64 / self.sound_rate(),
            _ => p.from + p.since.elapsed().as_secs_f64() * self.rate,
        }
    }

    unsafe fn pause(&mut self) {
        self.at = self.now();
        if let Some(mut p) = self.playing.take() {
            if let Some(out) = p.out {
                waveOutReset(out);
                for b in &mut p.buffers {
                    waveOutUnprepareHeader(out, &mut *b.head, size_of::<WAVEHDR>() as u32);
                }
                waveOutClose(out);
            }
        }
    }

    /// MM_MCINOTIFY; 1: ended, 4: stopped.
    unsafe fn told(&mut self, why: usize) {
        let to = std::mem::take(&mut self.tell);
        if !to.is_invalid() {
            let _ = PostMessageA(Some(to), 0x3b9, WPARAM(why), LPARAM(DEVICE as isize));
        }
    }

    /// True: another frame is to be seen.
    unsafe fn step(&mut self) -> bool {
        self.fill();
        let now = self.now();
        if self.playing.is_some() && now >= self.frames.len() as f64 {
            self.pause();
            self.told(1);
            return false;
        }
        // (a frame without data: as the one before)
        let mut n = (now.max(0.0) as usize).min(self.frames.len() - 1);
        while n > 0 && self.frames[n].1 == 0 {
            n -= 1;
        }
        if n == self.shown {
            return false;
        }
        self.shown = n;
        let data = read(&mut self.file, self.frames[n]);
        match crate::indeo::decode(&data) {
            Ok(p) => {
                (self.wide, self.high) = (p.wide as u32, p.high as u32);
                self.picture = p.colours();
            }
            Err(e) => log(&format!("film: frame {n}: {e}")),
        }
        true
    }
}

/// Microsoft's ADPCM: a block to samples.
fn adpcm(block: &[u8], channels: usize, samples: usize) -> Vec<i16> {
    const STEPS: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];
    const WAYS: [[i32; 2]; 7] = [[256, 0], [512, -256], [0, 0], [192, 64], [240, 0], [460, -208], [392, -232]];
    let n = channels;
    if block.len() < 7 * n {
        return vec![];
    }
    let short = |o: usize| i16::from_le_bytes([block[o], block[o + 1]]) as i32;
    let way: Vec<[i32; 2]> = (0..n).map(|c| WAYS[(block[c] as usize).min(6)]).collect();
    let mut step: Vec<i32> = (0..n).map(|c| short(n + c * 2)).collect();
    let mut last: Vec<[i32; 2]> = (0..n).map(|c| [short(3 * n + c * 2), short(5 * n + c * 2)]).collect();
    let mut all: Vec<i16> = Vec::with_capacity(samples * n);
    for i in [1, 0] {
        all.extend(last.iter().map(|l| l[i] as i16));
    }
    for (i, v) in block[7 * n..].iter().flat_map(|b| [b >> 4, b & 15]).enumerate() {
        if all.len() >= samples * n {
            break;
        }
        let c = i % n;
        let signed = if v > 7 { v as i32 - 16 } else { v as i32 };
        let new = ((last[c][0] * way[c][0] + last[c][1] * way[c][1]) / 256 + signed * step[c]).clamp(-32768, 32767);
        last[c] = [new, last[c][0]];
        step[c] = (step[c] * STEPS[v as usize] / 256).max(16);
        all.push(new as i16);
    }
    all
}

/// mciSendCommandA, for PANZ_AVI.DLL.
unsafe extern "system" fn command(_device: u32, what: u32, flags: u32, more: usize) -> u32 {
    let film = &mut *(&raw mut FILM);
    // MCI_OPEN: the file's name at +12
    if what == 0x803 {
        let name = std::ffi::CStr::from_ptr(get::<*const i8>(more + 12)).to_string_lossy().into_owned();
        *film = Film::open(&name);
        if film.is_none() {
            log(&format!("film {name}: cannot be read"));
            return 275; // MCIERR_FILE_NOT_FOUND
        }
        put(more + 4, DEVICE);
        return 0;
    }
    let Some(f) = film else { return 257 };
    match what {
        // MCI_CLOSE, MCI_STOP
        0x804 | 0x808 => {
            f.pause();
            log(&format!("film: stopped at {:.0}", f.at));
            if what == 0x804 {
                *film = None;
            }
        }
        // MCI_PLAY, MCI_RESUME; from (4)
        0x806 | 0x855 => {
            if what == 0x806 && flags & 1 != 0 {
                f.tell = HWND((get::<u32>(more) & 0xffff) as usize as *mut _);
            }
            if what == 0x806 && flags & 4 != 0 {
                f.pause();
                f.at = get::<u32>(more + 4) as f64;
            }
            f.play();
        }
        // MCI_SEEK
        0x807 => {
            f.pause();
            f.at = if flags & 8 != 0 { get::<u32>(more + 4) as f64 } else { 0.0 };
        }
        0x809 => {
            f.pause();
            f.told(4);
        }
        // MCI_STATUS: its window (none: we draw it), its length, where it is
        0x814 => put(more + 4, match get::<u32>(more + 8) {
            1 => f.frames.len() as u32,
            2 => f.now() as u32,
            _ => 0,
        }),
        _ => {}
    }
    0
}

/// mciGetDeviceIDA, for PANZ_AVI.DLL.
unsafe extern "system" fn device(_name: *const u8) -> u32 {
    if (*(&raw const FILM)).is_some() { DEVICE } else { 0 }
}

/// PANZ_AVI.DLL was loaded at `at`: its two ways to MCI.
pub unsafe fn attach(at: usize) {
    put(at + 0x71b4, command as *const () as usize);
    put(at + 0x71b0, device as *const () as usize);
}

pub struct Frame<'a> {
    pub number: usize,
    pub pixels: &'a [u32],
    pub wide: u32,
    pub high: u32,
}

/// Called again and again: the film's picture, if there is a film, and whether it is a new one.
pub unsafe fn step() -> Option<(bool, Frame<'static>)> {
    let f = (*(&raw mut FILM)).as_mut()?;
    let new = f.step();
    (!f.picture.is_empty()).then(|| (new, Frame { number: f.shown, pixels: &f.picture, wide: f.wide, high: f.high }))
}
