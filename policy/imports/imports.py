#!/usr/bin/env python3
"""Tirol upstream import pipeline (ticket I01).

Pins an upstream source, scans every file for its SPDX licence, rejects Apple
proprietary content, and writes third_party/<name>/ with PROVENANCE.json (an
A11 sidecar), SPDX.json (per-file report) and NOTICE. Also aggregates notices
and licence texts for an image and reports licences per dylib.

  imports.py import SPEC [--root REPO] [--source DIR]   fetch, scan, write third_party/<name>/
  imports.py scan DIR                                   deny + licence scan of a raw tree
  imports.py check DEST [--root REPO]                   re-verify an imported directory
  imports.py image --out DIR [--dylibs MAP] DEST...     NOTICE, LICENSES/ and dylib report
  imports.py dylibs MAP [--root REPO]                   per-dylib licence report
Add --json for machine-readable output. Exit 0 = pass, 1 = fail, 2 = usage.
Standard-library Python 3.10+. Engineering control, not legal advice.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import urllib.request
import zipfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, os.path.join(REPO, "policy", "provenance"))
import check as a11  # noqa: E402  (A11 provenance check, reused as is)

TOOL = "policy/imports/imports.py v0"
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
SPDX_TAG = re.compile(rb"SPDX-License-Identifier:\s*([^\r\n]+)")
SELF_CONTAINED = {"MIT", "ISC", "0BSD", "BSD-2-Clause", "BSD-3-Clause", "Zlib"}
GENERATED = ("PROVENANCE.json", "SPDX.json", "NOTICE")
MAGIC = [  # (code, prefix, description)
    ("APPLE_BINARY", bytes.fromhex("cffaedfe"), "Mach-O 64-bit"),
    ("APPLE_BINARY", bytes.fromhex("cefaedfe"), "Mach-O 32-bit"),
    ("APPLE_BINARY", bytes.fromhex("feedfacf"), "Mach-O 64-bit (big-endian)"),
    ("APPLE_BINARY", bytes.fromhex("feedface"), "Mach-O 32-bit (big-endian)"),
    ("APPLE_BINARY", bytes.fromhex("cafebabf"), "fat Mach-O 64"),
    ("APPLE_BINARY", b"dyld_v1", "dyld shared cache"),
    ("APPLE_BINARY", b"BOMStore", "asset catalog or BOM"),
    ("BINARY", b"\x7fELF", "ELF object"),
    ("BINARY", b"MZ", "PE executable"),
    ("BINARY", b"MTLB", "compiled metallib"),
    ("BINARY", bytes.fromhex("03022307"), "SPIR-V module"),
    ("BINARY", b"!<arch>\n", "static archive"),
    ("BINARY", b"BC\xc0\xde", "LLVM bitcode"),
]


# ---------------------------------------------------------------- helpers

def load_rules(path=os.path.join(HERE, "rules.json")):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def glob_re(pattern):
    """Glob with *, ?, ** and {a,b}; case-insensitive, anchored."""
    out, i = [], 0
    while i < len(pattern):
        c = pattern[i]
        if pattern.startswith("**/", i):
            out.append("(?:.*/)?"); i += 3
        elif pattern.startswith("**", i):
            out.append(".*"); i += 2
        elif c == "*":
            out.append("[^/]*"); i += 1
        elif c == "?":
            out.append("[^/]"); i += 1
        elif c == "{":
            j = pattern.index("}", i)
            out.append("(?:" + "|".join(re.escape(x) for x in pattern[i + 1:j].split(",")) + ")")
            i = j + 1
        else:
            out.append(re.escape(c)); i += 1
    return re.compile("^" + "".join(out) + "$", re.I)


def matches(globs, rel):
    return any(glob_re(g).match(rel) for g in globs)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def walk(root):
    out = []
    for dp, dns, fns in os.walk(root):
        dns[:] = sorted(d for d in dns if d != ".git")
        for fn in fns:
            full = os.path.join(dp, fn)
            if os.path.isfile(full):
                out.append(os.path.relpath(full, root).replace(os.sep, "/"))
    return sorted(out)


def read(root, rel, size=-1):
    with open(os.path.join(root, rel), "rb") as f:
        return f.read(size)


def normalize(data):
    """Lowercase text with comment leaders dropped and whitespace collapsed."""
    text = data.decode("utf-8", "replace").lower()
    text = re.sub(r"(?m)^[ \t]*(?:/\*+|\*+/|\*|//+|#+|;+|--|dnl|rem)[ \t]?", " ", text)
    text = text.replace("*/", " ")
    return re.sub(r"\s+", " ", text)


def is_text(data):
    return b"\0" not in data[:8192]


def tree_digest(files):
    lines = "".join(f"{files[p]}  {p}\n" for p in sorted(files))
    return sha256(lines.encode())


# ---------------------------------------------------------------- licence scan

def fingerprint(norm, rules):
    for fp in rules["fingerprints"]:
        if fp.get("all") and all(p in norm for p in fp["all"]):
            return fp["id"]
        if fp.get("any") and any(p in norm for p in fp["any"]):
            return fp["id"]
    return None


def spdx_tag(data):
    m = SPDX_TAG.search(data[:8192])
    if not m:
        return None
    expr = m.group(1).decode("utf-8", "replace")
    expr = re.split(r"\*/|-->|\"|'", expr)[0].strip()
    return expr or None


def is_license_file(rel, rules):
    return matches(rules["license_files"], os.path.basename(rel))


def scan_licenses(root, files, rules, overrides=()):
    """Per-file licence: SPDX tag, header fingerprint, override, then directory licence."""
    dir_lic, result = {}, {}
    for rel in files:  # licence files first, they govern their directory
        if is_license_file(rel, rules):
            data = read(root, rel)
            lid = spdx_tag(data) or (fingerprint(normalize(data), rules) if is_text(data) else None)
            if lid:
                d = os.path.dirname(rel)
                dir_lic.setdefault(d, (lid, rel))
    for rel in files:
        data = read(root, rel)
        lid, how = None, None
        if is_text(data):
            lid = spdx_tag(data)
            how = "spdx-tag" if lid else None
            if not lid:
                lid = fingerprint(normalize(data[:16384] if not is_license_file(rel, rules)
                                            else data), rules)
                how = "licence-text" if lid else None
        for ov in overrides:
            if matches([ov["glob"]], rel):
                lid, how = ov["license"], "override: " + ov["evidence"]
        if not lid:
            d = os.path.dirname(rel)
            while True:
                if d in dir_lic:
                    lid, how = dir_lic[d][0], "directory: " + dir_lic[d][1]
                    break
                if not d:
                    break
                d = os.path.dirname(d)
        result[rel] = {"license": lid or "NOASSERTION", "evidence": how or "none"}
    return result


# ---------------------------------------------------------------- deny scan

def sfnt_names(data):
    """Strings from an sfnt 'name' table (TTF/OTF, first font of a TTC)."""
    try:
        off = 0
        if data[:4] == b"ttcf":
            off = struct.unpack(">I", data[12:16])[0]
        num = struct.unpack(">H", data[off + 4:off + 6])[0]
        for i in range(num):
            tag, _, toff, _ = struct.unpack(">4sIII", data[off + 12 + 16 * i:off + 28 + 16 * i])
            if tag != b"name":
                continue
            _, count, soff = struct.unpack(">HHH", data[toff:toff + 6])
            out = []
            for k in range(count):
                pid, _, _, nid, ln, so = struct.unpack(
                    ">HHHHHH", data[toff + 6 + 12 * k:toff + 18 + 12 * k])
                raw = data[toff + soff + so:toff + soff + so + ln]
                s = raw.decode("utf-16-be", "replace") if pid in (0, 3) else raw.decode(
                    "latin-1")
                out.append((nid, s))
            return out
        return []
    except (struct.error, IndexError, ValueError):
        return None


def binary_kind(data):
    for code, magic, desc in MAGIC:
        if data.startswith(magic):
            return code, desc
    if data[:4] == bytes.fromhex("cafebabe") and len(data) >= 8:
        n = struct.unpack(">I", data[4:8])[0]
        return ("APPLE_BINARY", "fat Mach-O") if n < 45 else ("BINARY", "Java class")
    return None


def deny_scan(root, files, rules):
    """Return [{code, file, why}] for Apple proprietary or binary content."""
    hits = []
    low = {rel: rel.lower() for rel in files}
    covered_dirs = []
    for rule in rules["deny_name"]:
        rx = glob_re(rule["glob"])
        for rel in files:
            if rx.match(low[rel]) or rx.match("/" + low[rel]):
                hits.append({"code": rule["code"], "file": rel, "why": "name matches " + rule["glob"]})
                if rule.get("covers_directory"):
                    covered_dirs.append((os.path.dirname(rel), rel))
    for d, lic in covered_dirs:
        for rel in files:
            if rel != lic and (not d or rel.startswith(d + "/")):
                hits.append({"code": "APPLE_DRIVER_LICENSE", "file": rel,
                             "why": "under " + lic})
    for rel in files:
        data = read(root, rel)
        ext = rel.rsplit(".", 1)[-1].lower() if "." in os.path.basename(rel) else ""
        bk = binary_kind(data)
        if bk:
            hits.append({"code": bk[0], "file": rel, "why": "prebuilt " + bk[1]})
        if is_text(data):
            norm = normalize(data)
            for dt in rules["deny_text"]:
                if dt["phrase"] in norm:
                    hits.append({"code": dt["code"], "file": rel, "why": "text: " + dt["phrase"]})
        is_font = ext in rules["font_ext"] or data[:4] in (
            b"\0\1\0\0", b"OTTO", b"true", b"ttcf", b"wOFF", b"wOF2")
        if is_font:
            names = sfnt_names(data) if data[:4] not in (b"wOFF", b"wOF2") else None
            if names is None:
                hits.append({"code": "FONT_UNVERIFIED", "file": rel,
                             "why": "font name table unreadable; cannot rule out an Apple font"})
            else:
                blob = " ".join(s for _, s in names).lower()
                fams = {s.lower().strip() for n, s in names if n in (1, 4, 16)}
                if any(p in blob for p in rules["apple_media_phrases"]) or any(
                        f == a or f.startswith(a + " ") for f in fams
                        for a in rules["apple_font_families"]):
                    hits.append({"code": "APPLE_FONT", "file": rel,
                                 "why": "font names Apple: " + ", ".join(sorted(fams))[:120]})
        elif ext in rules["media_ext"]:
            blob = data.lower()
            for p in rules["apple_media_phrases"]:
                if p.encode("utf-8") in blob:
                    hits.append({"code": "APPLE_MEDIA", "file": rel,
                                 "why": "artwork/sound metadata names Apple"})
                    break
    seen, out = set(), []
    for h in hits:
        k = (h["code"], h["file"])
        if k not in seen:
            seen.add(k)
            out.append(h)
    return sorted(out, key=lambda h: (h["file"], h["code"]))


SWIFT_PAIR = ("Apache-2.0", "Swift-exception")
SWIFT_LICENSE = " WITH ".join(SWIFT_PAIR)
WITH_PAIR = re.compile(r"([A-Za-z0-9.-]+[+]?) WITH ([A-Za-z0-9.-]+)")


def import_policy(pol):
    """Use A11's token representation without changing its shared allowlist."""
    lp = pol["third_party_licenses"]
    allowed = [*lp["allowed"], "+WITH+".join(SWIFT_PAIR)]
    return {**pol, "third_party_licenses": {**lp, "allowed": allowed}}


