#!/usr/bin/env python3
"""F06 host model: the cases of vectors/cases.tsv run with real processes on the host.

Prints one `name<TAB>observation` line per case. Only parent-observable results are
recorded: spawn errors, wait status words, kill results, pipe reads. On the Linux
builder the output must equal the `linux` column; on a Mac it would be compared with the
`darwin` column (no Mac capture exists yet: see README).

Original code. Uses only os.posix_spawn, pipe, waitpid, kill and /bin/sh.
"""
import ctypes
import errno
import os
import signal
import sys
import tempfile
import time

SH = "/bin/sh"
DEF = {"setsigdef": (signal.SIGPIPE,)}  # Python ignores SIGPIPE; children get the default.


def en(e):
    return errno.errorcode[e.errno]


def spawn(argv, fa=(), env=None, path=SH):
    return os.posix_spawn(path, argv, env if env is not None else {}, file_actions=list(fa), **DEF)


def sh(script, *args, fa=(), env=None):
    return spawn([SH, "-c", script, "sh", *args], fa, env)


def status(pid):
    got, st = os.waitpid(pid, 0)
    assert got == pid
    return f"{st & 0xffff:#x}"


def zombie(pid):
    """Block until pid has exited, without reaping it."""
    os.waitid(os.P_PID, pid, os.WEXITED | os.WNOWAIT)


def try_spawn(fn):
    try:
        return fn(), "ok"
    except OSError as e:
        return None, en(e)


def wait_any_err():
    try:
        os.waitpid(-1, os.WNOHANG)
        return "children"
    except OSError as e:
        return en(e)


def case_exit_status():
    return "status=" + status(sh("exit 3"))


def case_exit_wrap():
    return "status=" + status(sh("exit 263"))


def case_signaled():
    c = sh("exec sleep 30")
    os.kill(c, signal.SIGTERM)
    return "status=" + status(c)


def case_spawn_enoent():
    _, r = try_spawn(lambda: spawn(["x"], path="/nonexistent/f06"))
    return f"spawn={r};wait={wait_any_err()}"


def case_spawn_enoexec():
    d = tempfile.mkdtemp()
    p = os.path.join(d, "bad")
    with open(p, "wb") as f:
        f.write(b"\x7fnot an executable\n" * 4)
    os.chmod(p, 0o755)
    _, r = try_spawn(lambda: spawn(["bad"], path=p))
    os.unlink(p)
    os.rmdir(d)
    return f"spawn={r};wait={wait_any_err()}"


def case_reap_twice():
    c = sh("exit 0")
    first = status(c)
    try:
        os.waitpid(c, 0)
        second = "reaped"
    except OSError as e:
        second = en(e)
    return f"first={first};second={second}"


def case_wnohang_running():
    c = sh("exec sleep 30")
    got = os.waitpid(c, os.WNOHANG)[0]
    os.kill(c, signal.SIGKILL)
    return f"wnohang={got};status={status(c)}"


def case_kill_zombie():
    c = sh("exit 0")
    zombie(c)
    os.kill(c, signal.SIGTERM)
    os.kill(c, 0)
    return "kill=0;status=" + status(c)


def case_kill_reaped():
    c = sh("exit 0")
    status(c)
    try:
        os.kill(c, signal.SIGTERM)
        return "kill=0"
    except OSError as e:
        return "kill=" + en(e)


def case_kill_range():
    c = sh("exec sleep 30")
    try:
        os.kill(c, 99)
        r = "0"
    except OSError as e:
        r = en(e)
    os.kill(c, signal.SIGKILL)
    return f"kill={r};status={status(c)}"


def case_ignored_by_default():
    c = sh("exec sleep 30")
    for s in (signal.SIGCHLD, signal.SIGURG, signal.SIGWINCH, signal.SIGCONT):
        os.kill(c, s)
    time.sleep(0.2)
    alive = os.waitpid(c, os.WNOHANG)[0]
    os.kill(c, signal.SIGKILL)
    return f"wnohang={alive};status={status(c)}"


def case_pipe_eof():
    r, w = os.pipe()
    c = sh("printf hi", fa=[(os.POSIX_SPAWN_DUP2, w, 1), (os.POSIX_SPAWN_CLOSE, r), (os.POSIX_SPAWN_CLOSE, w)])
    os.close(w)
    data = b""
    while True:
        b = os.read(r, 100)
        if not b:
            break
        data += b
    again = len(os.read(r, 100))
    os.close(r)
    return f"read={data.decode()};eof={again};status={status(c)}"


