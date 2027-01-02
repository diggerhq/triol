"""Build #871 with #872 shell sources in a private harness copy."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[4]
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)
if os.environ.get("C05_CPU_FRAMES") == "1":
    if any(os.environ.get(k) == "1" for k in ("C05_DISPLAY_CHILD", "C05_SINGLE_CHILD", "C05_EXT2")):
        raise SystemExit("CPU launcher requires standalone display")
    # Fail closed when applied without the matching CPU harness.
    if "#define CPU_PAGES 34816u" not in (root / "runtime/start/harness/kernel.c").read_text():
        raise SystemExit("CPU launcher requires the 544 MiB standalone harness")
with tempfile.TemporaryDirectory() as temp:
    stage = Path(temp)
    shutil.copy(root / "rust-toolchain.toml", stage)
    for name in ("kernel", "drivers", "runtime/mig", "runtime/tlv", "runtime/start/fixtures", "desktop/compositor"):
        path = stage / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.symlink_to(root / name)
    shell = stage / "desktop/shell"
    shell.mkdir()
    rev = "21bdb75ea74ff325af7559789a937b1cf9542c1e"
    for name in ("Cargo.toml", "src"):
        data = subprocess.check_output(["git", "archive", rev, "desktop/shell/" + name], cwd=root)
        subprocess.run(["tar", "-xf", "-"], input=data, cwd=stage, check=True)
    h = stage / "runtime/start/harness"
    shutil.copytree(root / "runtime/start/harness", h, ignore=shutil.ignore_patterns("target"))
    manifest = h / "Cargo.toml"
    manifest.write_text(manifest.read_text().replace("[dependencies]",
        '[dependencies]\ntirol-shell = { path = "../../../desktop/shell" }'))
    subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=h, check=True)
    env = dict(os.environ, RUSTFLAGS=os.getenv("RUSTFLAGS", "") + " --cfg c05_launcher",
               C05_DISPLAY="1")
    subprocess.run(["sh", h / "build.sh", out], env=env, check=True)
