//! Wayland clipboard integration for portico-ui text fields.
//!
//! portico-ui owns text editing and reports copy/paste intent through its
//! [`portico_ui_clipboard`](portico_ui::sys::portico_ui_clipboard) host callbacks. This module
//! turns those callbacks into event-loop messages, and implements the
//! Wayland side against the seat's `wl_data_device`:
//!
//! - **copy** creates a `wl_data_source`, offers UTF-8 text MIME types, and
//!   answers every `send` with the selected text;
//! - **paste** reads the current `wl_data_offer` on a worker thread with a
//!   bounded timeout, then delivers the payload to portico-ui through `Ui::paste`.
//!
//! The clipboard is explicit-only ([ADR-0043]): no primary selection is
//! advertised or consumed. Both directions use the standard
//! `wl_data_device` family, so the compositor's clipboard manager sees the
//! same selection a Ctrl+C or Ctrl+V in any other client would.
//!
//! [ADR-0043]: ../../../docs/adr/0043-explicit-clipboard-only.md

use std::ffi::c_void;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::raw::c_char;
use std::rc::Rc;
use std::slice;
use std::thread;
use std::time::{Duration, Instant};

use tessera_wl_client::WakeSender;

/// Largest clipboard payload accepted, matching portico-ui's staging buffer. Text
/// fields cannot use more, and an unbounded peer must not grow our heap.
const MAX_CLIPBOARD_BYTES: usize = 1024 * 1024 - 1; // Portico reserves a trailing NUL.
/// A clipboard owner that neither sends nor closes its pipe must not pin a
/// worker thread forever.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(5);
/// Cap simultaneous outgoing clipboard write threads so a peer spamming
/// `wl_data_offer.receive` cannot exhaust process thread limits.
const MAX_CONCURRENT_WRITES: usize = 8;

static ACTIVE_WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct WriteSlot;

impl WriteSlot {
    fn try_acquire() -> Option<Self> {
        use std::sync::atomic::Ordering;
        let mut current = ACTIVE_WRITES.load(Ordering::Relaxed);
        while current < MAX_CONCURRENT_WRITES {
            match ACTIVE_WRITES.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(Self),
                Err(observed) => current = observed,
            }
        }
        None
    }
}

impl Drop for WriteSlot {
    fn drop(&mut self) {
        ACTIVE_WRITES.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}
/// MIME types a text field can consume, most specific first. `UTF8_STRING`
/// covers X11-style clients; the charset parameter is what GTK and Qt emit.
pub(crate) const TEXT_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

/// Requests portico-ui raises on the host side of the clipboard interface.
#[derive(Debug, PartialEq, Eq)]
pub enum HostEvent {
    /// Ctrl+V: read the current selection.
    Paste(u64),
    /// Only the latest request may complete the editor's pending paste.
    ReadFinished(u64, Option<String>),
    /// Ctrl+C or Ctrl+X: own the selection with this payload.
    Copy(String),
}

/// Owns the event sender behind portico-ui's C callbacks. The shared value has a
/// stable address for the lifetime of the window, so the raw user pointer in
/// `portico_ui_desc` stays valid across surface reconfiguration.
pub struct Host {
    events: WakeSender<HostEvent>,
    request: std::cell::Cell<u64>,
}

impl Host {
    pub fn new(events: WakeSender<HostEvent>) -> Rc<Self> {
        Rc::new(Self {
            events,
            request: Default::default(),
        })
    }

    pub(super) fn descriptor(&self) -> portico_ui::sys::portico_ui_clipboard {
        portico_ui::sys::portico_ui_clipboard {
            request_text: Some(request_text),
            set_text: Some(set_text),
            user: self.as_user_data(),
        }
    }

    pub(super) fn current(&self, request: u64) -> bool {
        self.request.get() == request
    }

    /// Stable pointer for `portico_ui_desc.clipboard.user`.
    fn as_user_data(&self) -> *mut c_void {
        (self as *const Self).cast_mut().cast()
    }

