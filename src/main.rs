//! Space Invaders: a re-creation of the 1978 arcade game.

// Release builds on Windows don't open a console window of their own.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod game;
mod highscore;
mod platform;
mod settings;
mod synth;
mod video;

use game::screen::Screen;
use game::{Game, Input};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

const USAGE: &str = "usage: space-invaders [--backend=x11|wayland]

  --backend=NAME   Linux only: force the X11 or Wayland window system. By default
                   Wayland is used when WAYLAND_DISPLAY is set, otherwise X11.
                   The SPACE_INVADERS_BACKEND environment variable does the same.";

/// The window-system override from the command line, falling back to the environment.
fn parse_args(args: &[String], env_backend: Option<String>) -> Result<Option<String>, String> {
    let mut backend = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if let Some(v) = arg.strip_prefix("--backend=") {
            backend = Some(v.to_string());
        } else if arg == "--backend" {
            backend = Some(it.next().ok_or("--backend needs a value")?.clone());
        } else {
            return Err(format!("unknown argument {arg:?}"));
        }
    }
    Ok(backend.or(env_backend.filter(|v| !v.is_empty())))
}

fn main() -> ExitCode {
    platform::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let backend = match parse_args(&args, std::env::var("SPACE_INVADERS_BACKEND").ok()) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("space-invaders: {e}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match run(backend.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            platform::report_fatal(&e.to_string());
            ExitCode::FAILURE
        }
    }
}

fn run(backend: Option<&str>) -> platform::Result<()> {
    let hs_path = highscore::path();
    if hs_path.is_none() {
        eprintln!(
            "space-invaders: no data directory found; the high score won't be saved and default settings are used"
        );
    }
    let dips = match highscore::app_dir() {
        Some(dir) => {
            let path = dir.join(settings::FILE);
            let (dips, warnings) = settings::load(&path);
            for w in warnings {
                eprintln!("space-invaders: settings: {w} ({})", path.display());
            }
            dips
        }
        None => settings::Dips::default(),
    };
    let mut game = Game::new(hs_path.as_deref().map_or(0, highscore::load), dips);

    let mut window = platform::open_window("Space Invaders", backend)?;
    let audio = match platform::start_audio() {
        Ok(a) => Some(a),
        Err(e) => {
            eprintln!("space-invaders: no sound ({e}); running silently");
            None
        }
    };

    let mut screen = Screen::new();
    let mut next = Instant::now();
    loop {
        let Some(keys) = window.pump()? else { break };
        if keys.quit {
            break;
        }
        game.update(Input {
            left: keys.left,
            right: keys.right,
            fire: keys.fire,
            coin: keys.coin,
            start1: keys.start1,
            start2: keys.start2,
        });
        for s in game.drain_sounds() {
            if let Some(a) = &audio {
                a.play(s);
            }
        }
        if let (Some(score), Some(path)) = (game.take_hi_score_change(), &hs_path)
            && let Err(e) = highscore::save(path, score)
        {
            eprintln!(
                "space-invaders: couldn't save the high score to {}: {e}",
                path.display()
            );
        }
        game.render(&mut screen);
        window.present(&screen.px)?;

        // Fixed 60 Hz. If we fall far behind (e.g. the machine was suspended), resync.
        next += FRAME;
        let now = Instant::now();
        if next > now {
            thread::sleep(next - now);
        } else if now - next > FRAME * 6 {
            next = now;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_args;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn flag_forms_and_env_fallback() {
        assert_eq!(parse_args(&args(&[]), None), Ok(None));
        assert_eq!(
            parse_args(&args(&["--backend=x11"]), None),
            Ok(Some("x11".into()))
        );
        assert_eq!(
            parse_args(&args(&["--backend", "wayland"]), None),
            Ok(Some("wayland".into()))
        );
        assert_eq!(
            parse_args(&args(&[]), Some("x11".into())),
            Ok(Some("x11".into()))
        );
        assert_eq!(parse_args(&args(&[]), Some("".into())), Ok(None));
        // The flag beats the environment.
        assert_eq!(
            parse_args(&args(&["--backend=wayland"]), Some("x11".into())),
            Ok(Some("wayland".into()))
        );
    }

    #[test]
    fn bad_arguments() {
        assert!(parse_args(&args(&["--backend"]), None).is_err());
        assert!(parse_args(&args(&["--fast"]), None).is_err());
    }
}
