//! Local account defaults resolved once for a personalized shell profile.

use std::ffi::{CStr, CString, c_char};

/// Account-backed defaults for the effective user's presentation profile.
///
/// These fields are display content and must not be used as authenticated
/// Actor authority. Callers may replace them with an explicit personalized
/// value before sharing the profile with presentation hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub username: String,
    pub display_name: String,
    pub initials: String,
    pub groups: Vec<String>,
    /// The machine's hostname, shown beside the account so the panel reads
    /// as "who on which machine". Display content only, exactly like the
    /// account fields above.
    pub hostname: String,
}

impl Profile {
    /// Update presentation and fallback initials together, keeping the login identity.
    pub fn set_display_name(&mut self, name: String) {
        self.initials = initials(&name, &self.username);
        self.display_name = name;
    }

    pub fn current() -> Result<Self, std::io::Error> {
        let uid = unsafe { libc::geteuid() };
        let capacity = unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) };
        let capacity = usize::try_from(capacity)
            .ok()
            .filter(|value| *value >= 1024)
            .unwrap_or(16 * 1024);
        let mut buffer = vec![0u8; capacity];
        let mut record = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut result = std::ptr::null_mut();
        let status = unsafe {
            libc::getpwuid_r(
                uid,
                record.as_mut_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut result,
            )
        };
        if status != 0 || result.is_null() {
            return Err(std::io::Error::from_raw_os_error(status.max(libc::ENOENT)));
        }
        let record = unsafe { record.assume_init() };
        let username = c_string(record.pw_name);
        let gecos = c_string(record.pw_gecos);
        let display_name = gecos
            .split(',')
            .next()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(&username)
            .to_owned();
        let initials = initials(&display_name, &username);
        Ok(Self {
            groups: groups(&username, record.pw_gid),
            hostname: hostname(),
            username,
            display_name,
            initials,
        })
    }

    /// Stable across processes, machines and display-name edits. Used only
    /// to choose a swatch, never as an account identifier.
    #[must_use]
    pub fn avatar_seed(&self) -> u32 {
        self.username.bytes().fold(2166136261, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(16777619)
        })
    }

    pub fn fallback() -> Self {
        Self {
            username: "user".into(),
            display_name: "User".into(),
            initials: String::new(),
            groups: Vec::new(),
            hostname: hostname(),
        }
    }
}

fn initials(display_name: &str, username: &str) -> String {
    let letters = |name: &str, count| {
        name.split_whitespace()
            .filter_map(|part| part.chars().find(|c| c.is_alphanumeric()))
            .filter_map(|c| c.to_uppercase().next())
            .take(count)
            .collect::<String>()
    };
    let display = letters(display_name, 2);
    if display.is_empty() {
        letters(username, 1)
    } else {
        display
    }
}

/// The kernel's static hostname, trimmed. `/proc/sys/kernel/hostname`
/// mirrors `gethostname()` without a libc call and stays readable in
/// minimal environments; the empty string means "unknown".
fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn groups(username: &str, primary_gid: libc::gid_t) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(name) = group_name(primary_gid) {
        names.push(name);
    }
    let Ok(c_user) = CString::new(username) else {
        return names;
    };
    let mut count: libc::c_int = 0;
    unsafe {
        libc::getgrouplist(
            c_user.as_ptr(),
            primary_gid,
            std::ptr::null_mut(),
            &mut count,
        );
    }
    if count <= 0 {
        return names;
    }
    let mut gids = vec![0 as libc::gid_t; count as usize];
    let mut actual = count;
    let status =
        unsafe { libc::getgrouplist(c_user.as_ptr(), primary_gid, gids.as_mut_ptr(), &mut actual) };
    if status < 0 {
        return names;
    }
    for gid in gids.into_iter().take(actual.max(0) as usize) {
        if let Some(name) = group_name(gid)
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    names
}

fn group_name(gid: libc::gid_t) -> Option<String> {
    let mut buffer = vec![0u8; 4096];
    let mut record = std::mem::MaybeUninit::<libc::group>::uninit();
    let mut result = std::ptr::null_mut();
    let status = unsafe {
        libc::getgrgid_r(
            gid,
            record.as_mut_ptr(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut result,
        )
    };
    if status != 0 || result.is_null() {
        return None;
    }
    let name = c_string(unsafe { record.assume_init() }.gr_name);
    (!name.is_empty()).then_some(name)
}

fn c_string(pointer: *const c_char) -> String {
    if pointer.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_has_a_stable_shared_profile() {
        let profile = Profile::current().expect("passwd record for test user");
        assert!(!profile.username.is_empty());
        assert!(!profile.display_name.is_empty());
        assert!(!profile.initials.is_empty());
    }

    #[test]
    fn avatar_identity_uses_readable_initials_and_stable_account_color() {
        assert_eq!(initials("Jane Doe", "jane"), "JD");
        assert_eq!(initials("明月", "ming"), "明");
        assert_eq!(initials("  ", "_ming"), "M");
        assert_eq!(initials("...", ""), "");
        let mut profile = Profile::fallback();
        assert!(profile.initials.is_empty());
        profile.username = "ming".into();
        let seed = profile.avatar_seed();
        profile.display_name = "明月".into();
        assert_eq!(seed, profile.avatar_seed());
    }

    #[test]
    fn hostname_resolves_or_degrades_to_empty() {
        let host = hostname();
        assert!(!host.contains('\n'), "hostname must be trimmed");
        assert!(!host.contains(char::is_whitespace), "no embedded spaces");
        assert!(host.len() <= 255, "kernel hostnames are bounded");
        // Both constructors carry the same resolution.
        assert_eq!(Profile::fallback().hostname, host);
    }
}
