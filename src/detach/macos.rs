#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Socket {
    pid: i32,
    local: u64,
    peer: u64,
}

#[derive(Default, PartialEq, Eq)]
struct Session {
    listener: Option<Socket>,
    server: Option<Socket>,
    client: Option<Socket>,
}

impl Session {
    // A client or server can hold several descriptors for the same socket.
    // Two distinct accepted sockets mean we cannot identify the invoking client.
    fn record(&mut self, role: i32, socket: Socket) -> Option<()> {
        let slot = match role {
            0 => return Some(()),
            1 => &mut self.listener,
            2 => &mut self.server,
            3 => &mut self.client,
            _ => return None,
        };
        if socket.local == 0 || slot.is_some_and(|previous| previous != socket) {
            return None;
        }
        *slot = Some(socket);
        Some(())
    }

    fn client_pid(&self) -> Option<i32> {
        let (listener, server, client) = (self.listener?, self.server?, self.client?);
        (listener.pid == server.pid
            && server.pid != client.pid
            && client.pid > 1
            && server.local == client.peer
            && server.peer == client.local)
            .then_some(client.pid)
    }
}

// KERN_PROCARGS2 starts with argc, the executable path and NUL padding.
// Only parse argv. Environment entries following it are not arguments.
fn local_args(data: &[u8]) -> Option<bool> {
    let argc = i32::from_ne_bytes(data.get(..4)?.try_into().ok()?);
    if !(1..=4).contains(&argc) {
        return Some(false);
    }
    let rest = &data[4..];
    let rest = &rest[rest.iter().position(|&b| b == 0)?..];
    let mut argv = &rest[rest.iter().position(|&b| b != 0)?..];
    let mut args = Vec::new();
    for _ in 0..argc {
        let end = argv.iter().position(|&b| b == 0)?;
        args.push(&argv[..end]);
        argv = &argv[end + 1..];
    }
    Some(super::local_invocation(&args))
}

#[cfg(target_os = "macos")]
pub(super) use native::detach;

#[cfg(target_os = "macos")]
mod native {
    use super::{local_args, Session, Socket};
    use std::{
        env,
        ffi::{CStr, CString, OsStr},
        fs,
        mem::size_of,
        os::unix::ffi::OsStrExt,
        path::Path,
        ptr,
    };

    // Darwin's audit_token_t is eight 32-bit words. Keep its contents opaque.
    type AuditToken = [u32; 8];
    unsafe extern "C" {
        fn keyhints_socket(
            pid: i32,
            fd: i32,
            path: *const libc::c_char,
            local: *mut u64,
            peer: *mut u64,
        ) -> i32;
        fn keyhints_client_token(pid: i32, token: *mut AuditToken) -> bool;
        fn keyhints_interrupt(token: *mut AuditToken) -> bool;
    }

    // Both libproc list calls use byte counts. Reject a full buffer since
    // silent truncation could hide another client.
    fn list<T: Copy>(empty: T, read: impl Fn(*mut libc::c_void, i32) -> i32) -> Option<Vec<T>> {
        let needed = read(ptr::null_mut(), 0);
        if needed <= 0 {
            return None;
        }
        let mut rows = vec![empty; needed as usize / size_of::<T>() + 16];
        let capacity = size_of_val(rows.as_slice()).try_into().ok()?;
        let bytes = read(rows.as_mut_ptr().cast(), capacity);
        if bytes <= 0 || bytes >= capacity || !(bytes as usize).is_multiple_of(size_of::<T>()) {
            return None;
        }
        rows.truncate(bytes as usize / size_of::<T>());
        Some(rows)
    }

