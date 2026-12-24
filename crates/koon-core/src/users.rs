//! Local user accounts and avatars (lock screen and greeter).
//!
//! Avatars follow the AccountsService convention: the system-wide icon in
//! `/var/lib/AccountsService/icons/<user>` (readable by the greeter), then
//! `~/.face` and `~/.face.icon`.

use std::ffi::CStr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserAccount {
    pub name: String,
    /// GECOS full name, or the login name if empty.
    pub real_name: String,
    pub uid: u32,
    pub home: PathBuf,
    pub avatar: Option<PathBuf>,
}

impl UserAccount {
    /// First letter for the placeholder avatar.
    pub fn initial(&self) -> char {
        self.real_name
            .chars()
            .next()
            .map(|c| c.to_uppercase().next().unwrap_or(c))
            .unwrap_or('?')
    }
}

const ACCOUNTS_ICONS: &str = "/var/lib/AccountsService/icons";

/// PNG or JPEG by its first bytes: AccountsService icons have no file
/// extension, and `~/.face` may be an SVG, which can't be shown.
fn is_picture(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0_u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok_and(|()| magic == *b"\x89PNG" || magic[..3] == [0xff, 0xd8, 0xff])
}

/// Avatar image for `name`, if a readable PNG or JPEG exists.
pub fn avatar_path(name: &str, home: &Path) -> Option<PathBuf> {
    [
        Path::new(ACCOUNTS_ICONS).join(name),
        home.join(".face"),
        home.join(".face.icon"),
    ]
    .into_iter()
    .find(|p| is_picture(p))
}

fn from_passwd_fields(fields: &[&str]) -> Option<UserAccount> {
    let name = fields.first()?.to_string();
    let uid: u32 = fields.get(2)?.parse().ok()?;
    let gecos = fields.get(4).copied().unwrap_or("");
    let home = PathBuf::from(fields.get(5).copied().unwrap_or("/"));
    let real_name = gecos.split(',').next().unwrap_or("").trim();
    Some(UserAccount {
        real_name: if real_name.is_empty() {
            name.clone()
        } else {
            real_name.to_string()
        },
        avatar: avatar_path(&name, &home),
        name,
        uid,
        home,
    })
}

/// The user running this process.
pub fn current_user() -> Option<UserAccount> {
    // SAFETY: getuid never fails.
    let uid = unsafe { libc::getuid() };
    by_uid(uid).or_else(|| {
        // Fall back to the environment (containers without an NSS entry).
        let name = std::env::var("USER").ok()?;
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
        Some(UserAccount {
            real_name: name.clone(),
            avatar: avatar_path(&name, &home),
            name,
            uid,
            home,
        })
    })
}

/// The account with `uid`, system accounts such as `root` included.
pub fn by_uid(uid: u32) -> Option<UserAccount> {
    // SAFETY: getpwuid_r writes into our buffers only.
    unsafe {
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut buf = vec![0 as libc::c_char; 16 * 1024];
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let rc = libc::getpwuid_r(uid, &mut pwd, buf.as_mut_ptr(), buf.len(), &mut result);
        if rc != 0 || result.is_null() {
            return None;
        }
        let s = |p: *const libc::c_char| {
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        let fields = [
            s(pwd.pw_name),
            String::new(),
            uid.to_string(),
            String::new(),
            s(pwd.pw_gecos),
            s(pwd.pw_dir),
        ];
        let refs: Vec<&str> = fields.iter().map(String::as_str).collect();
        from_passwd_fields(&refs)
    }
}

/// `UID_MIN`/`UID_MAX` from `/etc/login.defs` (defaults 1000/60000).
fn uid_range() -> (u32, u32) {
    let defs = std::fs::read_to_string("/etc/login.defs").unwrap_or_default();
    parse_uid_range(&defs)
}

fn parse_uid_range(defs: &str) -> (u32, u32) {
    let mut min = 1000;
    let mut max = 60000;
    for line in defs.lines() {
        let mut parts = line.split_whitespace();
        match (parts.next(), parts.next().and_then(|v| v.parse().ok())) {
            (Some("UID_MIN"), Some(v)) => min = v,
            (Some("UID_MAX"), Some(v)) => max = v,
            _ => {}
        }
    }
    (min, max)
}

/// Parse `/etc/passwd`, keeping human accounts with a login shell.
pub fn parse_passwd(content: &str, uid_min: u32, uid_max: u32) -> Vec<UserAccount> {
    let mut users: Vec<UserAccount> = content
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            let shell = fields.get(6).copied().unwrap_or("");
            if shell.ends_with("nologin") || shell.ends_with("/false") {
                return None;
            }
            from_passwd_fields(&fields).filter(|u| u.uid >= uid_min && u.uid <= uid_max)
        })
        .collect();
    users.sort_by_key(|u| u.uid);
    users.dedup_by(|a, b| a.name == b.name);
    users
}

/// Accounts that can log in graphically (for the greeter's user picker).
pub fn login_users() -> Vec<UserAccount> {
    let (min, max) = uid_range();
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    parse_passwd(&passwd, min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_png_and_jpeg_count_as_avatars() {
        let dir = std::env::temp_dir().join(format!("koon-avatar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, data: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, data).unwrap();
            path
        };
        assert!(is_picture(&file("user", b"\x89PNG\r\n")));
        assert!(is_picture(&file("photo", &[0xff, 0xd8, 0xff, 0xe0])));
        assert!(!is_picture(&file(".face", b"<svg/>")));
        assert!(!is_picture(&dir.join("missing")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_human_accounts_only() {
        let passwd = "root:x:0:0:root:/root:/bin/bash
nobody:x:65534:65534:Nobody:/:/usr/sbin/nologin
egehan:x:1000:1000:Egehan Şımarık,,,:/home/egehan:/bin/bash
guest:x:1001:1001::/home/guest:/bin/zsh
svc:x:1002:1002::/srv:/bin/false
";
        let users = parse_passwd(passwd, 1000, 60000);
        let names: Vec<&str> = users.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["egehan", "guest"]);
        assert_eq!(users[0].real_name, "Egehan Şımarık");
        assert_eq!(users[0].initial(), 'E');
        assert_eq!(users[1].real_name, "guest");
    }

    #[test]
    fn reads_uid_range() {
        assert_eq!(
            parse_uid_range("UID_MIN 500\n#UID_MAX 1\nUID_MAX  2000\n"),
            (500, 2000)
        );
        assert_eq!(parse_uid_range(""), (1000, 60000));
    }
}
