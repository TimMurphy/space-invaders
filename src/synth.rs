//! Sound synthesis. Every sound is generated in code, approximating the original's
//! analog sound circuits; no recordings are used.

use crate::game::Sfx;
use std::f32::consts::TAU;

/// A playing one-shot sound.
struct Voice {
    kind: Sfx,
    /// Seconds since the sound started.
    t: f32,
    phase: f32,
    lp: f32,
    hold: f32,
    hold_left: f32,
}

pub struct Synth {
    rate: f32,
    rng: u32,
    voices: Vec<Voice>,
    ufo_on: bool,
    ufo_level: f32,
    ufo_phase: f32,
    ufo_lfo: f32,
}

fn duration(kind: Sfx) -> f32 {
    match kind {
        Sfx::Shot => 0.35,
        Sfx::InvaderDie => 0.30,
        Sfx::PlayerDie => 1.4,
        Sfx::March(_) => 0.10, // held 4 frames ($1767) plus the circuit's ring-out
        Sfx::UfoHit => 1.0,
        Sfx::ExtraLife => 1.1,
        Sfx::UfoOn | Sfx::UfoOff => 0.0,
    }
}

/// The march's four descending bass notes (F#2, E2, D2, C#2).
const MARCH_HZ: [f32; 4] = [92.5, 82.4, 73.4, 69.3];

impl Synth {
    pub fn new(sample_rate: u32) -> Self {
        Synth {
            rate: sample_rate as f32,
            rng: 0x1234_5678,
            voices: Vec::new(),
            ufo_on: false,
            ufo_level: 0.0,
            ufo_phase: 0.0,
            ufo_lfo: 0.0,
        }
    }

    pub fn trigger(&mut self, s: Sfx) {
        match s {
            Sfx::UfoOn => self.ufo_on = true,
            Sfx::UfoOff => self.ufo_on = false,
            _ => {
                // Retriggering restarts the sound, as the hardware did.
                let same =
                    |v: &Voice| std::mem::discriminant(&v.kind) == std::mem::discriminant(&s);
                self.voices.retain(|v| !same(v));
                self.voices.push(Voice {
                    kind: s,
                    t: 0.0,
                    phase: 0.0,
                    lp: 0.0,
                    hold: 0.0,
                    hold_left: 0.0,
                });
            }
        }
    }

