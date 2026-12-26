"""Run with Python 3.11+ after cargo build --release. Uses only temporary Herdr sessions."""

from contextlib import contextmanager
import os
from pathlib import Path
import pty
import re
import select
import subprocess
import tempfile
import termios
import time

ROOT = Path(__file__).resolve().parents[1]
CONFIG = """onboarding = false
[keys]
prefix = "ctrl+a"
[[keys.command]]
key = "ctrl+b"
type = "plugin_action"
command = "herdr-keyhints.open"
description = "Show shortcuts"
"""


def read(fd, seconds):
    deadline = time.monotonic() + seconds
    data = bytearray()
    while time.monotonic() < deadline:
        if not select.select([fd], [], [], max(0, deadline - time.monotonic()))[0]:
            break
        try:
            chunk = os.read(fd, 65536)
        except OSError:
            break  # Linux returns EIO on PTY close. macOS returns EOF.
        if not chunk:
            break
        data.extend(chunk)
    return re.sub(rb"\x1b\[[0-9;:?]*[a-zA-Z]| ", b"", data)


@contextmanager
def attach(env, args):
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(env["HOME"])
        termios.tcsetwinsize(0, (35, 91))
        os.execvpe("herdr", ["herdr", *args], env)
    try:
        read(fd, 1)
        yield pid, fd
    finally:
        os.close(fd)
        try:
            os.waitpid(pid, 0)
        except ChildProcessError:
            pass  # Already reaped by the clean-exit check.


def guide(fd, mode=b""):
    os.write(fd, b"\x02")
    assert b"PREFIX" in read(fd, 1), "Keyhints did not open"
    if mode:
        os.write(fd, mode)
        assert {b"w": b"NAVIGATE", b"r": b"RESIZE"}[mode] in read(fd, 0.4)
    os.write(fd, b"q")
    return read(fd, 2)


def check(home, named):
    config = home / "herdr"
    config.mkdir()
    (config / "config.toml").write_text(CONFIG)
    env = dict(
        HOME=str(home),
        XDG_CONFIG_HOME=str(home),
        XDG_RUNTIME_DIR=str(home),
        PATH=os.environ["PATH"],
        TERM="xterm-256color",
        SHELL="/bin/sh",
    )
    args = ["--session", "test"] if named else []
    socket = (config / "sessions/test" if named else config) / "herdr.sock"
    subprocess.run(
        ["herdr", "plugin", "link", ROOT, "--enabled"],
        cwd=home, env=env, check=True, stdout=subprocess.DEVNULL,
    )
    try:
        shell = None
        for mode in (b"", b"w", b"r"):
            with attach(env, args) as (pid, fd):
                assert socket.is_socket()
                os.write(fd, b'echo $$ > "$HOME/shell-pid"\r')
                read(fd, 0.4)
                marker = home / "shell-pid"
                current = int(marker.read_text())
                marker.unlink()
                assert shell in (None, current), "reattach replaced the shell"
                shell = current
                output = guide(fd, mode)
                assert os.waitpid(pid, os.WNOHANG) == (pid, 0), output[-300:]
                os.kill(shell, 0)  # The shell must still be alive while detached.
            if named:
                args = ["session", "attach", "test"]

        with attach(env, args) as (first, _), attach(env, args) as (second, fd):
            output = guide(fd)
            assert b"ctrl+a" in output and b"detach" in output, output[-300:]
            for pid in (first, second):
                assert os.waitpid(pid, os.WNOHANG) == (0, 0)
        print("Passed", "named" if named else "default", "session")
    finally:
        if socket.is_socket():
            subprocess.run(
                ["herdr", "server", "stop"], cwd=home,
                env=dict(env, HERDR_SOCKET_PATH=str(socket)), timeout=5, check=True,
            )


if __name__ == "__main__":
    for named in (False, True):
        with tempfile.TemporaryDirectory(dir="/tmp") as directory:
            check(Path(directory), named)
