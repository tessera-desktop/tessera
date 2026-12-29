//! Process signal helpers for graceful shutdown (`SIGINT`/`SIGTERM`).

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

static ACTIVE_FLAG: AtomicPtr<AtomicBool> = AtomicPtr::new(std::ptr::null_mut());
static ACTIVE_SIGNAL: AtomicPtr<ShutdownInner> = AtomicPtr::new(std::ptr::null_mut());

struct ShutdownInner {
    flag: AtomicBool,
    event_fd: OwnedFd,
}

impl ShutdownInner {
    fn trigger_async_signal_safe(&self) {
        self.flag.store(true, Ordering::Release);
        let value: u64 = 1;
        // SAFETY: `write(2)` on a non-blocking `eventfd` is POSIX async-signal-safe
        // and `self.event_fd` stays valid for the lifetime of `ShutdownInner`.
        unsafe {
            let _ = libc::write(
                self.event_fd.as_raw_fd(),
                (&value as *const u64).cast(),
                std::mem::size_of::<u64>(),
            );
        }
    }
}

/// Async-signal-safe shutdown latch backed by an `eventfd(2)` so event loops
/// can block in `poll(2)` with zero idle timer wakeups (ADR-0364).
#[derive(Clone)]
pub struct ShutdownSignal(Arc<ShutdownInner>);

impl ShutdownSignal {
    /// Allocate a fresh, untriggered shutdown signal.
    pub fn new() -> io::Result<Self> {
        // SAFETY: `eventfd` takes plain integer arguments and returns a new fd or -1.
        let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a newly created, uniquely owned descriptor.
        let event_fd = unsafe { OwnedFd::from_raw_fd(fd) };
        Ok(Self(Arc::new(ShutdownInner {
            flag: AtomicBool::new(false),
            event_fd,
        })))
    }

    /// Mark shutdown triggered and wake any thread blocked in [`Self::wait_readable`].
    pub fn trigger(&self) {
        self.0.trigger_async_signal_safe();
    }

    /// Whether shutdown has been triggered.
    #[must_use]
    pub fn is_triggered(&self) -> bool {
        self.0.flag.load(Ordering::Acquire)
    }

    /// Underlying `eventfd` file descriptor for custom `poll(2)` sets.
    #[must_use]
    pub fn raw_fd(&self) -> RawFd {
        self.0.event_fd.as_raw_fd()
    }

    /// Wire `SIGINT` and `SIGTERM` to trigger this signal.
    pub fn install_signal_handlers(&self) -> io::Result<()> {
        let raw = Arc::into_raw(Arc::clone(&self.0)).cast_mut();
        let prev = ACTIVE_SIGNAL.swap(raw, Ordering::AcqRel);
        if !prev.is_null() {
            // SAFETY: `prev` came from `Arc::into_raw`.
            unsafe { drop(Arc::from_raw(prev)) };
        }
        register_signal(libc::SIGINT)?;
        register_signal(libc::SIGTERM)?;
        Ok(())
    }

    /// Block until `fd` is readable (or errored/hung up) or shutdown triggers.
    ///
    /// Returns `Ok(true)` when `fd` has an event to service, and `Ok(false)`
    /// once shutdown has been triggered.
    pub fn wait_readable(&self, fd: RawFd) -> io::Result<bool> {
        loop {
            if self.is_triggered() {
                return Ok(false);
            }
            let mut fds = [
                libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // SAFETY: `fds` is a valid 2-element `pollfd` array for the call duration.
            let rc = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
            if rc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if self.is_triggered() || (fds[1].revents & libc::POLLIN) != 0 {
                return Ok(false);
            }
            if fds[0].revents != 0 {
                return Ok(true);
            }
        }
    }
}

extern "C" fn handle_signal(_sig: libc::c_int) {
    let ptr = ACTIVE_FLAG.load(Ordering::Acquire);
    if !ptr.is_null() {
        // SAFETY: `ptr` comes from `Arc::into_raw` before `sigaction` and is
        // only reclaimed after a newer pointer is swapped in.
        unsafe { (*ptr).store(true, Ordering::Release) };
    }
    let sig_ptr = ACTIVE_SIGNAL.load(Ordering::Acquire);
    if !sig_ptr.is_null() {
        // SAFETY: `sig_ptr` comes from `Arc::into_raw` before `sigaction` and is
        // only reclaimed after a newer pointer is swapped in.
        unsafe { (*sig_ptr).trigger_async_signal_safe() };
    }
}

fn register_signal(sig: libc::c_int) -> io::Result<()> {
    let mut sa: libc::sigaction = unsafe { std::mem::zeroed() };
    sa.sa_sigaction = handle_signal as *const () as usize;
    sa.sa_flags = libc::SA_RESTART;
    unsafe { libc::sigemptyset(&mut sa.sa_mask) };
    if unsafe { libc::sigaction(sig, &sa, std::ptr::null_mut()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Install `SIGINT` and `SIGTERM` handlers that set the returned flag to `true`.
pub fn install_shutdown_flag() -> io::Result<Arc<AtomicBool>> {
    let flag = Arc::new(AtomicBool::new(false));
    install_shutdown_flag_into(&flag)?;
    Ok(flag)
}

/// Install `SIGINT` and `SIGTERM` handlers that set `flag` to `true`.
pub fn install_shutdown_flag_into(flag: &Arc<AtomicBool>) -> io::Result<()> {
    let raw = Arc::into_raw(Arc::clone(flag)).cast_mut();
    let prev = ACTIVE_FLAG.swap(raw, Ordering::AcqRel);
    if !prev.is_null() {
        // SAFETY: `prev` came from `Arc::into_raw`.
        unsafe { drop(Arc::from_raw(prev)) };
    }
    register_signal(libc::SIGINT)?;
    register_signal(libc::SIGTERM)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn shutdown_signal_wakes_blocked_wait_immediately() {
        let signal = ShutdownSignal::new().expect("eventfd");
        let (rx, _tx) = UnixStream::pair().expect("pair");
        let waiter_signal = signal.clone();
        let started = Instant::now();
        let handle = thread::spawn(move || waiter_signal.wait_readable(rx.as_raw_fd()));
        thread::sleep(Duration::from_millis(20));
        signal.trigger();
        let ready = handle.join().expect("join").expect("wait_readable");
        assert!(!ready, "trigger must wake with false");
        assert!(signal.is_triggered());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn shutdown_signal_reports_fd_readiness_when_not_triggered() {
        let signal = ShutdownSignal::new().expect("eventfd");
        let (rx, mut tx) = UnixStream::pair().expect("pair");
        let waiter_signal = signal.clone();
        let handle = thread::spawn(move || waiter_signal.wait_readable(rx.as_raw_fd()));
        thread::sleep(Duration::from_millis(20));
        tx.write_all(b"x").expect("write");
        let ready = handle.join().expect("join").expect("wait_readable");
        assert!(ready, "readable fd must wake with true");
        assert!(!signal.is_triggered());
    }
}
