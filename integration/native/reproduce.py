"""Private C07 loader regression. No binary, guest ELF or capture leaves the temporary directory."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
TARGET = "aarch64-unknown-none-softfloat"


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def adapt(path):
    # Only change the test inputs in a private copy of C06. Keep its launcher,
    # loader, providers, memory checks and diagnostics unchanged.
    text = path.read_text()

    def replace(old, new):
        nonlocal text
        require(text.count(old) == 1, "C06 guest changed, review the private adapter")
        text = text.replace(old, new)

    replace('"/bin/c06prog"', '"/bin/probe"')
    replace('let args = [MAIN, self.arg.as_str()];', 'let args = ["probe"];')
    replace('let slides = [(MAIN, s[0]), (LIBSYSTEM_PATH, s[1]), (LIBC06_PATH, s[2])];',
            'let slides = [(MAIN, s[0]), (LIBSYSTEM_PATH, s[1])];')
    replace('add(LIBSYSTEM_PATH, Kind::Dylib, LIBSYSTEM);',
            'if !matches!(lib, Lib::Missing) { add(LIBSYSTEM_PATH, Kind::Dylib, LIBSYSTEM); }')
    replace('Lib::Good => add(LIBC06_PATH, Kind::Dylib, c06),', 'Lib::Good => {},')
    if '(4, source(malformed), &SET_A),' in text:
        replace('(1, good, &SET_A),', '(1, good, &separate),')
        replace('(4, source(malformed), &SET_A),', '(4, good, &SET_A),')
    else:
        replace('(1, Lib::Good, &SET_A),', '(1, Lib::Good, &separate),')
        replace('(4, malformed, &SET_A),', '(4, Lib::Good, &SET_A),')
    replace('let mut descriptors = 0usize;', '''let mut descriptors = 0usize;
    let mut separate = Slides(SET_A.0);
    separate.0[1] = 0x2_4000_0000;''')
    path.write_text(text)


def reproduce(tmp, probe):
    archive = tmp / "source.tar"
    subprocess.run(["git", "archive", "-o", archive, "HEAD"], cwd=ROOT, check=True)
    subprocess.run(["tar", "-xf", archive], cwd=tmp, check=True)
    os.chdir(tmp)
    sys.path.insert(0, str(tmp))
    from integration.dynamic.tools.diag import run

    kernel = Path("integration/dynamic/kernel")
    fixtures = tmp / "images"
    elf = tmp / "target" / TARGET / "debug/tirol-dynamic"
    os.environ.update(TIROL_C06_FIXTURES=str(fixtures), CARGO_TARGET_DIR=str(tmp / "target"),
                      CARGO_INCREMENTAL="0", RUSTC_WRAPPER="", RUSTC_WORKSPACE_WRAPPER="")
    build = ["cargo", "build", "--offline", "--locked", "--target", TARGET,
             "--manifest-path", kernel / "Cargo.toml", "--features", "diag"]
    subprocess.run(["sh", "integration/dynamic/fixtures/build.sh", fixtures], check=True)
    subprocess.run(build, check=True)
    subprocess.run([sys.executable, "integration/dynamic/tools/diag.py", "dynamic", elf,
                    "--log", "control.log"], check=True)
    adapt(kernel / "src/guest.rs")
    (fixtures / "c06prog").write_bytes(probe)
    subprocess.run(build, check=True)
    require(probe in elf.read_bytes(), "guest does not contain the frozen executable")
    for boot in range(2):
        _, lines = run(elf, f"boot-{boot}.log")
        require(lines[-2:] == ["T0 CLEAN 0 0", "T0 END"], "incomplete run or leak")
        for n, reason, detail in [
            (3, "MISSING_DYLIB", "MissingDylib"),
            (4, "IMAGE_OVERLAP", "ImageOverlap"),
            (1, 'UNSUPPORTED_COMMAND', 'UnsupportedCommand { image: "/bin/probe", cmd: 29 }'),
            (2, 'UNSUPPORTED_COMMAND', 'UnsupportedCommand { image: "/bin/probe", cmd: 29 }'),
        ]:
            refusals = [l for l in lines if l.startswith(f"TIROL DIAG REFUSED launch={n} ")]
            require(len(refusals) == 1 and detail in refusals[0]
                    and f"T0 FAULT {n} {reason}" in lines,
                    f"launch {n} changed: inspect the next divergence privately")
        require(not any(l.startswith(("TIROL DIAG SVC ", "TIROL DIAG LAUNCH ")) for l in lines),
                "unexpected guest execution")
        print(f"boot {boot + 1}: reproduced LC_CODE_SIGNATURE refusal, both controls distinct")


if __name__ == "__main__":
    require(len(sys.argv) == 2 and not os.environ.get("CI"), "private use: reproduce.py PATH_TO_C01")
    os.umask(0o077)
    data = Path(sys.argv[1]).read_bytes()
    artifact = json.loads((ROOT / "fixtures/native/manifest.json").read_text())["artifact"]
    require(hashlib.sha256(data).hexdigest() == artifact["sha256"], "wrong C01 artifact")
    with tempfile.TemporaryDirectory(dir=Path.home()) as directory:
        reproduce(Path(directory), data)
