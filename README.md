<img src="assets/icon.svg" width="104" align="right" alt="">

# CS2 Demo Viewer

Plays CS2 and CS:GO demos in 3D, in a program of its own. Maps, models, animations, sounds, weapon skins, stickers, charms, knives, gloves and agents are read from the CS2 installed on your computer. You can watch from any player's eyes, from a bodycam, or freely; search all your demos for highlights; and cut frag movies.

[한국어 설명](README.ko.md)

> Unofficial and not affiliated with Valve. Counter-Strike and CS2 are trademarks of Valve Corporation. **This repository holds no game files.** What the program makes from your game goes into `cache/`; it contains Valve's work, so do not share that folder.

The code is under the [MIT licence](LICENSE); what it builds on is listed in [THIRD_PARTY.md](THIRD_PARTY.md).

## What it does

- **Views:** first person, head, bodycam (with aiming over the sights), third person, free camera, and a small view of the opponent.
- **Dashboard:** scoreboard with ranks (competitive, Wingman and Premier, and what the match changed), ADR, KAST and rating, a 2D view, heatmaps, grenades, duels, weapons, economy, chat, export to CSV and JSON.
- **Highlights:** aces, clutches, kill streaks, no-scopes, wallbangs, prefires, peek kills and more, across all demos, by player, map, weapon, or an area you draw on the map. They play one after another, from demo to demo.
- **Frag movies:** scenes with their own camera, speed, slow motion, weather, text and skins; music with beat detection; depth of field and motion blur; export as a video up to 8K.
- **Picture:** volumetric smokes that bullets and grenades cut through, fire, water, weather, breaking glass and moving doors, and four levels of quality up to "Realistic".
- **Sound:** the game's own sounds, with optional ray tracing through walls and around corners.
- **Skins:** change the guns, knife, gloves and agent of any player in a demo. The demo file itself stays as it is.

## What you need