def exception_errors(root, licenses, rules):
    """Check actual licence grants independently of overrides and persisted labels."""
    grants = set()
    directories = {}
    for rel in licenses:
        if not (is_license_file(rel, rules) or rel.startswith("LICENSES/")):
            continue
        data = read(root, rel)
        norm = normalize(data)
        directory = os.path.dirname(rel)
        if fingerprint(norm, rules) or spdx_tag(data):
            directories.setdefault(directory, False)
        if ("runtime library exception to the apache 2.0 license" in norm and
                "you may redistribute such product without providing attribution" in norm
                and "sections 4(a), 4(b) and 4(d)" in norm):
            grants.add(rel)
            directories[directory] = True

    # A nearer component licence takes precedence over an enclosing grant.
    fetched = f"LICENSES/{SWIFT_LICENSE}.txt" in grants
    for rel, info in licenses.items():
        expr = info["license"]
        directory = os.path.dirname(rel)
        while directory and directory not in directories:
            directory = os.path.dirname(directory)
        supported = directories.get(directory, fetched)
        if expr == SWIFT_LICENSE:
            if not supported:
                yield {"code": "RUNTIME_EXCEPTION_TEXT_MISSING", "file": rel,
                       "msg": "no Swift runtime exception grant in licence text"}
        elif rel in grants or (expr == "Apache-2.0" and (
                supported or b"with runtime library exception" in read(root, rel, 4096).lower())):
            yield {"code": "MISSING_RUNTIME_EXCEPTION", "file": rel,
                   "msg": f"runtime exception requires {SWIFT_LICENSE}, got {expr!r}"}


