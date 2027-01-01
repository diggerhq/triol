"""B04 differential check of the v0 image contract.

    python3 -m images.run --adapter PATH [--fixtures DIR] [--dynamic DIR] [--seeds N] [--out DIR]

(run from qa/; check.sh does everything). Compares three judges on every input:
  stated  the hand-written expectation in envelopes.py
  model   B04's contract model (model.py)
  llvm    LLVM's Mach-O reader (declaration layer and segment map only)
  a05     the kernel/image adapter (examples/plan), the implementation under test
Exit 0 only if no comparison fails. Writes report.json and minimized failures to --out.
"""

import argparse
import hashlib
import json
import os
import random
import struct
import subprocess
import sys
import tempfile

from . import envelopes, inspect_llvm, model

HERE = os.path.dirname(os.path.abspath(__file__))


def write(p, data):
    with open(p, "wb") as f:
        f.write(data)


def a05(adapter, paths):
    """Run the A05 adapter on many files; returns {path: expect-object}."""
    out = {}
    for i in range(0, len(paths), 500):
        chunk = paths[i : i + 500]
        r = subprocess.run([adapter, *chunk], capture_output=True, text=True)
        recs = [json.loads(line) for line in r.stdout.splitlines() if line.strip()]
        if len(recs) != len(chunk) or r.returncode not in (0, 1):
            if len(chunk) > 1:  # find the file that crashed it
                for p in chunk:
                    out.update(a05(adapter, [p]))
                continue
            tail = (r.stderr.strip().splitlines() or ["no output"])[-1]
            out[chunk[0]] = {"crash": f"exit {r.returncode}: {tail}"[:200]}
            continue
        for rec in recs:
            out[rec["file"]] = rec.get("expect", {"io_error": rec.get("io_error")})
    return out


def a05_verdict(e):
    if "crash" in e:
        return "CRASH"
    return "ok" if "ok" in e else e.get("err", "io_error")


class Log:
    def __init__(self):
        self.failures, self.lines = [], []

    def ok(self, msg):
        self.lines.append("PASS " + msg)

    def fail(self, msg):
        self.failures.append(msg)
        self.lines.append("FAIL " + msg)

    def info(self, msg):
        self.lines.append("INFO " + msg)


def check_catalogue(adapter, tmp, log, rows):
    for d in envelopes.check_cases():
        log.fail("catalogue self-consistency: " + d)
    cs = envelopes.cases()
    paths = []
    for c in cs:
        p = os.path.join(tmp, "cat-" + c["name"] + ".macho")
        write(p, c["bytes"])
        paths.append(p)
    got = a05(adapter, paths)
    for c, p in zip(cs, paths):
        e = got[p]
        li = inspect_llvm.inspect(p)
        row = dict(name=c["name"], sha256=hashlib.sha256(c["bytes"]).hexdigest(), size=len(c["bytes"]),
                   stated=c["verdict"], a05=a05_verdict(e), llvm=li["status"], mapping=c["mapping"], why=c["why"])
        rows.append(row)
        tag = f"catalogue {c['name']}"
        if c["verdict"] == "ok":
            if e.get("ok") != c["plan"]:
                log.fail(f"{tag}: a05 {json.dumps(e)} != stated plan {json.dumps(c['plan'])}")
            else:
                log.ok(f"{tag}: a05 plan equals stated segment map")
        else:
            allowed = model.CATEGORY_TO_A05[c["verdict"]]
            v = a05_verdict(e)
            if v == "ok":
                log.fail(f"{tag}: a05 ACCEPTED, stated {c['verdict']} ({c['why']})")
            elif v not in allowed:
                log.fail(f"{tag}: a05 rejected with {v}, expected one of {sorted(allowed)} for {c['verdict']}")
            else:
                log.ok(f"{tag}: a05 {v} for {c['verdict']}")
        if li["status"] != c["llvm"]:
            log.fail(f"{tag}: llvm {li['status']} ({li['error']}), stated {c['llvm']}")
        elif li["status"] == "ok" and c["plan"] is not None:
            if li["segments"] != c["plan"]["segments"] or li["pc"] != int(c["plan"]["pc"], 16):
                log.fail(f"{tag}: llvm segment map differs: {li['segments']} pc={li['pc']}")
            else:
                log.ok(f"{tag}: llvm segment map equals stated segment map")


