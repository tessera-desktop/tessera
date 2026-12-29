//! A DRM session owns a single private conversation with its Polkit listener.
//! Neither the public SecretPrompt IPC nor the shell client has a route here.
mod wire;

use super::{
    CaptureWorker, CompositorChrome, CompositorRuntime, child_spawner::ChildSpawner, session,
    shell_client,
};
use std::{
    io,
    os::fd::{AsRawFd, OwnedFd},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tessera_shell::Shell;
use tessera_shell_compositor::AuthEvent;
use wire::{Channel, Message};

fn launch(endpoint: OwnedFd) -> io::Result<Child> {
    let mut command = Command::new(super::trusted_sibling_program("tessera-auth")?);
    // In particular never pass DBUS_SYSTEM_BUS_ADDRESS, debug switches,
    // WAYLAND_SOCKET, or environment-selected PAM/GLib plugin search paths.
    command.env_clear().env("PATH", "/usr/bin:/bin");
    for key in [
        "XDG_SESSION_ID",
        "XDG_SEAT",
        "LANG",
        "LANGUAGE",
        "LC_ALL",
        "LC_MESSAGES",
        "LC_CTYPE",
    ] {
        if let Some(val) = std::env::var_os(key) {
            command.env(key, val);
        }
    }
    command
        .arg("--socket-fd")
        .arg(endpoint.as_raw_fd().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    session::detach_from_frame_pin(&mut command);
    session::inherit_socket(&mut command, endpoint.as_raw_fd());
    command.spawn()
}

#[derive(Default)]
pub(super) struct Agent {
    // Drop the channel first so a normal logout lets GLib cancel and
    // unregister before the supervisor waits for the child.
    channel: Option<Channel>,
    supervisor: Option<Supervisor>,
    closed_this_batch: bool,
    dialog: Option<Dialog>,
}

struct Supervisor {
    spawner: ChildSpawner,
    spawning: bool,
    child: Option<Child>,
    started: Instant,
    disconnected: Option<Instant>,
    retry: Instant,
    backoff: Duration,
}

struct Dialog {
    id: u32,
    deadline: Instant,
}

impl Agent {
    pub(super) fn new(physical_session: bool, worker: &CaptureWorker) -> Self {
        if !physical_session
            || std::env::var_os("TESSERA_AUTH_AGENT").is_some_and(|v| v == "external")
        {
            return Self::default();
        }
        let spawner = match ChildSpawner::new(worker.wake_handle()) {
            Ok(spawner) => spawner,
            Err(e) => {
                log::warn!("auth: could not start launcher: {e}");
                return Self::default();
            }
        };
        let now = Instant::now();
        Self {
            supervisor: Some(Supervisor {
                spawner,
                spawning: false,
                child: None,
                started: now,
                disconnected: None,
                retry: now,
                backoff: Duration::from_secs(1),
            }),
            ..Self::default()
        }
    }

    pub(super) fn active(&self) -> bool {
        self.dialog.is_some()
    }

    // Hardware was drained *before* processing cancellation or EOF. Do not
    // let keystrokes from that batch land in the previously focused app.
    pub(super) fn owns_input(&self) -> bool {
        self.closed_this_batch || self.active()
    }

    fn begin_batch(&mut self, server: &mut tessera_wayland::Server) {
        // Slow Keys can retain presses past the closing batch, including
        // presses filtered *after* the listener disconnected. Retire them
        // and their paired releases before the next batch changes owners.
        if std::mem::take(&mut self.closed_this_batch) {
            server.cancel_pending_keys();
        }
    }

    fn maintain(&mut self, worker: &CaptureWorker, shell: &mut Shell) {
        let Some(s) = self.supervisor.as_mut() else {
            return;
        };
        let now = Instant::now();
        if s.spawning {
            let Some(result) = s.spawner.poll() else {
                return;
            };
            s.spawning = false;
            match result {
                Ok(child) => {
                    s.child = Some(child);
                    s.started = now;
                }
                Err(e) => {
                    self.channel = None;
                    s.failed(now, &e);
                    return;
                }
            }
        }
        if let Some(child) = &mut s.child {
            match child.try_wait() {
                Ok(None) => {
                    if s.disconnected
                        .is_some_and(|at| now.duration_since(at) >= Duration::from_secs(1))
                    {
                        let _ = child.kill();
                    }
                    return;
                }
                Ok(Some(status)) => {
                    s.child = None;
                    if now.duration_since(s.started) > Duration::from_secs(30) {
                        s.backoff = Duration::from_secs(1);
                    }
                    if status.code() == Some(2) {
                        log::info!(
                            "auth: another polkit agent owns this session, leaving it in place"
                        );
                        self.supervisor = None;
                    } else {
                        s.failed(now, &status);
                    }
                }
                Err(e) => {
                    log::warn!("auth: cannot reap listener: {e}");
                    return;
                }
            }
            self.close(shell);
            self.channel = None;
            return;
        }
        if now >= s.retry {
            match s.start(worker) {
                Ok(channel) => self.channel = Some(channel),
                Err(e) => s.failed(now, &e),
            }
        }
    }

    fn close(&mut self, shell: &mut Shell) {
        if self.dialog.take().is_some() {
            self.closed_this_batch = true;
            shell.cancel_secret_prompt();
        }
    }

    fn failed(&mut self, shell: &mut Shell, error: io::Error) {
        self.close(shell);
        self.channel = None;
        if let Some(s) = &mut self.supervisor {
            // EOF can precede waitpid readiness. Preserve the exit status,
            // especially the duplicate-agent result, and bound orphan life.
            s.disconnected = Some(Instant::now());
        }
        log::warn!("auth: closed listener channel: {error}");
    }

    pub(super) fn cancel(&mut self, shell: &mut Shell) {
        if let Some(d) = &self.dialog
            && let Some(channel) = &self.channel
            && let Err(error) = channel.reply(d.id, b'C', None)
        {
            self.failed(shell, error);
        }
        self.close(shell);
    }

    fn receive(&mut self, shell: &mut Shell, available: bool) -> io::Result<()> {
        // Level-triggered epoll wakes the next iteration for any remainder.
        for _ in 0..8 {
            let Some(channel) = &self.channel else { break };
            let Some((id, message)) = channel.read()? else {
                break;
            };
            match message {
                Message::Begin(params) => {
                    if !available || self.owns_input() || shell.modal_or_exclusive_active() {
                        channel.reply(id, b'C', None)?;
                        continue;
                    }
                    shell.start_auth_prompt(params);
                    if !shell.secret_prompt_active() {
                        channel.reply(id, b'C', None)?;
                        continue;
                    }
                    self.dialog = Some(Dialog {
                        id,
                        deadline: Instant::now() + Duration::from_secs(125),
                    });
                }
                _ if self.dialog.as_ref().is_none_or(|d| d.id != id) => continue,
                Message::Update(update) => shell.update_auth_prompt(update),
                Message::End => self.close(shell),
            }
        }
        Ok(())
    }

    /// Drain on every render path. A reply is never queued for a later
    /// generation, even if this process loses the socket mid-frame.
    pub(super) fn deliver(&mut self, shell: &mut Shell, locked: bool) {
        let Some(dialog) = &self.dialog else { return };
        if locked || !shell.secret_prompt_active() || Instant::now() >= dialog.deadline {
            self.cancel(shell);
            return;
        }
        let Some(event) = shell.take_auth_event() else {
            return;
        };
        let Some(channel) = &self.channel else {
            self.close(shell);
            return;
        };
        let result = match event {
            AuthEvent::Cancel => {
                self.cancel(shell);
                return;
            }
            AuthEvent::Select(index) => channel.reply(dialog.id, b'S', Some(&index.to_string())),
            AuthEvent::Response(answer) => channel.reply(dialog.id, b'R', Some(&answer)),
        };
        if let Err(e) = result {
            self.failed(shell, e);
        }
    }
}

impl Supervisor {
    fn start(&mut self, worker: &CaptureWorker) -> io::Result<Channel> {
        let (channel, endpoint) = Channel::pair()?;
        worker.register_server_wakeup_fd(channel.0.as_raw_fd())?;
        self.spawner.submit(move || launch(endpoint))?;
        self.disconnected = None;
        self.spawning = true;
        Ok(channel)
    }
    fn failed(&mut self, now: Instant, error: &dyn std::fmt::Display) {
        log::warn!(
            "auth: listener unavailable ({error}), retrying in {:?}",
            self.backoff
        );
        self.retry = now + self.backoff;
        self.backoff = (self.backoff * 2).min(Duration::from_secs(60));
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_millis(300);
            while Instant::now() < deadline {
                match child.try_wait() {
                    Ok(Some(_)) => return,
                    Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                    Err(_) => break,
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl CompositorRuntime<'_> {
    pub(super) fn drain_auth(&mut self) {
        self.auth.begin_batch(self.server);
        self.auth
            .maintain(&self.capture.capture_worker, &mut self.shell);
        let unavailable = self.desktop_unavailable();
        if unavailable {
            self.auth.cancel(&mut self.shell);
        } else if self
            .auth
            .dialog
            .as_ref()
            .is_some_and(|d| Instant::now() >= d.deadline)
        {
            // Watchdog if the child's GLib loop stops servicing its own deadline.
            self.auth
                .failed(&mut self.shell, io::ErrorKind::TimedOut.into());
        }
        let available = !unavailable && !self.protected_desktop();
        if let Err(error) = self.auth.receive(&mut self.shell, available) {
            self.auth.failed(&mut self.shell, error);
        }
        if available && self.auth.active() {
            shell_client::close_sheets(self.server);
            self.server.cancel_pending_keys();
        }
    }
}

#[cfg(test)]
mod tests;
