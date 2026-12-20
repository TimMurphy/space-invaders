//! Sound output through ALSA. On PipeWire or PulseAudio systems this goes through their
//! ALSA compatibility layer.

use crate::game::Sfx;
use crate::synth::Synth;
use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

const RATE: u32 = 48000;
const PERIOD: i64 = 512;

fn open() -> Result<(PCM, u32, usize), alsa::Error> {
    let pcm = PCM::new("default", Direction::Playback, false)?;
    let (rate, channels) = {
        let hw = HwParams::any(&pcm)?;
        hw.set_access(Access::RWInterleaved)?;
        hw.set_format(Format::S16LE)?;
        let channels = hw.set_channels_near(1)?;
        hw.set_rate(RATE, ValueOr::Nearest)?;
        hw.set_period_size_near(PERIOD, ValueOr::Nearest)?;
        hw.set_buffer_size_near(PERIOD * 4)?;
        pcm.hw_params(&hw)?;
        (hw.get_rate()?, channels as usize)
    };
    pcm.prepare()?;
    Ok((pcm, rate, channels))
}

/// Runs the audio thread: reports start-up success on `ready`, then plays until the
/// sending side of `rx` is dropped.
pub fn run_audio(rx: Receiver<Sfx>, ready: Sender<Result<(), String>>) {
    let (pcm, rate, channels) = match open() {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(format!("ALSA: {e}")));
            return;
        }
    };
    let io = match pcm.io_i16() {
        Ok(io) => io,
        Err(e) => {
            let _ = ready.send(Err(format!("ALSA: {e}")));
            return;
        }
    };
    let _ = ready.send(Ok(()));

    let mut synth = Synth::new(rate);
    let mut mono = vec![0.0f32; PERIOD as usize];
    let mut out = vec![0i16; PERIOD as usize * channels];
    loop {
        loop {
            match rx.try_recv() {
                Ok(s) => synth.trigger(s),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        synth.render(&mut mono);
        for (frame, &s) in out.chunks_mut(channels).zip(&mono) {
            frame.fill((s * i16::MAX as f32) as i16);
        }
        // Blocks until there is room, which paces this loop.
        if let Err(e) = io.writei(&out)
            && pcm.try_recover(e, true).is_err()
        {
            eprintln!("space-invaders: ALSA playback failed; continuing without sound");
            // Keep draining requests so the game never blocks.
            while rx.recv().is_ok() {}
            return;
        }
    }
}
