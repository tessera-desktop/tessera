//! Only the application adapter talks to the system account service. No
//! password or user-supplied command passes through the settings model.
use crate::SettingsHost;
use tessera_avatar::persona::Profile;
use tessera_dbus::{Connection, OwnedObjectPath, Proxy};
use tessera_i18n::Message;
use tessera_wl_client::{WakeReceiver, WakeSender, WakeSignal, wake_channel};

pub(crate) struct Account {
    pub profile: Profile,
    pub role: Option<Message>,
    pub rename: bool,
    pub password: bool,
    pub manage: bool,
}

impl Account {
    pub(crate) fn preview() -> Self {
        let mut profile = Profile {
            username: "alex".into(),
            hostname: "studio".into(),
            ..Profile::fallback()
        };
        profile.set_display_name("Alex Morgan".into());
        Self {
            profile,
            role: Some(Message::AccountStandard),
            rename: true,
            password: true,
            manage: false,
        }
    }
}

pub(crate) enum Request {
    Load,
    Rename(String),
    Password,
    Manage,
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 128
        && !name.contains([':', ','])
        && !name.chars().any(char::is_control)
}

fn user_proxy(bus: &Connection, uid: u32) -> tessera_dbus::Result<Proxy<'_>> {
    const DEST: &str = "org.freedesktop.Accounts";
    let path: OwnedObjectPath = Proxy::new(bus, DEST, "/org/freedesktop/Accounts", DEST)
        .call("FindUserById", &(i64::from(uid),))?;
    Ok(Proxy::new(
        bus,
        DEST,
        path.as_ref(),
        "org.freedesktop.Accounts.User",
    ))
}

fn executable(path: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn terminal() -> Option<&'static str> {
    if !executable("/usr/bin/passwd") {
        return None;
    }
    [
        "/usr/bin/foot",
        "/usr/bin/alacritty",
        "/usr/bin/kitty",
        "/usr/bin/konsole",
        "/usr/bin/xterm",
    ]
    .into_iter()
    .find(|p| executable(p))
}
fn manager() -> Option<&'static str> {
    [
        "/usr/bin/lxqt-admin-user",
        "/usr/bin/users-admin",
        "/usr/bin/system-config-users",
    ]
    .into_iter()
    .find(|p| executable(p))
}

fn run(request: Request) -> Result<Account, ()> {
    match request {
        Request::Load => {}
        Request::Rename(name) => {
            if !valid_name(&name) {
                return Err(());
            }
            let bus = Connection::system().map_err(|_| ())?;
            // SAFETY: geteuid takes no arguments.
            let user = user_proxy(&bus, unsafe { libc::geteuid() }).map_err(|_| ())?;
            user.call::<_, ()>("SetRealName", &(name.trim(),))
                .map_err(|_| ())?;
        }
        Request::Password | Request::Manage => {
            let mut cmd = match request {
                Request::Password => {
                    let term = terminal().ok_or(())?;
                    let mut cmd = std::process::Command::new(term);
                    if !matches!(term, "/usr/bin/foot" | "/usr/bin/kitty") {
                        cmd.arg("-e");
                    }
                    cmd.arg("/usr/bin/passwd");
                    cmd
                }
                _ => std::process::Command::new(manager().ok_or(())?),
            };
            if !cmd.status().is_ok_and(|s| s.success()) {
                return Err(());
            }
        }
    }
    Ok(local())
}

type Reply = Result<Account, ()>;
pub(super) struct Service {
    tx: WakeSender<Reply>,
    rx: WakeReceiver<Reply>,
}
impl Service {
    pub fn new(wake: WakeSignal) -> Self {
        let (tx, rx) = wake_channel(wake);
        Self { tx, rx }
    }
    pub fn receive(&self, host: &mut SettingsHost) -> bool {
        if let Ok(reply) = self.rx.try_recv() {
            host.account_status = match reply {
                Ok(account) => {
                    host.account = Some(account);
                    None
                }
                Err(()) => Some(Message::AccountOperationFailed),
            };
            return true;
        }
        false
    }
    pub fn dispatch(&self, host: &mut SettingsHost) -> bool {
        let Some(request) = host.account_request.take() else {
            return false;
        };
        if host.account_status == Some(Message::AccountWait) {
            return false;
        }
        if host.preview_only {
            let account = host.account.get_or_insert_with(Account::preview);
            if let Request::Rename(name) = request
                && valid_name(&name)
            {
                account.profile.set_display_name(name.trim().to_owned());
            }
            host.account_status = Some(Message::AccountPreview);
            return true;
        }
        host.account_status = Some(Message::AccountWait);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run(request));
        });
        true
    }
}

fn local() -> Account {
    // SAFETY: geteuid takes no arguments.
    let uid = unsafe { libc::geteuid() };
    let mut profile = Profile::current().unwrap_or_else(|_| Profile {
        display_name: format!("UID {uid}"),
        username: String::new(),
        initials: String::new(),
        ..Profile::fallback()
    });
    let mut role = None;
    let mut rename = false;
    if let Ok(bus) = Connection::system()
        && let Ok(user) = user_proxy(&bus, uid)
    {
        role = match user.get_property::<i32>("AccountType") {
            Ok(0) => Some(Message::AccountStandard),
            Ok(1) => Some(Message::AccountAdmin),
            _ => None,
        };
        if let Ok(name) = user.get_property::<String>("RealName") {
            rename = true;
            if !name.trim().is_empty() {
                profile.set_display_name(name);
            }
        }
    }
    Account {
        profile,
        role,
        rename,
        password: terminal().is_some(),
        manage: manager().is_some(),
    }
}

#[cfg(test)]
mod operations {
    use super::*;

    #[test]
    fn preview_actions_stay_local_and_update_initials() {
        let mut host = SettingsHost::new(Some("users"));
        let adapter = Service::new(WakeSignal::new().unwrap());
        for request in [
            Request::Rename("Ada Lovelace".into()),
            Request::Password,
            Request::Manage,
        ] {
            host.account_request = Some(request);
            assert!(adapter.dispatch(&mut host));
            assert_eq!(host.account_status, Some(Message::AccountPreview));
            assert!(!adapter.receive(&mut host));
        }
        let account = host.account.as_ref().unwrap();
        assert_eq!(account.profile.username, "alex");
        assert_eq!(account.profile.initials, "AL");
        assert!(host.take_outbox().is_empty());
    }

    #[test]
    fn reject_empty_and_structural_gecos_characters() {
        assert!(valid_name("明 月"));
        for name in [" ", "root:0", "User,Room", "A\nB", "X\0Y", &"x".repeat(129)] {
            assert!(!valid_name(name));
        }
    }
}