def license_verdict(expr, pol):
    """A11's allowlist applied to one file's expression: None when allowed, else a code."""
    if expr == "NOASSERTION":
        return "LICENSE_UNKNOWN"
    # A11 treats whitespace-separated tokens as alternatives. Reject malformed
    # WITH clauses and internal token spellings before delegating to it.
    if "WITH" in expr.upper():
        for atom in re.split(r"\s+(?:AND|OR)\s+|[()]", expr):
            if not re.search(r"\bWITH\b", atom, re.I):
                continue
            pair = WITH_PAIR.fullmatch(atom.strip())
            if not pair:
                return "LICENSE_NOT_ALLOWED"
            if pair.groups() == SWIFT_PAIR and expr == SWIFT_LICENSE:
                pol = import_policy(pol)
            elif "+WITH+".join(pair.groups()) not in pol["third_party_licenses"]["allowed"]:
                return "LICENSE_NOT_ALLOWED"
    r = a11.Result()
    a11.check_license({"license": expr}, pol, r, "")
    return r.errors[0]["code"] if r.errors else None


def scan_tree(root, files, rules, pol, overrides=(), excludes=(), extra_texts=None):
    """Deny + licence scan; excluded files are listed, not failed."""
    ex = {rel: e for rel in files for e in excludes if matches([e["glob"]], rel)}
    deny = deny_scan(root, files, rules)
    lic = scan_licenses(root, files, rules, overrides)
    for lid, rel in (extra_texts or {}).items():
        lic[rel] = {"license": lid, "evidence": "licence text fetched"}
    errors = []
    for h in deny:
        if h["file"] not in ex:
            errors.append({"code": h["code"], "file": h["file"], "msg": h["why"]})
    for rel, info in lic.items():
        if rel in ex:
            continue
        v = license_verdict(info["license"], pol)
        if v:
            errors.append({"code": v, "file": rel, "msg": f"licence {info['license']!r}"})
    errors.extend(exception_errors(root, {r: l for r, l in lic.items() if r not in ex}, rules))
    return {"deny": deny, "licenses": lic, "excluded": ex, "errors": errors}


