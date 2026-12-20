# Space Invaders — Specification

A Rust implementation of the classic Space Invaders.

This is a living document, updated as requirements are provided.
Items marked **TBD** have not been decided yet.

## 1. Overview

- **Language:** Rust
- **Game:** Clone of the classic arcade game Space Invaders
- **Platform / target:** Native desktop on Linux, Windows and macOS
- **Rendering / framework:** None. No third-party rendering or game libraries; rendering, game loop and related systems are written from scratch.

## 2. Gameplay

Gameplay replicates the original 1978 Taito/Midway arcade game exactly: rules, timings, speeds, scoring and quirks. Where this spec and the original disagree, the original wins. The reference for exact behaviour is the original ROM's disassembly, e.g. Computer Archeology's annotated Space Invaders code.

Rules to replicate include (not exhaustive):

- **Formation:** 55 invaders in 5 rows of 11. The top row is worth 30 points, the next two rows 20 each, and the bottom two rows 10 each.
- **Movement:** the original moves one invader per frame, so the formation naturally speeds up as invaders are destroyed. The formation steps sideways, then drops down a row when it hits a screen edge.
- **Player shot:** only one player shot can be on screen at a time.
- **Invader shots:** three shot types (rolling, plunger, squiggly) with their original firing and targeting rules. The rolling shot aims at the player. At most one shot of each type is on screen at a time. Invaders fire faster as the player's score rises.
- **Mystery ship (UFO):** crosses the top band periodically. Its score (50/100/150/300) follows the original's shot-count table, not randomness.
- **Shields:** four shields that wear away pixel by pixel when hit by player shots, invader shots, or invaders passing through them.
- **Lives:** the player starts with 3 lives and gets an extra life at 1,500 points.
- **Game over:** when the player loses their last life, or when the invaders reach the player's row.
- **Waves:** clearing all 55 invaders starts a new wave, with the formation starting lower, following the original's cycle of starting heights.
- **Timing:** 60 Hz, matching the original's frame and interrupt timing.

### Arcade framing

- The original coin/credit system is included: inserting a coin adds a credit, and starting a game uses one.
- The original attract mode (demo screens and demo play) runs when no game is in progress.
- 1-player and 2-player games are supported, as in the original. In a 2-player game, players take turns: control passes to the other player each time the current player loses a life. Each player has their own score, lives, invader formation and shield state. Both players share the same controls.

### High score

