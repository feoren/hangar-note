//! The audio math in front of whisper (downmix, resampling to 16 kHz, the energy gate that drops
//! silence) and the traits a microphone implements (the app crate does, through cpal). Taken from
//! Hangar's `dictation/audio.rs`. Audio stays in memory, is wiped once used and never logged.

use std::time::Duration;

use zeroize::Zeroizing;

/// The sample rate whisper expects.
pub const WHISPER_RATE: u32 = 16_000;
/// Hard cap of one recording. Past it the microphone closes, what was said so far is kept.
pub const MAX_SECONDS: u32 = 60;

/// Why the microphone could not be opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
    #[error("No microphone found")]
    NoMicrophone,
    #[error("The operating system denied access to the microphone")]
    PermissionDenied,
    #[error("The microphone could not be opened: {0}")]
    Failed(String),
}

/// What a finished capture hands over: raw interleaved samples in the device's format.
pub struct Recording {
    pub samples: Zeroizing<Vec<f32>>,
    pub rate: u32,
    pub channels: u16,
    /// How many times the device delivered data; zero means the stream never ran.
    pub callbacks: u64,
    /// How long the microphone was open. A quick tap may end before the first callback.
    pub elapsed: Duration,
}

/// A running capture. `finish` closes the microphone and returns what was recorded.
pub trait Capture: Send {
    fn finish(self: Box<Self>) -> Recording;
}

/// Opens the microphone. `level` receives the current input level (0 to 1) about ten times a
/// second while recording.
pub trait AudioSource: Send + Sync {
    fn open(&self, level: Box<dyn Fn(f32) + Send>) -> Result<Box<dyn Capture>, CaptureError>;
    /// Whether the system has an input device right now. Asked when the window reads the status,
    /// so the settings can say "no microphone" before anything is downloaded.
    fn has_input(&self) -> bool;
}

/// Averages the channels of each frame into one.
pub fn downmix(samples: &[f32], channels: u16) -> Vec<f32> {
    let channels = usize::from(channels.max(1));
    if channels == 1 {
        return samples.to_vec();
    }
    samples
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Appends `block` to `mono`, one sample per frame, up to `cap` samples; `true` when something
/// did not fit. The microphone's callback mixes down with it, so only mono is ever kept.
pub fn push_mono(mono: &mut Vec<f32>, block: &[f32], channels: u16, cap: usize) -> bool {
    let channels = usize::from(channels.max(1));
    let room = cap.saturating_sub(mono.len());
    let frames = block.chunks_exact(channels);
    let over = frames.len() > room;
    mono.extend(
        frames
            .take(room)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32),
    );
    over
}

/// Resamples mono audio from `from` Hz to `to` Hz. Downsampling first averages over the ratio
/// (a box low-pass against aliasing), then interpolates linearly. Plenty for speech recognition,
/// which only needs the band up to 8 kHz.
pub fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || samples.is_empty() || from == 0 || to == 0 {
        return samples.to_vec();
    }
    let ratio = f64::from(from) / f64::from(to);
    let filtered;
    let source: &[f32] = if ratio > 1.0 {
        filtered = Zeroizing::new(box_filter(samples, ratio.round().max(1.0) as usize));
        &filtered
    } else {
        samples
    };
    let out_len = ((samples.len() as f64) / ratio).floor() as usize;
    let last = source.len() - 1;
    (0..out_len)
        .map(|i| {
            let position = i as f64 * ratio;
            let index = position.floor() as usize;
            let next = (index + 1).min(last);
            let fraction = (position - index as f64) as f32;
            let a = source[index.min(last)];
            let b = source[next];
            a + (b - a) * fraction
        })
        .collect()
}