# ---------------------------------------------------------------- fetch and import

def git(*args, cwd=None):
    r = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if r.returncode:
        raise SystemExit(f"FETCH_FAILED: git {' '.join(args)}: {r.stderr.strip()}")
    return r.stdout.strip()


ZIP_DOWNLOAD = 64 << 20
ZIP_FILE = 64 << 20
ZIP_TOTAL = 256 << 20
ZIP_ENTRIES = 10_000


def extract_zip(data, spec, into):
    """Validate the entire directory before writing selected regular files."""
    strip = spec.get("strip", 0)
    subset = spec.get("subset")
    if type(strip) is not int or strip < 0:
        raise SystemExit("ZIP_STRIP: expected a nonnegative integer")
    if subset is not None and not (isinstance(subset, list) and subset
                                   and all(isinstance(p, str) for p in subset)):
        raise SystemExit("ZIP_SUBSET: expected a nonempty list of paths")
    selected = None if subset is None else set(subset)
    files = {}
    total = 0
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        if len(archive.infolist()) > ZIP_ENTRIES:
            raise SystemExit("ZIP_SIZE: too many entries")
        for entry in archive.infolist():
            name = entry.orig_filename
            parts = name.removesuffix("/").split("/")
            if (name != entry.filename or "\\" in name or ":" in name
                    or any(p in ("", ".", "..", ".git") for p in parts)):
                raise SystemExit(f"ZIP_PATH: {name!r}")
            kind = stat.S_IFMT(entry.external_attr >> 16)
            if kind == stat.S_IFLNK:
                raise SystemExit(f"ZIP_SYMLINK: {name!r}")
            if kind and kind != (stat.S_IFDIR if entry.is_dir() else stat.S_IFREG):
                raise SystemExit(f"ZIP_TYPE: {name!r}")
            # Only these codecs bound decompression output per read in ZipExtFile.
            if entry.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED):
                raise SystemExit(f"ZIP_COMPRESSION: {name!r}")
            total += entry.file_size
            if entry.file_size > ZIP_FILE or total > ZIP_TOTAL:
                raise SystemExit(f"ZIP_SIZE: {name!r}")
            if entry.is_dir() or len(parts) <= strip:
                continue
            rel = "/".join(parts[strip:])
            if rel in files:
                raise SystemExit(f"ZIP_DUPLICATE: {rel!r}")
            files[rel] = entry

        if selected is None:
            selected = set(files)
        if not selected or not selected <= files.keys():
            raise SystemExit(f"ZIP_SUBSET: empty selection or missing {sorted(selected - files.keys())}")
        for rel in sorted(selected):
            path = os.path.join(into, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with archive.open(files[rel]) as src, open(path, "xb") as dst:
                shutil.copyfileobj(src, dst)
                if dst.tell() != files[rel].file_size:
                    raise SystemExit(f"ZIP_SIZE: short entry {rel!r}")


def fetch(spec, into):
    """Materialize the pinned upstream into `into`; returns the verified revision."""
    rev = spec["revision"]
    if spec.get("type", "git") == "git":
        if not COMMIT_RE.match(rev):
            raise SystemExit(f"MUTABLE_REVISION: {rev!r} is not a 40-hex commit")
        git("init", "-q", into)
        git("fetch", "-q", "--depth", "1", spec["url"], rev, cwd=into)
        git("checkout", "-q", "FETCH_HEAD", cwd=into)
        got = git("rev-parse", "HEAD", cwd=into)
        if got != rev:
            raise SystemExit(f"REVISION_MISMATCH: wanted {rev}, fetched {got}")
        shutil.rmtree(os.path.join(into, ".git"))
        return rev
    kind = spec["type"]
    if kind in ("tarball", "zip"):
        rev = rev.removeprefix("sha256:")
        if not SHA256_RE.fullmatch(rev):
            raise SystemExit(f"MUTABLE_REVISION: {kind} revision must be its sha256")
        with urllib.request.urlopen(spec["url"], timeout=120) as response:
            data = response.read(ZIP_DOWNLOAD + 1) if kind == "zip" else response.read()
        if kind == "zip" and len(data) > ZIP_DOWNLOAD:
            raise SystemExit("ZIP_SIZE: download too large")
        got = sha256(data)
        if got != rev:
            raise SystemExit(f"DIGEST_MISMATCH: {kind} sha256 {got} != {rev}")
        if kind == "zip":
            try:
                extract_zip(data, spec, into)
            except (zipfile.BadZipFile, zlib.error, EOFError, RuntimeError,
                    FileExistsError, NotADirectoryError) as e:
                raise SystemExit(f"ZIP_INVALID: {e}") from e
            return "sha256:" + rev
        tf = os.path.join(into, ".tarball")
        os.makedirs(into, exist_ok=True)
        with open(tf, "wb") as f:
            f.write(data)
        subprocess.run(["tar", "-xf", tf, "-C", into, "--strip-components",
                        str(spec.get("strip", 1))], check=True)
        os.remove(tf)
        return "sha256:" + rev
    raise SystemExit(f"unknown spec type {spec['type']!r}")


def fetch_license_texts(spec, dest):
    out = {}
    for lid, src in (spec.get("license_texts") or {}).items():
        data = urllib.request.urlopen(src["url"], timeout=60).read()
        if sha256(data) != src["sha256"]:
            raise SystemExit(f"DIGEST_MISMATCH: licence text {lid} from {src['url']}")
        rel = f"LICENSES/{lid}.txt"
        os.makedirs(os.path.join(dest, "LICENSES"), exist_ok=True)
        with open(os.path.join(dest, rel), "wb") as f:
            f.write(data)
        out[lid] = rel
    return out


def copyrights(data):
    out = []
    for line in data.decode("utf-8", "replace").splitlines()[:60]:
        m = re.search(r"(copyright\s*(?:\(c\)|\u00a9)?\s*\d{4}.*)", line, re.I)
        if m:
            out.append(re.sub(r"\s*(\*/|-->)\s*$", "", m.group(1)).strip())
    return out


def build_outputs(spec, stage, dest_rel, scan, rules, extra_texts):
    """PROVENANCE.json, SPDX.json and NOTICE for a scanned, excluded-pruned stage tree."""
    name = spec["name"]
    files = [r for r in walk(stage) if r not in GENERATED]
    digests = {r: sha256(read(stage, r)) for r in files}
    lic = scan["licenses"]
    modified = set()
    for p in spec.get("modifications", []):
        modified.update(p.get("files", []))
    report = {"v": 0, "tool": TOOL, "name": name, "upstream": spec["url"],
              "revision": spec["revision"], "tree_sha256": tree_digest(digests),
              "files": [{"path": r, "sha256": digests[r], "license": lic[r]["license"],
                         "evidence": lic[r]["evidence"], "modified": r in modified}
                        for r in files],
              "excluded": [{"path": r, "glob": e["glob"], "reason": e["reason"],
                            "deny": [h["code"] for h in scan["deny"] if h["file"] == r]}
                           for r, e in sorted(scan["excluded"].items())]}
    by_lic = {}
    for r in files:
        by_lic.setdefault(lic[r]["license"], []).append(r)
    text_for = {}
    for r in files:
        if is_license_file(r, rules) or r.startswith("LICENSES/"):
            text_for.setdefault(lic[r]["license"], r)
    for r in files:  # permissive grants are complete in a file's own header
        if lic[r]["evidence"] == "licence-text" and lic[r]["license"] in SELF_CONTAINED:
            text_for.setdefault(lic[r]["license"], r)
    text_for.update(extra_texts)
    missing = sorted(l for l in by_lic if l not in text_for)
    # NOTICE: upstream, revision, licences with their text file, copyright lines.
    lines = [f"{name}", f"Upstream: {spec['url']}", f"Revision: {spec['revision']}",
             f"Imported into {dest_rel} by {TOOL}", ""]
    for l in sorted(by_lic):
        lines.append(f"Licence {l}: {len(by_lic[l])} files; text: "
                     f"{text_for.get(l, 'MISSING')}")
    lines.append("")
    seen = set()
    for r in files:
        for c in copyrights(read(stage, r)):
            if c.lower() not in seen:
                seen.add(c.lower())
                lines.append(c)
    if spec.get("modifications"):
        lines += ["", "Modified by Tirol:"] + [
            f"- {', '.join(m.get('files', []))}: {m['reason']}" for m in spec["modifications"]]
    notice = "\n".join(lines) + "\n"
    approved = spec.get("approved_by", "")
    base = {"location": "repo", "lane": "external-oss", "origin": "third-party",
            "authors": spec.get("authors") or ["upstream contributors of " + spec["url"]],
            "generated": "no",
            "upstream": {"url": spec["url"], "revision": spec["revision"]},
            "redistribution": "allowed-with-notices",
            "service_use": spec.get("service_use", "source fetched from upstream by the I01 pipeline"),
            "object_only": False, "sdk_access": "none", "status": "approved",
            "approved_by": approved, "classes": [spec.get("class", "permissive-oss-source")]}
    records = []
    for l in sorted(by_lic):
        records.append({**base, "id": f"{name}-{l}".lower(), "kind": "source",
                        "paths": sorted(by_lic[l]), "license": l,
                        "license_evidence": "per-file SPDX scan, see SPDX.json",
                        "notices": ["NOTICE"] + ([text_for[l]] if l in text_for else []),
                        "unknowns": ([f"no licence text in the tree for {l}"]
                                     if l in missing else []),
                        "sha256": {f"{dest_rel}/{r}": "sha256:" + digests[r] for r in by_lic[l]}})
    all_lic = " AND ".join(sorted(by_lic)) or "NOASSERTION"
    records.append({**base, "id": f"{name}-notice".lower(), "kind": "doc", "paths": ["NOTICE"],
                    "license": all_lic, "license_evidence": "aggregated upstream notices",
                    "notices": [], "unknowns": []})
    records.append({"id": f"{name}-import-report".lower(), "location": "repo", "kind": "data",
                    "lane": "original-support", "origin": "original",
                    "authors": ["Tirol I01 import pipeline"], "generated": "yes",
                    "generated_by": TOOL, "upstream": {}, "license": "Apache-2.0",
                    "redistribution": "owner-decision", "service_use": "none", "notices": [],
                    "object_only": False, "sdk_access": "none", "status": "recorded",
                    "unknowns": [], "paths": ["SPDX.json"]})
    prov = {"v": 0, "note": f"I01 import of {spec['url']} at {spec['revision']}. "
                            "Engineering record, not legal clearance.",
            "import": {"name": name, "url": spec["url"], "revision": spec["revision"],
                       "tree_sha256": report["tree_sha256"], "tool": TOOL,
                       "excluded": report["excluded"],
                       "modifications": spec.get("modifications", []),
                       "license_text_missing": missing},
            "records": records}
    return prov, report, notice


def write_outputs(stage, prov, report, notice):
    for fn, body in (("PROVENANCE.json", json.dumps(prov, indent=1, sort_keys=True) + "\n"),
                     ("SPDX.json", json.dumps(report, indent=1, sort_keys=True) + "\n"),
                     ("NOTICE", notice)):
        with open(os.path.join(stage, fn), "w", encoding="utf-8") as f:
            f.write(body)


def a11_check(root, dest_rel, pol):
    """Run A11's own check over the imported directory as a sidecar in the repo."""
    res = a11.Result()
    d = os.path.join(root, dest_rel)
    files = [f"{dest_rel}/{r}" for r in walk(d)]
    a11.check_tree(root, files, pol, [(os.path.join(d, "PROVENANCE.json"), dest_rel + "/")], res)
    return res


def cmd_import(a, rules, pol):
    with open(a.spec, encoding="utf-8") as f:
        spec = json.load(f)
    dest_rel = a.dest or f"third_party/{spec['name']}"
    dest = os.path.join(a.root, dest_rel)
    tmp = tempfile.mkdtemp(prefix="i01-")
    try:
        stage = os.path.join(tmp, "src")
        if a.source:
            shutil.copytree(a.source, stage, ignore=shutil.ignore_patterns(".git"))
        else:
            spec["revision"] = fetch(spec, stage)
        for m in spec.get("modifications", []):
            subprocess.run(["git", "apply", "--directory", ".", os.path.join(a.root, m["patch"])],
                           cwd=stage, check=True)
        files = walk(stage)
        extra = {} if a.source else fetch_license_texts(spec, stage)
        scan = scan_tree(stage, files, rules, pol, spec.get("overrides", []),
                         spec.get("exclude", []), extra)
        if scan["errors"]:
            return {"ok": False, "errors": scan["errors"]}
        for rel in scan["excluded"]:
            os.remove(os.path.join(stage, rel))
        prov, report, notice = build_outputs(spec, stage, dest_rel, scan, rules, extra)
        write_outputs(stage, prov, report, notice)
        if os.path.exists(dest):
            shutil.rmtree(dest)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        shutil.copytree(stage, dest)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    res = check_dest(a.root, dest_rel, rules, pol)
    res["dest"] = dest_rel
    return res


def check_dest(root, dest_rel, rules, pol):
    """Re-verify an imported directory: digests, deny scan, licences, A11 sidecar."""
    d = os.path.join(root, dest_rel)
    errors = []
    with open(os.path.join(d, "SPDX.json"), encoding="utf-8") as f:
        report = json.load(f)
    files = [r for r in walk(d) if r not in GENERATED]
    recorded = {e["path"]: e for e in report["files"]}
    actual = {r: sha256(read(d, r)) for r in files}
    tree = tree_digest(actual)
    if tree != report["tree_sha256"]:
        errors.append({"code": "TREE_DIGEST_MISMATCH", "file": "SPDX.json",
                       "msg": f"current tree sha256 {tree} differs from import"})
    for r in files:
        if r not in recorded:
            errors.append({"code": "UNRECORDED_FILE", "file": r, "msg": "not in SPDX.json"})
        elif actual[r] != recorded[r]["sha256"] and not recorded[r]["modified"]:
            errors.append({"code": "DIGEST_MISMATCH", "file": r,
                           "msg": "changed since import without a recorded modification"})
    for r in recorded:
        if r not in files:
            errors.append({"code": "MISSING_FILE", "file": r, "msg": "recorded but absent"})
    for h in deny_scan(d, files, rules):
        errors.append({"code": h["code"], "file": h["file"], "msg": h["why"]})
    for e in report["files"]:
        v = license_verdict(e["license"], pol)
        if v:
            errors.append({"code": v, "file": e["path"], "msg": f"licence {e['license']!r}"})
    live = {r: recorded[r] for r in files if r in recorded}
    errors.extend(exception_errors(d, live, rules))
    if any(e["license"] == SWIFT_LICENSE for e in live.values()) and not errors:
        pol = import_policy(pol)
    res = a11_check(root, dest_rel, pol)
    errors += [{"code": "A11_" + e["code"], "file": e["where"], "msg": e["msg"]}
               for e in res.errors]
    licenses = {}
    for e in report["files"]:
        licenses[e["license"]] = licenses.get(e["license"], 0) + 1
    return {"ok": not errors, "errors": errors, "files": len(files), "licenses": licenses,
            "tree_sha256": tree, "a11_records": res.records}


# ---------------------------------------------------------------- image and dylib report

def license_class(lid, rules):
    for cls, prefixes in rules["copyleft"].items():
        if any(t.startswith(p) for t in re.split(r"\s+(?:AND|OR|WITH)\s+|[()]", lid) if t
               for p in prefixes):
            return cls
    return "permissive"


def file_licenses(root, rels, pol):
    """Licence per repo-relative file: SPDX.json where imported, else A11 records."""
    reports, out = {}, {}
    tracked = a11.git_files(root) if os.path.isdir(os.path.join(root, ".git")) or \
        os.path.isfile(os.path.join(root, ".git")) else []
    res = a11.Result()
    recs = []
    for path, prefix in a11.repo_manifests(root, tracked):
        for r in a11.load_records(path, res, prefix) if os.path.exists(path) else []:
            r["_res"] = [a11.glob_to_regex(r["_prefix"] + p) for p in r.get("paths", [])]
            recs.append(r)
    for rel in rels:
        parts = rel.split("/")
        found = None
        for i in range(len(parts) - 1, 0, -1):
            base = "/".join(parts[:i])
            sp = os.path.join(root, base, "SPDX.json")
            if os.path.exists(sp):
                if base not in reports:
                    with open(sp, encoding="utf-8") as f:
                        reports[base] = {e["path"]: e["license"] for e in json.load(f)["files"]}
                found = reports[base].get("/".join(parts[i:]))
                break
        if found is None:
            lic = [r["license"] for r in recs if any(rx.match(rel) for rx in r["_res"])]
            found = lic[0] if lic else "NOASSERTION"
        out[rel] = found
    return out


def dylib_report(root, mapping, rules, pol):
    with open(mapping, encoding="utf-8") as f:
        m = json.load(f)
    all_files = walk(root)
    rows, errors = [], []
    for dylib, globs in sorted(m["dylibs"].items()):
        rels = [r for r in all_files if matches(globs, r) and os.path.basename(r) not in GENERATED]
        if not rels:
            errors.append({"code": "EMPTY_DYLIB", "file": dylib, "msg": "no inputs match"})
        lic = file_licenses(root, rels, pol)
        counts = {}
        for r in rels:
            counts[lic[r]] = counts.get(lic[r], 0) + 1
        classes = sorted({license_class(l, rules) for l in counts})
        for l in counts:
            if l == "NOASSERTION":
                errors.append({"code": "LICENSE_UNKNOWN", "file": dylib,
                               "msg": f"{counts[l]} inputs without a licence"})
        ids = list(counts)
        for inc in rules["incompatible"]:
            a_ = [l for l in ids if inc["a"] in l]
            b_ = [l for l in ids if inc["b"] in l and l not in a_]
            if a_ and b_:
                errors.append({"code": "COPYLEFT_CONFLICT", "file": dylib,
                               "msg": f"{a_[0]} with {b_[0]}: {inc['why']}"})
        rows.append({"dylib": dylib, "inputs": len(rels), "licenses": counts,
                     "classes": classes,
                     "boundary": "strong" if "strong" in classes else
                     ("weak" if any(c.startswith("weak") for c in classes) else "permissive")})
    return {"ok": not errors, "errors": errors, "dylibs": rows}


def dylib_markdown(rep):
    lines = ["| dylib | inputs | licences | copyleft |", "|---|---|---|---|"]
    for r in rep["dylibs"]:
        lic = ", ".join(f"{k} ({v})" for k, v in sorted(r["licenses"].items()))
        lines.append(f"| {r['dylib']} | {r['inputs']} | {lic} | {r['boundary']} |")
    return "\n".join(lines) + "\n"


def cmd_image(a, rules, pol):
    os.makedirs(os.path.join(a.out, "LICENSES"), exist_ok=True)
    notice, errors = [], []
    for dest_rel in a.dests:
        r = check_dest(a.root, dest_rel, rules, pol)
        errors += r["errors"]
        d = os.path.join(a.root, dest_rel)
        with open(os.path.join(d, "PROVENANCE.json"), encoding="utf-8") as f:
            prov = json.load(f)
        for lid in prov["import"]["license_text_missing"]:
            errors.append({"code": "LICENSE_TEXT_MISSING", "file": dest_rel,
                           "msg": f"no text for {lid}; add it to the spec's license_texts"})
        with open(os.path.join(d, "NOTICE"), encoding="utf-8") as f:
            notice.append(f.read())
        with open(os.path.join(d, "SPDX.json"), encoding="utf-8") as f:
            rep = json.load(f)
        texts = set(prov["records"][i]["notices"][-1] for i in range(len(prov["records"]))
                    if len(prov["records"][i]["notices"]) > 1)
        for e in rep["files"]:
            if e["path"] in texts:
                name = f"{prov['import']['name']}-{e['license']}-" + \
                    e["path"].replace("/", "_")
                shutil.copyfile(os.path.join(d, e["path"]),
                                os.path.join(a.out, "LICENSES", name))
    with open(os.path.join(a.out, "NOTICE"), "w", encoding="utf-8") as f:
        f.write("Third-party components in this Tirol image\n\n" + "\n----\n\n".join(notice))
    out = {"ok": not errors, "errors": errors, "out": a.out}
    if a.dylibs:
        rep = dylib_report(a.root, a.dylibs, rules, pol)
        out["ok"] = out["ok"] and rep["ok"]
        out["errors"] += rep["errors"]
        with open(os.path.join(a.out, "dylib-licenses.json"), "w", encoding="utf-8") as f:
            json.dump(rep, f, indent=1, sort_keys=True)
        with open(os.path.join(a.out, "dylib-licenses.md"), "w", encoding="utf-8") as f:
            f.write(dylib_markdown(rep))
    return out


# ---------------------------------------------------------------- main

def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--root", default=REPO)
    ap.add_argument("--rules", default=os.path.join(HERE, "rules.json"))
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("import"); p.add_argument("spec"); p.add_argument("--source")
    p.add_argument("--dest")
    p = sub.add_parser("scan"); p.add_argument("dir")
    p.add_argument("--spec", help="apply the spec's exclude and overrides")
    p = sub.add_parser("check"); p.add_argument("dest")
    p = sub.add_parser("image"); p.add_argument("dests", nargs="+")
    p.add_argument("--out", required=True); p.add_argument("--dylibs")
    p = sub.add_parser("dylibs"); p.add_argument("map")
    a = ap.parse_args(argv)
    rules, pol = load_rules(a.rules), a11.load_policy()
    if a.cmd == "import":
        res = cmd_import(a, rules, pol)
    elif a.cmd == "scan":
        spec = {}
        if a.spec:
            with open(a.spec, encoding="utf-8") as f:
                spec = json.load(f)
        s = scan_tree(a.dir, walk(a.dir), rules, pol, spec.get("overrides", []),
                      spec.get("exclude", []))
        res = {"ok": not s["errors"], "errors": s["errors"], "deny": s["deny"]}
    elif a.cmd == "check":
        res = check_dest(a.root, a.dest, rules, pol)
    elif a.cmd == "image":
        res = cmd_image(a, rules, pol)
    else:
        res = dylib_report(a.root, a.map, rules, pol)
    if a.json:
        print(json.dumps(res, indent=1, sort_keys=True))
    else:
        for e in res["errors"]:
            print(f"FAIL {e['code']} {e['file']}: {e['msg']}")
        if a.cmd == "dylibs":
            print(dylib_markdown(res), end="")
        extra = {k: res[k] for k in ("files", "licenses", "tree_sha256", "dest") if k in res}
        print(("PASS" if res["ok"] else f"FAIL ({len(res['errors'])} errors)"),
              json.dumps(extra, sort_keys=True) if extra else "")
    return 0 if res["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
