#!/usr/bin/env python3
"""P01 offline CI job: build and test a pinned zlib release, record the outcome.

Standard library only (Python 3.9+, the macOS Command Line Tools python works).

  workload.py host                                      facts about this host (JSON)
  workload.py run --variant V --tarball T --work W --out O [--deny-network]
  workload.py compare RESULT_A RESULT_B                 same outcome under the allowed variation?
  workload.py verify [--evidence DIR]                   job.json and committed evidence agree

A run never downloads anything: the tarball must already be on disk and match
job.json. Variants apply an original, one-line mutation to the extracted tree
(never to the tarball) so a failure is deliberate and reproducible.
"""
import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
JOB = os.path.join(HERE, "job.json")
MAX_OUT = 1 << 20


class JobError(Exception):
    pass


def load(path):
    with open(path, "rb") as f:
        return json.loads(f.read().decode("utf-8"))


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def tree_digest(root):
    """sha256 over sorted 'sha256  relpath\\n' lines of every regular file (symlinks as link text)."""
    lines = []
    for d, dirs, files in os.walk(root):
        dirs.sort()
        for name in files:
            p = os.path.join(d, name)
            rel = os.path.relpath(p, root).replace(os.sep, "/")
            if os.path.islink(p):
                digest = hashlib.sha256(os.readlink(p).encode()).hexdigest()
            else:
                digest = sha256_file(p)
            lines.append("%s  %s\n" % (digest, rel))
    lines.sort(key=lambda s: s.split("  ", 1)[1])
    return hashlib.sha256("".join(lines).encode()).hexdigest(), len(lines)


def first_line(argv):
    try:
        p = subprocess.run(argv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=20)
        return p.stdout.decode("utf-8", "replace").splitlines()[0].strip() if p.stdout else ""
    except (OSError, subprocess.TimeoutExpired):
        return None


def sysctl(name):
    try:
        p = subprocess.run(["sysctl", "-n", name], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=10)
        return p.stdout.decode().strip() if p.returncode == 0 else None
    except OSError:
        return None


def host_facts():
    facts = {"v": 0, "os": sys.platform, "machine": platform.machine(), "release": platform.release(),
             "python": platform.python_version()}
    if sys.platform == "darwin":
        for key, flag in (("product_name", "-productName"), ("product_version", "-productVersion"),
                          ("build_version", "-buildVersion")):
            facts[key] = first_line(["sw_vers", flag])
        for key in ("hw.model", "hw.pagesize", "hw.optional.arm64", "sysctl.proc_translated",
                    "machdep.cpu.brand_string", "hw.ncpu", "kern.osversion"):
            facts[key] = sysctl(key)
        facts["sdk_version"] = first_line(["xcrun", "--show-sdk-version"])
    else:
        facts["page_size"] = str(os.sysconf("SC_PAGE_SIZE"))
    job = load(JOB)
    facts["tools"] = {t["name"]: {"path": shutil.which(t["name"], path=job["env"]["PATH"]),
                                  "version": first_line(t["version_argv"]) if t.get("version_argv") else None}
                      for t in job["tools"]}
    facts["native_reference"] = (sys.platform == "darwin" and platform.machine() == "arm64"
                                 and facts.get("sysctl.proc_translated") in ("0", None)
                                 and facts.get("hw.pagesize") == "16384")
    return facts


def apply_mutation(src, mutation):
    if mutation is None:
        return
    path = os.path.join(src, mutation["file"])
    with open(path, "rb") as f:
        data = f.read()
    if mutation["kind"] == "replace":
        old, new = mutation["old"].encode(), mutation["new"].encode()
        if data.count(old) != 1:
            raise JobError("mutation anchor %r occurs %d times in %s" % (mutation["old"], data.count(old), mutation["file"]))
        data = data.replace(old, new)
    elif mutation["kind"] == "append":
        data += mutation["text"].encode()
    else:
        raise JobError("unknown mutation kind %r" % mutation["kind"])
    with open(path, "wb") as f:
        f.write(data)


