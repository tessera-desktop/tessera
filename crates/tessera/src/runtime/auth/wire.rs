//! One datagram per event. Only the launched sibling holds the other end.
//! No serde, debug representation, public IPC command or filesystem socket.
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use tessera_shell_compositor::{AuthPromptParams, AuthUpdate};
use zeroize::Zeroizing;

const MAX_PACKET: usize = 16384;
const MAX_RESPONSE: usize = 1024;

pub(super) struct Channel(pub(super) OwnedFd);

pub(super) enum Message {
    Begin(AuthPromptParams),
    Update(AuthUpdate),
    End,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid authentication packet")
}

fn display_text(raw: &str) -> String {
    // No line, control or bidi overrides may alter the trusted chrome.
    raw.chars()
        .map(|c| {
            let directional = matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if c.is_control() || directional { ' ' } else { c }
        })
        .collect()
}

fn decode(packet: &[u8]) -> io::Result<(u32, Message)> {
    let Some(([kind, a, b, c, d], mut tail)) = packet.split_first_chunk::<5>() else {
        return Err(invalid());
    };
    let id = u32::from_be_bytes([*a, *b, *c, *d]);
    if id == 0 || packet.len() > MAX_PACKET {
        return Err(invalid());
    }
    let mut fields = Vec::new();
    while !tail.is_empty() {
        if fields.len() >= 34 {
            return Err(invalid());
        }
        let (len, rest) = tail.split_first_chunk::<2>().ok_or_else(invalid)?;
        let (raw, rest) = rest
            .split_at_checked(u16::from_be_bytes(*len) as usize)
            .ok_or_else(invalid)?;
        let text = std::str::from_utf8(raw).map_err(|_| invalid())?;
        if text.contains('\0') {
            return Err(invalid());
        }
        fields.push(text);
        tail = rest;
    }
    let message = match (kind, fields.as_slice()) {
        (b'B', [action, message, users @ ..])
            if !action.is_empty()
                && !users.is_empty()
                && action.bytes().all(|b| b.is_ascii_graphic())
                && users.iter().all(|s| !s.is_empty() && display_text(s) == *s) =>
        {
            Message::Begin(AuthPromptParams {
                action_id: action.to_string(),
                message: display_text(message),
                identities: users.iter().map(|s| s.to_string()).collect(),
            })
        }
        (b'P', [prompt]) => Message::Update(AuthUpdate::Prompt(display_text(prompt))),
        (b'I', [info]) => Message::Update(AuthUpdate::Info(display_text(info))),
        (b'F', []) => Message::Update(AuthUpdate::Failed),
        (b'E', []) => Message::End,
        _ => return Err(invalid()),
    };
    Ok((id, message))
}

impl Channel {
    pub(super) fn pair() -> io::Result<(Self, OwnedFd)> {
        let mut fds = [-1; 2];
        // SAFETY: socketpair initializes exactly two distinct owned descriptors.
        unsafe {
            if libc::socketpair(
                libc::AF_UNIX,
                libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                0,
                fds.as_mut_ptr(),
            ) < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok((
                Self(OwnedFd::from_raw_fd(fds[0])),
                OwnedFd::from_raw_fd(fds[1]),
            ))
        }
    }

    pub(super) fn read(&self) -> io::Result<Option<(u32, Message)>> {
        let mut packet = [0u8; MAX_PACKET];
        // SAFETY: writable packet buffer, Linux MSG_TRUNC returns the original size.
        let n = unsafe {
            libc::recv(
                self.0.as_raw_fd(),
                packet.as_mut_ptr().cast(),
                packet.len(),
                libc::MSG_DONTWAIT | libc::MSG_TRUNC,
            )
        };
        if n < 0 {
            let e = io::Error::last_os_error();
            return match e.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(None),
                _ => Err(e),
            };
        }
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        decode(packet.get(..n as usize).ok_or_else(invalid)?).map(Some)
    }

    pub(super) fn reply(&self, id: u32, kind: u8, field: Option<&str>) -> io::Result<()> {
        let mut packet = Zeroizing::new(Vec::with_capacity(7 + MAX_RESPONSE));
        packet.push(kind);
        packet.extend_from_slice(&id.to_be_bytes());
        if let Some(value) = field {
            if value.len() > MAX_RESPONSE || value.contains(['\0', '\n', '\r']) {
                return Err(invalid());
            }
            packet.extend_from_slice(&(value.len() as u16).to_be_bytes());
            packet.extend_from_slice(value.as_bytes());
        }
        // SAFETY: send borrows this live buffer only for the syscall. No
        // retries/queues of credentials when the child cannot keep up.
        let n = unsafe {
            libc::send(
                self.0.as_raw_fd(),
                packet.as_ptr().cast(),
                packet.len(),
                libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
            )
        };
        if n != packet.len() as isize {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_framing_and_label_isolation() {
        let (id, Message::Begin(params)) =
            decode(b"B\0\0\0\x05\0\x03a.b\0\x04x\n y\0\x03bob\0\x03sam").unwrap()
        else {
            panic!()
        };
        assert_eq!(id, 5);
        assert_eq!(params.message, "x  y");
        assert_eq!(params.identities, ["bob", "sam"]);
        assert_eq!(display_text("a\u{202e}x"), "a x");
        for packet in [
            b"".as_slice(),
            b"E\0\0\0\0",
            b"B\0\0\0\x01\0\x01x\0\x01y",
            b"I\0\0\0\x01\0\x01\xff",
            b"P\0\0\0\x01\0\x01\0",
            b"E\0\0\0\x01\0",
            b"S\0\0\0\x01",
            b"I\0\0\0\x01\xff\xff",
        ] {
            assert!(decode(packet).is_err());
        }
    }

    #[test]
    fn seqpacket_reply_is_bounded_and_does_not_merge_with_cancel() {
        let (ch, peer) = Channel::pair().unwrap();
        assert!(ch.read().unwrap().is_none());
        assert!(ch.reply(9, b'R', Some("x\ny")).is_err());
        assert!(
            ch.reply(9, b'R', Some(&"a".repeat(MAX_RESPONSE + 1)))
                .is_err()
        );
        ch.reply(9, b'R', Some("组合")).unwrap();
        ch.reply(9, b'C', None).unwrap();
        for expected in [
            b"R\0\0\0\x09\0\x06\xe7\xbb\x84\xe5\x90\x88".as_slice(),
            b"C\0\0\0\x09",
        ] {
            let mut buf = [0u8; 32];
            let n = unsafe {
                libc::recv(
                    peer.as_raw_fd(),
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                    libc::MSG_DONTWAIT,
                )
            };
            assert_eq!(n as usize, expected.len());
            assert_eq!(&buf[..n as usize], expected);
        }
        drop(peer);
        assert!(ch.read().is_err());
    }
}
