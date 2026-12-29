//! Real seqpacket boundary and headless production chrome. All inputs are
//! literal fixtures. No system bus, login session, real password or PAM.
use super::*;
use tessera_primitives::input::{KeyChar, Mods, XKB_KEY_Return, XKB_KEY_Tab};
use tessera_shell::component::Input;
use tessera_shell_compositor::{SecretPrompt, SecretPromptParams};

const BEGIN: &[u8] = b"B\0\0\0\x01\0\x03a.b\0\x03msg\0\x03bob";
const PROMPT: &[u8] = b"P\0\0\0\x01\0\x04PIN?";
const END: &[u8] = b"E\0\0\0\x01";
const CANCEL: &[u8] = b"C\0\0\0\x01";

fn fixture() -> (Agent, Shell, OwnedFd) {
    let mut shell = Shell::headless().unwrap();
    shell.add(Box::new(SecretPrompt::new()));
    let (channel, peer) = Channel::pair().unwrap();
    (
        Agent {
            channel: Some(channel),
            ..Agent::default()
        },
        shell,
        peer,
    )
}
fn send(peer: &OwnedFd, data: &[u8]) {
    let n = unsafe {
        libc::send(
            peer.as_raw_fd(),
            data.as_ptr().cast(),
            data.len(),
            libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
        )
    };
    assert_eq!(n, data.len() as isize);
}
fn expect(peer: &OwnedFd, data: &[u8]) {
    let mut buf = [0u8; 128];
    let n = unsafe {
        libc::recv(
            peer.as_raw_fd(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            libc::MSG_DONTWAIT,
        )
    };
    assert_eq!(n, data.len() as isize);
    assert_eq!(&buf[..data.len()], data);
}
fn present(shell: &mut Shell) {
    let mut input = Input::default();
    input.set_display_size(1280., 800.);
    shell.frame_headless(&input);
}
fn key(shell: &mut Shell, keysym: u32, ch: Option<char>) {
    shell.auth_key_char(KeyChar {
        keysym,
        ch,
        mods: Mods::NONE,
    });
}
fn select(agent: &mut Agent, shell: &mut Shell, peer: &OwnedFd) {
    send(peer, BEGIN);
    agent.receive(shell, true).unwrap();
    assert!(agent.active() && shell.captures_keyboard());
    present(shell);
    key(shell, XKB_KEY_Tab, None);
    key(shell, XKB_KEY_Return, None);
    agent.deliver(shell, false);
    expect(peer, b"S\0\0\0\x01\0\x010");
}

#[test]
fn private_review_and_two_questions_never_reply_to_vault_ipc() {
    let (mut agent, mut shell, peer) = fixture();
    select(&mut agent, &mut shell, &peer);
    for byte in *b"12" {
        send(&peer, PROMPT);
        agent.receive(&mut shell, false).unwrap();
        present(&mut shell);
        key(&mut shell, byte as u32, Some(byte as char));
        key(&mut shell, XKB_KEY_Return, None);
        agent.deliver(&mut shell, false);
        expect(&peer, &[b'R', 0, 0, 0, 1, 0, 1, byte]);
        assert!(shell.take_secret_prompt_confirmed().is_none());
    }
    send(&peer, END);
    agent.receive(&mut shell, false).unwrap();
    assert!(!agent.active() && !shell.captures_keyboard());
}

#[test]
fn locks_preempt_queued_answers_and_late_packets_do_not_close_a_vault_prompt() {
    let (mut agent, mut shell, peer) = fixture();
    select(&mut agent, &mut shell, &peer);
    send(&peer, PROMPT);
    agent.receive(&mut shell, false).unwrap();
    present(&mut shell);
    key(&mut shell, 'x' as u32, Some('x'));
    key(&mut shell, XKB_KEY_Return, None);
    agent.deliver(&mut shell, true);
    expect(&peer, CANCEL);
    assert!(!agent.active() && !shell.secret_prompt_active());
    assert!(shell.take_auth_event().is_none());
    shell.start_secret_prompt(SecretPromptParams {
        title: "Vault".into(),
        reason: None,
    });
    send(&peer, END);
    send(&peer, BEGIN);
    agent.receive(&mut shell, true).unwrap();
    expect(&peer, CANCEL);
    assert!(!agent.active() && shell.secret_prompt_active());
    // Late physical keys have no fallback into the vault's field.
    key(&mut shell, 'x' as u32, Some('x'));
    key(&mut shell, XKB_KEY_Return, None);
    assert!(shell.take_secret_prompt_confirmed().is_none());
    assert!(shell.secret_prompt_active());
}

#[test]
fn unavailable_session_or_disconnected_listener_cannot_leave_a_modal() {
    let (mut agent, mut shell, peer) = fixture();
    send(&peer, BEGIN);
    agent.receive(&mut shell, false).unwrap();
    expect(&peer, CANCEL);
    assert!(!shell.captures_keyboard());
    select(&mut agent, &mut shell, &peer);
    send(&peer, b"E\0\0\0\x02");
    agent.receive(&mut shell, false).unwrap();
    assert!(agent.active());
    drop(peer);
    let err = agent.receive(&mut shell, false).unwrap_err();
    agent.failed(&mut shell, err);
    assert!(!agent.active() && !shell.captures_keyboard());
}

#[test]
fn modal_escape_cancels_once_and_expires_without_a_reply() {
    for expire in [false, true] {
        let (mut agent, mut shell, peer) = fixture();
        select(&mut agent, &mut shell, &peer);
        if expire {
            agent.dialog.as_mut().unwrap().deadline = Instant::now();
        } else {
            shell.dismiss_modal_overlays();
        }
        agent.deliver(&mut shell, false);
        expect(&peer, CANCEL);
        assert!(!agent.active() && !shell.captures_keyboard());
        assert!(!shell.take_secret_prompt_cancelled());
    }
}

#[test]
fn no_listener_outside_physical_sessions_and_cancellation_keeps_batch_ownership() {
    let worker = CaptureWorker::spawn().unwrap();
    let mut disabled = Agent::new(false, &worker);
    let (mut agent, mut shell, peer) = fixture();
    disabled.maintain(&worker, &mut shell);
    assert!(disabled.supervisor.is_none() && disabled.channel.is_none());
    select(&mut agent, &mut shell, &peer);
    agent.maintain(&worker, &mut shell);
    send(&peer, END);
    agent.receive(&mut shell, false).unwrap();
    assert!(!agent.active() && agent.owns_input());
    agent.begin_batch(&mut tessera_wayland::Server::new_without_listener().unwrap());
    assert!(!agent.owns_input());
}

#[test]
fn duplicate_registration_stops_supervision_but_failure_backs_off() {
    let worker = CaptureWorker::spawn().unwrap();
    for duplicate in [false, true] {
        let (mut agent, mut shell, peer) = fixture();
        select(&mut agent, &mut shell, &peer);
        let now = Instant::now();
        let mut child = Command::new("/bin/sh")
            .args(["-c", if duplicate { "exit 2" } else { "exit 1" }])
            .spawn()
            .unwrap();
        child.wait().unwrap();
        agent.supervisor = Some(Supervisor {
            spawner: ChildSpawner::new(worker.wake_handle()).unwrap(),
            spawning: false,
            child: Some(child),
            started: now,
            disconnected: None,
            retry: now,
            backoff: Duration::from_secs(1),
        });
        drop(peer);
        agent.failed(&mut shell, io::ErrorKind::UnexpectedEof.into());
        agent.maintain(&worker, &mut shell);
        assert!(!agent.active() && !shell.secret_prompt_active());
        assert_eq!(agent.supervisor.is_none(), duplicate);
        if let Some(s) = agent.supervisor.as_mut() {
            assert!(s.retry > now);
            for _ in 0..10 {
                s.failed(now, &"offline");
            }
            assert_eq!(s.retry - now, Duration::from_secs(60));
        }
    }
}

#[test]
fn closing_auth_retires_slow_keys_before_the_application_can_receive_them() {
    use tessera_primitives::accessibility::KeyboardAccessibilityConfig;
    use tessera_primitives::input::{ButtonState, InputEvent};

    for close_before_filter in [false, true] {
        let (mut agent, mut shell, peer) = fixture();
        let mut server = tessera_wayland::Server::new_without_listener().unwrap();
        server.set_keyboard_accessibility(KeyboardAccessibilityConfig {
            slow_keys_ms: 1000,
            ..Default::default()
        });
        select(&mut agent, &mut shell, &peer);
        let mut events = vec![InputEvent::Key {
            code: 30,
            state: ButtonState::Pressed,
        }];
        if close_before_filter {
            send(&peer, END);
            agent.receive(&mut shell, false).unwrap();
        }
        server.filter_physical_keys(&mut events);
        assert!(events.is_empty() && server.next_keyboard_wake_in().is_some());
        if !close_before_filter {
            shell.dismiss_modal_overlays();
            agent.deliver(&mut shell, false);
            expect(&peer, CANCEL);
        }
        assert!(agent.owns_input());
        agent.begin_batch(&mut server);
        assert!(!agent.owns_input() && server.next_keyboard_wake_in().is_none());
        events.push(InputEvent::Key {
            code: 30,
            state: ButtonState::Released,
        });
        server.filter_physical_keys(&mut events);
        assert!(events.is_empty());
    }
}
