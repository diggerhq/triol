import json
import subprocess
import sys
import tempfile
from pathlib import Path

from build import ROOTS, digest

EXPECTED = {
    "L01": "tls=1,2,3,4 main=17",
    "L06": "seeds=100 once=100 total=10188 qos=unsupported",
    "K03": "mach=unsupported\nSIGSEGV code=1 addr=fault\nSIGALRM code=128",
    "K11": "proc_pidinfo=unsupported\npipe=child exit=37",
    "K14": "raw=61,03 restored=1 foreground=SIGINT",
    "R01": "objc=unsupported",
    "K06": "tcp=qa udp=qa unix=q passed_fd=a",
    "K04": "dispatch=unsupported linux_timerfd=1",
}


def reject(session, reason):
    run = subprocess.run([sys.executable, "capture.py", session], capture_output=True, text=True)
    assert run.returncode and reason in run.stderr, run
    assert not (session / "capture").exists()
    print("rejected", reason)


with tempfile.TemporaryDirectory() as tmp:
    session = Path(tmp) / "dry"
    subprocess.run([sys.executable, "build.py", session], check=True)
    subprocess.run([sys.executable, "capture.py", session], check=True)
    output = session / "capture"
    assert set(ROOTS) == EXPECTED.keys() == {p.stem for p in output.iterdir()}
    for root, body in EXPECTED.items():
        sha = digest(session / root)
        header = f"v=0 profile=linux-dry-run ticket={root} sha256={sha}"
        assert (output / (root + ".txt")).read_text() == f"{header}\n{body}\n", root
    again = subprocess.run([sys.executable, "capture.py", session], capture_output=True)
    assert again.returncode and b"capture" in again.stderr and output.is_dir()
    output.rename(session / "first")
    with (session / "L01").open("ab") as f:
        f.write(b"tampered")
    reject(session, "L01: sha256 mismatch")

    # Register a deliberately unstable test build with its correct digest.
    subprocess.run(["cc", "-x", "c", "-", "-o", session / "L01"], check=True, text=True,
                   input="""#include <stdio.h>
#include <time.h>
int main(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) return 1;
    printf("%ld.%09ld\\n", (long)t.tv_sec, t.tv_nsec);
}
""")
    path = session / "build.json"
    manifest = json.loads(path.read_text())
    manifest["probes"]["L01"]["sha256"] = digest(session / "L01")
    path.write_text(json.dumps(manifest))
    reject(session, "L01: unstable stdout")
