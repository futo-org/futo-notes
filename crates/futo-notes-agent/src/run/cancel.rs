//! The two ways a run step waits: on a future or on blocking store work, each
//! abandoned when the run is cancelled first.
use tokio::sync::watch;

/// Awaits `work` unless the run is cancelled first (None).
pub(super) async fn cancellable<T>(
    cancel: &mut watch::Receiver<bool>,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    if *cancel.borrow() {
        return None;
    }
    tokio::select! {
        biased;
        _ = cancel.changed() => None,
        done = work => Some(done),
    }
}

/// Runs blocking store work off the runtime; None when the run is cancelled first.
pub(super) async fn blocking<T, F>(cancel: &mut watch::Receiver<bool>, work: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    if *cancel.borrow() {
        return None;
    }
    let task = tokio::task::spawn_blocking(work);
    tokio::select! {
        biased;
        _ = cancel.changed() => None,
        done = task => match done {
            Ok(value) => Some(value),
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => None,
        },
    }
}