def case_sigpipe():
    r, w = os.pipe()
    c = sh("while :; do echo y; done", fa=[(os.POSIX_SPAWN_DUP2, w, 1), (os.POSIX_SPAWN_CLOSE, r), (os.POSIX_SPAWN_CLOSE, w)])
    os.close(w)
    os.read(r, 1)
    os.close(r)
    return "status=" + status(c)


def case_psfa_close_not_open():
    fd = 50
    try:
        os.close(fd)
    except OSError:
        pass
    c, r = try_spawn(lambda: sh("exit 0", fa=[(os.POSIX_SPAWN_CLOSE, fd)]))
    if c is not None:
        status(c)
    return f"spawn={r}"


def fd_open_in_child(fd, fa):
    c = sh(f"exec 2>/dev/null 9>&{fd}", fa=fa)
    return "yes" if status(c) == "0x0" else "no"


def case_cloexec_not_inherited():
    r, w = os.pipe()
    os.set_inheritable(w, False)
    seen = fd_open_in_child(w, [])
    os.set_inheritable(w, True)
    plain = fd_open_in_child(w, [])
    os.close(r)
    os.close(w)
    return f"cloexec={seen};plain={plain}"


def case_dup2_same_fd():
    r, w = os.pipe()
    os.set_inheritable(w, False)
    seen = fd_open_in_child(w, [(os.POSIX_SPAWN_DUP2, w, w)])
    os.close(r)
    os.close(w)
    return f"child_sees_fd={seen}"


def case_argv_env():
    c = sh('test "$1" = b && test "$F06" = 1 && test -z "${OTHER+x}"', "b", env={"F06": "1"})
    return "status=" + status(c)


def case_wait_order():
    a = sh("exit 1")
    b = sh("exit 2")
    zombie(a)
    zombie(b)
    first = os.waitpid(-1, 0)[0]
    second = os.waitpid(-1, 0)[0]
    names = {a: "older", b: "newer"}
    return f"order={names[first]},{names[second]}"


def case_parent_killed_while_waiting():
    # We stand in for pid 1: orphans of our children come to us.
    libc = ctypes.CDLL(None, use_errno=True)
    PR_SET_CHILD_SUBREAPER = 36
    if libc.prctl(PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) != 0:
        return "unsupported=subreaper"
    r, w = os.pipe()
    # m starts a sleeper, reports its pid, then waits for it.
    m = sh('sleep 30 & echo $!; wait $!', fa=[(os.POSIX_SPAWN_DUP2, w, 1), (os.POSIX_SPAWN_CLOSE, r), (os.POSIX_SPAWN_CLOSE, w)])
    os.close(w)
    line = b""
    while not line.endswith(b"\n"):
        line += os.read(r, 1)
    a = int(line)
    time.sleep(0.2)
    os.kill(m, signal.SIGTERM)
    ms = status(m)
    os.kill(a, 0)
    os.kill(a, signal.SIGKILL)
    st = status(a)  # only possible because a was reparented to us
    os.close(r)
    libc.prctl(PR_SET_CHILD_SUBREAPER, 0, 0, 0, 0)
    return f"m={ms};orphan_reaped_by_reaper={st}"


CASES = [
    ("exit_status", case_exit_status),
    ("exit_wrap", case_exit_wrap),
    ("signaled", case_signaled),
    ("spawn_enoent", case_spawn_enoent),
    ("spawn_enoexec", case_spawn_enoexec),
    ("reap_twice", case_reap_twice),
    ("wnohang_running", case_wnohang_running),
    ("kill_zombie", case_kill_zombie),
    ("kill_reaped", case_kill_reaped),
    ("kill_range", case_kill_range),
    ("ignored_by_default", case_ignored_by_default),
    ("pipe_eof", case_pipe_eof),
    ("sigpipe", case_sigpipe),
    ("psfa_close_not_open", case_psfa_close_not_open),
    ("cloexec_not_inherited", case_cloexec_not_inherited),
    ("dup2_same_fd", case_dup2_same_fd),
    ("argv_env", case_argv_env),
    ("wait_order", case_wait_order),
    ("parent_killed_while_waiting", case_parent_killed_while_waiting),
]


def main():
    for name, fn in CASES:
        print(f"{name}\t{fn()}", flush=True)
    assert wait_any_err() == "ECHILD", "host model left a child"


if __name__ == "__main__":
    sys.exit(main())
