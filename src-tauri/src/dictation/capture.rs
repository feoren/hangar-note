//! The microphone through cpal (WASAPI, CoreAudio, ALSA), as Hangar's `dictation/audio.rs`.
//! Samples stay in memory, capped at 60 s, never written or logged.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use hangar_note_core::dictation::audio::{
    display_level, push_mono, AudioSource, Capture, CaptureError, Recording, MAX_SECONDS,
};
use hangar_note_core::fsio::lock;
use zeroize::Zeroizing;

/// How long opening the device may take.
const OPEN_LIMIT: Duration = Duration::from_secs(10);

/// The default input device through cpal (WASAPI, CoreAudio, ALSA).
pub struct CpalSource;

struct Shared {
    /// Mono, reserved in full up front: growing would leave copies of the audio in freed memory.
    samples: Mutex<Zeroizing<Vec<f32>>>,
    channels: u16,
    cap: usize,
    callbacks: AtomicU32,
    level: AtomicU32,
    full: AtomicBool,
}

impl Shared {
    fn push(&self, block: &[f32]) {
        self.callbacks.fetch_add(1, Ordering::Relaxed);
        self.level
            .store(display_level(block).to_bits(), Ordering::Relaxed);
        let mut samples = lock(&self.samples);
        if push_mono(&mut samples, block, self.channels, self.cap) {
            self.full.store(true, Ordering::Relaxed);
        }
    }
}

struct CpalCapture {
    stop: mpsc::Sender<()>,
    thread: JoinHandle<()>,
    shared: Arc<Shared>,
    rate: u32,
    started: Instant,
}

impl Capture for CpalCapture {
    fn finish(self: Box<Self>) -> Recording {
        let CpalCapture {
            stop,
            thread,
            shared,
            rate,
            started,
        } = *self;
        let elapsed = started.elapsed();
        let _ = stop.send(());
        // The thread drops the stream (closes the microphone) before it ends.
        let _ = thread.join();
        let samples = std::mem::take(&mut *lock(&shared.samples));
        Recording {
            samples,
            rate,
            channels: 1,
            callbacks: u64::from(shared.callbacks.load(Ordering::Relaxed)),
            elapsed,
        }
    }
}

fn map_error(error: &cpal::Error) -> CaptureError {
    match error.kind() {
        cpal::ErrorKind::PermissionDenied => CaptureError::PermissionDenied,
        cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::HostUnavailable => {
            CaptureError::NoMicrophone
        }
        _ => CaptureError::Failed(error.to_string()),
    }
}

/// Converts one block of any sample format to f32 and hands it to `shared`.
fn build_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, cpal::Error> {
    use cpal::traits::DeviceTrait as _;
    use cpal::Sample as _;
    let stream_config = config.config();
    let on_error = |error: cpal::Error| {
        // The stream's own failure (device unplugged); the recording keeps what it has.
        eprintln!("hangar-note: dictation input stream: {error}");
    };
    macro_rules! stream {
        ($t:ty) => {{
            let shared = shared.clone();
            let mut block: Vec<f32> = Vec::new();
            device.build_input_stream::<$t, _, _>(
                stream_config,
                move |data: &[$t], _| {
                    block.clear();
                    block.extend(data.iter().map(|s| s.to_sample::<f32>()));
                    shared.push(&block);
                    block.iter_mut().for_each(|s| *s = 0.0);
                },
                on_error,
                None,
            )
        }};
    }
    match config.sample_format() {
        cpal::SampleFormat::F32 => stream!(f32),
        cpal::SampleFormat::I16 => stream!(i16),
        cpal::SampleFormat::U16 => stream!(u16),
        cpal::SampleFormat::I32 => stream!(i32),
        cpal::SampleFormat::U8 => stream!(u8),
        cpal::SampleFormat::I8 => stream!(i8),
        cpal::SampleFormat::F64 => stream!(f64),
        other => Err(cpal::Error::with_message(
            cpal::ErrorKind::UnsupportedConfig,
            format!("sample format {other:?}"),
        )),
    }
}

impl AudioSource for CpalSource {
    fn has_input(&self) -> bool {
        use cpal::traits::HostTrait as _;
        cpal::default_host().default_input_device().is_some()
    }

    fn open(&self, level: Box<dyn Fn(f32) + Send>) -> Result<Box<dyn Capture>, CaptureError> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(Arc<Shared>, u32), CaptureError>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        // The stream lives on its own thread: cpal streams are not `Send` on every platform.
        let thread = std::thread::Builder::new()
            .name("dictation-capture".to_owned())
            .spawn(move || {
                use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
                let host = cpal::default_host();
                let Some(device) = host.default_input_device() else {
                    let _ = ready_tx.send(Err(CaptureError::NoMicrophone));
                    return;
                };
                let config = match device.default_input_config() {
                    Ok(config) => config,
                    Err(error) => {
                        let _ = ready_tx.send(Err(map_error(&error)));
                        return;
                    }
                };
                let rate = config.sample_rate();
                let channels = config.channels();
                let cap = (rate as usize).saturating_mul(MAX_SECONDS as usize);
                let shared = Arc::new(Shared {
                    samples: Mutex::new(Zeroizing::new(Vec::with_capacity(cap))),
                    channels,
                    cap,
                    callbacks: AtomicU32::new(0),
                    level: AtomicU32::new(0),
                    full: AtomicBool::new(false),
                });
                let mut stream = match build_stream(&device, &config, shared.clone()) {
                    Ok(stream) => Some(stream),
                    Err(error) => {
                        let _ = ready_tx.send(Err(map_error(&error)));
                        return;
                    }
                };
                if let Some(Err(error)) = stream.as_ref().map(|s| s.play()) {
                    let _ = ready_tx.send(Err(map_error(&error)));
                    return;
                }
                let _ = ready_tx.send(Ok((shared.clone(), rate)));
                // Until stop (or the window side hung up); meanwhile the level ten times a second.
                while let Err(mpsc::RecvTimeoutError::Timeout) =
                    stop_rx.recv_timeout(Duration::from_millis(100))
                {
                    if shared.full.load(Ordering::Relaxed) && stream.is_some() {
                        // The cap: the microphone closes now, the key may still be held.
                        stream = None;
                        level(0.0);
                    } else if stream.is_some() {
                        level(f32::from_bits(shared.level.load(Ordering::Relaxed)));
                    }
                }
                drop(stream);
            })
            .map_err(|error| CaptureError::Failed(error.to_string()))?;
        match ready_rx.recv_timeout(OPEN_LIMIT) {
            Ok(Ok((shared, rate))) => Ok(Box::new(CpalCapture {
                stop: stop_tx,
                thread,
                shared,
                rate,
                started: Instant::now(),
            })),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            // A driver that hangs: the thread is left behind, and ends itself once the driver
            // returns, since `stop_tx` is dropped here.
            Err(mpsc::RecvTimeoutError::Timeout) => Err(CaptureError::Failed(
                "the device did not open in time".to_owned(),
            )),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = thread.join();
                Err(CaptureError::Failed("capture thread ended".to_owned()))
            }
        }
    }
}
