# space-invaders
A Rust implementation of the classic Space Invaders

A re-creation of the 1978 arcade game, with its own window, input and sound code for each
operating system and no game or rendering libraries. See [SPEC.md](SPEC.md) for the full
specification.

## Status

| Platform        | Window   | Sound    |
| --------------- | -------- | -------- |
| Linux (X11)     | Done     | ALSA     |
| Linux (Wayland) | Not yet* | ALSA     |
| Windows         | Not yet  | Not yet  |
| macOS           | Not yet  | Not yet  |

\* On Wayland desktops the game currently runs through XWayland.

## Building and running (Linux)

You need [Rust](https://rustup.rs) and the ALSA development files:

```sh
sudo apt install libasound2-dev pkg-config   # Debian/Ubuntu
cargo run --release
```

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
