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
    /// The `audio`, `audio_att` and `level` uniforms: bass, mid, treble and their mean, then
    /// the same four smoothed, with 1 for normal loudness and 0 for silence, as in MilkDrop.
    /// Then the loudness of the left and of the right channel, as the needle of a VU meter.
    pub levels: [f32; 10],
    /// The audio texture, two rows of [`BINS`] bytes: the spectrum from 20 Hz to 20 kHz on a
    /// log scale, then the newest waveform with 128 for zero, as on Shadertoy. The waveform
    /// starts where the sound rises through zero, and fills the range at any volume.
    pub texture: Vec<u8>,
}

impl Frame {
    /// No sound.
    #[must_use]
    pub fn silent() -> Self {
        let mut texture = vec![0; 2 * BINS as usize];
        texture[BINS as usize..].fill(128);
        Self {
            levels: [0.0; 10],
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
    analysis: Analysis,
    at: Instant,
    frame: Arc<Frame>,
}

/// What turns samples into a [`Frame`].
struct Analysis {
    audio: Audio,
    smoothing: FftSmoothing,
    meter: Meter,
}

impl Analysis {
    fn new() -> Self {
        Self {
            audio: Audio::default(),
            // MilkDrop's defaults for `FFTAttack` and `FFTDecay`.
            smoothing: FftSmoothing::new(0.5, 0.7),
            meter: Meter::default(),
        }
    }

    /// Takes the interleaved samples of the last `dt` seconds.
    fn step(&mut self, data: &[f32], channels: u8, rate: u32, dt: f64) {
        self.audio.push(data, channels, rate);
        self.audio.analyze(dt);
        self.smoothing.update(self.audio.fft_levels());
        self.meter.step(data, channels, dt as f32);
    }

    fn frame(&self) -> Frame {
        let l = self.audio.levels();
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
            self.meter.needles[0],
            self.meter.needles[1],
        ];
        let mut wave = vec![0.0; 2 * BINS as usize];
        self.audio.waveform(0, &mut wave);
        // The row starts where the sound rises through zero, so a drawn wave stands still.
        let rises = |pair: &[f32]| pair[0] < 0.0 && pair[1] >= 0.0;
        let start = wave[..=BINS as usize].windows(2).position(rises);
        let wave = &wave[start.map_or(BINS as usize, |at| at + 1)..][..BINS as usize];
        let gain = self.meter.usual.map_or(1.0, |usual| Meter::WAVE / usual);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let texture = self
            .smoothing
            .values()
            .iter()
            .map(|&v| byte(v))
            .chain(wave.iter().map(|&s| byte(gain * s * 0.5 + 0.5)))
            .collect();
        Frame { levels, texture }
    }
}

/// The loudness of the left and of the right channel, as the needles of two VU meters: 0 is
/// silence and 1 is 0 VU. The loudness of the last seconds sits 3 dB under 0 VU, so the
/// needles work the scale at any volume.
#[derive(Default)]
struct Meter {
    needles: [f32; 2],
    /// The loudness of the last seconds, the mean of the two channels.
    usual: Option<f32>,
}

impl Meter {
    /// A needle rises and falls by these shares of its way in a second.
    const RISE: f32 = 9.0;
    const FALL: f32 = 5.0;
    /// The time constant of `usual`, in seconds.
    const USUAL: f32 = 3.0;
    /// Below this loudness the input is silence, and `usual` keeps its value.
    const SILENCE: f32 = 1e-4;
    /// The end of the scale: a needle stops here.
    const MOST: f32 = 2.0;
    /// The waveform is scaled so that the loudness of the last seconds is this share of
    /// the way from zero to the edge. Then the loud moments of music just reach the edge.
    const WAVE: f32 = 0.25;

    fn step(&mut self, data: &[f32], channels: u8, dt: f32) {
        let width = usize::from(channels.max(1));
        let frames = data.chunks_exact(width);
        let count = frames.len().max(1) as f32;
        let mut squares = [0.0; 2];
        for frame in frames {
            squares[0] += frame[0] * frame[0];
            squares[1] += frame[width.min(2) - 1] * frame[width.min(2) - 1];
        }
        let loud = squares.map(|sum| (sum / count).sqrt());
        let both = 0.5 * (loud[0] + loud[1]);
        if both > Self::SILENCE {
            let usual = self.usual.get_or_insert(both);
            *usual += (both - *usual) * (dt / Self::USUAL).min(1.0);
        }
        let zero_vu = std::f32::consts::SQRT_2 * self.usual.unwrap_or(1.0);
        for (needle, loud) in self.needles.iter_mut().zip(loud) {
            let target = (loud / zero_vu).min(Self::MOST);
            let rate = if target > *needle {
                Self::RISE
            } else {
                Self::FALL
            };
            *needle += (target - *needle) * (rate * dt).min(1.0);
        }
    }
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
        analysis: Analysis::new(),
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
        let dt = elapsed.as_secs_f64().min(0.25);
        state.analysis.step(&data, channels, rate, dt);
        state.frame = Arc::new(state.analysis.frame());
    }
    Arc::clone(&state.frame)
}