    fn session(path: &CStr, binary: &OsStr) -> Option<Session> {
        const PROC_UID_ONLY: u32 = 4;
        let mut session = Session::default();
        // SAFETY: list supplies a writable buffer of the requested byte size.
        let pids = list(0i32, |buf, len| unsafe {
            libc::proc_listpids(PROC_UID_ONLY, libc::geteuid(), buf, len)
        })?;
        let mut exe = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        for pid in pids {
            // SAFETY: proc_pidpath writes at most exe.len() bytes.
            let len = unsafe { libc::proc_pidpath(pid, exe.as_mut_ptr().cast(), exe.len() as u32) };
            if len <= 0 || exe.get(..len as usize) != Some(binary.as_bytes()) {
                continue;
            }
            let empty = libc::proc_fdinfo {
                proc_fd: -1,
                proc_fdtype: 0,
            };
            // SAFETY: list supplies space for whole proc_fdinfo records.
            let fds = list(empty, |buf, len| unsafe {
                libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, buf, len)
            })?;
            for fd in fds {
                if fd.proc_fdtype != libc::PROX_FDTYPE_SOCKET as u32 {
                    continue;
                }
                let mut socket = Socket {
                    pid,
                    local: 0,
                    peer: 0,
                };
                // SAFETY: path is NUL-terminated and both output fields are live.
                let role = unsafe {
                    keyhints_socket(
                        pid,
                        fd.proc_fd,
                        path.as_ptr(),
                        &mut socket.local,
                        &mut socket.peer,
                    )
                };
                session.record(role, socket)?;
            }
        }
        Some(session)
    }

    fn interactive(pid: i32) -> Option<bool> {
        let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        let mut size = usize::try_from(unsafe { libc::sysconf(libc::_SC_ARG_MAX) }).ok()?;
        let mut data = vec![0u8; size];
        // SAFETY: sysctl receives the MIB and output buffer with their exact lengths.
        let result = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                3,
                data.as_mut_ptr().cast(),
                &mut size,
                ptr::null_mut(),
                0,
            )
        };
        if result != 0 {
            return None;
        }
        local_args(data.get(..size)?)
    }

    pub(crate) fn detach() -> Option<()> {
        let api = env::var_os("HERDR_SOCKET_PATH")?;
        let path = super::super::client_socket(Path::new(&api))?;
        let path = CString::new(path.as_os_str().as_bytes()).ok()?;
        let binary = fs::canonicalize(env::var_os("HERDR_BIN_PATH")?).ok()?;
        let before = session(&path, binary.as_os_str())?;
        let pid = before.client_pid()?;
        let mut token = [0; 8];
        // SAFETY: both calls use the same live audit_token_t. The kernel checks
        // the process generation on delivery, even if this PID has been reused.
        if !unsafe { keyhints_client_token(pid, &mut token) }
            || !interactive(pid)?
            || session(&path, binary.as_os_str())? != before
        {
            return None;
        }
        unsafe { keyhints_interrupt(&mut token) }.then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut state = Session::default();
        for (role, pid, local, peer) in [(1, 21, 10, 0), (2, 21, 11, 12), (3, 22, 12, 11)] {
            let socket = Socket { pid, local, peer };
            state.record(role, socket).unwrap();
            state.record(role, socket).unwrap();
        }
        state
    }

    #[test]
    fn only_one_verified_client_can_detach() {
        let mut state = session();
        assert_eq!(state.client_pid(), Some(22));
        let extra = Socket {
            pid: 21,
            local: 13,
            peer: 14,
        };
        assert!(state.record(2, extra).is_none());
        assert!(state.record(-1, extra).is_none());
        state.client.as_mut().unwrap().peer = 10;
        assert_eq!(state.client_pid(), None);
        let mut state = session();
        state.listener.as_mut().unwrap().pid = 42;
        assert_eq!(state.client_pid(), None);
        let mut state = session();
        state.client.as_mut().unwrap().pid = 21;
        assert_eq!(state.client_pid(), None);
        state.client = None;
        assert_eq!(state.client_pid(), None);
    }

    #[test]
    fn only_local_client_arguments_are_eligible() {
        let args = |argc: i32, tail: &[u8]| {
            let mut data = argc.to_ne_bytes().to_vec();
            data.extend_from_slice(b"/opt/homebrew/bin/herdr\0\0\0herdr\0");
            data.extend_from_slice(tail);
            local_args(&data)
        };
        assert_eq!(args(1, b"TERM=xterm\0"), Some(true));
        assert_eq!(args(3, b"--session\0dev\0"), Some(true));
        assert_eq!(args(4, b"session\0attach\0dev\0"), Some(true));
        assert_eq!(args(2, b"server\0"), Some(false));
        assert_eq!(args(3, b"--remote\0host\0"), Some(false));
        assert_eq!(args(3, b"--session\0dev"), None);
        assert_eq!(local_args(&[]), None);
    }
}