def safe_extract(tarball, dest):
    with tarfile.open(tarball, "r:gz") as tf:
        for m in tf.getmembers():
            name = m.name
            if name.startswith("/") or ".." in name.split("/") or not (m.isfile() or m.isdir() or m.issym()):
                raise JobError("refusing tar member %r" % name)
            if m.issym() and (m.linkname.startswith("/") or ".." in m.linkname.split("/")):
                raise JobError("refusing symlink %r -> %r" % (name, m.linkname))
        if hasattr(tarfile, "tar_filter"):
            tf.extractall(dest, filter="tar")  # members already vetted above; same result as Python 3.9
        else:
            tf.extractall(dest)


def deny_network_prefix():
    """Wrap a stage so it cannot open network sockets. Returns argv prefix or raises."""
    if sys.platform == "darwin":
        sb = shutil.which("sandbox-exec", path="/usr/bin")
        if sb:
            return [sb, "-p", "(version 1)(allow default)(deny network*)"]
    else:
        un = shutil.which("unshare")
        if un and subprocess.run([un, "-rn", "true"], stderr=subprocess.DEVNULL).returncode == 0:
            return [un, "-rn"]
    raise JobError("no way to deny network on this host")


def normalize(text, work):
    return text.replace(work, "$WORK")


def run_variant(variant_id, tarball, work, out, deny_network):
    job = load(JOB)
    variants = {v["id"]: v for v in job["variants"]}
    if variant_id not in variants:
        raise JobError("unknown variant %r" % variant_id)
    variant = variants[variant_id]
    got = sha256_file(tarball)
    if got != job["source"]["sha256"]:
        raise JobError("tarball digest %s does not match job.json %s" % (got, job["source"]["sha256"]))
    work = os.path.realpath(work)
    if os.path.exists(work):
        raise JobError("work dir %s must not exist" % work)
    os.makedirs(work)
    os.makedirs(out, exist_ok=True)
    safe_extract(tarball, work)
    src = os.path.join(work, job["source"]["top_dir"])
    pristine, _ = tree_digest(src)
    if pristine != job["source"]["tree_sha256"]:
        raise JobError("extracted tree %s does not match job.json %s" % (pristine, job["source"]["tree_sha256"]))
    apply_mutation(src, variant.get("mutation"))
    tree, nfiles = tree_digest(src)

    env = dict(job["env"])
    env["HOME"] = work
    prefix = deny_network_prefix() if deny_network else []
    stages = []
    verdict = "pass"
    for stage in job["stages"]:
        argv = prefix + stage["argv"]
        t0 = time.monotonic()
        try:
            p = subprocess.run(argv, cwd=src, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, timeout=stage["timeout_s"])
            code, so, se, timed_out = p.returncode, p.stdout, p.stderr, False
        except subprocess.TimeoutExpired as e:
            code, so, se, timed_out = None, e.stdout or b"", e.stderr or b"", True
        secs = round(time.monotonic() - t0, 3)
        so_t = normalize(so[:MAX_OUT].decode("utf-8", "replace"), work)
        se_t = normalize(se[:MAX_OUT].decode("utf-8", "replace"), work)
        with open(os.path.join(out, "%s.stdout" % stage["name"]), "w") as f:
            f.write(so_t)
        with open(os.path.join(out, "%s.stderr" % stage["name"]), "w") as f:
            f.write(se_t)
        stages.append({"name": stage["name"], "exit": code, "timed_out": timed_out, "seconds": secs,
                       "stdout_sha256": hashlib.sha256(so_t.encode()).hexdigest(),
                       "stderr_sha256": hashlib.sha256(se_t.encode()).hexdigest(),
                       "markers": [m for m in job["markers"] if m in so_t or m in se_t]})
        if code != 0:
            verdict = "fail"
            break

    artifacts = []
    if verdict == "pass":
        for a in job["artifacts"]:
            p = os.path.join(src, a["path"])
            artifacts.append({"path": a["path"], "sha256": sha256_file(p), "size": os.path.getsize(p)})
            keep = os.path.join(out, "artifacts")
            os.makedirs(keep, exist_ok=True)
            shutil.copy2(p, os.path.join(keep, a["path"]))
        semantics = []
        for probe in job["semantic_probes"]:
            p = subprocess.run(["/bin/sh", "-c", probe["sh"]], cwd=src, env=env, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, timeout=30)
            semantics.append({"id": probe["id"], "exit": p.returncode,
                              "stdout": p.stdout.decode("utf-8", "replace").strip(),
                              "stderr": p.stderr.decode("utf-8", "replace").strip()})
    else:
        semantics = []
    failed = next((s["name"] for s in stages if s["exit"] != 0), None)
    result = {"v": 0, "job": job["id"], "variant": variant_id, "source_sha256": got, "tree_sha256": tree,
              "tree_files": nfiles, "network_denied": bool(prefix), "verdict": verdict, "failed_stage": failed,
              "stages": stages, "artifacts": artifacts, "semantics": semantics, "host": host_facts()}
    with open(os.path.join(out, "result.json"), "w") as f:
        json.dump(result, f, indent=1, sort_keys=True)
        f.write("\n")
    return result


