#!/usr/bin/env python3
"""Z01 host side: the TSM1 manifest, deterministic system image and app bundle staging.

  sysimg.py tree <inputs.json> <out-dir>          lay the pinned inputs out as a staging tree
  sysimg.py manifest <kind> <tree-dir> [--exec P]  print the TSM1 manifest of a tree
  sysimg.py verify <image.img> [--root HEX]        host-side check of an image (independent of the guest)

An image is an F09 TWV1 base volume with three entries:
  kernel    the boot ELF (built with the manifest root compiled in; not covered by the manifest)
  manifest  TSM1 text: every file and symlink of the system tree with size, mode and SHA-256
  tree      the file bytes concatenated in manifest order, no padding

An app bundle travels as a TWV1 input volume with `manifest` (kind bundle) and `tree`.

Reproducibility: the tree carries no time, owner, inode, host path or random field. Paths
are sorted by bytes, modes are normalised to 644/755, symlinks are recorded as text.
"""
import hashlib
import json
import os
import re
import stat
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, os.path.join(REPO, "drivers", "virtio", "tools"))
import twv  # noqa: E402  (F09 TWV1 writer)

PATH_RE = re.compile(rb"^[A-Za-z0-9._+-]+(/[A-Za-z0-9._+-]+)*$")
PATH_MAX = 200
MAX_FILES = 512
MANIFEST_MAX = 64 * 1024
ROLES = ("usr-lib", "framework", "service", "shell")
ROLE_PREFIX = {
    "usr-lib": ("usr/lib/",),
    "framework": ("System/Library/Frameworks/",),
    "service": ("System/Library/LaunchDaemons/", "sbin/launchd"),
    "shell": ("bin/sh", "bin/zsh"),
}


class Bad(Exception):
    pass


def sha256(b):
    return hashlib.sha256(b).hexdigest()


def check_path(p):
    if not isinstance(p, bytes):
        p = p.encode()
    if len(p) > PATH_MAX or not PATH_RE.match(p):
        raise Bad(f"bad path {p!r}")
    if any(part in (b".", b"..") for part in p.split(b"/")):
        raise Bad(f"dot component in {p!r}")
    return p


def walk(root):
    """Return sorted [(relpath bytes, kind, payload)] of a tree; kind 'file' or 'link'."""
    out = []
    for dirpath, dirs, files in os.walk(root, followlinks=False):
        dirs.sort()
        for name in sorted(dirs + files):
            full = os.path.join(dirpath, name)
            rel = os.path.relpath(full, root).replace(os.sep, "/").encode()
            st = os.lstat(full)
            if stat.S_ISLNK(st.st_mode):
                out.append((check_path(rel), "link", os.readlink(full).encode()))
            elif stat.S_ISREG(st.st_mode):
                with open(full, "rb") as f:
                    data = f.read()
                mode = 0o755 if st.st_mode & 0o111 else 0o644
                out.append((check_path(rel), "file", (mode, data)))
            elif not stat.S_ISDIR(st.st_mode):
                raise Bad(f"unsupported file type {rel!r}")
    out.sort(key=lambda t: t[0])
    return out


def link_ok(path, target):
    """A symlink target (checked by check_target) must resolve inside the tree."""
    parts = path.split(b"/")[:-1]
    for c in target.split(b"/"):
        if c == b"..":
            if not parts:
                raise Bad(f"link escapes tree: {path!r} -> {target!r}")
            parts.pop()
        elif c != b".":
            parts.append(c)


def check_target(t):
    if t.startswith(b"/") or len(t) > PATH_MAX or not re.match(rb"^[A-Za-z0-9._+/-]+$", t):
        raise Bad(f"bad link target {t!r}")


