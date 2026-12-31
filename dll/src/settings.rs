//! `panzerenhanced.ini` beside the game: `name = number` lines.

const FILE: &str = "panzerenhanced.ini";

macro_rules! settings {
    ($($(#[$doc:meta])* $name:ident = $default:expr;)*) => {
        #[derive(Clone, PartialEq)]
        pub struct Settings { $($(#[$doc])* pub $name: i32),* }
        impl Settings {
            pub fn load() -> Settings {
                let mut s = Settings { $($name: $default),* };
                for line in std::fs::read_to_string(FILE).unwrap_or_default().lines() {
                    let Some((k, v)) = line.split_once('=') else { continue };
                    let Ok(v) = v.trim().parse() else { continue };
                    match k.trim() { $(stringify!($name) => s.$name = v,)* _ => {} }
                }
                s
            }
            pub fn save(&self) -> bool {
                let mut t = String::new();
                $(t += &format!("{} = {}\r\n", stringify!($name), self.$name);)*
                std::fs::write(FILE, t).is_ok()
            }
            /// The menu's options have these names.
            pub fn set(&mut self, name: &str, v: i32) -> bool {
                match name { $(stringify!($name) => self.$name = v,)* _ => return false }
                true
            }
        }
    };
}

settings! {
    /// 1: the Modern Renderer, 0: the game's own picture.
    modern = 1;
    /// 1: as wide as the display, 0: the game's 16:10.
    wide = 1;
    /// In a wide picture: 1: energy bar and radar at its edges, 0: where a 16:10 one has them.
    display = 1;
    /// Lines drawn (0: as many as the display has).
    lines = 0;
    /// Samples per pixel: 1, 2, 4, 8.
    samples = 4;
    /// Smooth textures, by what they are on.
    smooth_world = 1;
    /// (the flat tiles below the horizon)
    smooth_water = 1;
    /// 1: the water and ground at full detail, 0: in the game's own 320 dots.
    plane = 1;
    /// 1: gentle ripples on the water.
    ripples = 1;
    smooth_sprites = 0;
    /// 1: half transparent things are every other dot, as the game has them.
    mesh = 0;
    /// 1: pictures between the game's steps, one for each of the display's.
    smooth = 1;
    /// Percent.
    music = 100;
    effects = 100;
    /// Of `pad::SCHEMES`; one more: `button_0` on (XInput's bits, 400h and 800h the triggers), as `pad::ACTIONS`.
    scheme = 0;
    button_0 = 0;
    button_1 = 0;
    button_2 = 0;
    button_3 = 0;
    button_4 = 0;
    button_5 = 0;
    /// 1: the right stick looks round.
    right = 1;
    dead_zone = 30;
}

impl Settings {
    pub fn layout(&self) -> crate::pad::Layout {
        let own = [self.button_0, self.button_1, self.button_2, self.button_3, self.button_4, self.button_5].map(|b| b as u16);
        crate::pad::SCHEMES.get(self.scheme as usize).map_or(own, |s| s.1)
    }
    /// From now on the player's own.
    pub fn set_layout(&mut self, l: crate::pad::Layout) {
        self.scheme = crate::pad::SCHEMES.len() as i32;
        [self.button_0, self.button_1, self.button_2, self.button_3, self.button_4, self.button_5] = l.map(i32::from);
    }
}
