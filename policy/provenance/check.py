#!/usr/bin/env python3
"""Provenance metadata check for Tirol (ticket A11).

Every file tracked in the repository must be covered by a provenance record,
either in policy/provenance/inventory.json or in a PROVENANCE.json sidecar
inside the owner's directory. Records must carry origin, revision, license,
redistribution, service use, notices, object-only, SDK access and approval
fields, and must not place forbidden material in the repository.

This is an engineering control, not a legal opinion or clearance.

Usage:
  check.py --repo [--root DIR]            whole tree (all tracked files)
  check.py --added BASE [--root DIR]      files added or modified since BASE
  check.py --manifest FILE [--files DIR]  a standalone manifest (test vectors)
  add --json for a machine-readable result. Exit 0 = pass, 1 = fail, 2 = usage.
Only the Python standard library is used.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field

HERE = os.path.dirname(os.path.abspath(__file__))
POLICY_PATH = os.path.join(HERE, "policy.json")
INVENTORY_REL = "policy/provenance/inventory.json"
SIDECAR = "PROVENANCE.json"

REQUIRED = (
    "id", "location", "paths", "kind", "lane", "origin", "authors", "generated",
    "upstream", "license", "redistribution", "service_use", "notices",
    "object_only", "sdk_access", "status", "unknowns",
)
UNKNOWN_VALUES = {"", "unknown", "noassertion", "none", "tbd", "?", "n/a"}
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")
SHA256_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
VERSION_DIGEST_RE = re.compile(r"^[^\s]+@sha256:[0-9a-f]{64}$")
BINARY_MAGICS = {
    "macho64-le": bytes.fromhex("cffaedfe"),
    "macho64-be": bytes.fromhex("feedfacf"),
    "macho32-le": bytes.fromhex("cefaedfe"),
    "fat": bytes.fromhex("cafebabe"),
    "dyld-cache": b"dyld_v1",
}


@dataclass
class Result:
    errors: list = field(default_factory=list)
    warnings: list = field(default_factory=list)
    checked_files: int = 0
    records: int = 0

    def err(self, code, where, msg):
        self.errors.append({"code": code, "where": where, "msg": msg})

    def warn(self, code, where, msg):
        self.warnings.append({"code": code, "where": where, "msg": msg})

    @property
    def ok(self):
        return not self.errors


def load_policy(path=POLICY_PATH):
    with open(path, encoding="utf-8") as f:
        pol = json.load(f)
    pol["_markers"] = [(m["id"], bytes.fromhex(m["hex"])) for m in pol["forbidden_markers"]]
    # Exact-identifier exemptions: {marker id: [(identifier bytes, set of paths)]}.
    pol["_marker_allow"] = {
        m["id"]: [(bytes.fromhex(a["identifier_hex"]), set(a["paths"])) for a in m.get("allow", [])]
        for m in pol["forbidden_markers"]}
    return pol


def glob_to_regex(pattern):
    """Translate a repo-relative glob (*, ?, **) to an anchored regex."""
    out, i = [], 0
    while i < len(pattern):
        c = pattern[i]
        if pattern.startswith("**/", i):
            out.append("(?:.*/)?")
            i += 3
        elif pattern.startswith("**", i):
            out.append(".*")
            i += 2
        elif c == "*":
            out.append("[^/]*")
            i += 1
        elif c == "?":
            out.append("[^/]")
            i += 1
        else:
            out.append(re.escape(c))
            i += 1
    return re.compile("^" + "".join(out) + "$")


def license_tokens(expr):
    """Split a simple SPDX expression. Returns (tokens, mode) with mode any|all."""
    cleaned = expr.replace("(", " ").replace(")", " ")
    if " WITH " in cleaned:
        # "Apache-2.0 WITH LLVM-exception" is one licence identity for policy.
        cleaned = re.sub(r"(\S+) WITH (\S+)", r"\1+WITH+\2", cleaned)
    if " AND " in cleaned:
        return [t for t in cleaned.split() if t not in ("AND", "OR")], "all"
    return [t for t in cleaned.split() if t != "OR"], "any"


def is_unknown(value):
    return isinstance(value, str) and value.strip().lower() in UNKNOWN_VALUES


def immutable_revision(rev):
    return bool(rev) and bool(
        COMMIT_RE.match(rev) or SHA256_RE.match(rev) or VERSION_DIGEST_RE.match(rev)
    )


def validate_record(rec, pol, res, where):
    """Field-level rules. Repo-located records are strict; external ones may be pending."""
    rid = rec.get("id", "?")
    w = f"{where}#{rid}"
    missing = [k for k in REQUIRED if k not in rec]
    if missing:
        res.err("MISSING_FIELD", w, "missing " + ", ".join(missing))
        return False
    enums = pol["enums"]
    for key in ("location", "kind", "lane", "origin", "generated", "redistribution",
                "sdk_access", "status"):
        if rec[key] not in enums[key]:
            res.err("BAD_VALUE", w, f"{key}={rec[key]!r} not in {enums[key]}")
    if not isinstance(rec["paths"], list) or not isinstance(rec["notices"], list) \
            or not isinstance(rec["unknowns"], list) or not isinstance(rec["authors"], list):
        res.err("BAD_VALUE", w, "paths, notices, unknowns and authors must be lists")
        return False
    if not isinstance(rec["object_only"], bool):
        res.err("BAD_VALUE", w, "object_only must be true or false")
    if res.errors and any(e["where"] == w for e in res.errors):
        return False

    in_repo = rec["location"] == "repo"
    third = rec["origin"] == "third-party"
    lic = rec["license"]
    up = rec["upstream"] or {}

    if in_repo and not rec["paths"]:
        res.err("BAD_VALUE", w, "repo record needs at least one path")
    if not in_repo and rec["paths"]:
        res.err("BAD_VALUE", w, "external record must not claim repo paths")
    for p in rec["paths"]:
        if p.startswith("/") or ".." in p.split("/"):
            res.err("BAD_VALUE", w, f"path {p!r} must stay inside its owner directory")

    # Unknown provenance: nothing of unknown origin, author or licence may live in the repo.
    if in_repo:
        if is_unknown(lic):
            res.err("UNKNOWN_PROVENANCE", w, "licence is unknown for repository content")
        if not rec["authors"] or any(is_unknown(a) for a in rec["authors"]):
            res.err("UNKNOWN_PROVENANCE", w, "authors are unknown for repository content")
        if rec["generated"] in ("yes", "mixed") and not rec.get("generated_by"):
            res.err("UNKNOWN_PROVENANCE", w, "generated content must name generated_by")
        if rec["generated"] == "unconfirmed" and not rec["unknowns"]:
            res.err("UNKNOWN_PROVENANCE", w, "generated=unconfirmed needs an unknowns entry")
    elif is_unknown(lic) or rec["unknowns"]:
        if rec["status"] not in ("pending", "rejected"):
            res.err("UNKNOWN_PROVENANCE", w, "external record with unknowns must be pending")
        else:
            res.warn("PENDING", w, "; ".join(rec["unknowns"]) or "licence unknown")

    # Original work carries the project licence chosen by the owner (policy.json project_license).
    if rec["origin"] in ("original", "observation") and in_repo:
        if lic != pol["project_license"]:
            res.err("LICENSE_SELECTED", w,
                    f"project content must use {pol['project_license']}; "
                    "it is the owner's chosen outbound licence")

    if third:
        if not up.get("url"):
            res.err("MISSING_FIELD", w, "upstream.url required for third-party/reference")
        rev = up.get("revision", "")
        if rec["kind"] != "service" and not immutable_revision(rev):
            strict = in_repo or (rec["lane"] == "external-oss" and rec["status"] == "approved")
            (res.err if strict else res.warn)(
                "MUTABLE_REVISION", w,
                f"revision {rev!r} is not a commit hash or sha256 digest")
        if not rec.get("license_evidence") and not is_unknown(lic):
            res.err("MISSING_FIELD", w, "license_evidence required for third-party/reference")

    # Forbidden classes. External records may describe forbidden material (that is the
    # inventory); repository content may never belong to one.
    for cls in rec.get("classes", []):
        if cls in pol["forbidden_classes"] and in_repo:
            res.err("FORBIDDEN_CLASS", w, f"class {cls!r}: {pol['forbidden_classes'][cls]}")
        elif cls not in pol["known_classes"] and cls not in pol["forbidden_classes"]:
            res.err("BAD_VALUE", w, f"unknown class {cls!r}")
    if in_repo and rec["sdk_access"] == "authorized-host-only":
        res.err("FORBIDDEN_CLASS", w, "SDK or tool material limited to authorized hosts")
    if in_repo and rec["lane"] == "authorized-reference" and rec["kind"] not in ("data", "doc"):
        res.err("LANE_MISMATCH", w, "reference lane may commit only observation data or docs")
    if in_repo and rec["lane"] == "host-tool":
        res.err("LANE_MISMATCH", w, "host tools are used on hosts, never committed")

    if in_repo and third:
        if rec["object_only"] or rec["kind"] == "binary":
            res.err("THIRD_PARTY_BINARY", w, "no third-party object code or binaries in the repo")
        if rec["lane"] == "original-kernel":
            res.err("LANE_MISMATCH", w, "the original kernel lane takes no third-party code")
        check_license(rec, pol, res, w)
        if rec["status"] != "approved" or not rec.get("approved_by"):
            res.err("UNAPPROVED_THIRD_PARTY", w, "third-party content needs owner approval")
        if rec["redistribution"] == "forbidden":
            res.err("FORBIDDEN_CLASS", w, "redistribution forbidden but stored in the repo")

    if in_repo and rec["status"] in ("pending", "rejected"):
        res.err("UNAPPROVED", w, f"status {rec['status']} cannot live in the repository")
    if rec["status"] == "approved" and not rec.get("approved_by"):
        res.err("MISSING_FIELD", w, "approved record needs approved_by")
    return True


def check_license(rec, pol, res, w):
    tokens, mode = license_tokens(rec["license"])
    lp = pol["third_party_licenses"]
    verdict = []
    for t in tokens:
        if t in lp["allowed"] or any(t.startswith(p) for p in lp.get("allowed_prefixes", [])):
            verdict.append("allowed")
        elif t in lp["escalate"] or any(t.startswith(p) for p in lp["escalate_prefixes"]):
            verdict.append("escalate")
        else:
            verdict.append("unlisted")
    good = any(v == "allowed" for v in verdict) if mode == "any" else all(
        v == "allowed" for v in verdict)
    if not good:
        code = "LICENSE_ESCALATE" if "escalate" in verdict else "LICENSE_NOT_ALLOWED"
        res.err(code, w, f"licence {rec['license']!r} needs the owner's decision")
    elif lp["status"] != "approved":
        res.err("POLICY_UNSETTLED", w,
                "third-party licence allowlist is only proposed; no external source may "
                "enter the repository until the owner approves it")


def scan_file(rel, data, recs, pol, res):
    """Content checks on one covered file."""
    original = any(r["origin"] in ("original", "observation") for r in recs)
    if original:
        for mid, marker in pol["_markers"]:
            seen = data
            for ident, paths in pol.get("_marker_allow", {}).get(mid, []):
                if rel in paths:
                    seen = seen.replace(ident, b"")
            if marker in seen:
                res.err("FORBIDDEN_MARKER", rel,
                        f"contains third-party licence or header marker {mid!r}")
    head = data[:8]
    for name, magic in BINARY_MAGICS.items():
        if head.startswith(magic):
            ok = any(r["kind"] in ("fixture", "binary") and r["origin"] == "original"
                     for r in recs)
            if not ok:
                res.err("THIRD_PARTY_BINARY", rel,
                        f"{name} image without an original fixture record")
    digest = "sha256:" + hashlib.sha256(data).hexdigest()
    for r in recs:
        want = (r.get("sha256") or {}).get(rel) if isinstance(r.get("sha256"), dict) else None
        if want and want != digest:
            res.err("DIGEST_MISMATCH", rel, f"recorded {want}, found {digest}")
        if r["kind"] in ("fixture", "binary") and not want:
            res.err("MISSING_FIELD", rel, "fixture and binary files need a recorded sha256")


def load_records(path, res, prefix=""):
    try:
        with open(path, encoding="utf-8") as f:
            doc = json.load(f)
    except (OSError, ValueError) as e:
        res.err("BAD_MANIFEST", path, str(e))
        return []
    if not isinstance(doc, dict) or doc.get("v") != 0 or not isinstance(doc.get("records"), list):
        res.err("BAD_MANIFEST", path, "expected {\"v\": 0, \"records\": [...]}")
        return []
    out = []
    for rec in doc["records"]:
        if not isinstance(rec, dict):
            res.err("BAD_MANIFEST", path, "record is not an object")
            continue
        rec = dict(rec)
        rec["_source"] = path
        rec["_prefix"] = prefix
        out.append(rec)
    return out


def check_tree(root, files, pol, manifests, res):
    """Validate manifests and then cover and scan each file in `files`."""
    records = []
    for path, prefix in manifests:
        records.extend(load_records(path, res, prefix))
    seen = set()
    for rec in records:
        if rec.get("id") in seen:
            res.err("DUPLICATE_ID", rec["_source"], f"record id {rec.get('id')!r} repeated")
        seen.add(rec.get("id"))
        src = rec["_source"]
        where = os.path.relpath(src, root) if src.startswith(os.path.abspath(root) + os.sep) \
            else os.path.relpath(src)
        if validate_record(rec, pol, res, where):
            rec["_res"] = [glob_to_regex(rec["_prefix"] + p) for p in rec["paths"]]
            res.records += 1
        else:
            rec["_res"] = []
    manifest_rels = {os.path.relpath(path, root).replace(os.sep, "/") for path, _ in manifests}
    for rel in sorted(files):
        res.checked_files += 1
        if rel in manifest_rels:
            continue  # a manifest is covered by its own records and validated above
        recs = [r for r in records if any(rx.match(rel) for rx in r["_res"])]
        if not recs:
            res.err("UNCOVERED", rel, "no provenance record covers this file")
            continue
        full = os.path.join(root, rel)
        if os.path.isfile(full) and not os.path.islink(full):
            with open(full, "rb") as f:
                scan_file(rel, f.read(), recs, pol, res)


def file_bytes(spec, pol=None):
    """Bytes of an embedded vector file: text, hex, or a policy marker by id."""
    if "text" in spec:
        return spec["text"].encode()
    if "hex" in spec:
        return bytes.fromhex(spec["hex"])
    markers = dict((pol or load_policy())["_markers"])
    return b"/* " + markers[spec["marker"]] + b" */\n"


def materialize(manifest, root):
    with open(manifest, encoding="utf-8") as f:
        doc = json.load(f)
    for rel, spec in (doc.get("files") or {}).items() if isinstance(doc, dict) else ():
        full = os.path.join(root, rel)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "wb") as out:
            out.write(file_bytes(spec))


def git_files(root, base=None):
    if base is None:
        cmd = ["git", "-C", root, "ls-files", "-z"]
    else:
        cmd = ["git", "-C", root, "diff", "-z", "--name-only", "--diff-filter=ACMR",
               f"{base}...HEAD"]
    out = subprocess.run(cmd, check=True, capture_output=True).stdout.decode()
    return [p for p in out.split("\0") if p]


def repo_manifests(root, tracked):
    mans = [(os.path.join(root, INVENTORY_REL), "")]
    for rel in tracked:
        if os.path.basename(rel) == SIDECAR:
            d = os.path.dirname(rel)
            mans.append((os.path.join(root, rel), d + "/" if d else ""))
    return mans


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--repo", action="store_true", help="check every tracked file")
    g.add_argument("--added", metavar="BASE", help="check files changed since BASE")
    g.add_argument("--manifest", metavar="FILE", help="check a standalone manifest")
    ap.add_argument("--root", default=os.path.abspath(os.path.join(HERE, "..", "..")))
    ap.add_argument("--files", metavar="DIR", help="with --manifest: tree to cover")
    ap.add_argument("--policy", default=POLICY_PATH)
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args(argv)
    pol = load_policy(a.policy)
    res = Result()
    if a.manifest:
        with tempfile.TemporaryDirectory() as tmp:
            root = a.files or tmp
            if not a.files:
                materialize(a.manifest, tmp)  # a vector may embed its files
            files = []
            for dp, _, fns in os.walk(root):
                files += [os.path.relpath(os.path.join(dp, f), root).replace(os.sep, "/")
                          for f in fns]
            check_tree(root, files, pol, [(os.path.abspath(a.manifest), "")], res)
    else:
        tracked = git_files(a.root)
        files = tracked if a.repo else git_files(a.root, a.added)
        check_tree(a.root, files, pol, repo_manifests(a.root, tracked), res)
    if a.json:
        print(json.dumps({"v": 0, "ok": res.ok, "records": res.records,
                          "files": res.checked_files, "errors": res.errors,
                          "warnings": res.warnings}, indent=1, sort_keys=True))
    else:
        for e in res.errors:
            print(f"FAIL {e['code']} {e['where']}: {e['msg']}")
        for wn in res.warnings:
            print(f"WARN {wn['code']} {wn['where']}: {wn['msg']}")
        print(f"provenance: {'PASS' if res.ok else 'FAIL'} "
              f"({res.records} records, {res.checked_files} files, "
              f"{len(res.errors)} errors, {len(res.warnings)} warnings)")
    return 0 if res.ok else 1


if __name__ == "__main__":
    sys.exit(main())