def build_manifest(kind, version, entries, exec_path=None):
    """entries from walk(). Returns (manifest bytes, tree bytes)."""
    if kind not in ("system", "bundle"):
        raise Bad("kind")
    if len(entries) > MAX_FILES:
        raise Bad("too many entries")
    lines = [b"TSM1 v=0", b"kind " + kind.encode(), b"version " + version.encode()]
    if kind == "bundle":
        if exec_path is None:
            raise Bad("bundle needs exec")
        lines.append(b"exec " + check_path(exec_path))
    tree = bytearray()
    nfiles = 0
    prev = None
    for path, k, payload in entries:
        if prev is not None and path <= prev:
            raise Bad("paths not strictly ascending")
        prev = path
        if k == "file":
            mode, data = payload
            lines.append(b"file %s %d %03o %s" % (sha256(data).encode(), len(data), mode, path))
            tree += data
            nfiles += 1
        else:
            check_target(payload)
            link_ok(path, payload)
            lines.append(b"link %s %s" % (path, payload))
    if kind == "bundle" and not any(p == exec_path.encode() and k == "file" for p, k, _ in entries):
        raise Bad("exec not in bundle")
    lines.append(b"end %d %d %d" % (nfiles, len(entries) - nfiles, len(tree)))
    m = b"\n".join(lines) + b"\n"
    if len(m) > MANIFEST_MAX:
        raise Bad("manifest too large")
    return m, bytes(tree)


def parse_manifest(m):
    """Independent re-parse used by `verify` and the tests. Returns dict."""
    lines = m.split(b"\n")
    if lines[-1] != b"" or lines[0] != b"TSM1 v=0":
        raise Bad("header")
    lines = lines[:-1]
    out = {"files": [], "links": [], "exec": None}
    i = 1
    for key in (b"kind ", b"version "):
        if not lines[i].startswith(key):
            raise Bad(f"missing {key!r}")
        out[key.strip().decode()] = lines[i][len(key):].decode()
        i += 1
    if out["kind"] == "bundle":
        if not lines[i].startswith(b"exec "):
            raise Bad("missing exec")
        out["exec"] = check_path(lines[i][5:])
        i += 1
    prev = None
    for ln in lines[i:-1]:
        f = ln.split(b" ")
        if f[0] == b"file" and len(f) == 5:
            p = check_path(f[4])
            out["files"].append((p, f[1].decode(), int(f[2]), int(f[3], 8)))
        elif f[0] == b"link" and len(f) == 3:
            p = check_path(f[1])
            check_target(f[2])
            out["links"].append((p, f[2]))
        else:
            raise Bad(f"bad line {ln!r}")
        if prev is not None and p <= prev:
            raise Bad("order")
        prev = p
    end = lines[-1].split(b" ")
    total = sum(s for _, _, s, _ in out["files"])
    if end[0] != b"end" or [int(x) for x in end[1:]] != [len(out["files"]), len(out["links"]), total]:
        raise Bad("end line")
    out["bytes"] = total
    return out


def check_tree(parsed, tree):
    off = 0
    for p, h, size, _ in parsed["files"]:
        if sha256(tree[off:off + size]) != h:
            raise Bad(f"file {p.decode()}")
        off += size
    if off != len(tree):
        raise Bad("tree length")


def layout(inputs_path, out_dir):
    """Copy the pinned inputs into a fresh staging tree, checking each pin."""
    with open(inputs_path) as f:
        spec = json.load(f)
    if spec.get("v") != 0:
        raise Bad("inputs v")
    base = os.path.dirname(os.path.abspath(inputs_path))
    seen = set()
    provenance = {}
    for item in spec["files"]:
        dst = check_path(item["path"]).decode()
        if dst.startswith("usr/share/tirol/"):
            raise Bad(f"{dst}: usr/share/tirol is generated by the builder")
        if item.get("link"):
            check_target(item["link"].encode())
            link_ok(dst.encode(), item["link"].encode())
            os.makedirs(os.path.dirname(os.path.join(out_dir, dst)), exist_ok=True)
            os.symlink(item["link"], os.path.join(out_dir, dst))
            continue
        with open(os.path.join(base, item["src"]), "rb") as f:
            data = f.read()
        if sha256(data) != item["sha256"]:
            raise Bad(f"pin mismatch {item['src']}")
        if item["role"] not in ROLES or not dst.startswith(ROLE_PREFIX[item["role"]]):
            raise Bad(f"role {item['role']} does not match {dst}")
        seen.add(item["role"])
        if not item.get("provenance"):
            raise Bad(f"{dst}: no provenance (I01 requires PROVENANCE.json for every input)")
        with open(os.path.join(base, item["provenance"]), "rb") as f:
            prov_bytes = f.read()
        prov = json.loads(prov_bytes)
        for key in ("v", "name", "origin", "license", "notices"):
            if key not in prov:
                raise Bad(f"{item['provenance']}: missing {key}")
        if not re.match(r"^[a-z0-9][a-z0-9._-]{0,63}$", prov["name"]):
            raise Bad(f"{item['provenance']}: bad name")
        if provenance.setdefault(prov["name"], prov_bytes) != prov_bytes:
            raise Bad(f"two different PROVENANCE.json files named {prov['name']}")
        full = os.path.join(out_dir, dst)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "wb") as f:
            f.write(data)
        os.chmod(full, 0o755 if item.get("exec") else 0o644)
    missing = [r for r in ROLES if r not in seen]
    if missing:
        raise Bad(f"image lacks {missing}")
    # Provenance and notices travel inside the image (I01).
    pdir = os.path.join(out_dir, "usr", "share", "tirol", "provenance")
    os.makedirs(pdir)
    notice = [b"Tirol system image notices\n"]
    for name in sorted(provenance):
        with open(os.path.join(pdir, name + ".json"), "wb") as f:
            f.write(provenance[name])
        prov = json.loads(provenance[name])
        notice.append(f"\n== {name} ({prov['license']})\n{prov['origin']}\n".encode())
        notice += [n.encode() + b"\n" for n in prov["notices"]]
    with open(os.path.join(out_dir, "usr", "share", "tirol", "NOTICE"), "wb") as f:
        f.write(b"".join(notice))


