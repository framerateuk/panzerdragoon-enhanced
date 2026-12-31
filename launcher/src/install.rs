//! Puts the game in place from the player's CD image: the folder `game` beside the program, with the CD's files, its
//! music as FLAC, and a changed copy of `PANZERDG.EXE` (patches.rs).

use panzer_disc::{Disc, TrackKind, sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use crate::patches::PATCHES;

/// PANZERDG.EXE of the CD
const EXE_SHA256: &str = "f5d71a8009f6d20ad4b6c856e326d3b433fcd20f3e16b7ba7821eb8baab19fa5";
/// The CD's program as it is; it comes last, so it is there only if all the rest is.
const ORIGINAL: &str = "panzerdg_cd.exe";
pub const PROGRAM: &str = "PANZERDG.EXE";
const DLL: &str = "pdenh.dll";

static DLL_BYTES: &[u8] = include_bytes!(env!("PANZER_DLL"));
/// The CRT filters (tool in `crt`).
const FILTERS: &str = "crt-shaders.pak";
static FILTER_BYTES: &[u8] = include_bytes!(env!("PANZER_PAK"));
/// The game's own settings to begin with.
const SETTINGS: &str = "PANZERDG.INI";
static SETTINGS_TEXT: &str = include_str!("panzerdg.ini");

/// For the window: thousandths done, and what is being done.
pub static DONE: AtomicU32 = AtomicU32::new(0);
pub static DOING: Mutex<String> = Mutex::new(String::new());
fn doing(text: &str) {
    *DOING.lock().unwrap() = text.into();
}

type Result<T> = std::result::Result<T, String>;

fn at<E: std::fmt::Display>(path: &Path) -> impl Fn(E) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

pub fn installed(game: &Path) -> bool {
    game.join(ORIGINAL).is_file()
}

fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["cue", "ccd", "mds", "iso"].contains(&e.to_ascii_lowercase().as_str()))
}

/// The CD image, checked: it is Panzer Dragoon, in the version known here. Its music tracks are counted.
pub fn check(image: &Path) -> Result<usize> {
    if !is_image(image) {
        return Err("Please choose the image's .cue file (or .ccd, .mds, .iso).".into());
    }
    let disc = Disc::open(image).map_err(|e| format!("This image cannot be read: {e}"))?;
    let fs = disc.filesystem().map_err(|e| format!("This image has no readable files: {e}"))?;
    let exe = fs.lookup("GAME/PANZERDG.EXE").ok().flatten().ok_or("This is not the CD of Panzer Dragoon for Windows 95.")?;
    let exe = fs.read_file(&exe).map_err(|e| format!("This image cannot be read: {e}"))?;
    if sha256::hex(&sha256::sha256(&exe)) != EXE_SHA256 {
        return Err("This is Panzer Dragoon, but another version than the one this program knows.".into());
    }
    Ok(disc.tracks().iter().filter(|t| t.kind == TrackKind::Audio).count())
}

/// A CD image of Panzer Dragoon in one of the folders, one with music first. Err: only images that cannot be used, and why.
pub fn find(folders: &[PathBuf]) -> Result<Option<PathBuf>> {
    let mut images: Vec<PathBuf> =
        folders.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && is_image(p)).collect();
    images.sort();
    let (mut best, mut problem) = (None, None);
    for image in images {
        match check(&image) {
            Ok(music) if best.as_ref().is_none_or(|b: &(usize, PathBuf)| music > b.0) => best = Some((music, image)),
            Ok(_) => {}
            Err(e) => drop(problem.get_or_insert(format!("{}\n{e}", image.display()))),
        }
    }
    match (best, problem) {
        (Some(b), _) => Ok(Some(b.1)),
        (None, Some(p)) => Err(p),
        _ => Ok(None),
    }
}

/// Written under another name first: a file with the right name is whole.
fn write(to: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(at(dir))?;
    }
    let part = to.with_extension("part");
    std::fs::write(&part, data).and_then(|()| std::fs::rename(&part, to)).map_err(at(to))
}

/// Where a file of the CD goes; None: not needed to play (DirectX, the CD's own installer).
fn place(path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    let (folder, file) = p.split_once('/')?;
    let wanted = match folder.to_ascii_uppercase().as_str() {
        "GAME" => !file.eq_ignore_ascii_case(PROGRAM),
        "DOC" => ["PD_E.HLP", "README.TXT"].contains(&file.to_ascii_uppercase().as_str()),
        _ => false,
    };
    wanted.then(|| file.to_string())
}

