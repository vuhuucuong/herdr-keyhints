// Use the SDK's definitions for Darwin structures missing from Rust's libc.
#include <libproc.h>
#include <mach/mach.h>
#include <signal.h>
#include <stdbool.h>
#include <string.h>
#include <sys/sysctl.h>
#include <sys/un.h>
#include <unistd.h>

_Static_assert(sizeof(audit_token_t) == 8 * sizeof(uint32_t), "unexpected audit token size");
_Static_assert(_Alignof(audit_token_t) == _Alignof(uint32_t), "unexpected audit token alignment");

// Older systems may not export this operation. Never substitute kill(pid).
extern int proc_signal_with_audittoken(audit_token_t *, int) __attribute__((weak_import));

// Return the socket's role on this session's client channel. Opaque socket
// handles can be compared across processes and duplicate file descriptors.
int keyhints_socket(pid_t pid, int fd, const char *path, uint64_t *local, uint64_t *peer) {
    struct socket_fdinfo info;
    if (proc_pidfdinfo(pid, fd, PROC_PIDFDSOCKETINFO, &info, sizeof(info)) != sizeof(info))
        return -1;

    const struct socket_info *s = &info.psi;
    if (s->soi_kind != SOCKINFO_UN || s->soi_type != SOCK_STREAM)
        return 0;
    const struct un_sockinfo *un = &s->soi_proto.pri_un;
    const struct sockaddr_un *addr = &un->unsi_addr.ua_sun;
    const struct sockaddr_un *other = &un->unsi_caddr.ua_sun;
    if (strlen(path) >= sizeof(addr->sun_path))
        return -1;
    bool bound = addr->sun_family == AF_UNIX &&
                 strncmp(addr->sun_path, path, sizeof(addr->sun_path)) == 0;
    bool connected = other->sun_family == AF_UNIX &&
                     strncmp(other->sun_path, path, sizeof(other->sun_path)) == 0;
    if (!bound && !connected)
        return 0;

    *local = s->soi_so;
    *peer = un->unsi_conn_so;
    if (bound && (s->soi_options & SO_ACCEPTCONN))
        return 1;  // Listener
    if (!(s->soi_state & SOI_S_ISCONNECTED) || !*peer || bound == connected)
        return -1;
    return bound ? 2 : 3;  // Accepted server socket or its client
}

bool keyhints_client_token(pid_t pid, audit_token_t *token) {
    mach_port_t task;
    if (task_name_for_pid(mach_task_self(), pid, &task) != KERN_SUCCESS)
        return false;
    mach_msg_type_number_t count = TASK_AUDIT_TOKEN_COUNT;
    kern_return_t result = task_info(task, TASK_AUDIT_TOKEN, (task_info_t)token, &count);
    mach_port_deallocate(mach_task_self(), task);
    if (result != KERN_SUCCESS || count != TASK_AUDIT_TOKEN_COUNT)
        return false;

    int mib[] = {CTL_KERN, KERN_PROC, KERN_PROC_PID, pid};
    struct kinfo_proc info;
    size_t size = sizeof(info);
    if (sysctl(mib, 4, &info, &size, NULL, 0) != 0 || size != sizeof(info))
        return false;
    const struct eproc *p = &info.kp_eproc;
    return info.kp_proc.p_pid == pid && p->e_pcred.p_ruid == geteuid() &&
           p->e_ucred.cr_uid == geteuid() && (p->e_flag & EPROC_CTTY) &&
           p->e_pgid > 0 && p->e_pgid == p->e_tpgid &&
           sigismember(&info.kp_proc.p_sigcatch, SIGINT) == 1;
}

bool keyhints_interrupt(audit_token_t *token) {
    return proc_signal_with_audittoken && proc_signal_with_audittoken(token, SIGINT) == 0;
}
