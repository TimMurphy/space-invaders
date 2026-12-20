//! Space Invaders: a re-creation of the 1978 arcade game.

mod game;
mod highscore;
mod platform;
mod synth;
mod video;

use game::screen::Screen;
use game::{Game, Input};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("space-invaders: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> platform::Result<()> {
    let hs_path = highscore::path();
    if hs_path.is_none() {
        eprintln!("space-invaders: no data directory found; the high score won't be saved");
    }
    let mut game = Game::new(hs_path.as_deref().map_or(0, highscore::load));

    let mut window = platform::open_window("Space Invaders")?;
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
