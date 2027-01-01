# SPDX-License-Identifier: Apache-2.0
"""Stage the L06-4 sources without its test-only link adapter."""
from pathlib import Path
import subprocess

PIN = "62a0e13d8f324d00899d24d26e8090f0db567fc5"
HERE = Path(__file__).resolve().parents[1]


def prepare(out, mutant):
    repo = HERE
    probe = ["git", "cat-file", "-e", PIN + "^{commit}"]
    if subprocess.run(probe, cwd=repo, stderr=subprocess.DEVNULL).returncode:
        # A shallow Actions checkout may not contain the prerequisite.
        repo = HERE / "build/pin.git"
        if not repo.exists():
            subprocess.run(["git", "init", "-q", "--bare", repo], check=True)
        if subprocess.run(probe, cwd=repo, stderr=subprocess.DEVNULL).returncode:
            subprocess.run(["git", "fetch", "--depth=1",
                            "https://github.com/diggerhq/triol.git", PIN], cwd=repo, check=True)

    def source(path):
        return subprocess.check_output(["git", "show", PIN + ":runtime/pthread-rwlock/" + path],
                                       cwd=repo)

    dest = Path(out).resolve() / "l06-4"
    (dest / "tests").mkdir(parents=True, exist_ok=True)
    for path in ("tests/rwlock.c", "tests/rwlock.expected"):
        (dest / path).write_bytes(source(path))
    # The declarations from the adapter are now public in L06.
    (dest / "rwlock.h").write_text('#include "l06_pthread.h"\n')
    locks = source("rwlock.c")
    if mutant == "trap-rdlock":
        locks = locks.replace(b"return take(l, 0, 0);", b"(void)l; l06_unsupported(5);")
    (dest / "rwlock.c").write_bytes(locks)

    # Drop the old symbol renames and inclusion of pthread.c. Bind the
    # padding accesses to the dedicated field in the same ABI location.
    names = source("threads.c").decode()
    names = names[names.index("#define NAME_BYTES"):]
    names = names.replace("main_thread.pad", "main_thread.name")
    storage = "main_thread.name" if mutant == "global-name" else "t->name"
    names = names.replace("t->pad", storage)
    if mutant == "global-name":
        names = names.replace("struct l06_thread *t = me();", "")
    (dest / "thread_names.inc").write_text(names)
    return dest