A04_EXPECT = {  # from fixtures/static/README.md "Layout" and vectors.json, stated here by hand
    "success.macho": (628, "277a8e31da4b8ef58d18f3fde42df5e7585cb87da2f616dbdb67d9b71876fdc2"),
    "guard_fault.macho": (440, "55411797b27072359fe3553297653c2b6ae33299351149b9b4fc19849182619a"),
}


def a04_plan(size):
    return envelopes.plan(0x100000190, envelopes.S(0, size, 0x100000000, 0x4000, 5, 5))


def check_fixtures(adapter, fixdir, log, rows):
    paths = [os.path.join(fixdir, n) for n in A04_EXPECT]
    missing = [p for p in paths if not os.path.exists(p)]
    if missing:
        log.fail(f"A04 fixtures missing: {missing}")
        return
    got = a05(adapter, paths)
    for p in paths:
        n = os.path.basename(p)
        b = open(p, "rb").read()
        size, digest = A04_EXPECT[n]
        h = hashlib.sha256(b).hexdigest()
        rows.append(dict(name="a04/" + n, sha256=h, size=len(b), stated="ok", a05=a05_verdict(got[p])))
        if (len(b), h) != (size, digest):
            log.fail(f"a04 {n}: built {len(b)} bytes {h}, recorded {size} {digest}")
            continue
        want = a04_plan(size)
        j = model.judge(b)
        li = inspect_llvm.inspect(p)
        checks = [("a05", got[p].get("ok")), ("model", j["plan"] and model.plan_json(j["plan"])),
                  ("llvm", li["status"] == "ok" and envelopes.plan(li["pc"] or 0, *li["segments"]))]
        for who, plan in checks:
            if plan != want:
                log.fail(f"a04 {n}: {who} plan {json.dumps(plan)} != {json.dumps(want)}")
            else:
                log.ok(f"a04 {n}: {who} plan equals the README layout")
        if j["map"] and [(p_["va"], p_["file_bytes"], p_["zero_bytes"]) for p_ in j["map"]] == [(0x100000000, size, 0x4000 - size)]:
            log.ok(f"a04 {n}: page map is one r-x page, {size} file bytes + {0x4000 - size} zero bytes")
        else:
            log.fail(f"a04 {n}: unexpected page map {j['map']}")


def check_dynamic(adapter, dyndir, log, rows):
    """Real linker output (ld64.lld): must be well-formed for LLVM and rejected by A05,
    also after its header flags are patched to the profile's, so the rejection does not
    rest on flags alone."""
    files = sorted(f for f in os.listdir(dyndir) if f.endswith(".exe"))
    if not files:
        log.fail("no real dynamic executables built")
        return
    paths = []
    for f in files:
        p = os.path.join(dyndir, f)
        b = bytearray(open(p, "rb").read())
        struct.pack_into("<I", b, 24, model.MH_NOUNDEFS)
        q = p + ".flags1"
        write(q, b)
        paths += [p, q]
    got = a05(adapter, paths)
    for p in paths:
        b = open(p, "rb").read()
        li = inspect_llvm.inspect(p)
        j = model.judge(b)
        v = a05_verdict(got[p])
        name = "dynamic/" + os.path.basename(p)
        rows.append(dict(name=name, sha256=hashlib.sha256(b).hexdigest(), size=len(b), stated="reject", a05=v,
                         model=model.verdict(j), llvm=li["status"], cmds=li.get("cmds")))
        dyn = [c for c in li.get("cmds", []) if c in ("LC_LOAD_DYLINKER", "LC_MAIN", "LC_LOAD_DYLIB")]
        if li["status"] != "ok" or "LC_LOAD_DYLINKER" not in dyn:
            log.fail(f"{name}: not a well-formed dynamic executable for llvm: {li['error']} {li.get('cmds')}")
            continue
        if v == "ok":
            log.fail(f"{name}: a05 ACCEPTED a real dynamic executable ({', '.join(dyn)})")
        elif model.verdict(j) == "ok":
            log.fail(f"{name}: B04 model accepted it")
        else:
            allowed = model.CATEGORY_TO_A05[model.verdict(j)]
            (log.ok if v in allowed else log.fail)(
                f"{name}: a05 {v}, model {model.verdict(j)} {j['detail']} (commands {', '.join(dyn)})")


