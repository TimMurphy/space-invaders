# History

How this project got from an empty repository to a working game in one day, 20 December
2026. Times are AEDT and come from the commits and pull requests. Steps that left neither
have no time; they're listed in order.

## Who did what

Everything here was done by Claude Code, an AI coding assistant. That covers the spec
text, all the code and tests, the ROM research, the testing, the commits and the pull
requests. Tim's part was answering Claude's questions, plus one-line go-aheads such as
"implement", "merge the pr" and "go ahead". Each design decision in the spec was Tim's
answer to a question Claude asked. Claude worked out how to build it and checked the
result.

## Morning: the specification

**10:05 — Initial commit.** An empty repository with a README, licence and Rust
`.gitignore`.

**Writing the spec.** [SPEC.md](SPEC.md) was built up one question at a time. Claude
asked a question and Tim answered it. Claude then recorded each answer in the spec and
its changelog. These were the decisions:

- **Platform:** native desktop on Linux, Windows and macOS, with no game or rendering
  libraries. Each OS's own window and sound system is called directly.
- **Linux:** both X11 and Wayland, chosen at start-up. There is a `--backend` override.
- **Display:** always fullscreen, no windowed mode. The original 224×256 resolution is
  enlarged by a whole number, with black bars.
- **Colour:** the original cabinet's coloured overlay strips.
- **Gameplay:** an exact copy of the 1978 arcade game. Where the spec and the original
  disagree, the original wins.
- **Controls:** `,` and `.` to move, Space to fire, `I` to insert a coin, `S` and `D` to
  start a 1- or 2-player game, Escape to quit. Keys are matched by physical position.
- **Arcade extras:** coins and credits, the attract mode and 2-player alternating play.
  The high score is saved between sessions.
- **Sound:** the original's sounds, generated in code with no recordings. It uses WASAPI
  on Windows, Core Audio on macOS and ALSA only on Linux. If no sound device is
  available, the game runs silently.

**10:52 — Spec committed** (`8ae3964`) and pushed to GitHub.

**GitHub set-up.** The repository was switched to SSH. A branch rule was added so that
`main` only changes through pull requests, with force-pushes and deletion blocked.

## Late morning: building it, one platform at a time

**Rust installed** with rustup, plus the Windows and macOS targets so their code could be
type-checked on Linux.

