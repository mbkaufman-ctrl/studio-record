//! Independent microphone and screen audio inputs for the recorder.

use crossbeam_channel::{bounded, Sender};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const SCREEN_RATE: u32 = 48_000;
pub const SCREEN_CHANNELS: u16 = 2;
pub type PauseTime = Arc<Mutex<(Duration, Option<Instant>)>>;
type Writer = hound::WavWriter<std::io::BufWriter<std::fs::File>>;

#[derive(Clone)]
pub enum InputState {
    Waiting,
    Receiving,
    Error(String),
}

pub struct InputTrack {
    gain: AtomicU8,
    muted: Arc<AtomicBool>,
    level: AtomicU32,
    state: Mutex<InputState>,
}

impl InputTrack {
    pub fn new(volume: u8, muted: Arc<AtomicBool>) -> Arc<Self> {
        Arc::new(Self {
            gain: AtomicU8::new(volume.min(100)),
            muted,
            level: AtomicU32::new(0),
            state: Mutex::new(InputState::Waiting),
        })
    }

    pub fn set_volume(&self, volume: u8) {
        self.gain.store(volume.min(100), Relaxed);
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Relaxed);
        if muted {
            self.level.store(0, Relaxed);
        }
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }

    pub fn state(&self) -> InputState {
        self.state.lock().clone()
    }

    fn fail(&self, message: String) {
        log::warn!("recording audio: {message}");
        self.level.store(0, Relaxed);
        *self.state.lock() = InputState::Error(message);
    }

    fn write(&self, mut writer: Option<&mut Writer>, samples: impl Iterator<Item = f32>) -> Result<(), String> {
        let gain = if self.muted.load(Relaxed) {
            0.0
        } else {
            self.gain.load(Relaxed) as f32 / 100.0
        };
        let mut peak: f32 = 0.0;
        for sample in samples {
            let sample = if sample.is_finite() {
                (sample * gain).clamp(-1.0, 1.0)
            } else {
                0.0
            };
            if let Some(writer) = writer.as_deref_mut() {
                writer.write_sample(sample).map_err(|error| error.to_string())?;
            }
            peak = peak.max(sample.abs());
        }
        self.level
            .store(peak.max(self.level() * 0.9).to_bits(), Relaxed);
        let mut state = self.state.lock();
        if !matches!(*state, InputState::Receiving) {
            *state = InputState::Receiving;
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
pub struct ScreenAudioFeed {
    sender: Arc<Mutex<Option<Sender<ScreenSamples>>>>,
    bridge_sender: Arc<Mutex<Option<Sender<ScreenSamples>>>>,
    level: Arc<Mutex<Option<(Instant, f32)>>>,
}

impl ScreenAudioFeed {
    pub fn connect_bridge(&self, sender: Sender<ScreenSamples>) {
        *self.bridge_sender.lock() = Some(sender);
    }

    pub fn disconnect_bridge(&self) {
        *self.bridge_sender.lock() = None;
    }

    #[cfg(test)]
    fn sender(&self) -> Option<Sender<ScreenSamples>> {
        self.sender.lock().clone()
    }

    pub fn level(&self) -> f32 {
        self.level.lock().filter(|(time, _)| time.elapsed() < Duration::from_millis(400)).map_or(0.0, |(_, level)| level)
    }

    #[cfg(target_os = "macos")]
    pub fn submit(&self, received_at: Instant, interleaved: Vec<f32>) {
        let peak = interleaved.iter().filter(|sample| sample.is_finite()).fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        *self.level.lock() = Some((received_at, peak));
        if let Some(sender) = self.bridge_sender.lock().as_ref() {
            let _ = sender.try_send(ScreenSamples { received_at, interleaved: interleaved.clone() });
        }
        if let Some(sender) = self.sender.lock().as_ref() {
            let _ = sender.try_send(ScreenSamples { received_at, interleaved });
        }
    }
}

pub struct ScreenSamples {
    pub received_at: Instant,
    pub interleaved: Vec<f32>,
}

pub struct ScreenAudioRequest {
    pub feed: ScreenAudioFeed,
    pub volume: u8,
    pub muted: bool,
}

pub struct TrackFile {
    pub path: PathBuf,
    pub offset: Duration,
}

pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<Result<Option<TrackFile>, String>>>,
    track: Arc<InputTrack>,
}

impl AudioCapture {
    fn spawn(
        name: &str,
        track: Arc<InputTrack>,
        capture: impl FnOnce(Arc<AtomicBool>) -> Result<Option<TrackFile>, String> + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_capture = stop.clone();
        let report = track.clone();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let result = capture(stop_capture);
                if let Err(error) = &result {
                    report.fail(error.clone());
                }
                result
            });
        if let Err(error) = &thread {
            track.fail(error.to_string());
        }
        Self {
            stop,
            thread: thread.ok(),
            track,
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    pub fn finish(mut self) -> Option<TrackFile> {
        self.stop();
        match self.thread.take()?.join() {
            Ok(Ok(Some(file))) => Some(file),
            Ok(Ok(None)) => {
                if !matches!(self.track.state(), InputState::Error(_)) {
                    self.track.fail("No audio samples were received.".into());
                }
                None
            }
            Ok(Err(_)) => None,
            Err(_) => {
                self.track
                    .fail("Audio capture stopped unexpectedly.".into());
                None
            }
        }
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn wav_writer(path: &Path, channels: u16, sample_rate: u32) -> Result<Writer, String> {
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    hound::WavWriter::create(path, spec).map_err(|error| error.to_string())
}

fn record_position(t0: Instant, at: Instant, pauses: &PauseTime) -> Duration {
    at.saturating_duration_since(t0)
        .saturating_sub(pauses.lock().0)
}

pub fn microphone(
    mic: Option<String>,
    path: Option<PathBuf>,
    t0: Instant,
    paused: Arc<AtomicBool>,
    pauses: PauseTime,
    track: Arc<InputTrack>,
) -> AudioCapture {
    AudioCapture::spawn("recording microphone", track.clone(), move |stop| {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use cpal::Sample;

        // Find the chosen microphone again on every (re)connection: a USB microphone that
        // drops out comes back as a new device, and the old handle never works again.
        let find_device = |mic: &Option<String>| {
            let host = cpal::default_host();
            let named = mic.as_ref().and_then(|name| {
                host.input_devices().ok().and_then(|mut devices| {
                    devices.find(|device| device.description().is_ok_and(|d| d.name() == *name))
                })
            });
            named.or_else(|| host.default_input_device())
        };
        let device = find_device(&mic).ok_or("No microphone found.")?;
        let config = device
            .default_input_config()
            .map_err(|error| error.to_string())?;
        // The file keeps the format the recording started with. If the microphone later
        // runs at another rate (Zoom often switches it when a meeting starts), its samples
        // are converted instead of forcing the device back and fighting the call.
        let channels = config.channels();
        let rate = config.sample_rate();
        let writer = Arc::new(Mutex::new(path.as_deref().map(|path| wav_writer(path, channels, rate)).transpose()?));
        let first = Arc::new(Mutex::new(None));
        let mut device = Some(device);
        let mut config = Some(config);
        while !stop.load(Relaxed) {
            let Some(device) = device.take().or_else(|| find_device(&mic)) else {
                track.fail("Microphone disconnected. Waiting for it to return.".into());
                std::thread::sleep(Duration::from_millis(500));
                continue;
            };
            let config = match config.take().map_or_else(|| device.default_input_config(), Ok) {
                Ok(config) => config,
                Err(error) => {
                    track.fail(error.to_string());
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            };
            let mut adapt = Adapter::new(config.channels(), config.sample_rate(), channels, rate);
            let input_channels = config.channels();
            let input_rate = config.sample_rate();
            let mut converted = Vec::new();
            let (sink, first_sample, report) = (writer.clone(), first.clone(), track.clone());
            let last_callback = Arc::new(Mutex::new(Instant::now()));
            let heartbeat = last_callback.clone();
            let restart = Arc::new(AtomicBool::new(false));
            let mut align = true;
            let paused = paused.clone();
            let pauses = pauses.clone();
            let stop_on_write_error = stop.clone();
            let mut push = move |samples: &mut dyn ExactSizeIterator<Item = f32>| {
                *heartbeat.lock() = Instant::now();
                if paused.load(Relaxed) || stop_on_write_error.load(Relaxed) || samples.len() == 0 {
                    return;
                }
                let buffer_length = Duration::from_secs_f64(
                    samples.len() as f64 / (input_channels as f64 * input_rate as f64),
                );
                let start = Instant::now().checked_sub(buffer_length).unwrap_or(t0);
                let position = record_position(t0, start, &pauses);
                let offset = *first_sample.lock().get_or_insert(position);
                let mut output = sink.lock();
                if align {
                    align = false;
                    if let Some(wav) = output.as_mut() {
                        let target = (position.saturating_sub(offset).as_secs_f64() * rate as f64) as u64;
                        let missing = target.saturating_sub(u64::from(wav.duration()));
                        for _ in 0..missing * u64::from(channels) {
                            if let Err(error) = wav.write_sample(0.0f32) {
                                report.fail(error.to_string());
                                stop_on_write_error.store(true, Relaxed);
                                return;
                            }
                        }
                    }
                }
                converted.clear();
                adapt.push(samples, &mut converted);
                if let Err(error) = report.write(output.as_mut(), converted.iter().copied()) {
                    report.fail(error);
                    stop_on_write_error.store(true, Relaxed);
                }
            };
            let restart_on_error = restart.clone();
            let status = track.clone();
            let on_error = move |error: cpal::Error| {
                // These leave the stream running: a missed processing deadline (the next buffer
                // arrives normally), a reroute of the default input, or no real-time priority.
                if matches!(
                    error.kind(),
                    cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::RealtimeDenied
                ) {
                    return;
                }
                status.fail(error.to_string());
                restart_on_error.store(true, Relaxed);
            };
            macro_rules! input {
                ($sample:ty) => {
                    device.build_input_stream::<$sample, _, _>(
                        config.config(),
                        move |data: &[$sample], _| {
                            push(&mut data.iter().copied().map(f32::from_sample))
                        },
                        on_error,
                        None,
                    )
                };
            }
            let stream = match config.sample_format() {
                cpal::SampleFormat::F32 => input!(f32),
                cpal::SampleFormat::F64 => input!(f64),
                cpal::SampleFormat::I16 => input!(i16),
                cpal::SampleFormat::I24 => input!(cpal::I24),
                cpal::SampleFormat::I32 => input!(i32),
                cpal::SampleFormat::U16 => input!(u16),
                cpal::SampleFormat::U32 => input!(u32),
                format => return Err(format!("Unsupported microphone format {format:?}")),
            };
            match stream {
                Ok(stream) => match stream.play() {
                    Ok(()) => {
                        while !stop.load(Relaxed) && !restart.load(Relaxed)
                            && last_callback.lock().elapsed() < Duration::from_secs(3)
                        {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    }
                    Err(error) => track.fail(error.to_string()),
                },
                Err(error) => track.fail(error.to_string()),
            }
            if !stop.load(Relaxed) {
                track.fail("Microphone interrupted. Reconnecting.".into());
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        if let Some(writer) = writer.lock().take() {
            writer.finalize().map_err(|error| error.to_string())?;
        }
        let offset = *first.lock();
        let Some(path) = path else { return Ok(None) };
        if offset.is_none() {
            let _ = std::fs::remove_file(&path);
        }
        Ok(offset.map(|offset| TrackFile { path, offset }))
    })
}

/// Converts interleaved microphone samples to the channel count and rate of the file.
struct Adapter {
    in_channels: usize,
    out_channels: usize,
    step: f64,
    phase: f64,
    previous: Option<Vec<f32>>,
    frame: Vec<f32>,
}

impl Adapter {
    fn new(in_channels: u16, in_rate: u32, out_channels: u16, out_rate: u32) -> Self {
        Self {
            in_channels: usize::from(in_channels.max(1)),
            out_channels: usize::from(out_channels.max(1)),
            step: f64::from(in_rate.max(1)) / f64::from(out_rate.max(1)),
            phase: 0.0,
            previous: None,
            frame: Vec::new(),
        }
    }

    /// Maps one input frame to the output channel layout.
    fn map(&self, input: &[f32], out: &mut Vec<f32>) {
        out.clear();
        if self.out_channels == 1 {
            out.push(input.iter().sum::<f32>() / input.len() as f32);
        } else {
            out.extend((0..self.out_channels).map(|c| input[c.min(input.len() - 1)]));
        }
    }

    fn push(&mut self, samples: &mut dyn Iterator<Item = f32>, out: &mut Vec<f32>) {
        let mut mapped = Vec::with_capacity(self.out_channels);
        loop {
            self.frame.clear();
            self.frame.extend((&mut *samples).take(self.in_channels));
            if self.frame.len() < self.in_channels {
                return;
            }
            self.map(&self.frame, &mut mapped);
            if (self.step - 1.0).abs() < 1e-9 {
                out.extend_from_slice(&mapped);
                continue;
            }
            let Some(previous) = self.previous.as_mut() else {
                self.previous = Some(mapped.clone());
                continue;
            };
            // Linear interpolation between the previous and the current input frame.
            while self.phase < 1.0 {
                let t = self.phase as f32;
                out.extend(previous.iter().zip(&mapped).map(|(a, b)| a + (b - a) * t));
                self.phase += self.step;
            }
            self.phase -= 1.0;
            previous.copy_from_slice(&mapped);
        }
    }
}

pub fn screen(
    feed: ScreenAudioFeed,
    path: PathBuf,
    t0: Instant,
    paused: Arc<AtomicBool>,
    pauses: PauseTime,
    track: Arc<InputTrack>,
) -> AudioCapture {
    AudioCapture::spawn("recording screen audio", track.clone(), move |stop| {
        let mut writer = wav_writer(&path, SCREEN_CHANNELS, SCREEN_RATE)?;
        let (sender, receiver) = bounded::<ScreenSamples>(32);
        *feed.sender.lock() = Some(sender.clone());
        let mut first = None;
        let mut frames_written = 0u64;
        let result = (|| {
            while !stop.load(Relaxed) {
                let Ok(packet) = receiver.recv_timeout(Duration::from_millis(20)) else {
                    continue;
                };
                if paused.load(Relaxed) || packet.interleaved.is_empty() {
                    continue;
                }
                let channels = SCREEN_CHANNELS as usize;
                let frames = packet.interleaved.len() / channels;
                let buffer_length = Duration::from_secs_f64(frames as f64 / SCREEN_RATE as f64);
                let start = packet.received_at.checked_sub(buffer_length).unwrap_or(t0);
                let position = record_position(t0, start, &pauses);
                let offset = *first.get_or_insert(position);
                let expected_frame = (position.saturating_sub(offset).as_secs_f64()
                    * SCREEN_RATE as f64)
                    .round() as u64;
                // A quiet or disconnected source may stop delivering buffers.
                // Replace real gaps with silence without chasing callback jitter.
                if expected_frame > frames_written + SCREEN_RATE as u64 / 10 {
                    for _ in 0..(expected_frame - frames_written) * channels as u64 {
                        writer
                            .write_sample(0.0f32)
                            .map_err(|error| error.to_string())?;
                    }
                    frames_written = expected_frame;
                }
                track.write(Some(&mut writer), packet.interleaved.into_iter())?;
                frames_written += frames as u64;
            }
            Ok::<_, String>(())
        })();
        let mut route = feed.sender.lock();
        if route
            .as_ref()
            .is_some_and(|active| active.same_channel(&sender))
        {
            *route = None;
        }
        drop(route);
        writer.finalize().map_err(|error| error.to_string())?;
        result?;
        if first.is_none() {
            let _ = std::fs::remove_file(&path);
        }
        Ok(first.map(|offset| TrackFile { path, offset }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "captures a microphone for two minutes and checks the final ten seconds; set STUDIO_TEST_MIC to its name if the default input is virtual"]
    fn microphone_delivers_samples_after_ninety_seconds() {
        let path = std::env::temp_dir().join(format!("studio-mic-long-{}.wav", std::process::id()));
        let capture = microphone(std::env::var("STUDIO_TEST_MIC").ok(), Some(path.clone()), Instant::now(), Arc::default(),
            Arc::default(), InputTrack::new(100, Arc::default()));
        std::thread::sleep(Duration::from_secs(120));
        let file = capture.finish().expect("microphone did not produce a track");
        let mut reader = hound::WavReader::open(&file.path).unwrap();
        let rate = reader.spec().sample_rate;
        let frames = reader.duration();
        let start = reader.seek(rate * 110);
        let audible = start.is_ok() && reader.samples::<f32>().any(|v| v.is_ok_and(|s| s.abs() > 0.0001));
        drop(reader);
        std::fs::remove_file(path).unwrap();
        assert!(frames >= 118 * rate, "only {frames} microphone frames at {rate} Hz");
        assert!(audible, "no microphone signal in the last ten seconds");
    }

    #[test]
    fn microphone_rate_change_keeps_the_recording_in_its_original_format() {
        // Same format passes through untouched.
        let mut same = Adapter::new(2, 48_000, 2, 48_000);
        let mut out = Vec::new();
        same.push(&mut [0.1, 0.2, 0.3, 0.4].into_iter(), &mut out);
        assert_eq!(out, [0.1, 0.2, 0.3, 0.4]);

        // A mono 16 kHz microphone (as Zoom may switch it to) fills a stereo 48 kHz file
        // with three output frames per input frame, split across callbacks.
        let mut zoom = Adapter::new(1, 16_000, 2, 48_000);
        let mut out = Vec::new();
        let input: Vec<f32> = (0..1600).map(|i| (i as f32 / 1600.0)).collect();
        zoom.push(&mut input[..800].iter().copied(), &mut out);
        zoom.push(&mut input[800..].iter().copied(), &mut out);
        let frames = out.len() / 2;
        assert!((4790..=4800).contains(&frames), "{frames} frames");
        assert!(out.chunks(2).all(|f| f[0] == f[1]));
        assert!(out.windows(2).step_by(2).all(|w| w[1] >= w[0] - 1e-6));

        // A stereo 44.1 kHz microphone into a mono 48 kHz file.
        let mut down = Adapter::new(2, 44_100, 1, 48_000);
        let mut out = Vec::new();
        down.push(&mut std::iter::repeat_n([0.2f32, 0.6], 4410).flatten(), &mut out);
        assert!((4790..=4801).contains(&out.len()), "{} frames", out.len());
        assert!(out.iter().all(|s| (s - 0.4).abs() < 1e-6));
    }

    #[test]
    fn mix_controls_affect_only_the_selected_input() {
        let mic = InputTrack::new(100, Arc::default());
        let screen = InputTrack::new(50, Arc::default());
        let path =
            std::env::temp_dir().join(format!("studio-record-controls-{}.wav", std::process::id()));
        let mut writer = wav_writer(&path, 1, SCREEN_RATE).unwrap();
        mic.write(Some(&mut writer), [0.8].into_iter()).unwrap();
        screen.write(Some(&mut writer), [0.8].into_iter()).unwrap();
        mic.set_muted(true);
        screen.set_volume(25);
        mic.write(Some(&mut writer), [0.8].into_iter()).unwrap();
        screen.write(Some(&mut writer), [0.8].into_iter()).unwrap();
        writer.finalize().unwrap();
        let mut reader = hound::WavReader::open(&path).unwrap();
        let samples: Vec<_> = reader.samples::<f32>().map(Result::unwrap).collect();
        drop(reader);
        std::fs::remove_file(path).unwrap();
        assert_eq!(samples, [0.8, 0.4, 0.0, 0.2]);
    }

    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "requires Screen Recording permission and plays a quiet test tone"]
    fn native_screen_audio_captures_a_test_tone() {
        use crate::capture::{self, SourceState};
        use std::process::{Command, Stdio};

        assert!(
            capture::mac::screen_recording_allowed(),
            "Screen Recording permission is required"
        );
        let display = capture::list_displays()
            .into_iter()
            .next()
            .expect("a display is required");
        let feed = ScreenAudioFeed::default();
        let (sender, receiver) = bounded(32);
        *feed.sender.lock() = Some(sender);
        let handle = capture::mac::open_system_audio(&display, feed);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5)
            && !matches!(handle.state(), SourceState::Live)
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            matches!(handle.state(), SourceState::Live),
            "{:?}",
            handle.state()
        );

        let tone =
            std::env::temp_dir().join(format!("studio-record-tone-{}.wav", std::process::id()));
        let mut writer = hound::WavWriter::create(
            &tone,
            hound::WavSpec {
                channels: SCREEN_CHANNELS,
                sample_rate: SCREEN_RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        let angle = |frame, hz| std::f32::consts::TAU * frame as f32 * hz / SCREEN_RATE as f32;
        for frame in 0..SCREEN_RATE {
            writer
                .write_sample((angle(frame, 997.0f32).sin() * 7500.0) as i16)
                .unwrap();
            writer
                .write_sample((angle(frame, 611.0f32).sin() * 7500.0) as i16)
                .unwrap();
        }
        writer.finalize().unwrap();
        let mut player = Command::new("/usr/bin/afplay")
            .args(["-v", "0.15"])
            .arg(&tone)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut detected = false;
        while Instant::now() < deadline {
            let Ok(samples) = receiver.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            let power = |channel, hz| {
                let (sin, cos) = samples
                    .interleaved
                    .iter()
                    .skip(channel)
                    .step_by(2)
                    .enumerate()
                    .fold((0.0, 0.0), |(sin, cos), (frame, sample)| {
                        let (s, c) = angle(frame as u32, hz).sin_cos();
                        (sin + s * sample, cos + c * sample)
                    });
                sin.hypot(cos)
            };
            let left = power(0, 997.0);
            let right = power(1, 611.0);
            if left > 0.05
                && right > 0.05
                && left > power(0, 611.0) * 3.0
                && right > power(1, 997.0) * 3.0
            {
                detected = true;
                break;
            }
        }
        let _ = player.kill();
        let _ = player.wait();
        std::fs::remove_file(tone).unwrap();
        assert!(
            detected,
            "ScreenCaptureKit did not deliver the two test frequencies"
        );
    }
}
