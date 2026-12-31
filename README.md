# Panzer Dragoon Enhanced

**Sega's 1996 PC version of the dragon-riding shooter, with a modern renderer, widescreen, 60 fps and full controller support.**

The original Windows 95 game, running on today's computers and on the Steam Deck. No emulator, no wrappers, one program.

<p align="center">
  <img src="assets/episode1-ultrawide.jpg" width="100%" alt="Panzer Dragoon Enhanced on Windows at 3840 x 1600: the blue dragon and its rider over a clear sea, sunken stone towers left and right, a long ruined wall ahead">
</p>
<p align="center"><em>Episode 1, on Windows at 3840 x 1600 (21:9 ultrawide).</em></p>

<table>
  <tr>
    <td width="50%"><img src="assets/episode3.jpg" alt="Episode 3: Imperial airships over a dark canyon of rock pillars, one of them on fire"></td>
    <td width="50%"><img src="assets/episode5.jpg" alt="Episode 5: the dragon with spread wings over a thick green and brown forest under a pale sky"></td>
  </tr>
</table>

<p align="center"><em>Episodes 3 and 5, with the Modern Renderer.</em></p>

> [!IMPORTANT]
> No game files are included. You need your own Panzer Dragoon CD for Windows 95.

## What this project is (and what it isn't)

This project is about keeping an old game going. Panzer Dragoon for the PC is long past its sell-by date: it was made for Windows
95, and on a modern computer it doesn't want to run any more. The aim is to get it working on modern systems, in a way that suits
modern screens and modern controllers and does what players expect today, so that people can keep playing the games they own.

It **isn't** a remaster. There are no new models, no hi-res textures and no attempt to make everything HD or 4K. The dragon, the
world and the music are the ones from the 1996 CD. They are drawn sharply, smoothly and at the shape of your screen, and the game
underneath is still the original.