**11:17 — [#1](https://github.com/TimMurphy/space-invaders/pull/1) The game on Linux
(X11 + ALSA), merged 11:25.**
- **What it included:** the whole game: the invader formation, three invader shot types,
  the mystery ship, shields, scoring, waves, the attract mode with a demo, 2-player play
  and the saved high score. Also the sound synthesizer, the overlay colours and the
  scaling. The X11 window talks to the X protocol directly.
- **How it was tested:** in a nested X server (Xephyr), driven by simulated key presses.

**11:34 — [#2](https://github.com/TimMurphy/space-invaders/pull/2) Native Wayland,
merged 11:37.**
- **What it included:** a fullscreen xdg-shell window drawn into shared-memory buffers,
  with HiDPI scaling. At start-up the game picks Wayland when `WAYLAND_DISPLAY` is set,
  otherwise X11. If an automatic Wayland start fails, it falls back to X11.
- **How it was tested:** against Weston, unpacked but not installed, running inside
  Xephyr.

**11:41 — [#3](https://github.com/TimMurphy/space-invaders/pull/3) Windows (Win32 +
WASAPI), merged 11:44.**
- **What it included:** a borderless fullscreen window that is DPI aware. Keys are read
  by scan code. Sound uses event-driven WASAPI.
- **How it was tested:** type-checked only; it couldn't be run here.

**11:48 — [#4](https://github.com/TimMurphy/space-invaders/pull/4) macOS (Cocoa + Core
Audio), merged 11:49.**
- **What it included:** native fullscreen, with frames shown as Core Graphics images.
  Keys are read by virtual key code. Sound uses an AudioQueue.
- **How it was tested:** type-checked only; it couldn't be run here.

## Midday: matching the original arcade game

**Checking against the ROM.** The game was compared with Computer Archeology's annotated
disassembly of the original code. The checking was split into five areas: the invader
formation, the player and its shot, the invader shots, the mystery ship, and game flow
with screen layout. Every finding had to cite the original code, and the citations were
spot-checked. Sprite and font data was read directly from the ROM bytes.

**12:05 — [#5](https://github.com/TimMurphy/space-invaders/pull/5) Gameplay, layout and
graphics matched to the ROM, merged 12:06.**
- **Graphics:** every sprite and the font now come from the ROM data.
- **Timing:** the formation's edge detection and the player's hidden start delay now
  match the original. So do the invader fire delay and reload rule, and the mystery
  ship's countdown, direction and scoring.
- **Screens:** death and turn timings, screen positions and attract-mode timing all
  match.

**12:12 — [#6](https://github.com/TimMurphy/space-invaders/pull/6) Animated attract-mode
variants, merged 12:15.** These alternate with the plain ones, as in the original:
- An invader fixes the upside-down Y in "PLAY".
- An invader shoots the extra C in "INSERT CCOIN".

**12:28 — [#7](https://github.com/TimMurphy/space-invaders/pull/7) Operator settings,
merged 12:28.** The original's DIP switches are now set in a `settings` file: ships 3–6,
the extra ship at 1500 or 1000, and coin info on or off.

**12:32 — [#8](https://github.com/TimMurphy/space-invaders/pull/8) Spec: tilt is out of
scope.**

**12:35 — [#9](https://github.com/TimMurphy/space-invaders/pull/9) Spec: overlay band
rows confirmed.** This closed the spec's last open question.

## Early afternoon: continuous integration

**12:38 — [#10](https://github.com/TimMurphy/space-invaders/pull/10) CI on Linux, Windows
and macOS, merged 12:48.**
- **What it does:** on every pull request and every push to `main`, it checks formatting,
  runs clippy (warnings as errors), runs the tests and makes a release build on each OS.
  The builds are uploaded so they can be downloaded.
- **First run:** every job failed at checkout. This repository uses SHA-256 object IDs,
  which `actions/checkout` can't fetch, so it was replaced with a manual checkout
  (12:39).
- **Result:** this was the first build, link and test on real Windows and macOS. It
  passed.

**Required checks.** All three CI checks are now required before anything can merge into
`main`.

**12:53 — [#11](https://github.com/TimMurphy/space-invaders/pull/11) This history,
merged 12:58.** It was the first pull request merged with the CI checks required.

## Early afternoon: the first release

**13:01 — [#12](https://github.com/TimMurphy/space-invaders/pull/12) Release workflow,
merged 13:04.**
- **What it does:** pushing a version tag builds the game on each OS and publishes a
  GitHub release that anyone can download from, without a GitHub account. The tag must
  match the version in `Cargo.toml`.
- **The downloads:** a Linux `.tar.gz`, built on Ubuntu 22.04 to work on older
  distributions; a Windows `.zip`; and a universal macOS **Space Invaders.app** for Apple
  Silicon and Intel, ad-hoc signed so it runs.
- **How it was tested:** the pull request ran the full packaging without publishing. That
  confirmed the macOS app contains both architectures and that its signature verifies.
- **Not signed:** the builds aren't code-signed or notarised, so Windows and macOS warn
  the first time. The README explains how to get past that.

**13:06 — Tag `v0.1.0` pushed** on `main` (`5be4565`).

**13:08 — [Space Invaders v0.1.0](https://github.com/TimMurphy/space-invaders/releases/tag/v0.1.0)
published.** The release workflow built all three packages and published the release
with them attached:

| Download | Size |
| -------- | ---- |
| `space-invaders-v0.1.0-linux-x86_64.tar.gz` | 540 KB |
| `space-invaders-v0.1.0-windows-x86_64.zip` | 159 KB |
| `space-invaders-v0.1.0-macos-universal.zip` | 529 KB |

## Where things stand

- **Released:** [v0.1.0](https://github.com/TimMurphy/space-invaders/releases/tag/v0.1.0)
  can be downloaded for Linux, Windows and macOS.
- **Done:** every requirement in the spec is implemented. The spec has no open questions.
- **Not yet tried on real hardware:** Windows and macOS have been built and tested by CI
  but never played. The sound hasn't been listened to on any platform. Wayland hasn't
  been tried on GNOME or KDE.
- **Known small differences from the original ROM:**
  - one fire attempt per invader shot cycle, where the original makes two;
  - one bug in the original isn't reproduced;
  - two rare two-player edge cases;
  - the board's self-test isn't emulated.
