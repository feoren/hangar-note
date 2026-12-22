//! What reaches the app from outside through a window procedure of the main thread (a second
//! start, a key combination for the whole system), done in order on a thread of its own once the
//! app has started.
//!
//! Such a call can arrive in the middle of a window being built: WebView2 pumps messages while it
//! is created. Building another window right there waits for a lock the same thread already holds
//! further up its stack, and the app hangs for good. On its own thread the call waits for the
//! main thread's event loop like any other instead.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;

use crate::fsio::lock;

#[derive(Debug)]
pub struct AfterStart<T> {
    sender: Sender<T>,
    /// Taken by [`AfterStart::start`].
    receiver: Mutex<Option<Receiver<T>>>,
}

impl<T> Default for AfterStart<T> {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver: Mutex::new(Some(receiver)),
        }
    }
}

impl<T: Send + 'static> AfterStart<T> {
    /// Leaves `item` for the thread and returns at once. `false` when that thread is gone.
    pub fn push(&self, item: T) -> bool {
        self.sender.send(item).is_ok()
    }

    /// The app has started: everything left so far and from now on goes to `act`, one after the
    /// other. A second call does nothing.
    pub fn start(&self, mut act: impl FnMut(T) + Send + 'static) -> std::io::Result<()> {
        let Some(receiver) = lock(&self.receiver).take() else {
            return Ok(());
        };
        std::thread::Builder::new()
            .name("from-outside".into())
            .spawn(move || {
                for item in receiver {
                    act(item);
                }
            })
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(5);

    /// The hang of 0.10.0-258: a second start came while the first one built its window. The
    /// caller holds the window lock here; acting on its thread would never return.
    #[test]
    fn a_call_during_the_start_waits_and_never_runs_on_the_callers_thread() {
        let window_lock = std::sync::Arc::new(Mutex::new(()));
        let queue = AfterStart::default();
        let (done, seen) = mpsc::channel();

        let building = lock(&window_lock);
        assert!(queue.push("second start"));
        assert!(queue.push("key"));
        assert!(seen.try_recv().is_err());
        let for_thread = window_lock.clone();
        queue
            .start(move |item| {
                let _window = lock(&for_thread);
                done.send((item, std::thread::current().id())).unwrap();
            })
            .unwrap();
        assert!(seen.recv_timeout(Duration::from_millis(50)).is_err());
        drop(building);

        let (first, thread) = seen.recv_timeout(WAIT).unwrap();
        assert_eq!(first, "second start");
        assert_ne!(thread, std::thread::current().id());
        assert_eq!(seen.recv_timeout(WAIT).unwrap().0, "key");
        assert!(queue.push("later"));
        assert_eq!(seen.recv_timeout(WAIT).unwrap().0, "later");
    }

    #[test]
    fn starting_twice_keeps_the_first_thread() {
        let queue = AfterStart::default();
        let (done, seen) = mpsc::channel();
        queue.start(move |item| done.send(item).unwrap()).unwrap();
        queue.start(|_: u8| panic!("not used")).unwrap();
        assert!(queue.push(1));
        assert_eq!(seen.recv_timeout(WAIT).unwrap(), 1);
    }
}
