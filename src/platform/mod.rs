//! Per-OS window, keyboard and audio layers, each written directly against the OS's own APIs.

use crate::game::Sfx;
use std::error::Error;
use std::sync::mpsc;
use std::thread;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{open_window, run_audio};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{open_window, run_audio};

#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub use win32::{init, open_window, report_fatal, run_audio};

/// Called first thing in main, before anything is printed.
#[cfg(not(windows))]
pub fn init() {}

/// Reports an error that stops the game.
#[cfg(not(windows))]
pub fn report_fatal(msg: &str) {
    eprintln!("space-invaders: {msg}");
}

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Game controls, identified by physical key position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Fire,
    Coin,
    Start1,
    Start2,
    Quit,
}

/// Which controls are held down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub left: bool,
    pub right: bool,
    pub fire: bool,
    pub coin: bool,
    pub start1: bool,
    pub start2: bool,
    pub quit: bool,
}

impl Keys {
    pub fn set(&mut self, key: Key, down: bool) {
        let slot = match key {
            Key::Left => &mut self.left,
            Key::Right => &mut self.right,
            Key::Fire => &mut self.fire,
            Key::Coin => &mut self.coin,
            Key::Start1 => &mut self.start1,
            Key::Start2 => &mut self.start2,
            Key::Quit => &mut self.quit,
        };
        *slot = down;
    }
}

/// A fullscreen window showing the game.
pub trait Window {
    /// Handles pending window events. Returns None once the window has been closed.
    fn pump(&mut self) -> Result<Option<Keys>>;
    /// Shows a frame: one byte per pixel of the 224x256 game screen.
    fn present(&mut self, px: &[u8]) -> Result<()>;
}

/// Sends sound requests to the audio thread.
pub struct Audio {
    tx: mpsc::Sender<Sfx>,
}

impl Audio {
    pub fn play(&self, s: Sfx) {
        let _ = self.tx.send(s);
    }
}

/// Starts sound output on its own thread. Fails if no audio device can be opened.
pub fn start_audio() -> std::result::Result<Audio, String> {
    let (tx, rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::channel();
    thread::Builder::new()
        .name("audio".into())
        .spawn(move || run_audio(rx, ready_tx))
        .map_err(|e| e.to_string())?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(Audio { tx }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("audio thread exited during start-up".into()),
    }
}
