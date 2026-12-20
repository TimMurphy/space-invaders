//! Sound output through Core Audio's AudioQueue (AudioToolbox), declared directly.
//!
//! The queue calls back on its own thread whenever a buffer has played; the callback
//! drains pending sound requests, renders the next buffer and re-queues it.

use crate::game::Sfx;
use crate::synth::Synth;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

const RATE: u32 = 48000;
const CHANNELS: u32 = 2;
const BYTES_PER_FRAME: u32 = CHANNELS * 4;
/// Frames per buffer: about 10.7 ms each, three in flight.
const FRAMES: u32 = 512;
const BUFFERS: usize = 3;

const K_AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
const K_AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
const K_AUDIO_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;

#[repr(C)]
struct AudioStreamBasicDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioQueueBuffer {
    audio_data_bytes_capacity: u32,
    audio_data: *mut c_void,
    audio_data_byte_size: u32,
    user_data: *mut c_void,
    packet_description_capacity: u32,
    packet_descriptions: *mut c_void,
    packet_description_count: u32,
}

type AudioQueueRef = *mut c_void;
type AudioQueueBufferRef = *mut AudioQueueBuffer;
type OSStatus = i32;
type OutputCallback = unsafe extern "C" fn(*mut c_void, AudioQueueRef, AudioQueueBufferRef);

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioQueueNewOutput(
        format: *const AudioStreamBasicDescription,
        callback: OutputCallback,
        user_data: *mut c_void,
        run_loop: *const c_void,
        run_loop_mode: *const c_void,
        flags: u32,
        out_queue: *mut AudioQueueRef,
    ) -> OSStatus;
    fn AudioQueueAllocateBuffer(
        queue: AudioQueueRef,
        byte_size: u32,
        out_buffer: *mut AudioQueueBufferRef,
    ) -> OSStatus;
    fn AudioQueueEnqueueBuffer(
        queue: AudioQueueRef,
        buffer: AudioQueueBufferRef,
        num_packet_descs: u32,
        packet_descs: *const c_void,
    ) -> OSStatus;
    fn AudioQueueStart(queue: AudioQueueRef, start_time: *const c_void) -> OSStatus;
    fn AudioQueueStop(queue: AudioQueueRef, immediate: u8) -> OSStatus;
    fn AudioQueueDispose(queue: AudioQueueRef, immediate: u8) -> OSStatus;
}

struct Shared {
    synth: Synth,
    rx: Receiver<Sfx>,
    mono: Vec<f32>,
    /// The game has gone; stop.
    done: bool,
}

/// Renders one buffer's worth of sound into `buf` and queues it.
unsafe extern "C" fn fill(user: *mut c_void, queue: AudioQueueRef, buf: AudioQueueBufferRef) {
    // SAFETY: `user` is the Mutex<Shared> owned by run_audio, which outlives the queue;
    // `buf` is a buffer the queue allocated with room for FRAMES stereo f32 frames.
    unsafe {
        let shared = &*user.cast::<Mutex<Shared>>();
        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match s.rx.try_recv() {
                Ok(sfx) => s.synth.trigger(sfx),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    s.done = true;
                    break;
                }
            }
        }
        let frames = ((*buf).audio_data_bytes_capacity / BYTES_PER_FRAME) as usize;
        let Shared { synth, mono, .. } = &mut *s;
        mono.resize(frames, 0.0);
        synth.render(mono);
        let out = std::slice::from_raw_parts_mut(
            (*buf).audio_data.cast::<f32>(),
            frames * CHANNELS as usize,
        );
        for (frame, &v) in out
            .as_chunks_mut::<{ CHANNELS as usize }>()
            .0
            .iter_mut()
            .zip(mono.iter())
        {
            frame.fill(v);
        }
        (*buf).audio_data_byte_size = frames as u32 * BYTES_PER_FRAME;
        AudioQueueEnqueueBuffer(queue, buf, 0, std::ptr::null());
    }
}

fn check(status: OSStatus, what: &str) -> Result<(), String> {
    if status == 0 {
        Ok(())
    } else {
        Err(format!("Core Audio: {what} failed ({status})"))
    }
}

/// Runs the audio thread: reports start-up success on `ready`, then plays until the
/// sending side of `rx` is dropped.
pub fn run_audio(rx: Receiver<Sfx>, ready: Sender<Result<(), String>>) {
    let shared = Box::new(Mutex::new(Shared {
        synth: Synth::new(RATE),
        rx,
        mono: Vec::new(),
        done: false,
    }));
    let user = (&*shared as *const Mutex<Shared>)
        .cast_mut()
        .cast::<c_void>();
    let format = AudioStreamBasicDescription {
        sample_rate: RATE as f64,
        format_id: K_AUDIO_FORMAT_LINEAR_PCM,
        format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT | K_AUDIO_FORMAT_FLAG_IS_PACKED,
        bytes_per_packet: BYTES_PER_FRAME,
        frames_per_packet: 1,
        bytes_per_frame: BYTES_PER_FRAME,
        channels_per_frame: CHANNELS,
        bits_per_channel: 32,
        reserved: 0,
    };

    let mut queue: AudioQueueRef = std::ptr::null_mut();
    // SAFETY: every pointer passed is valid; `shared` outlives the queue (disposed below).
    let started = unsafe {
        (|| {
            // No run loop: the queue calls back on its own internal thread.
            check(
                AudioQueueNewOutput(
                    &format,
                    fill,
                    user,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    &mut queue,
                ),
                "AudioQueueNewOutput",
            )?;
            for _ in 0..BUFFERS {
                let mut buf: AudioQueueBufferRef = std::ptr::null_mut();
                check(
                    AudioQueueAllocateBuffer(queue, FRAMES * BYTES_PER_FRAME, &mut buf),
                    "AudioQueueAllocateBuffer",
                )?;
                fill(user, queue, buf); // prime with silence
            }
            check(AudioQueueStart(queue, std::ptr::null()), "AudioQueueStart")
        })()
    };
    if let Err(e) = started {
        if !queue.is_null() {
            // SAFETY: the queue was created above and isn't used afterwards.
            unsafe { AudioQueueDispose(queue, 1) };
        }
        let _ = ready.send(Err(e));
        return;
    }
    let _ = ready.send(Ok(()));

    // The callback does the work; this thread just waits for the game to finish.
    while !shared.lock().unwrap_or_else(|e| e.into_inner()).done {
        thread::sleep(Duration::from_millis(50));
    }
    // SAFETY: stop and free the queue before `shared` is dropped.
    unsafe {
        AudioQueueStop(queue, 1);
        AudioQueueDispose(queue, 1);
    }
    drop(shared);
}
