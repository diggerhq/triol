#!/usr/bin/env python3
"""Read an Xcode project.pbxproj (OpenStep plist) and list a target's sources.

Original code for Tirol I03. Standard library only.
  pbx.py targets PROJECT            list native targets: name, product type, source count
  pbx.py sources PROJECT TARGET     print the target's source files, repo-relative
"""
import os
import re
import sys

TOKEN = re.compile(r'\s*(?:(/\*.*?\*/)|(//[^\n]*)|("(?:[^"\\]|\\.)*")|([{}()=;,])|([^\s{}()=;,"]+))', re.S)


def tokens(text):
    pos = 0
    while pos < len(text):
        m = TOKEN.match(text, pos)
        if not m or m.end() == pos:
            if text[pos:].strip():
                raise ValueError("pbxproj: cannot read at offset %d" % pos)
            return
        pos = m.end()
        if m.group(1) or m.group(2):
            continue
        if m.group(3):
            yield ("s", bytes(m.group(3)[1:-1], "utf-8").decode("unicode_escape", "replace")) if "\\" in m.group(3) else ("s", m.group(3)[1:-1])
        elif m.group(4):
            yield ("p", m.group(4))
        else:
            yield ("s", m.group(5))


def parse(text):
    if text.startswith("// !$*UTF8*$!"):
        text = text.split("\n", 1)[1]
    it = tokens(text)

    def value(tok):
        kind, v = tok
        if kind == "s":
            return v
        if v == "{":
            d = {}
            while True:
                t = next(it)
                if t == ("p", "}"):
                    return d
                key = t[1]
                eq = next(it)
                if eq != ("p", "="):
                    raise ValueError("pbxproj: expected = after %r" % key)
                d[key] = value(next(it))
                if next(it) != ("p", ";"):
                    raise ValueError("pbxproj: expected ; after %r" % key)
        if v == "(":
            out = []
            while True:
                t = next(it)
                if t == ("p", ")"):
                    return out
                out.append(value(t))
                t = next(it)
                if t == ("p", ")"):
                    return out
                if t != ("p", ","):
                    raise ValueError("pbxproj: expected , in list")
        raise ValueError("pbxproj: unexpected %r" % (v,))

    return value(next(it))


class Project:
    def __init__(self, path):
        with open(path, encoding="utf-8", errors="replace") as f:
            self.plist = parse(f.read())
        self.objects = self.plist["objects"]
        self.root = os.path.dirname(os.path.dirname(os.path.abspath(path)))
        self.parent = {}
        for oid, o in self.objects.items():
            for child in o.get("children", []):
                self.parent[child] = oid
        main = self.objects[self.plist["rootObject"]]
        self.main_group = main.get("mainGroup")

    def path_of(self, ref):
        """Repo-relative path of a file reference, or None for SDK/built products."""
        parts = []
        oid = ref
        while oid is not None:
            o = self.objects[oid]
            tree = o.get("sourceTree", "<group>")
            if o.get("path") and oid != self.main_group:
                parts.append(o["path"])
            if tree == "SOURCE_ROOT":
                break
            if tree != "<group>":
                return None
            oid = self.parent.get(oid)
        return os.path.normpath(os.path.join(*reversed(parts))) if parts else None

    def targets(self):
        for oid, o in self.objects.items():
            if o.get("isa") == "PBXNativeTarget":
                yield oid, o

    def target(self, name):
        for oid, o in self.targets():
            if o.get("name") == name:
                return o
        raise KeyError("no target %r" % name)

    SRC_EXT = (".c", ".cc", ".cpp", ".cxx", ".m", ".mm", ".s", ".S")

    def synced_sources(self, tid, target):
        """Xcode 16 folder groups: every source under the folder belongs to the
        targets that list the folder, minus that target's membership exceptions;
        for a target that does not list it, the exceptions are the members."""
        out = []
        listed = set(target.get("fileSystemSynchronizedGroups", []))
        for gid, g in self.objects.items():
            if g.get("isa") != "PBXFileSystemSynchronizedRootGroup":
                continue
            exc = set()
            for eid in g.get("exceptions", []):
                e = self.objects.get(eid, {})
                if e.get("isa") == "PBXFileSystemSynchronizedBuildFileExceptionSet" and e.get("target") == tid:
                    exc.update(e.get("membershipExceptions", []))
            if gid not in listed and not exc:
                continue
            base = self.path_of(gid)
            if base is None:
                continue
            if gid in listed:
                for dp, dns, fns in os.walk(os.path.join(self.root, base)):
                    dns.sort()
                    for fn in sorted(fns):
                        rel = os.path.relpath(os.path.join(dp, fn), os.path.join(self.root, base))
                        if fn.endswith(self.SRC_EXT) and rel not in exc:
                            out.append(os.path.normpath(os.path.join(base, rel)))
            else:
                out += [os.path.normpath(os.path.join(base, r)) for r in sorted(exc) if r.endswith(self.SRC_EXT)]
        return out

    def sources(self, target, tid=None):
        if tid is None:
            tid = next(k for k, v in self.objects.items() if v is target)
        out = self.synced_sources(tid, target)
        for ph in target.get("buildPhases", []):
            p = self.objects[ph]
            if p.get("isa") != "PBXSourcesBuildPhase":
                continue
            for bf in p.get("files", []):
                ref = self.objects[bf].get("fileRef")
                if ref is None or ref not in self.objects:
                    continue
                rel = self.path_of(ref)
                if rel:
                    out.append(rel)
        return out