- Windows 10 or 11 (64-bit) and CS2 installed through Steam
- A graphics card with OpenGL 4.6. Developed and tested on one computer only, with an RTX 3070
- Free disk space: 0.5 to 3 GB for every map you open, and about 17% of the size of every demo
- [FFmpeg](https://ffmpeg.org) for exporting videos and reading music: `ffmpeg.exe` in a folder on the PATH, or in `C:\ffmpeg`

## Getting it

1. Download `cs2-demo-viewer-…-windows-x64.zip` from [Releases](https://github.com/RoTuSil/cs2-demo-viewer/releases/latest).
2. Unpack it into a folder of its own that you can write to (not `Program Files`), on a disk with enough room.
3. Start `bin/demoview.exe`.

The program is not signed, so Windows may warn about it; choose "More info" and "Run anyway".

You do not have to copy any game files. The program finds the CS2 that Steam installed and makes what it needs when you first start it. If it does not find it, set the environment variable `CS2_PATH` to the folder `Counter-Strike Global Offensive/game`.

## Building it yourself

This, too, is one double-click:

1. On GitHub press **Code → Download ZIP** and unpack it, or clone the repository.
2. Double-click **`build.cmd`**. It looks for the tools it needs, offers to install missing ones, builds the viewer and starts it.

The tools take up to 10 GB when none of them is there yet, most of it for Microsoft's C++ compiler. The first build took 4 minutes on an 8-core computer; expect longer on smaller ones. Afterwards open `bin/demoview.exe`.

### By hand

`build.cmd` needs these; with them installed you can also build in Git Bash:

- [Rust](https://rustup.rs) 1.95 or later, and "Desktop development with C++" from the Visual Studio Build Tools
- [Go](https://go.dev/dl) 1.25.6 or later
- [Git for Windows](https://git-scm.com)

```sh
git clone https://github.com/RoTuSil/cs2-demo-viewer.git
cd cs2-demo-viewer
sh build.sh
bin/demoview.exe
```

`sh build.sh viewer --quick` builds only the viewer, sooner and a little slower to run. `sh build.sh parsers` builds only what reads demos. `sh release/make.sh` makes the ZIP for a release.

## Using it

Start `bin/demoview.exe`. Drop a demo onto the window or choose one from the list. Demos in the replay folder of CS2 are listed by themselves; add other folders under "Folders". The language can be changed in the upper right corner of the first page.

The first time a demo is opened it is read completely, which takes a few seconds. A map is converted once, when it is first opened, and again after an update of CS2.

| Key | |
| --- | --- |
| Space | Play, pause |
| ← → | 5 seconds back or on (1 second with Shift) |
| , . | One tick back or on |
| P N | Previous, next round |
| [ ] | Previous, next highlight |
| 1 to 0 | Choose a player |
| V B J C F | First person, head, bodycam, third person, free camera (WASD, Q/E, Shift, drag the mouse) |
| Z | Aiming over the sights in the bodycam: off, when shooting, always |
| R | Small view of the opponent |
| X | See players behind walls |
| H | Hide everything but the picture |
| G | Quality |
| T | Weather |
| O | Depth of field |
| L | Lean with the speed to the side |
| Y | Ray-traced sound |
| K | Change skins |
| U | Settings: recoil, hands, light flares, kill marks |
| M | Frag movie editor |
| I | Repeat a part: press for the start, the end, and to stop |
| Enter | Go to a round, time or tick: `12`, `12 1:05`, `33000` |

### Frag movies

Add scenes with "Add" under "Find highlights", or press M while watching. Scenes, camera, speed and transitions are set under "Scene", everything else under "Whole movie". Movies are kept in `movies/`, videos in `movies/videos/`.

Exporting in 4K with motion blur takes long, because every picture is drawn 4 to 16 times. To look something over quickly, export in 1080p without motion blur. Films with a side longer than 4096 pixels are written as H.265, all others as H.264.

### Quality

"Fast" draws smaller and enlarges it. "Normal" is close to the game. "Finest" draws up to twice as large and adds reflections, softer shadows, and props and lamps that are not in the game's maps. "Realistic" adds the light of a real noon and the exposure of a camera; it does not try to look like CS2.

### Frames per second

Average over the same 15 seconds of a round on Dust II, and in brackets what 99% of the frames reach. Measured in December 2026 on a GeForce RTX 3070 (8 GB) and a Ryzen 7 5700X3D with 32 GB of RAM, without V-sync and with a few other programs open; normally the rate stops at that of your monitor. Other maps, smokes and weather change it.

| First person / bodycam | 1920×1080 | 2560×1440 | 3840×2160 |
| --- | --- | --- | --- |
| Fast | **255** (185) / **227** (137) | **208** (143) / **198** (154) | **175** (130) / **156** (120) |
| Normal | **219** (167) / **170** (130) | **181** (137) / **133** (98) | **129** (91) / **87** (58) |
| Finest | **86** (39) / **84** (49) | **82** (38) / **81** (32) | **77** (40) / **76** (54) |
| Realistic | **81** (46) / **79** (47) | **78** (40) / **76** (32) | **98** (74) / **67** (49) |

"Fast" draws at 70% of the size. "Finest" and "Realistic" choose their size as they go, up to twice as large, and leave out effects when that is still too slow. They aim for a steady rate, so their numbers say little about the resolution.

"Finest" and "Realistic" can take more than 8 GB of memory on large maps. When memory runs short the program lowers the quality by itself.

### Where things are kept

| | |
| --- | --- |
| `cache/` | Everything made from the game, and parsed demos. It can be deleted and is made again |
| `movies/`, `exports/` | Frag movies and videos, exported tables |
| `settings.json`, `view.json`, `lens.json`, `weather.json` | Your settings |
| `swaps.json`, `notes.json` | Changed skins, stars and notes |

None of these are part of the repository (see `.gitignore`). If the program ends unexpectedly, the reason is in `cache/crash.txt`.

## What differs from the game

- Demos hold no spread, so bullet holes appear where the player aimed. Pellets are scattered by the spread of the weapon.
- Keys are not recorded; they are worked out from the movement.
- Old demos are played on today's version of the map.
- Demos recorded before August 2025 do not say when somebody inspects a weapon.
- Viewmodel positions and crosshairs are only in recent CS2 demos; otherwise CS2's defaults are used.
- Agents of CS:GO that CS2 does not have appear as the default ones.
- Holographic stickers are drawn in a simplified way, and some of the newest gloves are paler than in the game.
- The bodycam, the head view, weather and the props of "Finest" do not exist in the game.

## How it is made

`native/` is the viewer, in Rust with OpenGL 4.6:

- `src/convert/` reads VPK archives, compiled resources and KV3 directly, and makes maps, collision, light probes, models, animations, skins, sounds and effects.
- `src/world.rs`, `gfx.rs`, `post.rs`, `shade.rs`, `lamps.rs` draw the map; `shaders/` holds the shaders.
- `src/actors.rs`, `anim.rs`, `action.rs`, `ragdoll.rs`, `recoil.rs`, `cuffs.rs` move the players and their weapons.
- `src/smoke.rs`, `fire.rs`, `shots.rs`, `weather.rs`, `zeus.rs`, `things.rs` are effects and things that break.
- `src/sound.rs`, `acoustics.rs` mix the sound and find its way by ray tracing.
- `src/library.rs` lists the demos and searches for highlights; `board.rs` and `tabs.rs` are the dashboard, `ranks.rs` the ranks on it.
- `src/movie.rs`, `studio.rs`, `film.rs`, `blur.rs` are frag movies.
- `src/lang.rs` holds the languages. Every text stands in the source in English and Korean: `tr!("Play", "재생")`.

`assets/icon.svg` is the icon; `icon.ico` holds it in nine sizes and goes into the program.

`parser/` reads demos, in Go, with [demoinfocs-golang](https://github.com/markus-wa/demoinfocs-golang): version 5 for CS2, version 4 for CS:GO. `cmd/csgo` is made from `cmd/cs2` by `gen-csgo.sh`.

The program has commands for checking things without its window, for example:

```sh
bin/demoview.exe --shots <demo id> 1280x720 <tick>,<player>,eyes out.png   # a moment as a picture; also head, body, chase
bin/demoview.exe --convert de_mirage     # convert a map
bin/demoview.exe --parse-all             # parse all demos
bin/demoview.exe --board all <demo id>   # the numbers of the dashboard
bin/demoview.exe --tables <folder> <demo id>   # the files that "Export" writes
bin/demoview.exe --names <word>...       # files of the game with these words in their names
```

The comments in `native/src/main.rs` describe the others.
