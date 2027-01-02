"""L01-2. Keep launch refusals distinct from the EL0 runtime controls."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

ROOT = Path.cwd().parents[1]
TLV = ROOT / "runtime/tlv"
START = ROOT / "runtime/start"
LIB = "/usr/lib/libSystem.B.dylib"


def output(*cmd):
    return subprocess.check_output(cmd, text=True, timeout=180).removesuffix("\n")


def replace_once(path, old, new):
    src = path.read_text()
    if src.count(old) != 1:
        raise RuntimeError(f"anchor changed in {path}: {old}")
    path.write_text(src.replace(old, new))


def controls(tmp, blob):
    # Build in a scratch tree because the upstream builder writes k01/target.
    local = tmp / "runtime/tlv"
    (tmp / "kernel").symlink_to(ROOT / "kernel")
    for directory in ("guest", "harness", "k01"):
        shutil.copytree(TLV / directory, local / directory,
                        ignore=shutil.ignore_patterns("target", "build"))
    # TLVB v0 has six little-endian header words. Supply the real initialized
    # bytes from four to image A, retaining its extra zero-fill and checks.
    data = (tmp / "four.tlvb").read_bytes()
    if struct.unpack_from("<6Q", data) != (0x42564C54, 0, 16, 16, 3, 1):
        raise RuntimeError("unexpected four TLVB header")
    magic, count = struct.unpack_from("<QQ", data, 48)
    driver = local / "harness/driver.c"
    replace_once(driver, "a_init[2] = {MAGIC, C0}",
                 f"a_init[2] = {{{magic}UL, {count}UL}}")
    replace_once(driver, "  res[w].addr = (u64)cnt;",
                 "  if (w <= 4) *cnt += w;\n  res[w].addr = (u64)cnt;")
    replace_once(driver, "lifo &= val == C0 + ITER;", "lifo &= val == C0 + ITER + w;")
    # dlog records the actual TLV value before teardown. Read it after join
    # in worker order, without adding output or synchronization in workers.
    replace_once(driver, "      if ((who & 0xff) == 2) seen2 = 1;",
                 """      if ((who & 0xff) == 2) {
        adddec(w); add(" "); adddec(val); flush();
        seen2 = 1;
      }""")
    golden = (TLV / "vectors/v0.txt").read_text()
    anchor = "L01 T _tlv_atexit destructors"
    values = "".join("L01 T " + s for s in Path("expected.txt").read_text().splitlines(True))
    golden = golden.replace(anchor, values + anchor)
    for mutant in (False, True):
        if mutant:
            replace_once(local / "guest/tlv.c", "i < im->init_size; i++",
                         "i < im->init_size / 2; i++")
        subprocess.run([local / "harness/build.sh", tmp], check=True)
        got = output("qemu-system-aarch64", "-M", "virt,gic-version=3", "-accel", "tcg",
                     "-smp", "1", "-cpu", "cortex-a57", "-m", "256M", "-nographic",
                     "-monitor", "none", "-nic", "none", "-kernel", tmp / "tlv.elf",
                     "-device", f"loader,file={blob},addr=0x48000000,force-raw=on") + "\n"
        print("half-copy" if mutant else "baseline", got, sep="\n")
        if not mutant:
            if got != golden or "T0 UNSUPPORTED 2 tlv_unregistered_image\n" not in got:
                raise RuntimeError("K01 baseline mismatch")
        else:
            wrong = "".join(f"L01 T {i} {20000+i}\n" for i in range(1, 5))
            if not (wrong in got and "L01 T per-thread values, 4 preempted threads x 20000 updates FAIL\n" in got
                    and got.endswith("L01 K END\n")):
                raise RuntimeError("missing specific half-copy failure")


def launch(tmp, path, image):
    cmd = [tmp / "debug/tstart", "--main", path, "--image", f"{path}={image}",
           "--image", f"{LIB}={tmp}/libSystem.B.dylib", "--interp", f"/usr/lib/dyld={tmp}/dyld",
           "--slide", path + "=0x4000000", "--slide", LIB + "=0x200000000",
           "--arg", path, "--out", tmp / ("launch-" + image.name)]
    # Never interpret a new outcome as a guest pass.
    run = subprocess.run(cmd, text=True, stdout=subprocess.PIPE)
    print(path, run.returncode, run.stdout.strip())
    if run.returncode != 1 or json.loads(run.stdout)["reason"] != "unresolved_symbol":
        raise RuntimeError(f"{path}: C05 outcome changed, inspect before grading")


def check(tmp, args):
    jq = Path(output(ROOT / "research/targets/acquire.sh", "jq-1.8.2-macos-arm64", tmp / "jq"))
    subprocess.run(["./build.sh", tmp], check=True)
    for crate, binary in [(TLV, "ttlv"), (START, "tstart")]:
        subprocess.run(["cargo", "build", "--locked", "--quiet", "--manifest-path",
                        crate / "Cargo.toml", "--bin", binary, "--target-dir", tmp], check=True)
    blob = tmp / "jq.tlvb"
    for image, size, init in [(jq, 4, 0), (tmp / "four", 16, 16)]:
        print(image.name, hashlib.sha256(image.read_bytes()).hexdigest())
        dest = blob if image == jq else tmp / "four.tlvb"
        plan = json.loads(output(tmp / "debug/ttlv", image, "--blob", dest))
        desc, = plan["descriptors"]
        template = plan["template"]
        if not (plan["flag"] and template["size"] == hex(size) and template["init_size"] == hex(init)
                and desc["offset"] == "0x0" and desc["thunk"] == dict(bind="__tlv_bootstrap", dylib=LIB, addend=0)):
            raise RuntimeError(plan)
    controls(tmp, blob)
    if args.controls:
        return
    subprocess.run(["sh", ROOT / "runtime/libsystem/build-protected.sh", tmp], check=True)
    subprocess.run(["sh", START / "guest/build.sh", tmp], check=True)
    subprocess.run(["python3", "-I", START / "tools/round_linkedit.py", tmp / "libSystem.B.dylib"], check=True)
    launch(tmp, "/usr/bin/jq", jq)
    launch(tmp, "/bin/four", tmp / "four")
    raise SystemExit("BLOCKED: C05 refused both images before QEMU entry")


parser = argparse.ArgumentParser()
parser.add_argument("--controls", action="store_true", help="only run the independent K01 controls and image checks")
with tempfile.TemporaryDirectory() as work:
    check(Path(work), parser.parse_args())
