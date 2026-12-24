//! Speech to text with whisper.cpp, as Hangar's `dictation/whisper.rs`. The model is loaded per
//! transcription and dropped right after: loading takes 0.1 to 0.3 s (measured by Hangar),
//! keeping it would hold 250 to 500 MB of memory for a feature used now and then.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};

use hangar_note_core::dictation::speech::{Language, TranscribeError, Transcriber};

pub struct Whisper;

/// Threads for whisper: half the logical cores (about the physical ones), at most 8. Measured: 8
/// threads take 35 % less time than 4 on a 12-core CPU; more would only slow the rest of the machine.
pub fn threads() -> i32 {
    let logical = std::thread::available_parallelism().map_or(4, std::num::NonZeroUsize::get);
    i32::try_from((logical / 2).clamp(1, 8)).unwrap_or(4)
}

static LOGGING: Once = Once::new();

/// whisper.cpp asks this between its steps whether to give up.
///
/// # Safety
///
/// `flag` points to a live `AtomicBool`.
unsafe extern "C" fn aborted(flag: *mut c_void) -> bool {
    // SAFETY: `transcribe` passes its `Arc<AtomicBool>`, which outlives the call that asks here.
    unsafe { &*flag.cast::<AtomicBool>() }.load(Ordering::Relaxed)
}

impl Transcriber for Whisper {
    fn transcribe(
        &self,
        model: &[u8],
        audio: &[f32],
        language: Language,
        abort: &Arc<AtomicBool>,
    ) -> Result<String, TranscribeError> {
        use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
        // Without a logging feature this swallows whisper.cpp's and ggml's console output.
        LOGGING.call_once(whisper_rs::install_logging_hooks);
        let context =
            WhisperContext::new_from_buffer_with_params(model, WhisperContextParameters::default())
                .map_err(|_| TranscribeError::Load)?;
        let mut state = context
            .create_state()
            .map_err(|_| TranscribeError::Failed)?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(threads());
        params.set_language(language.code());
        params.set_no_context(true);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        // SAFETY: the flag the callback reads is `abort`, alive until `full` has returned, and it
        // is only read. whisper-rs's own safe setter is not used: its trampoline casts wrongly.
        unsafe {
            params.set_abort_callback(Some(aborted));
            params.set_abort_callback_user_data(Arc::as_ptr(abort).cast_mut().cast());
        }
        state
            .full(params, audio)
            .map_err(|_| TranscribeError::Failed)?;
        let mut text = String::new();
        for segment in state.as_iter() {
            if let Ok(part) = segment.to_str_lossy() {
                text.push_str(&part);
            }
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_stay_in_range() {
        assert!((1..=8).contains(&threads()));
    }
}