# ---------------------------------------------------------------- comparison

def outcome(result):
    """The part of a result that must be identical between runs (timings and host excluded)."""
    return {
        "variant": result["variant"], "source_sha256": result["source_sha256"], "tree_sha256": result["tree_sha256"],
        "verdict": result["verdict"], "failed_stage": result["failed_stage"],
        "stages": [{k: s[k] for k in ("name", "exit", "timed_out", "markers", "stdout_sha256", "stderr_sha256")}
                   for s in result["stages"]],
        "artifacts": result["artifacts"], "semantics": result["semantics"],
    }


def compare(a, b):
    """Return a list of differences; empty means identical under the allowed variation."""
    oa, ob = outcome(a), outcome(b)
    diffs = []
    for key in oa:
        if oa[key] != ob[key]:
            diffs.append("%s: %s != %s" % (key, json.dumps(oa[key], sort_keys=True)[:300],
                                           json.dumps(ob[key], sort_keys=True)[:300]))
    return diffs


def check_expectation(result, variant):
    """Does a result meet the variant's frozen expectation (job.json)? Returns problems."""
    exp = variant["expect"]
    probs = []
    if result["variant"] != variant["id"]:
        probs.append("variant %s != %s" % (result["variant"], variant["id"]))
    if result["verdict"] != exp["verdict"]:
        probs.append("verdict %s != %s" % (result["verdict"], exp["verdict"]))
    if result["failed_stage"] != exp.get("failed_stage"):
        probs.append("failed_stage %s != %s" % (result["failed_stage"], exp.get("failed_stage")))
    names = [s["name"] for s in result["stages"]]
    if names != exp["stages_run"]:
        probs.append("stages_run %s != %s" % (names, exp["stages_run"]))
    markers = sorted({m for s in result["stages"] for m in s["markers"]})
    if markers != sorted(exp["markers"]):
        probs.append("markers %s != %s" % (markers, sorted(exp["markers"])))
    for s in result["stages"]:
        if s["timed_out"]:
            probs.append("stage %s timed out" % s["name"])
    if exp["verdict"] == "fail" and result["stages"] and result["stages"][-1]["exit"] in (0, None):
        probs.append("last stage should exit non-zero")
    return probs


# ---------------------------------------------------------------- verify committed evidence