/// The sample rate of the test sound.
pub const TEST_RATE: u32 = 44_100;

/// The test sound at `time` seconds, for a picture with no run: a still shows what a
/// wallpaper does with sound, and the same time gives the same picture. The sound is a loop
/// of eight seconds, so it does not jump when the time starts again after an hour.
#[must_use]
pub fn test(time: f32) -> Frame {
    // The analysis hears this many frames before `time`, so its averages have settled.
    const STEPS: i64 = 240;
    const STEP: i64 = TEST_RATE as i64 / 60;
    let end = (f64::from(time) * f64::from(TEST_RATE)) as i64;
    let mut analysis = Analysis::new();
    let mut data = Vec::with_capacity(2 * STEP as usize);
    for step in (0..STEPS).rev() {
        let start = end - (step + 1) * STEP;
        data.clear();
        data.extend((start..start + STEP).flat_map(test_sample));
        analysis.step(&data, 2, TEST_RATE, 1.0 / 60.0);
    }
    analysis.frame()
}

/// One stereo sample of the test sound: 120 beats in a minute with a kick, a snare, a
/// hi-hat, a bass line, a chord for each bar and a melody that changes sides, so every part
/// of the spectrum moves and the two channels differ.
#[must_use]
pub fn test_sample(index: i64) -> [f32; 2] {
    use std::f64::consts::TAU;
    const LOOP: i64 = 8 * TEST_RATE as i64;
    // A whole second is 70 ms after a kick, where the bass is at its top.
    const SHIFT: i64 = TEST_RATE as i64 * 7 / 100;
    // The three notes of each bar, in Hz: A minor, F, C and G.
    const CHORDS: [[f64; 3]; 4] = [
        [220.0, 261.63, 329.63],
        [174.61, 220.0, 261.63],
        [261.63, 329.63, 392.0],
        [196.0, 246.94, 293.66],
    ];
    const ROOTS: [f64; 4] = [55.0, 43.65, 65.41, 49.0];
    let index = (index + SHIFT).rem_euclid(LOOP);
    let noise = |i: i64| {
        let mut h = i.rem_euclid(LOOP) as u32;
        h = (h ^ (h >> 16)).wrapping_mul(0x7feb_352d);
        h = (h ^ (h >> 15)).wrapping_mul(0x846c_a68b);
        f64::from((h ^ (h >> 16)) >> 8) / f64::from(1_u32 << 23) - 1.0
    };
    let white = noise(index);
    // White noise with less of its low part.
    let hiss = 0.6 * (white - 0.6 * noise(index - 1));
    let t = index as f64 / f64::from(TEST_RATE);
    let beats = 2.0 * t;
    let bar = (t / 2.0) as usize % 4;
    // Seconds since the last note of each kind.
    let since = |notes_in_a_beat: f64, offset: f64| {
        (beats * notes_in_a_beat + offset).fract() / (2.0 * notes_in_a_beat)
    };
    let beat = since(1.0, 0.0);
    let kick =
        (TAU * (45.0 * beat + 2.5 * (1.0 - (-30.0 * beat).exp()))).sin() * (-14.0 * beat).exp();
    let eighth = since(2.0, 0.0);
    let root = ROOTS[bar];
    let bass = (-6.0 * eighth).exp()
        * ((TAU * root * eighth).sin()
            + 0.5 * (TAU * 2.0 * root * eighth).sin()
            + 0.3 * (TAU * 3.0 * root * eighth).sin());
    let in_bar = t % 2.0;
    let swell = (in_bar / 0.05).min(1.0) * ((2.0 - in_bar) / 0.1).min(1.0);
    // A voice with overtones, so the chord reaches into the treble.
    let voice = |hz: f64| {
        let turn = TAU * hz * in_bar;
        turn.sin()
            + 0.4 * (2.0 * turn).sin()
            + 0.25 * (3.0 * turn).sin()
            + 0.15 * (5.0 * turn).sin()
    };
    let pad = |detune: f64| {
        swell
            * CHORDS[bar]
                .iter()
                .map(|&hz| voice(hz * detune))
                .sum::<f64>()
    };
    let sixteenth = since(4.0, 0.0);
    let note = (beats * 4.0) as usize;
    let pitch = CHORDS[bar][(note * 5 + bar) % 3] * [2.0, 4.0, 2.0, 3.0][note % 4];
    let turn = TAU * pitch * sixteenth;
    let melody = (-10.0 * sixteenth).exp()
        * (turn.sin() + 0.5 * (3.0 * turn).sin() + 0.3 * (5.0 * turn).sin());
    let (melody_left, melody_right) = if note.is_multiple_of(2) {
        (0.8, 0.3)
    } else {
        (0.3, 0.8)
    };
    // The hi-hat is loud between the beats and soft on the sixteenths around them, and a
    // cymbal rings on from each beat.
    let hat = ((-22.0 * since(1.0, 0.5)).exp()
        + 0.45 * (-30.0 * sixteenth).exp()
        + 0.5 * (-5.0 * beat).exp())
        * hiss;
    // The snare is on the second and the fourth beat of a bar.
    let back_beat = since(0.5, 0.5);
    let snare = (-18.0 * back_beat).exp() * (0.5 * white + 0.5 * (TAU * 190.0 * back_beat).sin());
    let centre = 0.5 * kick + 0.26 * bass + 0.2 * hat + 0.2 * snare;
    let left = centre + 0.05 * pad(1.0) + 0.15 * melody_left * melody;
    let right = centre + 0.05 * pad(1.004) + 0.15 * melody_right * melody;
    [left as f32, right as f32]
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
        assert_eq!(silent.levels, [0.0; 10]);
        assert!(silent.texture[..BINS as usize].iter().all(|&b| b == 0));
        assert!(silent.texture[BINS as usize..].iter().all(|&b| b == 128));
    }

    #[test]
    fn a_tone_fills_the_spectrum_and_the_waveform() {
        let mut analysis = Analysis::new();
        for step in 0..30 {
            let tone: Vec<f32> = (0..1470)
                .map(|i| ((step * 1470 + i) as f32 * 0.06).sin() * 0.5)
                .collect();
            analysis.step(&tone, 1, 44_100, 1.0 / 30.0);
        }
        let frame = analysis.frame();
        assert_eq!(frame.texture.len(), 2 * BINS as usize);
        // The loudest bin sits at 0.7 of the range, under tidewarp's headroom.
        assert!(frame.texture[..BINS as usize].iter().any(|&b| b > 150));
        // The wave of a steady tone has the same height at any volume, and starts at zero
        // on its way up.
        let wave = &frame.texture[BINS as usize..];
        assert_eq!(wave.iter().max(), Some(&173));
        assert_eq!(wave.iter().min(), Some(&82));
        assert!(
            (128..=134).contains(&wave[0]) && wave[8] > wave[0],
            "{:?}",
            &wave[..9]
        );
        assert!(frame.levels[1] > 0.5, "mid {}", frame.levels[1]);
        // A steady tone is the loudness of the last seconds: 3 dB under 0 VU on both needles.
        assert!(
            (frame.levels[8] - 0.707).abs() < 0.02,
            "left {}",
            frame.levels[8]
        );
        assert_eq!(frame.levels[8], frame.levels[9]);
    }

    #[test]
    fn a_needle_follows_its_own_channel_and_rests_in_silence() {
        let mut meter = Meter::default();
        let left_only: Vec<f32> = (0..735)
            .flat_map(|i| [(i as f32 * 0.1).sin(), 0.0])
            .collect();
        for _ in 0..120 {
            meter.step(&left_only, 2, 1.0 / 60.0);
        }
        assert!(meter.needles[0] > 0.9, "left {}", meter.needles[0]);
        assert!(meter.needles[1] < 0.01, "right {}", meter.needles[1]);
        // Silence does not change what counts as loud.
        let usual = meter.usual;
        for _ in 0..120 {
            meter.step(&[0.0; 1470], 2, 1.0 / 60.0);
        }
        assert!(meter.needles[0] < 0.01, "left {}", meter.needles[0]);
        assert_eq!(meter.usual, usual);
    }

    #[test]
    fn the_test_sound_is_the_same_each_time_and_repeats_with_the_hour() {
        let frame = test(10.0);
        assert_eq!(frame, test(10.0));
        assert_eq!(frame, test(18.0));
        assert_ne!(frame, test(10.5));
        // Every band sounds, the spectrum is filled from the bass to the treble, and the
        // needles are near 0 VU.
        assert!(
            frame.levels[..8].iter().all(|&level| level > 0.2),
            "{:?}",
            frame.levels
        );
        let spectrum = &frame.texture[..BINS as usize];
        for part in spectrum[40..440].chunks(100) {
            assert!(part.iter().any(|&b| b > 60), "{part:?}");
        }
        assert!(
            frame.levels[8..].iter().all(|l| (0.3..1.6).contains(l)),
            "{:?}",
            frame.levels
        );
    }
}
