"""Run L06's unmodified inspector, loader and serial judge with a test link."""
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
PIN = Path(sys.argv[1])
SEEDS = int(sys.argv[2])
sys.path.insert(0, str(PIN / "tools"))
import run as harness  # pinned tools/run.py, imported with python -I

OUT = PIN.parent.parent
EXTRA = ["_pthread_rwlockattr_" + s for s in ("init", "destroy", "getpshared", "setpshared")]
variant = None


def build(out, unused):
    dest = Path(out)
    dest.mkdir(parents=True)
    objects = []
    for src in [PIN / "src/sys.c", PIN / "src/sync.c", HERE / "threads.c", HERE / "rwlock.c"]:
        obj = dest / (src.name + ".o")
        flags = ["-D" + variant] if variant and src.name == "rwlock.c" else []
        subprocess.run(["clang", "--target=" + harness.TARGET, *harness.CFLAGS, *flags,
                        "-I", PIN / "include", "-I", PIN / "src", "-c", src, "-o", obj], check=True)
        objects.append(obj)
    lib = dest / "libsystem_pthread.dylib"
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
                    "-dylib", "-install_name", harness.INSTALL_NAME, "-dead_strip",
                    "-unexported_symbol", "_old_*", "-o", lib, *objects], check=True)
    return str(lib)


# A separate directory supplies the additional expected exports and vector.
# All L06 sources, numbers, programs and reference lines remain read-only.
view = OUT / "view"
for folder in ("facts", "vectors"):
    (view / folder).mkdir(parents=True)
for item in ("include", "src", "tests", "vectors/prog.expected", "vectors/unsupported.expected"):
    (view / item).symlink_to(PIN / item)
(view / "vectors/rwlock.expected").symlink_to(HERE / "tests/rwlock.expected")
facts = json.loads((PIN / "facts/darwin-pthread.json").read_text())
facts["exports"].extend(EXTRA)
(view / "facts/darwin-pthread.json").write_text(json.dumps(facts))
harness.HERE = str(view)
harness.build = build
rwlock = {"rwlock": (str(HERE / "tests/rwlock.c"), None, 0)}
harness.PROGRAMS.update(rwlock)
sys.argv = ["run.py", "--out", str(OUT / "positive"), "--seeds", str(SEEDS)]
if not 1 <= SEEDS <= 100 or harness.main():
    sys.exit("positive run failed")
for slide in harness.SLIDES:
    path = OUT / "positive" / f"guest-{slide:x}" / "rwlock/serial.txt"
    _, stats = harness.judge(path.read_text(), False, (HERE / "tests/rwlock.expected")
                             .read_text().splitlines(), SEEDS, 0)
    if any(int(s["blocks"]) == 0 for s in stats.values()):
        sys.exit("no blocking observed")

harness.PROGRAMS = rwlock
for variant, failure in [("MUTANT_READER", "reader-exclusion"),
                         ("MUTANT_SIGNATURE", "static-signature EINVAL")]:
    harness.results.clear()
    dest = OUT / variant
    slide = harness.SLIDES[0]
    sys.argv = ["run.py", "--out", str(dest), "--slides", hex(slide), "--seeds", "1"]
    rc = harness.main()
    failed = [n for n, ok in harness.results if not ok]
    serial = (dest / f"guest-{slide:x}" / "rwlock/serial.txt").read_text()
    if (rc != 1 or failed != [f"guest_rwlock_slide_{slide:#x}"] or
            f"L06 s=0 FAIL {failure}\n" not in serial or
            "L06 s=0 EXIT 1\n" not in serial or "L06 END unclean=0" not in serial):
        sys.exit(f"{variant}: missing specific failure")
    print(f"Negative control PASS {variant}: {failure}")
