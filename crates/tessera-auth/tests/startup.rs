//! Exercise the installed entry point without connecting to logind or Polkit.
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::Command;

fn agent() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tessera-auth"));
    command
        .env_clear()
        .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/dev/null");
    command
}

#[test]
fn public_flags_work_without_a_desktop() -> io::Result<()> {
    for flag in ["--version", "--help"] {
        let result = agent().arg(flag).output()?;
        assert!(result.status.success());
        assert!(String::from_utf8_lossy(&result.stdout).contains("tessera-auth"));
    }
    Ok(())
}

#[test]
fn missing_or_invalid_transport_arguments_fail_closed() -> io::Result<()> {
    for args in [
        &[][..],
        &["--socket-fd"],
        &["--socket-fd", "-1"],
        &["--socket-fd", "0"],
        &["--socket-fd", "2"],
        &["--socket-fd", "abc"],
        &["--socket-fd", "3", "unexpected"],
    ] {
        let result = agent().args(args).output()?;
        assert_eq!(result.status.code(), Some(1), "{args:?}");
        assert!(result.stdout.is_empty());
    }
    Ok(())
}

#[test]
fn connected_stream_from_parent_is_not_a_packet_channel() -> io::Result<()> {
    let (_parent, child) = UnixStream::pair()?;
    let fd = child.as_raw_fd();
    let mut command = agent();
    command.arg("--socket-fd").arg(fd.to_string());
    // SAFETY: only clear CLOEXEC on our own child descriptor after fork.
    // fcntl is async-signal-safe and the stream outlives the spawn.
    unsafe {
        command.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let result = command.output()?;
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid parent channel"));
    Ok(())
}
