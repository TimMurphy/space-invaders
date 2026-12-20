//! Sound output through WASAPI (shared mode, event driven).

use crate::game::Sfx;
use crate::synth::Synth;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient,
    IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const RATE: u32 = 48000;
const CHANNELS: usize = 2;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
/// Requested buffer length, in 100 ns units (30 ms).
const BUFFER_HNS: i64 = 300_000;

struct Stream {
    client: IAudioClient,
    render: IAudioRenderClient,
    event: HANDLE,
    frames: u32,
}

/// Opens the default output device for 48 kHz stereo float samples. Windows converts to
/// the device's own format if it differs.
unsafe fn open() -> windows::core::Result<Stream> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let block = (CHANNELS * size_of::<f32>()) as u16;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * block as u32,
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            BUFFER_HNS,
            0,
            &format,
            None,
        )?;
        let event = CreateEventW(None, false, false, None)?;
        client.SetEventHandle(event)?;
        let frames = client.GetBufferSize()?;
        let render: IAudioRenderClient = client.GetService()?;
        client.Start()?;
        Ok(Stream {
            client,
            render,
            event,
            frames,
        })
    }
}

/// Fills whatever space the device has free. Returns false once the game has gone.
unsafe fn feed(
    s: &Stream,
    synth: &mut Synth,
    mono: &mut Vec<f32>,
    rx: &Receiver<Sfx>,
) -> windows::core::Result<bool> {
    loop {
        match rx.try_recv() {
            Ok(sfx) => synth.trigger(sfx),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => return Ok(false),
        }
    }
    unsafe {
        let free = s.frames - s.client.GetCurrentPadding()?;
        if free == 0 {
            return Ok(true);
        }
        mono.resize(free as usize, 0.0);
        synth.render(mono);
        let data = s.render.GetBuffer(free)?.cast::<f32>();
        // SAFETY: GetBuffer returned room for `free` frames of CHANNELS f32 samples.
        let out = std::slice::from_raw_parts_mut(data, free as usize * CHANNELS);
        for (frame, &v) in out
            .as_chunks_mut::<CHANNELS>()
            .0
            .iter_mut()
            .zip(mono.iter())
        {
            frame.fill(v);
        }
        s.render.ReleaseBuffer(free, 0)?;
    }
    Ok(true)
}

/// Runs the audio thread: reports start-up success on `ready`, then plays until the
/// sending side of `rx` is dropped.
pub fn run_audio(rx: Receiver<Sfx>, ready: Sender<Result<(), String>>) {
    // SAFETY: COM is initialised for this thread only and torn down at the end.
    unsafe {
        if let Err(e) = CoInitializeEx(None, COINIT_MULTITHREADED).ok() {
            let _ = ready.send(Err(format!("WASAPI: {e}")));
            return;
        }
        let stream = match open() {
            Ok(s) => s,
            Err(e) => {
                let _ = ready.send(Err(format!("WASAPI: {e}")));
                CoUninitialize();
                return;
            }
        };
        let _ = ready.send(Ok(()));

        let mut synth = Synth::new(RATE);
        let mut mono = Vec::new();
        loop {
            // Woken when the device wants more; the timeout keeps sound requests flowing.
            WaitForSingleObject(stream.event, 100);
            match feed(&stream, &mut synth, &mut mono, &rx) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    // e.g. the device was unplugged.
                    eprintln!(
                        "space-invaders: WASAPI playback failed ({e}); continuing without sound"
                    );
                    while rx.recv().is_ok() {}
                    break;
                }
            }
        }
        let _ = stream.client.Stop();
        let _ = CloseHandle(stream.event);
        drop(stream);
        CoUninitialize();
    }
}
