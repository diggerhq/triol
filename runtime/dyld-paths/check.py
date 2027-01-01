"""L02-2 fixture check: real clang + ld64.lld images through `dpaths`.

1. The Mach-O reader agrees with llvm-objdump (an independent reader) on every fixture file:
   file type, LC_ID_DYLIB, every dylib load command (kind, name, versions) and LC_RPATH.
2. The good store resolves to fixtures/expect.json (launch order, then the plugin dlopen).
3. Negative control: the store whose libv is too old fails with incompatible_library_version.
Usage: python3 -I check.py <fixture OUT dir> <dpaths binary>
"""
import json, os, re, subprocess, sys

here = os.path.dirname(os.path.abspath(__file__))
out, dpaths = sys.argv[1], sys.argv[2]
fails = []

KINDS = {"LC_LOAD_DYLIB": "normal", "LC_LOAD_WEAK_DYLIB": "weak", "LC_REEXPORT_DYLIB": "reexport",
         "LC_LOAD_UPWARD_DYLIB": "upward", "LC_LAZY_LOAD_DYLIB": "normal"}
FTYPES = {"DYLIB": "dylib", "BUNDLE": "bundle", "EXECUTE": "executable"}


def objdump(path):
    text = subprocess.run(["llvm-objdump", "--macho", "--private-headers", path],
                          check=True, capture_output=True, text=True).stdout
    hdr = re.search(r"MH_MAGIC_64\s+ARM64\s+ALL\s+\S+\s+(\w+)", text)
    info = {"kind": FTYPES.get(hdr.group(1), "other_macho"), "id": None, "compat": "0.0.0",
            "current": "0.0.0", "rpaths": [], "deps": []}
    for block in re.split(r"\nLoad command \d+\n", text)[1:]:
        cmd = re.search(r"^\s*cmd (\S+)", block, re.M).group(1)
        name = re.search(r"^\s*(?:name|path) (.*) \(offset \d+\)$", block, re.M)
        cur = re.search(r"^\s*current version (\S+)", block, re.M)
        comp = re.search(r"^\s*compatibility version (\S+)", block, re.M)
        if cmd == "LC_ID_DYLIB":
            info.update(id=name.group(1), current=cur.group(1), compat=comp.group(1))
        elif cmd in KINDS:
            info["deps"].append([name.group(1), KINDS[cmd], comp.group(1), cur.group(1)])
        elif cmd == "LC_RPATH":
            info["rpaths"].append(name.group(1))
    return info


def run(*args):
    r = subprocess.run([dpaths, *args], check=True, capture_output=True, text=True)
    return [json.loads(l) for l in r.stdout.splitlines()]


good = os.path.join(out, "good")
files = []
for d, _, fs in os.walk(good):
    for f in fs:
        p = os.path.join(d, f)
        if not os.path.islink(p):
            files.append("/" + os.path.relpath(p, good))
files.sort()
args = ["--root", good]
for f in files:
    args += ["--info", f]
ours = {j["info"]: j for j in run(*args)}
for f in files:
    want = objdump(good + f)
    got = {k: ours[f][k] for k in want}
    if got != want:
        fails.append(f"reader vs llvm-objdump on {f}:\n  objdump {want}\n  reader  {got}")
print(f"{'PASS' if not fails else 'FAIL'} reader matches llvm-objdump on {len(files)} images")

expect = json.load(open(os.path.join(here, "fixtures", "expect.json")))
main = expect["main"]
got = run("--root", good, "--main", main, *sum((["--dlopen", f"{main}={p}"] for p in expect["dlopen"]), []))
want = [{"launch": {"images": expect["images"]}}] + expect["dlopen_results"]
if got != want:
    fails.append("good store:\n  want " + json.dumps(want) + "\n   got " + json.dumps(got))
else:
    print(f"PASS good store: {len(expect['images'])} images in order, dlopen of the plugin")

neg = run("--root", os.path.join(out, "neg"), "--main", main)
e = neg[0]["launch"].get("error", {})
w = expect["neg_error"]
if {k: e.get(k) for k in w} != w:
    fails.append(f"negative store: want {w}\n  got {neg}")
else:
    print("PASS negative control: " + e["text"])

for f in fails:
    print("FAIL " + f)
sys.exit(1 if fails else 0)
