//! What the menu holds, and what its options do.

use crate::crt_menu::Crt;
use crate::episodes::{self, Go};
use crate::overlay::{Item, Menu, Row, Tab, Value};
use crate::pad;
use crate::settings::Settings;
use crate::{get, put};

const SAMPLES: &[i32] = &[1, 2, 4, 8];
/// The game's own option: up is down (its INI's `Reverse`).
const REVERSE: usize = 0x42c488;

/// The tabs, in this order.
pub const GAME: usize = 0;
pub const GRAPHICS: usize = 2;
pub const AUDIO: usize = 3;
pub const CONTROLS: usize = 4;

/// Something to do once the menu is closed.
#[derive(Clone, Copy, PartialEq)]
pub enum Act {
    Go(Go),
    /// The game's own page for the keyboard.
    Keys,
    Quit,
}

/// Not kept: off when the game starts.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Cheats {
    pub invincible: bool,
    pub fast: bool,
}

fn item(id: &str, label: &str, value: Value, hint: &str) -> Row {
    Row::Item { item: Item { id: id.into(), label: label.into(), value, hint: hint.into(), inactive: false }, depth: 0 }
}
fn choice(id: &str, label: &str, options: &[&str], index: i32, hint: &str) -> Row {
    item(id, label, Value::Choice { options: options.iter().map(|s| s.to_string()).collect(), index: (index.max(0) as usize).min(options.len() - 1) }, hint)
}
fn action(id: &str, label: &str, text: &str, hint: &str) -> Row {
    item(id, label, Value::Action(text.into()), hint)
}
fn percent(id: &str, label: &str, value: i32, (min, max, step): (i32, i32, i32), hint: &str) -> Row {
    item(id, label, Value::Number { value, min, max, step, suffix: "%".into() }, hint)
}
fn section(t: &str) -> Row {
    Row::Section(t.into())
}

/// `ask`: the action whose button is waited for.
pub fn build(s: &Settings, crt: &mut Crt, cheats: Cheats, difficulty: u32, ask: Option<usize>) -> Menu {
    const FILTER: &[&str] = &["Sharp", "Smooth"];
    const ON_OFF: &[&str] = &["Off", "On"];
    let samples = SAMPLES.iter().position(|l| *l == s.samples).unwrap_or(2) as i32;

    let mut game = vec![section("Game"), action("resume", "Back to the game", "Resume", "The game waits while this menu is open.")];
    if let Some(n) = episodes::now() {
        game.push(action("restart", "Start this episode again", "Restart", &format!("Episode {n} from its beginning, with a new score.")));
    }
    if !episodes::at_title() {
        game.push(action("title", "The title screen", "Leave", "Ends the game you are playing."));
    }
    game.extend([section("Leave"), action("quit", "Quit Panzer Dragoon", "Quit", "")]);

    let mut list = vec![
        section("Start at an episode"),
        choice("difficulty", "Difficulty", &["Easy", "Normal", "Hard"], difficulty as i32, "For the episode started here."),
    ];
    for n in 1..=7 {
        list.push(action(&format!("episode:{n}"), &format!("Episode {n}"), "Play", "A new game from this episode on."));
    }
    list.push(action("episode:0", "Episode 0", "Play", "The game's hidden bonus episode."));
    list.extend([
        section("Cheats"),
        choice("invincible", "Invincible", ON_OFF, cheats.invincible as i32, "The game's hidden Invincible Mode. Off again when you next start the game."),
        choice("fast", "Fast game", ON_OFF, cheats.fast as i32, "The game's hidden Wizard Mode: half as fast again. Off again when you next start the game."),
    ]);

    let mut names: Vec<&str> = pad::SCHEMES.iter().map(|p| p.0).collect();
    names.push("Your own");
    let about = pad::SCHEMES.get(s.scheme as usize).map_or("Your own buttons, as set below.", |p| p.2);
    let mut controls = vec![section("Controller"), choice("scheme", "Control scheme", &names, s.scheme, about), section("Buttons")];
    let layout = s.layout();
    for (i, (name, _)) in pad::ACTIONS.iter().enumerate() {
        let text = if ask == Some(i) { "Press a button...".into() } else { pad::names(layout[i]) };
        controls.push(action(&format!("button:{i}"), name, &text, if ask == Some(i) { "Select or Esc: leave it as it was." } else { "Enter / A, then press the new button. What it did before gets the old one." }));
    }
    controls.extend([
        section("Sticks"),
        choice("right", "Right stick", &["Nothing", "Looks left and right"], s.right, "The left stick and the D-pad aim."),
        percent("dead_zone", "Dead zone", s.dead_zone, (10, 70, 5), "How far the left stick has to move before anything happens."),
        choice("reverse", "Up and down", &["Normal", "Swapped"], unsafe { (get::<i32>(REVERSE) != 0) as i32 }, "For the keyboard as well."),
        section("Keyboard"),
        action("keys", "Keys", "Open", "The game's own page. F6 leaves it."),
    ]);

    let mut m = Menu::new(vec![
        Tab { title: "Game".into(), page: 0, rows: game },
        Tab { title: "Episodes".into(), page: 0, rows: list },
        Tab {
            title: "Graphics".into(),
            page: 0,
            rows: vec![
                section("Picture"),
                choice("modern", "Renderer", &["Original (software)", "Modern Renderer"], s.modern, "Original: the 1996 picture. Ctrl+F6 switches as well. The options below are for the Modern Renderer."),
                choice("wide", "Widescreen", ON_OFF, s.wide, "On: you see more at the sides, on a display wider than the game's 16:10. Needs the water and ground at full detail."),
                choice("display", "Energy bar and radar", &["In the middle", "At the sides"], s.display, "Where they stand in a wide picture."),
                choice("samples", "Anti-aliasing", &["Off", "2x", "4x", "8x"], samples, "Smooth edges of everything drawn."),
                choice("mesh", "Transparency", &["See-through", "Saturn (mesh)"], s.mesh, "Saturn: every other dot left out, as the console and the 1996 picture do it."),
                choice("smooth", "Smooth motion", ON_OFF, s.smooth, "The game moves about 20 times a second. On: the movement in between is drawn, at your display's rate."),
                section("Texture filtering"),
                choice("smooth_world", "Dragon, enemies, scenery", FILTER, s.smooth_world, "Everything in 3D, and the sky."),
                choice("smooth_sprites", "Sprites and instruments", FILTER, s.smooth_sprites, "Splashes, explosions, radar, text."),
                section("Water and ground"),
                choice("plane", "Detail", &["Original", "Full"], s.plane, "Full: the game's own picture of it, drawn at the display's size. Original: 320 dots across."),
                choice("smooth_water", "Texture filtering", FILTER, s.smooth_water, "The flat surface you fly over."),
                choice("ripples", "Ripples", ON_OFF, s.ripples, "Gentle movement on the water of Episode 1. Needs full detail."),
            ],
        },
        Tab {
            title: "Audio".into(),
            page: 0,
            rows: vec![section("Volume"), percent("music", "Music", s.music, (0, 100, 5), ""), percent("effects", "Sound effects", s.effects, (0, 100, 5), "")],
        },
        Tab { title: "Controls".into(), page: 0, rows: controls },
        crt.tab(),
    ]);
    m.heading = "PANZER DRAGOON ENHANCED".into();
    m.open = true;
    m
}