**If you want a new Panzer Dragoon, there is a brilliant one.**
[**Panzer Dragoon: Remake**](https://store.steampowered.com/app/1178880/Panzer_Dragoon_Remake/), officially licensed from Sega,
looks absolutely beautiful. I'd recommend it to anyone: please buy it, and support Sega and the people keeping these games alive.
This project is for playing the old one next to it.

## What's new

### The picture

- **The Modern Renderer**: the PC version drew 320 dots across, in software. Here everything is drawn on the GPU (Direct3D 11)
  at your display's resolution, with anti-aliasing.
- **Widescreen**, at any aspect ratio up to ultrawide: you see more of the world at the sides (Hor+), nothing is stretched. The
  energy bar and radar can move out to the sides, or stay in the middle.
- **Smooth motion**: the game moves about 20 times a second. The movement in between is now drawn too, 60 times a second or more,
  without changing the game's speed.
- **Steady textures**: they no longer swim and bend as things come close.
- **Sharper water and ground**: the game's own pictures at full detail, with gentle ripples on the water of Episode 1.
- **Your choice of look**: filtered or sharp textures, separately for the world, the water and the sprites, and see-through or
  Saturn-style mesh transparency.
- **CRT filters**: 108 RetroArch CRT shaders (crt-royale, crt-geom, crt-guest-advanced and many more), through a built-in port
  of [ShaderGlass](https://github.com/mausimus/ShaderGlass).

### The controls

- **Controllers as they should be**: any Xbox controller works from the first start, with the D-pad or the left stick.
- **Look around with the right stick**, or with LB and RB as on the Saturn pad.
- **Two layouts**, and your own: any action on any button.

### The menu

- **One menu for everything**: press View (or F10). The game waits while it is open.
- **Start at any episode**, on any difficulty, including the hidden Episode 0.
- **The game's own cheats** without the button codes: invincibility, and the hidden fast mode.
- **Volume** for music and sound effects.

### The rest

- **It installs the game for you**, straight from your CD image, in a few seconds. No setup program.
- **The films play again**, from the CD's own files. Windows and Proton no longer know their format (Indeo 4), so this program
  decodes them itself. Nothing is converted.
- **The CD's soundtrack**, without the CD, kept without any loss.
- **The original look** is still there: set the renderer to *Original (software)*, or press Ctrl+F6 to compare.

## Setting up

1. Make a new folder and unzip this program into it.
2. Put your CD in the same folder, as a CD image (`.cue` and `.bin`, or CloneCD's `.ccd` and `.img`).
3. Run `PanzerDragoonEnhanced.exe`.

```
PanzerDragoonEnhanced.exe
PanzerDragoon.cue
PanzerDragoon.bin
```

The image's name does not matter, and if there is none in the folder, a window asks you for it. The first start installs the
game into a folder named `game` (about 450 MB). If it is interrupted, just run it again.

**The CD image is not needed after that.**

An `.iso` works too, but has no music. The program checks that the CD holds the version of the game it knows, and says so if
yours is another one.

To update, replace `PanzerDragoonEnhanced.exe` with the new one. Your settings stay.

### Steam Deck

1. Set up the folder as above, anywhere on the Deck.
2. In Desktop Mode, open Steam: *Games > Add a Non-Steam Game to My Library*, browse to `PanzerDragoonEnhanced.exe` and add it.
3. In the shortcut's *Properties*:
   - *Compatibility*: force **Proton 11**.
   - *Launch options*: none needed.
   - *Controller*: the **Gamepad** layout.
4. Back in Gaming Mode, play.

## Controls

The *Standard* layout. The other one, and your own buttons, are in the menu under *Controls*.

| Action | Controller | Keyboard |
|---|---|---|
| Aim and steer | Left stick or D-pad | Arrow keys |
| Fire; hold and let go to lock on | A or RT | X |
| Look left / right | LB / RB or right stick | Z / C |
| Views 1, 2 and 3 | X, Y, B | A, S, D |
| Start, pause | Menu (Start) | Enter, F3 |
| Skip a film | A or Menu (Start) | Enter |
| **The menu** | | |
| Open / close | View (Back) | F10 |
| Move, change | D-pad or left stick | Arrow keys or mouse |
| Previous / next tab | LB / RB | Page Up / Page Down |
| **To compare** | | |
| Original picture / Modern Renderer | | Ctrl+F6 |

The keys can be changed on the game's own page: *Controls > Keys*. Esc closes the game.

**Controllers: XInput** (Xbox controllers and pads that act as one). For a PlayStation controller, add the game to Steam as
a non-Steam game with Steam Input on, or use DS4Windows, so that it appears as an Xbox controller.

## Settings

Press **View** (keyboard: F10) and change the tab with LB / RB. They are kept in the folder `game`: `panzerenhanced.ini`,
`panzercrt.ini` and the game's own `PANZERDG.INI`.

| | |
|---|---|
| **Game, Episodes** | |
| Start this episode again, title screen, quit | |
| Difficulty and episode | begin a new game at any of them |
| Invincible, fast game | the game's own cheats, off again at the next start |
| **Graphics** | |
| Renderer | *Modern Renderer*, or *Original (software)*: the picture of 1996 |
| Widescreen | on (default), or the original 16:10 |
| Energy bar and radar | at the sides (default) or in the middle |
| Anti-aliasing | off, 2x, 4x (default), 8x |
| Transparency | see-through, or *Saturn (mesh)* |
| Smooth motion | on (default), or the original 20 pictures a second |
| Texture filtering | for the world, the sprites, and the water and ground |
| Water and ground | full or original detail; ripples |
| **CRT** | the CRT filters and their settings |
| **Audio** | music and sound effects, 0 to 100% |
| **Controls** | layout, buttons, right stick, dead zone, up and down swapped |

## Known limits

- The title screen and the films are 16:10 pictures: black bars at the sides on a wide screen.
- Episode 0 runs as fast as the original did, which is very fast.
- Not yet played through from start to end. If something looks wrong, Ctrl+F6 shows the original picture: please open an issue.
- Images from Alcohol 120% (`.mds`) should work, but have not been tried with this game.

If something goes wrong, `game\panzer.log` often says why.

## How it works

`PanzerDragoonEnhanced.exe` copies the game's files from your CD image and makes a changed copy of `PANZERDG.EXE`; the CD's original
stays beside it as `panzerdg_cd.exe`. The game's own code still runs the show. It used to draw through DirectDraw (`ddraw.dll`); the
copy loads our DLL, `pdenh.dll`, instead. That takes over the game's drawing functions, draws the same things with Direct3D 11, and
makes all other changes in memory while the game runs. It is written in Rust. Nothing of the game itself is in this repository.

- **The launcher** (`launcher/`): the first-run window, the install, the changed bytes (`patches.rs`), and the start of the game.
- **The CD image** (`disc/`): reads `.cue`, `.ccd`, `.mds` and `.iso` images, their files and music tracks.
- **The Modern Renderer** (`dll/src/picture.rs`, `world.rs`, `plane.rs`, `gpu.rs`, `shader.hlsl`), and the movement in between the
  game's steps (`between.rs`).
- **The films** (`film.rs`, `indeo.rs`) and **the music** (`music.rs`).
- **The menu** (`menu.rs`, `overlay.rs`, `settings.rs`), **the controller** (`pad.rs`), **episodes and cheats** (`episodes.rs`).
- **The CRT filters** (`crt/`, `dll/src/crt_menu.rs`).

## Building from source

On Windows, with Rust (stable), Visual Studio 2022's C++ build tools and Git Bash:

```
rustup target add i686-pc-windows-msvc x86_64-pc-windows-msvc
sh build.sh
```

The program is `dist/PanzerDragoonEnhanced.exe`. `sh build.sh test` runs the tests, and `python release/make_zip.py` packs the zip.

The CRT shader library is not in this repository. The release has it inside; to build with it, make the file with the `srtool
crt-pack` tool of [racrally-recomp](https://github.com/framerateuk/racrally-recomp) and put it at `work/crt-shaders.pak`. Without it
everything else works, and the CRT tab says that it is missing.

## The earlier kit

This repository used to hold a set of Python scripts that prepared the game for dgVoodoo2 and ogg-winmm, and converted its films.
They are still here, under the tag [`python-kit`](../../tree/python-kit). This program does what they did, and needs none of that.

## Legal

This project contains **no part of the original game**: no game data and no executables. It installs and runs the copy you
provide.

*Panzer Dragoon* is © Sega. This project is not affiliated with or endorsed by Sega, or by the makers of the remake.

The code is released under the **GNU General Public License v3.0** ([LICENSE](LICENSE)).

## Credits

- **Team Andromeda** and **Sega**, for the original game.
- **Rick-Barber**, for [ScreamerRally-Recomp](https://github.com/Rick-Barber/ScreamerRally-Recomp): the menu and the CD
  image reader come from it.
- **mausimus**, for ShaderGlass, and the libretro shader authors (CRT filters).
- **Maxim Poliakovski** and the **FFmpeg** project: the film decoder is based on theirs.
- **claxon** and **flacenc**, the FLAC libraries used for the music.
- Developed with [Claude Code](https://claude.com/claude-code).
