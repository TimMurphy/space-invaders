//! Linux: X11 window, ALSA sound.

mod alsa;
mod x11;

pub use alsa::run_audio;

use super::{Key, Result, Window};

pub fn open_window(title: &str) -> Result<Box<dyn Window>> {
    Ok(Box::new(x11::X11Window::open(title)?))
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
