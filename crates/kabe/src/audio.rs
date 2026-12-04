//! The sound the computer plays: captured while a wallpaper reads it, and analysed once for
//! all monitors.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::{Duration, Instant};

use tidewarp::audio::{Audio, FFT_BINS, FftSmoothing};

/// The width of the audio texture: the spectrum bins in row 0, the waveform in row 1.
pub const BINS: u32 = FFT_BINS as u32;

/// The sound of one moment, as a wallpaper reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// The `audio` and `audio_att` uniforms: bass, mid, treble and their mean, then the same
    /// four smoothed. 1 is normal loudness and 0 silence, as in MilkDrop.
    pub levels: [f32; 8],
    /// The audio texture, two rows of [`BINS`] bytes: the spectrum from 20 Hz to 20 kHz on a
    /// log scale, then the newest waveform with 128 for zero, as on Shadertoy.
    pub texture: Vec<u8>,
}

impl Frame {
    /// No sound.
    #[must_use]
    pub fn silent() -> Self {
        let mut texture = vec![0; 2 * BINS as usize];
        texture[BINS as usize..].fill(128);
        Self {
            levels: [0.0; 8],
            texture,
        }
    }
}

/// A wallpaper read the sound since the capture thread last looked.
static ASKED: AtomicBool = AtomicBool::new(false);

/// Captured samples that the analysis has not read yet.
static SAMPLES: Mutex<Samples> = Mutex::new(Samples {
    data: VecDeque::new(),
    channels: 2,
    rate: 44_100,
    at: None,
});

/// The analysis and its last result.
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Two monitors that draw within this time share one analysis.
const SHARED: Duration = Duration::from_millis(4);

/// The capture stops when no wallpaper read the sound for one to two of these.
const IDLE: Duration = Duration::from_secs(1);

/// Samples kept for the analysis at most: half a second of stereo at 48 kHz.
const KEPT: usize = 48_000;

/// No samples for this long is silence. A WASAPI loopback sends nothing while nothing plays.
const QUIET: Duration = Duration::from_millis(100);

struct Samples {
    data: VecDeque<f32>,
    channels: u8,
    rate: u32,
    /// When the capture sent samples last.
    at: Option<Instant>,
}

struct State {
    audio: Audio,
    smoothing: FftSmoothing,
    at: Instant,
    frame: Arc<Frame>,
}

/// The sound at this moment. The first call starts the capture, so a wallpaper that reads no
/// sound costs nothing, and the capture stops again a second or two after the last call.
#[must_use]
pub fn now() -> Arc<Frame> {
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("kabe-audio".to_string())
            .spawn(listen);
    });
    ASKED.store(true, Ordering::Relaxed);
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let state = state.get_or_insert_with(|| State {
        audio: Audio::default(),
        // MilkDrop's defaults for `FFTAttack` and `FFTDecay`.
        smoothing: FftSmoothing::new(0.5, 0.7),
        at: Instant::now(),
        frame: Arc::new(Frame::silent()),
    });
    let elapsed = state.at.elapsed();
    if elapsed >= SHARED {
        state.at = Instant::now();
        let mut samples = SAMPLES.lock().unwrap_or_else(PoisonError::into_inner);
        let (channels, rate) = (samples.channels, samples.rate);
        let mut data: Vec<f32> = samples.data.drain(..).collect();
        if samples.at.is_none_or(|at| at.elapsed() > QUIET) {
            let frames = (elapsed.as_secs_f64() * f64::from(rate)) as usize;
            data.resize(frames.min(KEPT) * usize::from(channels), 0.0);
        }
        drop(samples);
        state.audio.push(&data, channels, rate);
        state.audio.analyze(elapsed.as_secs_f64().min(0.25));
        state.smoothing.update(state.audio.fft_levels());
        state.frame = Arc::new(frame(&state.audio, &state.smoothing));
    }
    Arc::clone(&state.frame)
}

fn frame(audio: &Audio, smoothing: &FftSmoothing) -> Frame {
    let l = audio.levels();
    let mean = |a: f64, b: f64, c: f64| ((a + b + c) / 3.0) as f32;
    let levels = [
        l.bass as f32,
        l.mid as f32,
        l.treb as f32,
        mean(l.bass, l.mid, l.treb),
        l.bass_att as f32,
        l.mid_att as f32,
        l.treb_att as f32,
        mean(l.bass_att, l.mid_att, l.treb_att),
    ];
    let mut wave = vec![0.0; BINS as usize];
    audio.waveform(0, &mut wave);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let texture = smoothing
        .values()
        .iter()
        .map(|&v| byte(v))
        .chain(wave.iter().map(|&s| byte(s * 0.5 + 0.5)))
        .collect();
    Frame { levels, texture }
}

/// Adds interleaved samples from the capture.
fn push(data: &[f32], channels: u8, rate: u32) {
    let mut samples = SAMPLES.lock().unwrap_or_else(PoisonError::into_inner);
    if (samples.channels, samples.rate) != (channels, rate) {
        samples.data.clear();
        (samples.channels, samples.rate) = (channels, rate);
    }
    samples.data.extend(data);
    samples.at = Some(Instant::now());
    let excess = samples.data.len().saturating_sub(KEPT);
    samples.data.drain(..excess);
}