    fn send(&self, event: HostEvent) {
        let _ = self.events.send(event);
    }
}

/// `portico_ui_clipboard.request_text`: the focused text widget wants a paste.
///
/// # Safety
/// `user` must be the pointer from [`Host::as_user_data`] and remain valid
/// for the call.
unsafe extern "C" fn request_text(user: *mut c_void) {
    // SAFETY: portico-ui echoes the pointer we gave it; it stays owned by `App`.
    let Some(host) = (unsafe { (user as *const Host).as_ref() }) else {
        return;
    };
    let request = host.request.get().wrapping_add(1);
    host.request.set(request);
    host.send(HostEvent::Paste(request));
}

/// `portico_ui_clipboard.set_text`: a text widget copied or cut a selection.
///
/// # Safety
/// `utf8` must point to `len` readable bytes; `user` must be the pointer from
/// [`Host::as_user_data`]. portico-ui satisfies both for the duration of the call.
unsafe extern "C" fn set_text(utf8: *const c_char, len: usize, user: *mut c_void) {
    if utf8.is_null() || len == 0 {
        return;
    }
    // SAFETY: the callback contract guarantees `len` bytes at `utf8`.
    let bytes = unsafe { slice::from_raw_parts(utf8.cast::<u8>(), len) };
    let Ok(text) = std::str::from_utf8(bytes) else {
        log::warn!("settings: clipboard copy supplied non-UTF-8 text");
        return;
    };
    // SAFETY: see `request_text`.
    let Some(host) = (unsafe { (user as *const Host).as_ref() }) else {
        return;
    };
    let mut end = text.len().min(MAX_CLIPBOARD_BYTES);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    host.send(HostEvent::Copy(text[..end].to_owned()));
}

/// Pick the best text MIME type from an offer. The comparison is
/// case-insensitive and ignores parameters on the generic `text/plain` entry.
pub(crate) fn pick_text_mime(mime_types: &[String]) -> Option<String> {
    for wanted in TEXT_MIME_TYPES {
        if let Some(found) = mime_types
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(wanted))
        {
            return Some(found.clone());
        }
    }
    mime_types
        .iter()
        .find(|candidate| {
            let mut parts = candidate.split(';');
            let base_is_plain = parts
                .next()
                .is_some_and(|base| base.trim().eq_ignore_ascii_case("text/plain"));
            let charset = parts.find_map(|parameter| {
                let (name, value) = parameter.split_once('=')?;
                name.trim()
                    .eq_ignore_ascii_case("charset")
                    .then_some(value.trim())
            });
            base_is_plain && charset.is_none_or(|value| value.eq_ignore_ascii_case("utf-8"))
        })
        .cloned()
}

/// Whether a `wl_data_source.send` request asks for a UTF-8 text MIME type
/// this client can fulfill.
pub(crate) fn is_supported_text_mime(mime_type: &str) -> bool {
    TEXT_MIME_TYPES
        .iter()
        .any(|supported| mime_type.eq_ignore_ascii_case(supported))
}

/// Write a UTF-8 selection payload to a receiver's pipe on a worker thread
/// with non-blocking I/O and a bounded timeout so a stalled paste recipient
/// cannot freeze the Settings UI event loop.
pub(crate) fn spawn_write(pipe: OwnedFd, text: String) {
    let Some(slot) = WriteSlot::try_acquire() else {
        log::debug!("settings: dropping clipboard write; too many concurrent transfers");
        return;
    };
    let spawned = thread::Builder::new()
        .name("settings-clipboard-write".into())
        .spawn(move || {
            let _slot = slot;
            let _ = write_bounded(pipe, text.as_bytes(), TRANSFER_TIMEOUT);
        });
    if let Err(error) = spawned {
        log::warn!("settings: could not start clipboard writer: {error}");
    }
}