- The high score is saved to disk and restored the next time the game starts. This is a deliberate change from the original, which lost it at power-off.
- It is stored in the OS's standard per-user data directory:
  - **Linux:** `$XDG_DATA_HOME/space-invaders/` (default `~/.local/share/space-invaders/`)
  - **Windows:** `%APPDATA%\space-invaders\`
  - **macOS:** `~/Library/Application Support/space-invaders/`
- A missing or corrupt high-score file is treated as a high score of 0, not as an error.

### Operator settings (DIP switches)

- The original's operator DIP switches are set in a plain-text `settings` file in the same per-user data folder as the high score. They can't be changed from inside the game, as on the original, where they were switches inside the cabinet.
- Settings, with the original's defaults:

  | Setting      | Values            | Default | Original switch |
  | ------------ | ----------------- | ------- | --------------- |
  | `ships`      | 3, 4, 5 or 6      | 3       | DIP3 + DIP5     |
  | `extra_ship` | 1500 or 1000      | 1500    | DIP6            |
  | `coin_info`  | on or off         | on      | DIP7            |

- `coin_info = off` hides the "*1 PLAYER  1 COIN" and "*2 PLAYERS 2 COINS" lines on the insert-coin screen.
- The format is `name = value` lines, with `#` comments. If the file is missing, the game creates it with the defaults and explanatory comments. Unknown settings and bad values are reported on stderr and that setting keeps its default.
- DIP4 (the board's power-on self-test) is not emulated. Tilt is out of scope (§6).

## 3. Controls

| Key               | Action                               |
| ----------------- | ------------------------------------ |
| `,` (the `<` key) | Move left                            |
| `.` (the `>` key) | Move right                           |
| Space             | Fire                                 |
| `I`               | Insert coin (adds a credit)          |
| `S`               | Start 1-player game (uses 1 credit)  |
| `D`               | Start 2-player game (uses 2 credits) |
| Escape            | Quit the game immediately            |

- Keys are matched by **physical position**, not by the character typed. The names above are the keys at those positions on a US QWERTY keyboard; on other layouts (AZERTY, Dvorak, etc.) the same physical keys are used, whatever their labels.

## 4. Visuals & Audio

### Visuals

- Internal resolution 224×256 (portrait), integer-scaled fullscreen with black bars (see §5).
- The game is drawn in monochrome (white on black). Colour comes only from a simulated overlay, like the coloured plastic strips on the original cabinet. Every lit pixel is tinted by the colour of the horizontal band it falls in:
  - **Top band (UFO/mystery ship area):** red
  - **Middle (invaders):** white
  - **Lower band (player cannon and shields):** green
  - **Bottom row (lives and credits):** green under the reserve-cannon icons on the left; white elsewhere
- The overlay is a fixed function of screen position, not a property of the sprite. A sprite changes colour as it moves between bands; for example, a bullet turns red as it passes through the top band.
- Provisional band boundaries (rows, y from the top; to be confirmed against the original cabinet):
  - **Red:** rows 32–63
  - **Green:** rows 184–239, plus rows 240–255 for x < 136 (the lives area)

### Audio

- Audio replicates the original arcade's sound set and triggers exactly:
  - Four-note descending "march" bass, whose tempo follows the original's table of invaders remaining, so it speeds up as invaders are destroyed
  - UFO (mystery ship) siren, looping while the UFO is on screen
  - Player shot
  - Invader hit
  - Player death
  - UFO hit
  - Extra life
- All sounds are **synthesized in code** at runtime, modelling the original's analog sound circuits. No recorded samples or audio files are bundled.
- No music beyond the march; this matches the original.

## 5. Technical Requirements

- Runs as a native desktop application on Linux, Windows and macOS.
- No third-party rendering or game libraries/engines. Rendering (e.g. drawing into a pixel framebuffer), the game loop, timing and input handling are self-written.
- Window creation and input use each OS's native window system directly, with a self-written platform layer per OS:
  - **Windows:** Win32
  - **macOS:** Cocoa (AppKit)
  - **Linux:** Both X11 and Wayland, each with its own native backend. The backend is chosen at runtime: Wayland if `WAYLAND_DISPLAY` is set, otherwise X11. If Wayland was chosen this way and fails to start, the game warns on stderr and falls back to X11. The `--backend=x11|wayland` command-line flag, or the `SPACE_INVADERS_BACKEND` environment variable, forces one backend with no fallback; the flag takes precedence.
- The game always runs fullscreen. There is no windowed mode, so no window decorations (title bar, borders) are drawn or required, including on Wayland.
- The game renders at a fixed internal resolution of 224×256 (width × height, portrait), matching the original arcade's rotated monitor. It is scaled up by the largest whole-number factor that fits the screen. The remaining space is filled with black bars (letterboxing/pillarboxing). No stretching or non-integer scaling.
- Audio output uses each OS's native audio API directly, with a self-written audio layer per OS:
  - **Windows:** WASAPI
  - **macOS:** Core Audio
  - **Linux:** ALSA only. On systems running PipeWire or PulseAudio, output goes through their ALSA compatibility layer. No native PipeWire/PulseAudio backends.
- If no audio device is available, or the audio system fails to start, the game runs silently. A warning is written to stderr, but the game does not stop or show an error.
- No windowing-abstraction or audio-abstraction crates (e.g. `winit`, `minifb`, `sdl2`, `cpal`, `rodio`).
- Other third-party crates are allowed, e.g. raw OS binding crates (`windows-sys`, `objc2`, `x11-dl`) or audio output.

## 6. Out of Scope

- **Tilt:** the cabinet's tilt switch and the original's tilt handling (ending the game with "TILT") are not implemented.

## 7. Open Questions

- Exact overlay band boundaries (rows), taken from the original cabinet. Provisional values are in §4.

## Changelog

- 2026-12-20 — Initial spec skeleton created.
- 2026-12-20 — Target set to native desktop. No rendering or game libraries; everything is self-written.
- 2026-12-20 — Supported OSes: Linux, Windows, macOS. Windows are created through each OS's native window system. Other third-party crates are allowed.
- 2026-12-20 — Linux supports both X11 and Wayland, each with its own native backend.
- 2026-12-20 — Linux backend selection: Wayland if `WAYLAND_DISPLAY` is set, otherwise X11, with an override. The game runs fullscreen, so no window decorations are needed.
- 2026-12-20 — No windowed mode. Scaling is integer-only with letterboxing.
- 2026-12-20 — Internal resolution set to 224×256 (portrait), matching the original.
- 2026-12-20 — Colour comes from simulated cabinet overlay strips: red top band, green lower band, white elsewhere.
- 2026-12-20 — Gameplay replicates the original arcade exactly. Controls: `,` left, `.` right, Space fire.
- 2026-12-20 — Added coin (`I`), start (`S`) and quit (Escape) keys. Keys are matched by physical position. Coin/credit system and attract mode are included. The high score is saved to disk.
- 2026-12-20 — Added 2-player alternating mode, started with `D`.
- 2026-12-20 — Audio replicates the original's sounds, synthesized in code (no samples).
- 2026-12-20 — Audio output is self-written per OS: WASAPI on Windows, Core Audio on macOS. No audio-abstraction crates.
- 2026-12-20 — Linux audio uses ALSA only.
- 2026-12-20 — The game runs silently if audio is unavailable.
- 2026-12-20 — Recorded provisional overlay band rows. Corrected the march description: its tempo follows the number of invaders left.
- 2026-12-20 — Linux backend override named: `--backend=x11|wayland` flag or `SPACE_INVADERS_BACKEND`. An automatically chosen Wayland backend falls back to X11 if it fails.
- 2026-12-20 — Added operator settings (the original's DIP switches: ships, extra-ship score, coin info), set in a `settings` file, not changeable in game.
- 2026-12-20 — Tilt is out of scope.