# ---------------------------------------------------------------- fuzz
INTERESTING = [0, 1, 2, 4, 5, 7, 8, 0x48, 0x120, 0x1000, 0x3FFF, 0x4000, 0x4001, 0x8000, 0x7FFFFFFF, 0xFFFFFFFF,
               1 << 32, 0x100000000, 0x100004000, (1 << 47) - 0x4000, 1 << 47, (1 << 64) - 0x4000, (1 << 64) - 1,
               64 << 20, (64 << 20) + 0x4000]


def field_offsets(b):
    """(offset, width) of every header and load-command field, found by walking the declared
    commands leniently."""
    out = [(o, 4) for o in range(0, 32, 4)]
    if len(b) < 32:
        return [(o, w) for o, w in out if o + w <= len(b)]
    n, size = struct.unpack_from("<II", b, 16)
    pos, end = 32, min(len(b), 32 + size)
    for _ in range(min(n, 16)):
        if pos + 8 > end:
            break
        cmd, cs = struct.unpack_from("<II", b, pos)
        out += [(pos, 4), (pos + 4, 4)]
        if cmd == model.LC_SEGMENT_64:
            out += [(pos + o, 8) for o in (24, 32, 40, 48)] + [(pos + o, 4) for o in (56, 60, 64, 68)]
        elif cmd == model.LC_UNIXTHREAD:
            out += [(pos + 8, 4), (pos + 12, 4), (pos + 16 + 256, 8), (pos + 16 + 248, 8)]
        if cs < 8:
            break
        pos += cs
    return [(o, w) for o, w in out if o + w <= len(b)]


def mutate(base, rnd):
    b = bytearray(base)
    steps = []
    for _ in range(rnd.choice((1, 1, 2, 3))):
        k = rnd.random()
        fo = field_offsets(bytes(b))
        if k < 0.55 and fo:
            o, w = rnd.choice(fo)
            v = rnd.choice(INTERESTING) if rnd.random() < 0.7 else rnd.getrandbits(8 * w)
            if rnd.random() < 0.3:  # nudge the current value
                v = struct.unpack_from("<Q" if w == 8 else "<I", b, o)[0] + rnd.choice((-0x4000, -8, -4, -1, 1, 4, 8, 0x1000, 0x4000))
            v &= (1 << (8 * w)) - 1
            struct.pack_into("<Q" if w == 8 else "<I", b, o, v)
            steps.append(f"set {w * 8}-bit @{o:#x} = {v:#x}")
        elif k < 0.75 and len(b):
            o = rnd.randrange(len(b))
            b[o] ^= 1 << rnd.randrange(8)
            steps.append(f"flip bit @{o:#x}")
        elif k < 0.87 and len(b):
            n = rnd.randrange(len(b))
            del b[n:]
            steps.append(f"truncate to {n}")
        else:
            n = rnd.choice((1, 4, 8, 0x4000))
            b += bytes(n)
            steps.append(f"append {n} zero bytes")
    return bytes(b), steps


def disagree(j, e):
    mv, av = model.verdict(j), a05_verdict(e)
    if av == "CRASH":
        return f"a05 crashed ({e['crash']})"
    if (mv == "ok") != (av == "ok"):
        return f"model {mv} vs a05 {av}"
    if mv == "ok" and model.plan_json(j["plan"]) != e["ok"]:
        return "both accept, plans differ"
    return None


def minimize(adapter, tmp, data, base):
    """Greedy delta reduction towards the valid base image, keeping the disagreement."""
    def still(x):
        p = os.path.join(tmp, "min.macho")
        write(p, x)
        return disagree(model.judge(x), a05(adapter, [p])[p])

    cur = bytearray(data)
    changed = True
    while changed:
        changed = False
        if len(cur) != len(base):
            t = bytes(cur[: len(base)]) + bytes(base[len(cur):]) if len(cur) < len(base) else bytes(cur[: len(base)])
            if still(t):
                cur, changed = bytearray(t), True
        for i in range(min(len(cur), len(base))):
            if cur[i] != base[i]:
                t = bytearray(cur)
                t[i] = base[i]
                if still(bytes(t)):
                    cur, changed = t, True
    return bytes(cur), still(bytes(cur))


