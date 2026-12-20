//! Linux: Wayland or X11 window, ALSA sound.

mod alsa;
mod wayland;
mod x11;

pub use alsa::run_audio;

use super::{Key, Result, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    X11,
    Wayland,
}

/// Picks the window system: the requested one if given, otherwise Wayland when
/// `WAYLAND_DISPLAY` is set and X11 when it isn't. Returns whether the choice was forced.
fn choose(requested: Option<&str>, wayland_display: Option<&str>) -> Result<(Backend, bool)> {
    match requested.map(str::to_ascii_lowercase).as_deref() {
        Some("x11") => Ok((Backend::X11, true)),
        Some("wayland") => Ok((Backend::Wayland, true)),
        Some(other) => Err(format!("unknown backend {other:?}; use \"x11\" or \"wayland\"").into()),
        None if wayland_display.is_some_and(|d| !d.is_empty()) => Ok((Backend::Wayland, false)),
        None => Ok((Backend::X11, false)),
    }
}

pub fn open_window(title: &str, requested: Option<&str>) -> Result<Box<dyn Window>> {
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();
    match choose(requested, wayland_display.as_deref())? {
        (Backend::X11, _) => Ok(Box::new(x11::X11Window::open(title)?)),
        (Backend::Wayland, true) => Ok(Box::new(wayland::WaylandWindow::open(title)?)),
        (Backend::Wayland, false) => match wayland::WaylandWindow::open(title) {
            Ok(w) => Ok(Box::new(w)),
            Err(e) => {
                eprintln!("space-invaders: Wayland failed ({e}); trying X11");
                Ok(Box::new(x11::X11Window::open(title)?))
            }
        },
    }
}

/// Maps a Linux evdev key code (physical key position) to a game control.
pub fn evdev_key(code: u32) -> Option<Key> {
    // Codes from linux/input-event-codes.h.
    match code {
        51 => Some(Key::Left),   // KEY_COMMA
        52 => Some(Key::Right),  // KEY_DOT
        57 => Some(Key::Fire),   // KEY_SPACE
        23 => Some(Key::Coin),   // KEY_I
        31 => Some(Key::Start1), // KEY_S
        32 => Some(Key::Start2), // KEY_D
        1 => Some(Key::Quit),    // KEY_ESC
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_follows_wayland_display() {
        assert_eq!(
            choose(None, Some("wayland-0")).unwrap(),
            (Backend::Wayland, false)
        );
        assert_eq!(choose(None, Some("")).unwrap(), (Backend::X11, false));
        assert_eq!(choose(None, None).unwrap(), (Backend::X11, false));
    }

    #[test]
    fn request_overrides_environment() {
        assert_eq!(
            choose(Some("x11"), Some("wayland-0")).unwrap(),
            (Backend::X11, true)
        );
        assert_eq!(
            choose(Some("Wayland"), None).unwrap(),
            (Backend::Wayland, true)
        );
        assert!(choose(Some("gdi"), None).is_err());
    }
}