/// Opens the capture while wallpapers read the sound, and closes it when they stop.
fn listen() {
    let mut told = None;
    loop {
        while !ASKED.swap(false, Ordering::Relaxed) {
            std::thread::sleep(IDLE / 4);
        }
        let stream = match capture::open() {
            Ok(stream) => stream,
            Err(error) => {
                if told.as_ref() != Some(&error) {
                    eprintln!("kabe: no sound to react to: {error}");
                    told = Some(error);
                }
                std::thread::sleep(IDLE * 5);
                continue;
            }
        };
        told = None;
        loop {
            std::thread::sleep(IDLE);
            if !ASKED.swap(false, Ordering::Relaxed) || stream.stale() {
                break;
            }
        }
    }
}

/// The capture of Windows: a WASAPI loopback of the default output.
#[cfg(windows)]
mod capture {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{Device, ErrorKind, SampleFormat};

    pub struct Stream {
        _stream: cpal::Stream,
        /// The name of the output it listens to.
        output: String,
        failed: Arc<AtomicBool>,
    }

    pub fn open() -> Result<Stream, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        if config.sample_format() != SampleFormat::F32 {
            return Err(format!("the output has {} samples", config.sample_format()));
        }
        let channels = u8::try_from(config.channels()).map_err(|e| e.to_string())?;
        let rate = config.sample_rate();
        let failed = Arc::new(AtomicBool::new(false));
        let fail = Arc::clone(&failed);
        let stream = device
            .build_input_stream(
                config.config(),
                move |data: &[f32], _: &cpal::InputCallbackInfo| super::push(data, channels, rate),
                // A loopback reports an overrun soon after it opens, and plays on.
                move |e: cpal::Error| {
                    if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                        fail.store(true, Ordering::Relaxed);
                    }
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Stream {
            _stream: stream,
            output: name(&device),
            failed,
        })
    }

    impl Stream {
        /// The stream failed, or the default output is another one now.
        pub fn stale(&self) -> bool {
            let output = cpal::default_host().default_output_device();
            self.failed.load(Ordering::Relaxed) || output.is_none_or(|d| name(&d) != self.output)
        }
    }

    fn name(device: &Device) -> String {
        device
            .description()
            .map_or_else(|_| String::new(), |d| d.name().to_string())
    }
}

/// The capture of Linux: the monitor of the default output, through PulseAudio or
/// pipewire-pulse.
#[cfg(target_os = "linux")]
mod capture {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::JoinHandle;

    use libpulse_binding::def::BufferAttr;
    use libpulse_binding::sample::{Format, Spec};
    use libpulse_binding::stream::Direction;
    use libpulse_simple_binding::Simple;

    const RATE: u32 = 44_100;
    const CHANNELS: u8 = 2;
    /// One read: 512 stereo frames of four bytes, about 12 ms.
    const READ: usize = 512 * 2 * 4;

    pub struct Stream {
        stop: Arc<AtomicBool>,
        failed: Arc<AtomicBool>,
        reader: Option<JoinHandle<()>>,
    }

    pub fn open() -> Result<Stream, String> {
        let spec = Spec {
            format: Format::F32le,
            rate: RATE,
            channels: CHANNELS,
        };
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: READ as u32,
        };
        let device = Some("@DEFAULT_MONITOR@");
        let simple = Simple::new(
            None,
            "kabe",
            Direction::Record,
            device,
            "wallpaper",
            &spec,
            None,
            Some(&attr),
        )
        .map_err(|e| e.to_string().unwrap_or_else(|| format!("{e:?}")))?;
        let stop = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(AtomicBool::new(false));
        let (halt, fail) = (Arc::clone(&stop), Arc::clone(&failed));
        let reader = std::thread::spawn(move || {
            let mut bytes = vec![0; READ];
            let mut samples = Vec::with_capacity(READ / 4);
            while !halt.load(Ordering::Relaxed) {
                if simple.read(&mut bytes).is_err() {
                    fail.store(true, Ordering::Relaxed);
                    return;
                }
                samples.clear();
                samples.extend(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b)),
                );
                super::push(&samples, CHANNELS, RATE);
            }
        });
        Ok(Stream {
            stop,
            failed,
            reader: Some(reader),
        })
    }

    impl Stream {
        /// The stream failed.
        pub fn stale(&self) -> bool {
            self.failed.load(Ordering::Relaxed)
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_has_no_levels_and_a_flat_waveform() {
        let silent = Frame::silent();
        assert_eq!(silent.levels, [0.0; 8]);
        assert!(silent.texture[..BINS as usize].iter().all(|&b| b == 0));
        assert!(silent.texture[BINS as usize..].iter().all(|&b| b == 128));
    }

    #[test]
    fn a_tone_fills_the_spectrum_and_the_waveform() {
        let mut audio = Audio::default();
        let mut smoothing = FftSmoothing::new(0.0, 0.0);
        for step in 0..30 {
            let tone: Vec<f32> = (0..1470)
                .map(|i| ((step * 1470 + i) as f32 * 0.06).sin() * 0.5)
                .collect();
            audio.push(&tone, 1, 44_100);
            audio.analyze(1.0 / 30.0);
            smoothing.update(audio.fft_levels());
        }
        let frame = frame(&audio, &smoothing);
        assert_eq!(frame.texture.len(), 2 * BINS as usize);
        // The loudest bin sits at 0.7 of the range, under tidewarp's headroom.
        assert!(frame.texture[..BINS as usize].iter().any(|&b| b > 150));
        let wave = &frame.texture[BINS as usize..];
        assert!(wave.iter().any(|&b| b > 180) && wave.iter().any(|&b| b < 76));
        assert!(frame.levels[1] > 0.5, "mid {}", frame.levels[1]);
    }
}
