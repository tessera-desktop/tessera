//! Private session child. The only inherited endpoint is a connected
//! compositor socket, never a public listener or a secret-bearing argument.
use std::{io, os::fd::RawFd, process::ExitCode};

unsafe extern "C" {
    fn tessera_auth_session() -> *mut libc::c_char;
    fn tessera_auth_run(fd: RawFd, session_id: *const libc::c_char) -> libc::c_int;
}

fn main() -> ExitCode {
    tessera_env::init("info");
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--help" => {
            println!("tessera-auth: private polkit agent started by the Tessera DRM session");
            ExitCode::SUCCESS
        }
        [flag] if flag == "--version" => {
            println!("tessera-auth {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [flag, fd] if flag == "--socket-fd" => {
            match fd.to_str().and_then(|s| s.parse().ok()).filter(|&n| n >= 3) {
                Some(n) => match run(n) {
                    Ok(code) => code,
                    Err(error) => {
                        log::error!("session agent unavailable: {error}");
                        ExitCode::FAILURE
                    }
                },
                None => ExitCode::FAILURE,
            }
        }
        _ => {
            log::error!("this service must be started by Tessera");
            ExitCode::FAILURE
        }
    }
}

fn run(fd: RawFd) -> io::Result<ExitCode> {
    // SAFETY: single-threaded startup. Nothing in the authentication helper
    // may inherit this descriptor. Do not set NO_NEW_PRIVS: libpolkit-agent
    // uses the distribution's privileged helper for the PAM conversation.
    unsafe {
        if libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) < 0
            || libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) < 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut kind: libc::c_int = 0;
        let mut len = size_of_val(&kind) as libc::socklen_t;
        let mut peer: libc::ucred = std::mem::zeroed();
        let mut peer_len = size_of_val(&peer) as libc::socklen_t;
        if libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&raw mut kind).cast(),
            &mut len,
        ) < 0
            || kind != libc::SOCK_SEQPACKET
            || libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut peer).cast(),
                &mut peer_len,
            ) < 0
            || peer_len as usize != size_of_val(&peer)
            || peer.uid != libc::getuid()
            || peer.pid != libc::getppid()
        {
            return Err(io::Error::other("invalid parent channel"));
        }
        // Initialize the C locale from the inherited language selection
        // before GLib starts any threads or looks up translated messages.
        libc::setlocale(libc::LC_ALL, c"".as_ptr());
        let session = tessera_auth_session();
        if session.is_null() {
            return Err(io::Error::other(
                "no active local logind session on this seat",
            ));
        }
        // The native listener borrows both arguments until its loop returns.
        let result = tessera_auth_run(fd, session);
        libc::free(session.cast());
        Ok(match result {
            0 => ExitCode::SUCCESS,
            2 => ExitCode::from(2),
            _ => ExitCode::FAILURE,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_conversation() {
        let result = std::process::Command::new("sh")
            .arg("native/test.sh")
            .status()
            .unwrap();
        assert!(result.success());
    }
}