def verify(evidence_dir, job=None):
    job = job if job is not None else load(JOB)
    probs = []
    for field in ("id", "source", "env", "stages", "variants", "artifacts", "markers", "tools", "time_limits"):
        if field not in job:
            probs.append("job.json missing %s" % field)
    if probs:
        return probs
    if not re.fullmatch(r"[0-9a-f]{64}", job["source"]["sha256"]) or not re.fullmatch(r"[0-9a-f]{40}", job["source"]["commit"]):
        probs.append("source must be pinned by sha256 and a full commit hash")
    if any(s["timeout_s"] > job["time_limits"]["stage_max_s"] for s in job["stages"]):
        probs.append("a stage timeout exceeds time_limits.stage_max_s")
    variants = {v["id"]: v for v in job["variants"]}
    ref = job.get("reference")
    if not ref:
        return probs + ["job.json has no reference block"]
    if not os.path.isdir(evidence_dir):
        return probs + ["no evidence dir %s" % evidence_dir]
    if ref.get("host", {}).get("native_reference") is not True:
        probs.append("reference host is not a native arm64 16 KiB Mac")
    seen = set()
    for run in ref["runs"]:
        path = os.path.join(evidence_dir, run["result"])
        if not os.path.isfile(path):
            probs.append("missing %s" % run["result"])
            continue
        if sha256_file(path) != run["sha256"]:
            probs.append("%s sha256 does not match job.json" % run["result"])
        res = load(path)
        if res["host"].get("native_reference") is not True:
            probs.append("%s: not captured on a native reference host" % run["result"])
        if res["source_sha256"] != job["source"]["sha256"]:
            probs.append("%s: source sha256 differs" % run["result"])
        v = variants.get(res["variant"])
        if v is None:
            probs.append("%s: unknown variant" % run["result"])
            continue
        if res["tree_sha256"] != v["tree_sha256"]:
            probs.append("%s: tree sha256 %s != job.json %s" % (run["result"], res["tree_sha256"], v["tree_sha256"]))
        probs += ["%s: %s" % (run["result"], p) for p in check_expectation(res, v)]
        for s in res["stages"]:
            lim = next(st["timeout_s"] for st in job["stages"] if st["name"] == s["name"])
            if s["seconds"] > lim:
                probs.append("%s: stage %s took %ss > %ss" % (run["result"], s["name"], s["seconds"], lim))
        if res["verdict"] == "pass":
            if res["artifacts"] != ref["artifacts"]:
                probs.append("%s: artifacts differ from job.json reference" % run["result"])
            if res["semantics"] != ref["semantics"]:
                probs.append("%s: semantic probes differ from job.json reference" % run["result"])
        seen.add((res["variant"], run["session"]))
    for vid in variants:
        sessions = {s for (v, s) in seen if v == vid}
        if len(sessions) < 2:
            probs.append("variant %s has %d reference sessions, need 2" % (vid, len(sessions)))
    by_variant = {}
    for run in ref["runs"]:
        path = os.path.join(evidence_dir, run["result"])
        if os.path.isfile(path):
            by_variant.setdefault(load(path)["variant"], []).append(load(path))
    for vid, results in by_variant.items():
        for other in results[1:]:
            for d in compare(results[0], other):
                probs.append("variant %s sessions differ: %s" % (vid, d))
    return probs


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("host")
    r = sub.add_parser("run")
    r.add_argument("--variant", required=True)
    r.add_argument("--tarball", required=True)
    r.add_argument("--work", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--deny-network", action="store_true")
    c = sub.add_parser("compare")
    c.add_argument("a")
    c.add_argument("b")
    v = sub.add_parser("verify")
    v.add_argument("--evidence", default=os.path.join(HERE, "evidence"))
    args = ap.parse_args(argv)
    try:
        if args.cmd == "host":
            print(json.dumps(host_facts(), indent=1, sort_keys=True))
        elif args.cmd == "run":
            res = run_variant(args.variant, args.tarball, args.work, args.out, args.deny_network)
            job = load(JOB)
            v = next(x for x in job["variants"] if x["id"] == args.variant)
            probs = check_expectation(res, v)
            print(json.dumps({"variant": args.variant, "verdict": res["verdict"], "failed_stage": res["failed_stage"],
                              "tree_sha256": res["tree_sha256"], "meets_expectation": not probs, "problems": probs}))
            return 0 if not probs else 1
        elif args.cmd == "compare":
            diffs = compare(load(args.a), load(args.b))
            for d in diffs:
                print("DIFF " + d)
            print("SAME" if not diffs else "DIFFERENT")
            return 0 if not diffs else 1
        elif args.cmd == "verify":
            probs = verify(args.evidence)
            for p in probs:
                print("FAIL " + p)
            print("OK" if not probs else "%d problem(s)" % len(probs))
            return 0 if not probs else 1
    except JobError as e:
        print("error: %s" % e, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