/// Centered moving average over `width` samples.
fn box_filter(samples: &[f32], width: usize) -> Vec<f32> {
    if width <= 1 {
        return samples.to_vec();
    }
    let half = width / 2;
    let mut prefix = Zeroizing::new(Vec::with_capacity(samples.len() + 1));
    prefix.push(0.0f64);
    for sample in samples {
        let last = prefix.last().copied().unwrap_or(0.0);
        prefix.push(last + f64::from(*sample));
    }
    (0..samples.len())
        .map(|i| {
            let start = i.saturating_sub(half);
            let end = (i + width - half).min(samples.len());
            ((prefix[end] - prefix[start]) / (end - start) as f64) as f32
        })
        .collect()
}

/// Turns a recording into what whisper takes: mono, 16 kHz.
pub fn to_whisper(recording: &Recording) -> Zeroizing<Vec<f32>> {
    let mono = Zeroizing::new(downmix(&recording.samples, recording.channels));
    Zeroizing::new(resample(&mono, recording.rate, WHISPER_RATE))
}

/// Frame length of the energy gate: 20 ms at 16 kHz.
const FRAME: usize = 320;
/// A frame counts as voiced above this RMS (about -40 dBFS).
const VOICED_RMS: f32 = 0.01;
/// At least this many voiced frames (200 ms) before the audio goes to whisper. Whisper invents
/// text for silence ("Thank you.", "Untertitel von ..."), so silence never reaches it.
const MIN_VOICED_FRAMES: usize = 10;