def image(kernel, manifest, tree):
    return twv.build("base", {b"kernel": kernel, b"manifest": manifest, b"tree": tree})


def entries(img):
    """Check the TWV1 volume with F09's host reader; return {name: bytes}."""
    try:
        return twv.read_volume(img)
    except twv.Bad as e:
        raise Bad(f"volume {e}")


def verify_image(img, root=None):
    e = entries(img)
    if set(e) != {b"kernel", b"manifest", b"tree"}:
        raise Bad("entries")
    if root is not None and sha256(e[b"manifest"]) != root:
        raise Bad("manifest root")
    parsed = parse_manifest(e[b"manifest"])
    check_tree(parsed, e[b"tree"])
    return parsed, sha256(e[b"manifest"])


def tamper(img, path, mutate, update_manifest=False):
    """Test helper: rewrite one file of an image's tree with `mutate(bytes) -> bytes` and
    re-seal the TWV1 volume (valid header and payload digests), keeping the kernel. With
    `update_manifest`, the manifest is regenerated to match, as a consistent attacker would."""
    e = entries(img)
    parsed = parse_manifest(e[b"manifest"])
    off, found, parts = 0, False, []
    for p, _, size, _ in parsed["files"]:
        data = e[b"tree"][off:off + size]
        if p == path.encode():
            data, found = mutate(data), True
        parts.append((p, data))
        off += size
    if not found:
        raise Bad(f"no file {path}")
    tree = b"".join(d for _, d in parts)
    manifest = e[b"manifest"]
    if update_manifest:
        new = {p: d for p, d in parts}
        lines = []
        for ln in manifest.split(b"\n"):
            f = ln.split(b" ")
            if f[0] == b"file" and f[4] in new:
                d = new[f[4]]
                ln = b"file %s %d %s %s" % (sha256(d).encode(), len(d), f[3], f[4])
            elif f[0] == b"end":
                ln = b"end %s %s %d" % (f[1], f[2], len(tree))
            lines.append(ln)
        manifest = b"\n".join(lines)
        parse_manifest(manifest)
    return image(e[b"kernel"], manifest, tree)


def main(argv):
    if len(argv) >= 4 and argv[1] == "tree":
        layout(argv[2], argv[3])
    elif len(argv) >= 4 and argv[1] == "manifest":
        ex = argv[argv.index("--exec") + 1] if "--exec" in argv else None
        m, _ = build_manifest(argv[2], "0", walk(argv[3]), ex)
        sys.stdout.buffer.write(m)
    elif len(argv) >= 3 and argv[1] == "verify":
        root = argv[argv.index("--root") + 1] if "--root" in argv else None
        with open(argv[2], "rb") as f:
            parsed, r = verify_image(f.read(), root)
        print(f"OK root={r} files={len(parsed['files'])} links={len(parsed['links'])} bytes={parsed['bytes']}")
    else:
        print(__doc__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv))
    except Bad as e:
        print(f"FAIL {e}", file=sys.stderr)
        sys.exit(1)