def fuzz(adapter, tmp, log, seeds, per_seed, outdir):
    bases = [c for c in envelopes.cases() if c["verdict"] == "ok"]
    stats = dict(inputs=0, accepted_both=0, rejected_both=0, category_agree=0, category_other=0, disagreements=0)
    found = []
    for seed in range(seeds):
        rnd = random.Random(seed)
        batch = []
        for i in range(per_seed):
            base = rnd.choice(bases)
            data, steps = mutate(base["bytes"], rnd)
            p = os.path.join(tmp, f"fz-{seed}-{i}.macho")
            write(p, data)
            batch.append((p, base, data, steps, i))
        got = a05(adapter, [x[0] for x in batch])
        for p, base, data, steps, i in batch:
            stats["inputs"] += 1
            j, e = model.judge(data), got[p]
            d = disagree(j, e)
            mv, av = model.verdict(j), a05_verdict(e)
            if d:
                stats["disagreements"] += 1
                if len([f for f in found if f["first_divergence"].split(" vs")[0] == d.split(" vs")[0]]) < 3:
                    small, why = minimize(adapter, tmp, data, base["bytes"])
                    found.append(dict(seed=seed, index=i, base=base["name"], steps=steps, first_divergence=d,
                                      minimized_hex=small.hex(), minimized_sha256=hashlib.sha256(small).hexdigest(),
                                      minimized_divergence=why, model=model.verdict(model.judge(small)),
                                      model_detail=model.judge(small)["detail"]))
            elif mv == "ok":
                stats["accepted_both"] += 1
            else:
                stats["rejected_both"] += 1
                if av in model.CATEGORY_TO_A05.get(mv, ()):
                    stats["category_agree"] += 1
                else:
                    stats["category_other"] += 1
        for f in found:
            os.makedirs(os.path.join(outdir, "minimized"), exist_ok=True)
            with open(os.path.join(outdir, "minimized", f"seed{f['seed']}-{f['index']}.json"), "w") as fh:
                json.dump(f, fh, indent=1)
    msg = (f"fuzz seeds 0..{seeds - 1} x {per_seed}: {stats['inputs']} inputs, {stats['accepted_both']} accepted by both, "
           f"{stats['rejected_both']} rejected by both ({stats['category_agree']} same category, "
           f"{stats['category_other']} different first check), {stats['disagreements']} accept/reject or plan disagreements")
    (log.fail if stats["disagreements"] else log.ok)(msg)
    for f in found:
        log.fail(f"fuzz seed {f['seed']} #{f['index']} from {f['base']}: {f['first_divergence']}; minimized "
                 f"{f['minimized_sha256'][:12]} ({f['minimized_divergence']}, model {f['model']} {f['model_detail']})")
    return stats


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--adapter", required=True)
    ap.add_argument("--fixtures")
    ap.add_argument("--dynamic")
    ap.add_argument("--seeds", type=int, default=20)
    ap.add_argument("--per-seed", type=int, default=500)
    ap.add_argument("--out", default=os.path.join(tempfile.gettempdir(), "tirol-b04"))
    a = ap.parse_args(argv)
    os.makedirs(a.out, exist_ok=True)
    log, rows = Log(), []
    with tempfile.TemporaryDirectory() as tmp:
        check_catalogue(a.adapter, tmp, log, rows)
        if a.fixtures:
            check_fixtures(a.adapter, a.fixtures, log, rows)
        if a.dynamic:
            check_dynamic(a.adapter, a.dynamic, log, rows)
        stats = fuzz(a.adapter, tmp, log, a.seeds, a.per_seed, a.out) if a.seeds else None
    report = dict(v=0, llvm=inspect_llvm.version(), failures=log.failures, rows=rows, fuzz=stats)
    with open(os.path.join(a.out, "report.json"), "w") as f:
        json.dump(report, f, indent=1)
    print("\n".join(log.lines))
    print(f"B04: {len(log.failures)} failure(s); report {os.path.join(a.out, 'report.json')}")
    return 1 if log.failures else 0


if __name__ == "__main__":
    sys.exit(main())