fn write_bounded(pipe: OwnedFd, bytes: &[u8], timeout: Duration) -> bool {
    let raw = pipe.as_raw_fd();
    // SAFETY: `pipe` owns `raw` throughout both fcntl calls.
    let nonblocking_ok = unsafe {
        let flags = libc::fcntl(raw, libc::F_GETFL);
        flags >= 0 && libc::fcntl(raw, libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
    };
    if !nonblocking_ok {
        return false;
    }
    let deadline = Instant::now() + timeout;
    let mut offset = 0usize;
    while offset < bytes.len() {
        let remaining = &bytes[offset..];
        // SAFETY: `raw` is a valid open descriptor and `remaining` is valid for its length.
        let written = unsafe { libc::write(raw, remaining.as_ptr().cast(), remaining.len()) };
        if written > 0 {
            offset += written as usize;
            continue;
        }
        if written == 0 {
            return false;
        }
        let error = io::Error::last_os_error();
        match error.kind() {
            io::ErrorKind::Interrupted => continue,
            io::ErrorKind::WouldBlock => {
                if !wait_pipe(raw, libc::POLLOUT, deadline) {
                    log::debug!("settings: clipboard write timed out");
                    return false;
                }
            }
            _ => {
                log::debug!("settings: clipboard write failed: {error}");
                return false;
            }
        }
    }
    true
}

// Use one deadline for the entire transfer, including interrupted polls.
fn wait_pipe(fd: i32, events: i16, deadline: Instant) -> bool {
    let mut poll_fd = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    while let Some(wait) = deadline.checked_duration_since(Instant::now()) {
        let ms = wait.as_millis().clamp(1, i32::MAX as u128) as i32;
        // SAFETY: poll_fd is writable and its owner keeps fd open.
        let ready = unsafe { libc::poll(&mut poll_fd, 1, ms) };
        if ready > 0 {
            // Drain buffered input and observe EOF after the writer closes.
            return if events == libc::POLLIN {
                poll_fd.revents & (libc::POLLIN | libc::POLLHUP) != 0
            } else {
                poll_fd.revents & libc::POLLOUT != 0
                    && poll_fd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) == 0
            };
        }
        if ready == 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            break;
        }
    }
    false
}

impl Host {
    pub(super) fn spawn_read(&self, pipe: OwnedFd, request: u64) -> io::Result<()> {
        let events = self.events.clone();
        thread::Builder::new()
            .name("settings-clipboard-read".into())
            .spawn(move || {
                let text =
                    read_bounded(File::from(pipe)).and_then(|bytes| String::from_utf8(bytes).ok());
                let _ = events.send(HostEvent::ReadFinished(request, text));
            })?;
        Ok(())
    }
}