/// What was chosen besides the settings.
#[derive(Default)]
pub struct Chosen {
    pub act: Option<Act>,
    /// The action whose button is to be asked for.
    pub ask: Option<usize>,
    /// The menu shows something else now.
    pub again: bool,
}

/// Do what was changed.
pub fn apply(m: &mut Menu, s: &mut Settings, crt: &mut Crt, cheats: &mut Cheats, difficulty: &mut u32) -> Chosen {
    const SURE: &str = "Sure? Again";
    let mut out = Chosen::default();
    let old = s.clone();
    let mut kept = false;
    for id in std::mem::take(&mut m.changed) {
        if id.starts_with("crt_") {
            if let Some(told) = crt.apply(m, &id) {
                m.status = told;
            }
            continue;
        }
        let Some(item) = m.item_mut(&id) else { continue };
        match (&mut item.value, id.as_str()) {
            (Value::Action(_), "resume") => m.open = false,
            (Value::Action(_), "keys") => out.act = Some(Act::Keys),
            // (asked once more)
            (Value::Action(t), "restart" | "title" | "quit") if t != SURE => *t = SURE.into(),
            (Value::Action(_), "restart") => out.act = episodes::now().map(|n| Act::Go(Go::Episode(n, unsafe { get(episodes::DIFFICULTY) }))),
            (Value::Action(_), "title") => out.act = Some(Act::Go(Go::Title)),
            (Value::Action(_), "quit") => out.act = Some(Act::Quit),
            (Value::Action(_), l) => {
                if let Some(n) = l.strip_prefix("episode:").and_then(|n| n.parse().ok()) {
                    out.act = Some(Act::Go(Go::Episode(n, *difficulty)));
                }
                out.ask = l.strip_prefix("button:").and_then(|n| n.parse().ok());
            }
            (Value::Choice { index, .. }, "difficulty") => *difficulty = *index as u32,
            (Value::Choice { index, .. }, "invincible") => cheats.invincible = *index != 0,
            (Value::Choice { index, .. }, "fast") => cheats.fast = *index != 0,
            (Value::Choice { index, .. }, "reverse") => {
                // (written by the game when it ends)
                unsafe { put(REVERSE, *index as i32) };
                kept = true;
            }
            (Value::Choice { index, .. }, "samples") => s.samples = SAMPLES[*index],
            (Value::Choice { index, .. }, "scheme") => match pad::SCHEMES.get(*index) {
                Some(_) => s.scheme = *index as i32,
                // (never set: from the one shown)
                None if s.button_0 | s.button_1 | s.button_2 == 0 => s.set_layout(s.layout()),
                None => s.scheme = *index as i32,
            },
            (Value::Choice { index, .. }, name) => drop(s.set(name, *index as i32)),
            (Value::Number { value, .. }, name) => drop(s.set(name, *value)),
            _ => {}
        }
    }
    if *s != old || kept {
        m.status = if *s == old || s.save() { "Saved".into() } else { "Could not be saved".into() };
        out.again = s.scheme != old.scheme;
    }
    if out.act.is_some() {
        m.open = false;
    }
    out
}
