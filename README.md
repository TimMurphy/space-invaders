# space-invaders
A Rust implementation of the classic Space Invaders

A re-creation of the 1978 arcade game, with its own window, input and sound code for each
operating system and no game or rendering libraries. See [SPEC.md](SPEC.md) for the full
specification.

## Status

| Platform        | Window   | Sound         |
| --------------- | -------- | ------------- |
| Linux (X11)     | Done     | ALSA          |
| Linux (Wayland) | Done     | ALSA          |
| Windows         | Win32\*  | WASAPI\*      |
| macOS           | Cocoa\*  | Core Audio\*  |

\* Builds and passes its tests on that operating system in CI, but hasn't been played on it
yet.

## Download

Ready-to-run builds for Linux, Windows and macOS are on the
[Releases page](https://github.com/TimMurphy/space-invaders/releases). No Rust needed.

- **Windows:** unzip and run `space-invaders.exe`. The build isn't code-signed, so
  SmartScreen may warn the first time. Choose **More info**, then **Run anyway**.
- **macOS:** unzip and open **Space Invaders.app**. It runs on Apple Silicon and Intel
  Macs. The app isn't notarised by Apple, so the first time, right-click it and choose
  **Open**. Or run `xattr -dr com.apple.quarantine "Space Invaders.app"` in Terminal.
- **Linux (x86-64):** extract and run `./space-invaders`. It needs ALSA's runtime library
  (`libasound2`), which almost every desktop has.

### Making a release

Set `version` in `Cargo.toml`, merge that, then tag `main` with the same version and push
the tag:

```sh
git tag v0.1.0
git push origin v0.1.0
```

The [Release workflow](.github/workflows/release.yml) builds all three, checks that the
tag matches `Cargo.toml`, and publishes the release with the downloads attached.

## Building and running (Linux)

You need [Rust](https://rustup.rs) and the ALSA development files:

```sh
sudo apt install libasound2-dev pkg-config   # Debian/Ubuntu
cargo run --release
```

The game uses Wayland when `WAYLAND_DISPLAY` is set and X11 otherwise. To force one:

```sh
cargo run --release -- --backend=x11       # or --backend=wayland
SPACE_INVADERS_BACKEND=x11 cargo run --release
```

## Building and running (Windows)

You need [Rust](https://rustup.rs) with the Visual Studio C++ build tools that rustup offers
to install. Then, from a terminal:

```sh
cargo run --release
```

Release builds don't open a console window. When started from a terminal, warnings still
appear there; fatal errors also show a message box.

## Building and running (macOS)

You need [Rust](https://rustup.rs) and the Xcode command line tools
(`xcode-select --install`). Then:

```sh
cargo run --release
```

The game opens in macOS's native fullscreen. Escape or Cmd+Q quits.

## Controls

| Key               | Action                               |
| ----------------- | ------------------------------------ |
| `,` (the `<` key) | Move left                            |
| `.` (the `>` key) | Move right                           |
| Space             | Fire                                 |
| `I`               | Insert coin (adds a credit)          |
| `S`               | Start 1-player game (uses 1 credit)  |
| `D`               | Start 2-player game (uses 2 credits) |
| Escape            | Quit                                 |

Keys are matched by position, so they're in the same place on any keyboard layout.

## Operator settings

The original's DIP switches live in a `settings` file next to the high score. It's created
with the defaults the first time the game runs:

| OS      | Settings file                                           |
| ------- | ------------------------------------------------------- |
| Linux   | `~/.local/share/space-invaders/settings`                |
| Windows | `%APPDATA%\space-invaders\settings`                     |
| macOS   | `~/Library/Application Support/space-invaders/settings` |

```
ships = 3          # 3, 4, 5 or 6
extra_ship = 1500  # 1500 or 1000
coin_info = on     # show the coin table on the insert-coin screen
```
