"""Relink the ARM64 AppKit experiment against graphics, layout and text providers."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.check import AK, UI, KEYS, appkit_sources, digest, measure, object_name, output, probe
from link import imageio
from link.onyx import CG, CT, O2, diagnostic, require, verify

LAYOUT = "/System/Library/PrivateFrameworks/CoreAutoLayout.framework/Versions/A/CoreAutoLayout"
COLLECTION = "/System/Library/PrivateFrameworks/CollectionViewCore.framework/Versions/A/CollectionViewCore"
QUARTZ = "/System/Library/Frameworks/QuartzCore.framework/Versions/A/QuartzCore"
REEXPORT = (UI, LAYOUT, COLLECTION)
COUNTS = {UI: 57, LAYOUT: 19, COLLECTION: 0, QUARTZ: 7, CG: 325, CT: 57, O2: 24}
ENGINES = {CG: "05831d0a5f0b7d471a10d80dc6a17d12855978cb7db49f5c6e14bb62457b744b",
           CT: "97126981347953a937897a0148cdb45481ef8ac7c273b494ee7cce8e65f6c659",
           O2: "94988e5b74b094fc4f124110be955a80fdd139b370141bc1df4ac6d349adcf94"}
BASE = "5a6cfeb3eb7e02ba9635fb527324789a5dae14388261457b6dc1b7d6dd3f59d8"
OMIT = {"CAPrivateFailLoud.m", "CAPrivateNames.m", "CAWindowServer.m", "CADisplayMode.m",
        "UIFoundation.m", "NSCollectionViewFlowLayout.m", "NSATSTypesetter.m"}


def exports(path):
    return {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", path)
            if line.startswith("0x")}


def sources(root):
    cmake = (root/"CMakeLists.txt").read_text()

    def group(name):
        block = cmake.split("set(" + name, 1)[1].split("\n)", 1)[0]
        return re.findall(r"^\s*([\w/]+\.(?:m|mm|cpp))\s*$", block, re.M)

    units = group(root.name + "_sources")
    if root.name == "CoreAutoLayout":
        units += group("CoreAutoLayout_engine_sources")
    for unit in units:
        path = root/unit
        if root.name == "QuartzCore" and path.suffix != ".m":
            continue
        if path.name not in OMIT and "darling-stub-forwarding" not in path.read_text():
            yield path


def build(a, *, layout_only=False):
    dar = a.src/"darling"
    pins = measure.load("pins.json")
    repos = {a.src/n: p["rev"] for n, p in dict(pins["repos"], darling=pins["darling"],
                                               objc4=pins["objc4"]).items()}
    for repo in (a.metal, dar/"src/external/libcxx"):
        sub = "src/external/" + ("metal" if repo == a.metal else "libcxx")
        repos[repo] = output("git", "-C", dar, "rev-parse", "HEAD:" + sub)[0]
    for repo, commit in repos.items():
        require(repo.name, output("git", "-C", repo, "rev-parse", "HEAD"), [commit])

    profile = measure.load("profile.json")
    flags = measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(job):
        root, path, obj = job
        p = profile
        if path.suffix == ".cpp":
            p = dict(profile, appkit=dict(profile["appkit"], prefix=[]))
        args = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
        args += ["-I" + str(d) for d in (root, root/"include", root/"private-include", a.metal/"include")]
        if path.suffix in (".mm", ".cpp"):
            args += ["-isystem", str(dar/"src/external/libcxx/include"), "-std=c++14"]
        cmd = measure.command(str(a.src), str(a.work), p, None, "clang", str(path), str(obj), args + flags)
        subprocess.run(cmd, check=True)

    jobs, objects = [], {}
    for install, count in [(LAYOUT, 8), (COLLECTION, 1), (UI, 48), (QUARTZ, 50)]:
        if layout_only and install not in (LAYOUT, COLLECTION):
            continue
        name = Path(install).name
        root = (dar/"src/private-frameworks" if install == UI else a.src/"darling-cocotron")/name
        target = a.work/"obj"/name
        target.mkdir(parents=True)
        units = [(root, path, target/(path.name + ".o")) for path in sources(root)]
        objects[install] = sorted({obj for _, _, obj in units})
        require(name, (len(units), len(objects[install])), (count, count))
        jobs.extend(units)
    with ThreadPoolExecutor(a.jobs) as pool:
        list(pool.map(compile_one, jobs))
    return objects


def check_client(required, weak, direct, providers):
    require("Ghostty demand", (len(required), len(weak)), (86, 6))
    require("direct gaps", required - direct, KEYS)
    require("keys", providers[UI] & required, KEYS)
    indirect = set().union(*(providers[p] for p in REEXPORT))
    require("weak coverage", weak & (direct | indirect), set())
    require("Swift client entry points", {"_NSApplicationMain", "_NSBeep"} - direct, set())


def run(a):
    require("Ghostty", digest(a.thin), probe.PIN["sha256"])
    arm = a.thin.read_bytes()
    require("ordinal 8", probe.macho.read(arm)["dylibs"][7]["name"], AK)
    required = {n for n, o, w in probe.chained(arm) if o == 8 and not w}
    weak = {n for n, o, w in probe.chained(arm) if o == 8 and w}
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    demand = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    paths, providers = {}, {}
    for install, sha in ENGINES.items():
        path = a.engines/Path(install).name
        require(path.name, digest(path), sha)
        paths[install] = path
        providers[install] = exports(path)

    a.work.mkdir()
    groups = build(a)
    counts = dict(COUNTS)
    if a.imageio:
        providers[imageio.IO] = imageio.build(a, paths[O2], providers[O2])
        paths[imageio.IO] = a.work/"ImageIO"
        counts[imageio.IO] = len(imageio.NAMES)
    for install, inputs in groups.items():
        version = {UI: ("1", "547.5"), QUARTZ: ("1.2", "1.11")}.get(install, ("1", "1"))
        deps = [paths[p] for p in ENGINES] if install in (UI, QUARTZ) else []
        if a.imageio and install == QUARTZ:
            deps.append(paths[imageio.IO])
        _, providers[install], binds = diagnostic(a.work, install, inputs, deps, version)
        paths[install] = a.work/Path(install).name
        summary = {UI: {-2: 153, 1: 38, 2: 17}, QUARTZ: {-2: 287, 1: 133, 2: 12, 3: 4},
                   LAYOUT: {-2: 72, -3: 312}, COLLECTION: {-2: 17}}
        if a.imageio and install == QUARTZ:
            summary[QUARTZ].update({-2: 282, 4: 5})
            require("QuartzCore residual", digest(a.work/"QuartzCore.flat"),
                    "7f30c83fd5ec3b4289c38d1521a5c28aaa3fbed5427fb7576ddb61e5098582fc")
            (a.work/"QuartzCore.inputs").write_text(shlex.join(map(str, [*inputs, *deps])) + "\n")
            require("QuartzCore image calls", {n for n, o, weak in binds if o == 4 and not weak},
                    imageio.QUARTZ_NAMES)
        require(install, dict(Counter(o for _, o, _ in binds)), summary[install])

    deps = []
    for p in counts:
        if p in REEXPORT:
            deps.append("-reexport_library")
        deps.append(paths[p])
    info, direct, binds = diagnostic(a.work, AK, objects, deps, ("45", "1499.11"))
    require("direct exports", direct, exports(baseline))
    check_client(required, weak, direct, providers)
    verify(info, binds, demand, [(p, providers[p], count) for p, count in counts.items()],
           weak_flat={"__LSOpenFileOnHost"}, reexports=REEXPORT)
    require("AppKit residual", digest(a.work/"AppKit.flat"),
            "59b7a76752d478311907063a64b41e3657bf3f2bd0ad807d779fde3fcafc83a9" if a.imageio else
            "49bb8993d11cfe839ef4293e7a8b1b0bf0d59eeefc66f533597e2bb0ad906601")
    (a.work/"AppKit.inputs").write_text(shlex.join(map(str, [*objects, *deps])) + "\n")
    (a.work/"AppKit.bindings").write_text("".join(
        f"{n}\t{info['dylibs'][o-1]['name'] if o > 0 else 'flat'}\t{'weak' if w else 'strong'}\n"
        for n, o, w in sorted(binds)))
    print((a.work/"AppKit.errors").read_text().splitlines()[0])
    bound = sum(counts.values())
    print(f"Host only. Ghostty 84 direct + 2 via UIFoundation. AppKit {bound} bound,"
          f" {len(binds)-bound} flat. Strict failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "metal", "base", "engines", "thin", "work"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    parser.add_argument("--imageio", action="store_true")
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