    fn noise(&mut self) -> f32 {
        // xorshift32
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Fills `out` with mono samples in -1.0..=1.0.
    pub fn render(&mut self, out: &mut [f32]) {
        let dt = 1.0 / self.rate;
        for sample in out.iter_mut() {
            let mut mix = 0.0;

            // UFO: a warbling siren that fades in and out to avoid clicks.
            let target = if self.ufo_on { 1.0 } else { 0.0 };
            self.ufo_level += (target - self.ufo_level) * 0.002;
            if self.ufo_level > 0.0005 {
                self.ufo_lfo = (self.ufo_lfo + 7.0 * dt).fract();
                let tri = 1.0 - (self.ufo_lfo * 2.0 - 1.0).abs();
                let hz = 380.0 + 520.0 * tri;
                self.ufo_phase = (self.ufo_phase + hz * dt).fract();
                let s = (self.ufo_phase * TAU).sin() + 0.3 * (self.ufo_phase * 2.0 * TAU).sin();
                mix += s * 0.22 * self.ufo_level;
            }

            let mut i = 0;
            while i < self.voices.len() {
                let n = self.noise();
                let v = &mut self.voices[i];
                let dur = duration(v.kind);
                let p = v.t / dur;
                let s = match v.kind {
                    Sfx::Shot => {
                        // A short hiss that darkens as it fades.
                        let a = 0.5 * (1.0 - p) + 0.03;
                        v.lp += a * (n - v.lp);
                        v.lp * (1.0 - p).powi(2) * 1.4
                    }
                    Sfx::InvaderDie => {
                        let hz = 700.0 * (0.18f32).powf(p);
                        v.phase = (v.phase + hz * dt).fract();
                        let sq = if v.phase < 0.5 { 1.0 } else { -1.0 };
                        (sq * 0.5 + n * 0.35) * (1.0 - p)
                    }
                    Sfx::PlayerDie => {
                        // Crackling noise that slows down: sample-and-hold at a falling rate.
                        if v.hold_left <= 0.0 {
                            v.hold = n;
                            v.hold_left = 1.0 / (3000.0 * (1.0 - p) + 200.0);
                        }
                        v.hold_left -= dt;
                        v.lp += 0.25 * (v.hold - v.lp);
                        v.lp * (1.0 - p) * 0.9
                    }
                    Sfx::March(note) => {
                        let hz = MARCH_HZ[note as usize % 4];
                        v.phase = (v.phase + hz * dt).fract();
                        let sq = if v.phase < 0.5 { 1.0 } else { -1.0 };
                        v.lp += 0.08 * (sq - v.lp);
                        v.lp * (-v.t * 18.0).exp() * 1.3
                    }
                    Sfx::UfoHit => {
                        // Rapid falling sweeps.
                        let sweep = (v.t * 9.0).fract();
                        let hz = 1300.0 - 900.0 * sweep;
                        v.phase = (v.phase + hz * dt).fract();
                        let sq = if v.phase < 0.5 { 1.0 } else { -1.0 };
                        let env = if p < 0.75 { 1.0 } else { (1.0 - p) * 4.0 };
                        sq * 0.25 * env
                    }
                    Sfx::ExtraLife => {
                        v.phase = (v.phase + 1050.0 * dt).fract();
                        let gate = if (v.t * 10.0).fract() < 0.55 {
                            1.0
                        } else {
                            0.0
                        };
                        (v.phase * TAU).sin() * 0.35 * gate * (1.0 - p * 0.5)
                    }
                    Sfx::UfoOn | Sfx::UfoOff => 0.0,
                };
                mix += s;
                v.t += dt;
                if v.t >= dur {
                    self.voices.swap_remove(i);
                } else {
                    i += 1;
                }
            }

            *sample = (mix * 0.8).tanh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_when_idle() {
        let mut s = Synth::new(48000);
        let mut buf = vec![1.0; 512];
        s.render(&mut buf);
        assert!(buf.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn every_sound_makes_bounded_noise_then_stops() {
        for sfx in [
            Sfx::Shot,
            Sfx::InvaderDie,
            Sfx::PlayerDie,
            Sfx::March(2),
            Sfx::UfoHit,
            Sfx::ExtraLife,
        ] {
            let mut s = Synth::new(48000);
            s.trigger(sfx);
            let mut buf = vec![0.0; 4800];
            s.render(&mut buf);
            assert!(buf.iter().any(|x| x.abs() > 0.01), "{sfx:?} silent");
            assert!(buf.iter().all(|x| x.abs() <= 1.0), "{sfx:?} clips");
            let mut rest = vec![0.0; 48000 * 2];
            s.render(&mut rest);
            assert!(s.voices.is_empty(), "{sfx:?} never ends");
        }
    }

    #[test]
    fn ufo_loops_until_stopped() {
        let mut s = Synth::new(48000);
        s.trigger(Sfx::UfoOn);
        let mut buf = vec![0.0; 48000 * 3];
        s.render(&mut buf);
        assert!(buf[48000 * 2..].iter().any(|x| x.abs() > 0.05));
        s.trigger(Sfx::UfoOff);
        s.render(&mut buf);
        assert!(buf[48000..].iter().all(|x| x.abs() < 0.001));
    }

    #[test]
    fn retrigger_replaces() {
        let mut s = Synth::new(48000);
        s.trigger(Sfx::March(0));
        s.trigger(Sfx::March(1));
        s.trigger(Sfx::Shot);
        assert_eq!(s.voices.len(), 2);
    }
}
