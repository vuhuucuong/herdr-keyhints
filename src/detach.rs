#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn try_detach() -> bool {
    false
}

#[cfg(any(target_os = "macos", test))]
mod macos;

#[cfg(target_os = "macos")]
pub fn try_detach() -> bool {
    macos::detach().is_some()
}

#[cfg(target_os = "linux")]
pub fn try_detach() -> bool {
    linux::detach().is_some()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn client_socket(api: &std::path::Path) -> Option<std::path::PathBuf> {
    Some(api.with_file_name(format!("{}-client.sock", api.file_stem()?.to_str()?)))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn local_invocation(args: &[&[u8]]) -> bool {
    matches!(
        args,
        [_] | [_, b"--session", _] | [_, b"session", b"attach", _]
    )
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        env, fs,
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
        path::PathBuf,
        process::Command,
    };

    // ss can list several file descriptors for one endpoint.
    fn owner(row: &[&str]) -> Option<i32> {
        let mut ids = row
            .get(8)?
            .split("pid=")
            .skip(1)
            .map(|part| part.split_once(',')?.0.parse::<i32>().ok());
        let pid = ids.next()??;
        (pid > 1 && ids.all(|id| id == Some(pid))).then_some(pid)
    }

    fn unique<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
        let item = items.next()?;
        items.next().is_none().then_some(item)
    }

    // Match both socket inodes, not just the process name. The named end
    // belongs to the server, and only the anonymous peer may be signalled.
    fn identify(output: &str, socket: &str) -> Option<(i32, u64)> {
        let rows: Vec<Vec<_>> = output
            .lines()
            .map(|line| line.split_whitespace().collect())
            .filter(|row: &Vec<_>| row.len() >= 8 && row[0] == "u_str")
            .collect();
        let named = rows.iter().filter(|row| row[4] == socket);
        let server = owner(unique(named.clone().filter(|row| row[1] == "LISTEN"))?)?;
        let connection = unique(named.filter(|row| row[1] == "ESTAB"))?;
        if owner(connection)? != server {
            return None;
        }
        let peer = unique(rows.iter().filter(|row| {
            row[1] == "ESTAB" && row[4] == "*" && row[5] == connection[7] && row[7] == connection[5]
        }))?;
        let client = owner(peer)?;
        (client != server).then_some((client, peer[5].parse().ok()?))
    }

    fn client(socket: &str) -> Option<(i32, u64)> {
        let output = Command::new("ss")
            .arg("-Hxnpa")
            .env("LC_ALL", "C")
            .output()
            .ok()?;
        if !output.status.success() || !output.stderr.is_empty() {
            return None;
        }
        identify(std::str::from_utf8(&output.stdout).ok()?, socket)
    }

    fn interactive(status: &str, uid: u32, args: &[u8]) -> bool {
        let field = |name: &str| {
            status
                .lines()
                .find_map(|line| line.strip_prefix(name))
                .map(str::trim)
        };
        let same_user = field("Uid:").is_some_and(|ids| {
            ids.split_whitespace()
                .take(2)
                .filter(|id| id.parse::<u32>() == Ok(uid))
                .count()
                == 2
        });
        let catches_interrupt = field("SigCgt:")
            .and_then(|s| u64::from_str_radix(s, 16).ok())
            .is_some_and(|mask| mask & (1 << (libc::SIGINT - 1)) != 0);
        let args: Vec<_> = args
            .strip_suffix(&[0])
            .unwrap_or(args)
            .split(|b| *b == 0)
            .collect();
        same_user && catches_interrupt && super::local_invocation(&args)
    }

    pub(super) fn detach() -> Option<()> {
        let api = PathBuf::from(env::var_os("HERDR_SOCKET_PATH")?);
        let path = super::client_socket(&api)?;
        let socket = path.to_str()?;
        let (pid, inode) = client(socket)?;
        // Pin the process before inspecting it, so PID reuse cannot redirect SIGINT.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
        if fd < 0 {
            return None;
        }
        // SAFETY: pidfd_open returned a fresh descriptor.
        let handle = unsafe { OwnedFd::from_raw_fd(fd as i32) };
        let proc = PathBuf::from(format!("/proc/{pid}"));
        if fs::read_link(proc.join("exe")).ok()?
            != fs::canonicalize(env::var_os("HERDR_BIN_PATH")?).ok()?
            || !fs::read_link(proc.join("fd/0"))
                .ok()?
                .starts_with("/dev/pts")
            || !interactive(
                &fs::read_to_string(proc.join("status")).ok()?,
                unsafe { libc::geteuid() },
                &fs::read(proc.join("cmdline")).ok()?,
            )
            || client(socket)? != (pid, inode)
        {
            return None;
        }
        // Herdr's foreground client handles SIGINT by sending Detach and restoring the terminal.
        let result = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                handle.as_raw_fd(),
                libc::SIGINT,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        };
        (result == 0).then_some(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        const SOCKET: &str = "/tmp/herdr-client.sock";
        const SAMPLE: &str = r#"u_str LISTEN 0 4096 /tmp/herdr-client.sock 10 * 0 users:(("herdr",pid=21,fd=4))
u_str ESTAB 0 0 /tmp/herdr-client.sock 11 * 12 users:(("herdr",pid=21,fd=5))
u_str ESTAB 0 0 * 12 * 11 users:(("herdr",pid=22,fd=6),("herdr",pid=22,fd=7))"#;

        #[test]
        fn only_a_unique_connected_peer_is_eligible() {
            assert_eq!(identify(SAMPLE, SOCKET), Some((22, 12)));
            assert_eq!(identify(SAMPLE, "/other"), None);
            assert_eq!(identify(&SAMPLE.replace("pid=22", "pid=21"), SOCKET), None);
            assert_eq!(
                identify(&SAMPLE.replace("* 12 * 11", "* 12 * 13"), SOCKET),
                None
            );
            assert_eq!(
                identify(
                    &format!("{SAMPLE}\nu_str ESTAB 0 0 {SOCKET} 13 * 14"),
                    SOCKET
                ),
                None
            );
        }

        #[test]
        fn requires_local_interactive_invocation_with_handler() {
            let status = "Uid:\t1000 1000 1000 1000\nSigCgt:\t0000000108004443";
            assert!(interactive(status, 1000, b"herdr\0--session\0dev\0"));
            assert!(!interactive(status, 1000, b"herdr\0server\0"));
            assert!(!interactive(status, 1001, b"herdr\0"));
            assert!(!interactive(
                &status.replace("4443", "4441"),
                1000,
                b"herdr\0"
            ));
        }
    }
}