pub fn install(image: &Path, game: &Path) -> Result<()> {
    DONE.store(0, Relaxed);
    doing("Reading the CD image");
    let bad = at(image);
    let disc = Disc::open(image).map_err(|e| bad(e.to_string()))?;
    let fs = disc.filesystem().map_err(|e| bad(e.to_string()))?;
    let mut files = Vec::new();
    fs.walk(|path, e| {
        if let (false, Some(to)) = (e.is_dir, place(path)) {
            files.push((to, e.clone()));
        }
    })
    .map_err(|e| bad(e.to_string()))?;
    let songs: Vec<_> = disc.tracks().iter().filter(|t| t.kind == TrackKind::Audio).collect();
    // (a second of music is four times the work of as many bytes of a file)
    let music: u64 = songs.iter().map(|t| t.length as u64 * 2352 * 4).sum();
    let all = (files.iter().map(|f| f.1.size as u64).sum::<u64>() + music).max(1);
    let mut done = 0u64;
    let mut more = |n: u64| {
        done += n;
        DONE.store((done * 1000 / all) as u32, Relaxed);
    };
    doing("Copying the game and its films");
    for (to, e) in &files {
        let to = game.join(to);
        if !std::fs::metadata(&to).is_ok_and(|m| m.len() == e.size as u64) {
            write(&to, &fs.read_file(e).map_err(|e| bad(e.to_string()))?)?;
        }
        more(e.size as u64);
    }
    doing("Copying the music");
    // (several tracks at a time)
    let (next, step) = (AtomicUsize::new(0), Mutex::new(&mut more));
    std::thread::scope(|scope| {
        let work = || -> Result<()> {
            let disc = Disc::open(image).map_err(|e| bad(e.to_string()))?;
            while let Some(t) = songs.get(next.fetch_add(1, Relaxed)) {
                let to = game.join(format!("Music/Track{:02}.flac", t.number));
                if !to.is_file() {
                    let mut raw = vec![0u8; t.length as usize * 2352];
                    for (n, part) in raw.chunks_mut(256 * 2352).enumerate() {
                        disc.read_raw(t.start + n as u32 * 256, (part.len() / 2352) as u32, part).map_err(|e| bad(e.to_string()))?;
                    }
                    write(&to, &flac(music_of(&raw))?)?;
                }
                (step.lock().unwrap())(t.length as u64 * 2352 * 4);
            }
            Ok(())
        };
        let count = std::thread::available_parallelism().map_or(2, |n| n.get()).div_ceil(2).clamp(1, 6);
        let all: Vec<_> = (0..count).map(|_| scope.spawn(work)).collect();
        all.into_iter().try_for_each(|t| t.join().unwrap_or_else(|_| Err("The music could not be copied.".into())))
    })?;
    doing("Finishing");
    let settings = game.join(SETTINGS);
    if !settings.is_file() {
        write(&settings, SETTINGS_TEXT.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes())?;
    }
    let exe = fs.lookup("GAME/PANZERDG.EXE").ok().flatten().ok_or("PANZERDG.EXE is not on the CD")?;
    write(&game.join(ORIGINAL), &fs.read_file(&exe).map_err(|e| bad(e.to_string()))?)
}

/// The silence before the next track (two seconds): left out, or a tune would pause before it repeats.
const GAP: usize = 150 * 2352;
fn music_of(raw: &[u8]) -> &[u8] {
    let quiet = raw.iter().rev().take_while(|b| **b == 0).count().min(GAP);
    &raw[..raw.len() - quiet / 4 * 4]
}

fn flac(raw: &[u8]) -> Result<Vec<u8>> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let samples: Vec<i32> = raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32).collect();
    let config = flacenc::config::Encoder::default().into_verified().map_err(|e| format!("music: {e:?}"))?;
    let source = flacenc::source::MemSource::from_samples(&samples, 2, 16, 44100);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size).map_err(|e| format!("music: {e:?}"))?;
    let mut out = flacenc::bitsink::ByteSink::new();
    stream.write(&mut out).map_err(|e| format!("music: {e:?}"))?;
    Ok(out.into_inner())
}

/// The changed program and our DLL, as this version of ours makes them (every start: an update needs no more).
pub fn prepare(game: &Path) -> Result<()> {
    let original = game.join(ORIGINAL);
    let mut exe = std::fs::read(&original).map_err(at(&original))?;
    if sha256::hex(&sha256::sha256(&exe)) != EXE_SHA256 {
        return Err(format!("{} is damaged. Please delete it, start again and choose the CD image.", original.display()));
    }
    for (place, bytes) in PATCHES {
        exe[*place..place + bytes.len()].copy_from_slice(bytes);
    }
    for (name, data) in [(PROGRAM, &exe[..]), (DLL, DLL_BYTES), (FILTERS, FILTER_BYTES)] {
        let to = game.join(name);
        // (built without the filters)
        if !data.is_empty() && std::fs::read(&to).ok().as_deref() != Some(data) {
            write(&to, data)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!(place("GAME/PANZ_AVI.DLL").as_deref(), Some("PANZ_AVI.DLL"));
        assert_eq!(place("DOC\\README.TXT").as_deref(), Some("README.TXT"));
        for p in ["GAME/PANZERDG.EXE", "DIRECTX/DDRAW.DLL", "AUTORUN.INF", "SETUP.EXE"] {
            assert_eq!(place(p), None, "{p}");
        }
    }

    #[test]
    fn gap() {
        let mut raw = vec![1u8; GAP + 80];
        assert_eq!(music_of(&raw).len(), GAP + 80);
        raw[40..].fill(0);
        assert_eq!(music_of(&raw).len(), 80);
    }

    #[test]
    fn flac_round_trip() {
        let raw: Vec<u8> = (0..50000i32).flat_map(|i| (((i * 7919) % 20011 - 10000) as i16).to_le_bytes()).collect();
        let f = flac(&raw).unwrap();
        assert_eq!(&f[..4], b"fLaC");
        let back: Vec<u8> = claxon::FlacReader::new(&f[..]).unwrap().samples().flat_map(|s| (s.unwrap() as i16).to_le_bytes()).collect();
        assert_eq!(back, raw);
    }
}
