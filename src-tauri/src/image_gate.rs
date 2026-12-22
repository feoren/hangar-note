//! How many images are stored or read at once (ADR 0038). Each may take several times its 10 MiB
//! while it is decoded, hashed and encoded, and a note full of images asks for all of them together.

use tauri::async_runtime::{channel, spawn_blocking, Receiver, Sender};

use crate::windows::AppError;

/// Images worked on at once, over all windows; the others wait their turn.
const AT_ONCE: usize = 3;

/// The places are the free slots of a bounded channel nothing is ever sent through: Tauri hands out
/// tokio's channel but not its semaphore, and this needs no dependency of its own.
pub struct ImageGate {
    places: Sender<()>,
    /// Keeps the channel open.
    _open: Receiver<()>,
}

impl Default for ImageGate {
    fn default() -> Self {
        let (places, open) = channel(AT_ONCE);
        Self {
            places,
            _open: open,
        }
    }
}

impl ImageGate {
    /// Runs `work` on a blocking thread once a place is free. The place is taken before the thread
    /// is asked for and kept until `work` ends, also when nobody waits for its answer anymore.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, AppError> {
        let place = self
            .places
            .clone()
            .reserve_owned()
            .await
            .map_err(|error| AppError::Task(error.to_string()))?;
        spawn_blocking(move || {
            let _place = place;
            work()
        })
        .await
        .map_err(|error| AppError::Task(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn only_a_few_images_are_worked_on_at_once() {
        let gate = Arc::new(ImageGate::default());
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let tasks: Vec<_> = (0..12)
            .map(|index| {
                let (gate, running, most) = (gate.clone(), running.clone(), most.clone());
                tauri::async_runtime::spawn(async move {
                    gate.run(move || {
                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(20));
                        running.fetch_sub(1, Ordering::SeqCst);
                        // One that fails gives its place back as well.
                        assert_ne!(index, 0, "expected panic of this test");
                        index
                    })
                    .await
                })
            })
            .collect();
        let done = tasks
            .into_iter()
            .map(|task| tauri::async_runtime::block_on(task).unwrap())
            .filter(Result::is_ok)
            .count();
        assert_eq!(done, 11);
        assert_eq!(most.load(Ordering::SeqCst), AT_ONCE);
    }
}