/// Whether 16 kHz mono audio holds enough sound to be worth transcribing.
pub fn has_speech(samples: &[f32]) -> bool {
    samples
        .chunks(FRAME)
        .filter(|frame| rms(frame) > VOICED_RMS)
        .count()
        >= MIN_VOICED_FRAMES
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// The display level for a block of samples: RMS scaled so normal speech fills most of the meter.
pub fn display_level(samples: &[f32]) -> f32 {
    (rms(samples) * 6.0).clamp(0.0, 1.0)
}

/// How long a recording must run before missing or all-zero data says something about the device.
const JUDGE_AFTER: Duration = Duration::from_millis(500);

/// Whether the device delivered nothing usable for half a second or more: no data at all, or only
/// exact zeros (Windows hands out digital silence when the microphone privacy switch blocks
/// desktop apps `[UNVERIFIED]`). Real microphones always carry some noise. A shorter recording (a
/// quick tap of the key, released before the device's first buffer) is never judged.
pub fn looks_blocked(recording: &Recording) -> bool {
    let enough = recording.rate as usize / 2 * usize::from(recording.channels.max(1));
    (recording.callbacks == 0 && recording.elapsed >= JUDGE_AFTER)
        || (recording.samples.len() >= enough && recording.samples.iter().all(|s| *s == 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, seconds: f32, amplitude: f32) -> Vec<f32> {
        let count = (rate as f32 * seconds) as usize;
        (0..count)
            .map(|i| amplitude * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    fn zero_crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count()
    }

    #[test]
    fn downmix_averages_each_frame() {
        assert_eq!(
            downmix(&[1.0, 0.0, 0.5, 0.5, -1.0, 1.0], 2),
            [0.5, 0.5, 0.0]
        );
        assert_eq!(downmix(&[0.25, 0.5], 1), [0.25, 0.5]);
        // A trailing partial frame is dropped rather than read past.
        assert_eq!(downmix(&[1.0, 1.0, 1.0], 2), [1.0]);
    }

    #[test]
    fn the_callback_keeps_mono_frames_up_to_the_cap() {
        let mut mono = Vec::with_capacity(3);
        assert!(!push_mono(&mut mono, &[1.0, 0.0, 0.5, 0.5], 2, 3));
        assert!(push_mono(&mut mono, &[-1.0, 1.0, 0.25, 0.25], 2, 3));
        assert_eq!(mono, [0.5, 0.5, 0.0]);
        assert_eq!(mono.capacity(), 3, "the reserved memory never moves");
    }

    #[test]
    fn resample_keeps_length_and_pitch() {
        let tone = sine(440.0, 48_000, 1.0, 0.5);
        let out = resample(&tone, 48_000, WHISPER_RATE);
        assert_eq!(out.len(), 16_000);
        // 440 Hz crosses zero 880 times a second, before and after.
        let crossings = zero_crossings(&out);
        assert!((870..=890).contains(&crossings), "{crossings}");

        let cd = sine(440.0, 44_100, 1.0, 0.5);
        assert_eq!(resample(&cd, 44_100, WHISPER_RATE).len(), 16_000);
        let low = sine(440.0, 8_000, 1.0, 0.5);
        assert_eq!(resample(&low, 8_000, WHISPER_RATE).len(), 16_000);
        assert_eq!(
            resample(&[0.1, 0.2], WHISPER_RATE, WHISPER_RATE),
            [0.1, 0.2]
        );
        assert!(resample(&[], 48_000, WHISPER_RATE).is_empty());
    }

    #[test]
    fn resample_damps_tones_above_the_new_band() {
        // 15 kHz cannot exist at 16 kHz; the box filter keeps it from folding back loudly.
        let high = sine(15_000.0, 48_000, 0.5, 0.5);
        let out = resample(&high, 48_000, WHISPER_RATE);
        assert!(rms(&out) < 0.1, "{}", rms(&out));
        let speech_band = sine(1_000.0, 48_000, 0.5, 0.5);
        assert!(rms(&resample(&speech_band, 48_000, WHISPER_RATE)) > 0.3);
    }

    #[test]
    fn to_whisper_turns_stereo_48k_into_mono_16k() {
        let mono = sine(300.0, 48_000, 0.5, 0.4);
        let stereo: Vec<f32> = mono.iter().flat_map(|s| [*s, *s]).collect();
        let recording = Recording {
            samples: Zeroizing::new(stereo),
            rate: 48_000,
            channels: 2,
            callbacks: 1,
            elapsed: Duration::from_millis(500),
        };
        assert_eq!(to_whisper(&recording).len(), 8_000);
    }

    #[test]
    fn energy_gate_drops_silence_noise_and_clicks() {
        assert!(!has_speech(&[]));
        assert!(!has_speech(&vec![0.0; 16_000]));
        // Faint room noise, well under the threshold.
        assert!(!has_speech(&sine(120.0, 16_000, 2.0, 0.003)));
        // A click of 100 ms is not speech.
        let mut click = vec![0.0; 16_000];
        click[..1_600].copy_from_slice(&sine(500.0, 16_000, 0.1, 0.5));
        assert!(!has_speech(&click));
        // Half a second of voice level passes.
        let mut voice = vec![0.0; 16_000];
        voice[4_000..12_000].copy_from_slice(&sine(220.0, 16_000, 0.5, 0.1));
        assert!(has_speech(&voice));
    }

    #[test]
    fn blocked_microphone_is_recognized() {
        let recording = |samples: Vec<f32>, callbacks, millis| Recording {
            samples: Zeroizing::new(samples),
            rate: 16_000,
            channels: 1,
            callbacks,
            elapsed: Duration::from_millis(millis),
        };
        assert!(looks_blocked(&recording(Vec::new(), 0, 1_000)));
        assert!(looks_blocked(&recording(vec![0.0; 16_000], 50, 1_000)));
        assert!(!looks_blocked(&recording(vec![0.0001; 16_000], 50, 1_000)));
        // Too short to judge: a quick tap of the key, with or without a first buffer.
        assert!(!looks_blocked(&recording(vec![0.0; 100], 1, 20)));
        assert!(!looks_blocked(&recording(Vec::new(), 0, 30)));
    }

    #[test]
    fn display_level_is_clamped() {
        assert_eq!(display_level(&[]), 0.0);
        assert_eq!(display_level(&[1.0, -1.0]), 1.0);
        assert!(display_level(&sine(200.0, 16_000, 0.1, 0.05)) > 0.1);
    }
}
