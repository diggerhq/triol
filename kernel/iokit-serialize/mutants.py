#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a scratch copy and require a test to fail.
Usage: python3 kernel/iokit-serialize/mutants.py   (exits 1 if any mutant survives)"""
import os, shutil, subprocess, sys, tempfile
src = os.path.dirname(os.path.abspath(__file__))
work = tempfile.mkdtemp(prefix="k07-1-mutants-")
muts = [
 ("nonzero padding accepted", "src/binary.rs", "    if all[len..].iter().any(|&x| x != 0) {", "    if false {"),
 ("depth limit off by one", "src/builder.rs", "        if self.depth >= self.lim.max_depth.min(MAX_DEPTH_CAP) {", "        if self.depth > self.lim.max_depth.min(MAX_DEPTH_CAP) {"),
 ("root without END accepted", "src/binary.rs", "            if b.depth() == 0 {\n                return Err(Error::BadArgument {", "            if false {\n                return Err(Error::BadArgument {"),
 ("declared count not checked", "src/builder.rs", "        if top.declared != NONE && n.count != top.declared {", "        if false {"),
 ("reference index off by one", "src/binary.rs", "            put_key(w, OBJECT, t.obj as usize, end)", "            put_key(w, OBJECT, t.obj as usize + 1, end)"),
 ("ampersand not escaped", "src/xml.rs", "            b'&' => w.put(b\"&amp;\")?,", ""),
 ("base64 padding dropped", "src/base64.rs", "                b'='\n", "                b'A'\n"),
 ("partial tree kept on error", "src/binary.rs", "    if r.is_err() {\n        doc.clear();", "    if false {\n        doc.clear();"),
 ("booleans not interned", "src/builder.rs", "        if self.intern && self.bools[b as usize] != NONE {", "        if false {"),
 ("number width not checked", "src/builder.rs", "        if bits < 64 && v >> bits != 0 {", "        if false {"),
 ("reference to unfinished collection", "src/builder.rs", "            Some(_) => return Err(bad(\"reference to an unfinished collection\")),", "            Some(_) => {}"),
 ("trailing bytes accepted", "src/binary.rs", "    if pos != input.len() {", "    if false {"),
 ("duplicate key accepted", "src/builder.rs", "                if self.text(c) == self.text(k) {", "                if false {"),
 ("XML trailing content accepted", "src/xml.rs", "        if done {\n", "        if false {\n"),
 ("XML tag numbering counts keys", "src/builder.rs", "        let taggable = n.flags & F_KEY == 0 && !matches!(n.kind, Kind::Boolean | Kind::Ref);", "        let taggable = !matches!(n.kind, Kind::Boolean | Kind::Ref);"),
]
missed = 0
for name, f, a, b in muts:
    d = os.path.join(work, "crate")
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(src, d, ignore=shutil.ignore_patterns("target", "build"))
    p = os.path.join(d, f); s = open(p).read()
    assert s.count(a) >= 1, name
    open(p, "w").write(s.replace(a, b, 1))
    r = subprocess.run(["cargo", "test", "--locked", "--no-fail-fast"], cwd=d, capture_output=True, text=True,
                       env={**os.environ, "CARGO_TARGET_DIR": os.path.join(work, "target")})
    failed = [l.split()[1] for l in r.stdout.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
    print(f"{'CAUGHT' if r.returncode else 'MISSED'} | {name} | {', '.join(failed) or r.stderr[-300:]}")
    missed += r.returncode == 0
shutil.rmtree(work, ignore_errors=True)
sys.exit(1 if missed else 0)
