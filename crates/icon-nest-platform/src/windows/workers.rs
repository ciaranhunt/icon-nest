//! Fixed-size STA workers isolate slow Shell extensions from rendering. Icons
//! have a separate queue so thumbnail providers cannot starve file operations.
use super::com::ComGuard;
use crate::PlatformError;
use async_channel::{Sender, bounded};
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

type Job = Box<dyn FnOnce() + Send>;
static SHELL: OnceLock<Sender<Job>> = OnceLock::new();
static ICONS: OnceLock<Sender<Job>> = OnceLock::new();

fn pool() -> Sender<Job> {
    let (sender, receiver) = bounded::<Job>(32);
    for _ in 0..4 {
        let jobs = receiver.clone();
        let _ = std::thread::Builder::new()
            .name("icon-nest-sta".into())
            .spawn(move || {
                let Ok(_com) = ComGuard::enter() else {
                    return;
                };
                while let Ok(job) = jobs.recv_blocking() {
                    job();
                }
            });
    }
    sender
}

pub(super) fn shell<T: Send + 'static>(
    seconds: u64,
    job: impl FnOnce() -> Result<T, PlatformError> + Send + 'static,
) -> Result<T, PlatformError> {
    submit(SHELL.get_or_init(pool), seconds, job)
}

pub(super) fn icon<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, PlatformError> + Send + 'static,
) -> Result<T, PlatformError> {
    submit(ICONS.get_or_init(pool), 2, job)
}

fn submit<T: Send + 'static>(
    queue: &Sender<Job>,
    seconds: u64,
    job: impl FnOnce() -> Result<T, PlatformError> + Send + 'static,
) -> Result<T, PlatformError> {
    let timeout = Duration::from_secs(seconds);
    let deadline = Instant::now() + timeout;
    let (tx, rx) = mpsc::sync_channel(1);
    queue
        .try_send(Box::new(move || {
            // Do not start a queued mutation after the caller has timed out.
            if Instant::now() < deadline {
                let _ = tx.send(job());
            }
        }))
        .map_err(|_| PlatformError::Timeout("Shell 工作队列已满或不可用".into()))?;
    rx.recv_timeout(timeout)
        .map_err(|_| PlatformError::Timeout("Shell 操作超时，请检查桌面刷新结果".into()))?
}