fn read_bounded(mut reader: File) -> Option<Vec<u8>> {
    let deadline = Instant::now() + TRANSFER_TIMEOUT;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        if !wait_pipe(reader.as_raw_fd(), libc::POLLIN, deadline) {
            log::debug!("settings: clipboard transfer timed out");
            return None;
        }
        match reader.read(&mut chunk) {
            Ok(0) => return Some(bytes),
            Ok(read) => {
                if bytes.len() + read > MAX_CLIPBOARD_BYTES {
                    log::warn!("settings: clipboard payload exceeds {MAX_CLIPBOARD_BYTES} bytes");
                    return None;
                }
                bytes.extend_from_slice(&chunk[..read]);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                log::debug!("settings: clipboard read failed: {error}");
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;
    use tessera_wl_client::pipe_pair;

    #[test]
    fn ui_callbacks_become_loop_events() {
        let wake = tessera_wl_client::WakeSignal::new().unwrap();
        let (events, received) = tessera_wl_client::wake_channel(wake);
        let host = Host::new(events);
        let user = host.as_user_data();
        // SAFETY: `host` owns the user pointer for both calls.
        unsafe {
            request_text(user);
            set_text(c"clipboard text".as_ptr(), 14, user);
        }
        assert_eq!(received.try_recv().unwrap(), HostEvent::Paste(1));
        assert_eq!(
            received.try_recv().unwrap(),
            HostEvent::Copy("clipboard text".into())
        );
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn new_paste_supersedes_even_an_already_queued_result() {
        let wake = tessera_wl_client::WakeSignal::new().unwrap();
        let (events, received) = tessera_wl_client::wake_channel(wake);
        let host = Host::new(events);
        let desc = host.descriptor();
        let request = desc.request_text.unwrap();
        // SAFETY: host owns the callback data throughout both requests.
        unsafe { request(desc.user) };
        host.send(HostEvent::ReadFinished(1, Some("old".into())));
        unsafe { request(desc.user) };
        assert_eq!(received.try_recv().unwrap(), HostEvent::Paste(1));
        let HostEvent::ReadFinished(id, _) = received.try_recv().unwrap() else {
            panic!("missing first completion");
        };
        assert!(!host.current(id));
        assert_eq!(received.try_recv().unwrap(), HostEvent::Paste(2));
        assert!(host.current(2));
    }

    #[test]
    fn expired_transfer_cannot_extend_its_deadline_with_more_data() {
        let (read, write) = pipe_pair().unwrap();
        File::from(write).write_all(b"late").unwrap();
        assert!(!wait_pipe(
            read.as_raw_fd(),
            libc::POLLIN,
            Instant::now() - Duration::from_secs(1)
        ));
    }

    #[test]
    fn mime_pick_prefers_utf8_then_plain_text() {
        let offered = vec!["image/png".to_owned(), "text/plain".to_owned()];
        assert_eq!(pick_text_mime(&offered).as_deref(), Some("text/plain"));
        let utf8 = vec![
            "text/plain".to_owned(),
            "text/plain;charset=UTF-8".to_owned(),
        ];
        assert_eq!(
            pick_text_mime(&utf8).as_deref(),
            Some("text/plain;charset=UTF-8")
        );
        assert_eq!(pick_text_mime(&["image/png".to_owned()]), None);
        assert_eq!(
            pick_text_mime(&["text/plain;charset=iso-8859-1".to_owned()]),
            None,
            "a non-UTF-8 charset would corrupt the text field"
        );
    }

    #[test]
    fn a_selection_read_round_trips_utf8() {
        let (read_fd, write_fd) = pipe_pair().unwrap();
        let mut writer = File::from(write_fd);
        writer.write_all("hello, Tessera".as_bytes()).unwrap();
        drop(writer);
        let bytes = read_bounded(File::from(read_fd)).unwrap();
        assert_eq!(bytes, b"hello, Tessera");
    }

    #[test]
    fn an_oversized_selection_is_refused() {
        let (read_fd, write_fd) = pipe_pair().unwrap();
        let writer = thread::spawn(move || {
            let mut writer = File::from(write_fd);
            // A short write means the reader already stopped; either way the
            // read side must refuse the payload.
            let _ = writer.write_all(&vec![b'x'; MAX_CLIPBOARD_BYTES + 1]);
        });
        assert!(read_bounded(File::from(read_fd)).is_none());
        writer.join().unwrap();
    }

    #[test]
    fn bounded_write_round_trips_and_times_out_on_stalled_reader() {
        let (read_fd, write_fd) = pipe_pair().unwrap();
        let writer = thread::spawn(move || {
            assert!(write_bounded(
                write_fd,
                b"hello, Tessera",
                Duration::from_secs(1)
            ));
        });
        let bytes = read_bounded(File::from(read_fd)).unwrap();
        assert_eq!(bytes, b"hello, Tessera");
        writer.join().unwrap();

        // A stalled reader with a payload larger than the kernel pipe buffer
        // must time out instead of hanging.
        let (_stalled_read, write_fd) = pipe_pair().unwrap();
        let large = vec![b'x'; 512 * 1024];
        assert!(!write_bounded(write_fd, &large, Duration::from_millis(50)));
    }
}