SAMPLE = """// !$*UTF8*$!
{ objects = {
  R = { isa = PBXProject; mainGroup = G; };
  G = { isa = PBXGroup; children = (S, F); sourceTree = "<group>"; };
  S = { isa = PBXGroup; children = (A, B); path = src; sourceTree = "<group>"; };
  A = { isa = PBXFileReference; path = a.c; sourceTree = "<group>"; };
  B = { isa = PBXFileReference; path = "b file.c"; sourceTree = "<group>"; };
  F = { isa = PBXFileSystemSynchronizedRootGroup; exceptions = (X, Y); path = sync; sourceTree = "<group>"; };
  X = { isa = PBXFileSystemSynchronizedBuildFileExceptionSet; membershipExceptions = (skip.c); target = T1; };
  Y = { isa = PBXFileSystemSynchronizedBuildFileExceptionSet; membershipExceptions = (skip.c); target = T2; };
  BA = { isa = PBXBuildFile; fileRef = A; };
  P1 = { isa = PBXSourcesBuildPhase; files = (BA); };
  T1 = { isa = PBXNativeTarget; name = one; buildPhases = (P1); fileSystemSynchronizedGroups = (F); };
  T2 = { isa = PBXNativeTarget; name = two; buildPhases = (); };
}; rootObject = R; }
"""


def selftest():
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        os.makedirs(os.path.join(tmp, "x.xcodeproj"))
        os.makedirs(os.path.join(tmp, "sync", "d"))
        for f in ("keep.c", "skip.c", "d/deep.m", "notes.txt"):
            open(os.path.join(tmp, "sync", f), "w").close()
        pj = os.path.join(tmp, "x.xcodeproj", "project.pbxproj")
        with open(pj, "w") as f:
            f.write(SAMPLE)
        pr = Project(pj)
        one, two = (sorted(pr.sources(pr.target(n))) for n in ("one", "two"))
        # one: listed folder minus its exception, plus its build phase; not b file.c (no build file)
        assert one == ["src/a.c", "sync/d/deep.m", "sync/keep.c"], one
        # two: does not list the folder, so its exceptions are its members
        assert two == ["sync/skip.c"], two
        # Negative: a broken list must be rejected, not silently read as empty.
        try:
            parse("{ a = (x y); }")
        except ValueError:
            pass
        else:
            raise AssertionError("malformed pbxproj accepted")
    print("pbx selftest: build phase, synced folder and exception membership resolved; malformed list rejected")
    return 0


def main(argv):
    if argv == ["selftest"]:
        return selftest()
    if len(argv) >= 2 and argv[0] == "targets":
        pr = Project(argv[1])
        for _, t in sorted(pr.targets(), key=lambda x: x[1].get("name", "")):
            print("%-40s %-45s %d" % (t.get("name"), t.get("productType", ""), len(pr.sources(t))))
        return 0
    if len(argv) == 3 and argv[0] == "sources":
        pr = Project(argv[1])
        for s in pr.sources(pr.target(argv[2])):
            print(s)
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
