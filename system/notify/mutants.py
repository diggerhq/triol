#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a temporary copy of the crate and
require the tests to fail.

Run: python3 -I system/notify/mutants.py   (exit 1 if any mutant survives)
"""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

N, D, P = "src/notifyd.rs", "src/distnoted.rs", "src/pboard.rs"
MUTANTS = [
    ("post delivers to every name", N, "            if c.nid == nid {\n                c.changed = true;", "            if true {\n                c.changed = true;"),
    ("unregistered name reported OK", N, "None => (NAME_ID_NONE, NOTIFY_STATUS_NO_NID),", "None => (NAME_ID_NONE, NOTIFY_STATUS_OK),"),
    ("suspend ignored", N, "                    if c.suspend > 0 {", "                    if false {"),
    ("suspend not counted", N, "c.suspend = c.suspend.saturating_add(1);", "c.suspend = 1;"),
    ("tokens shared across processes", N, ".position(|c| c.pid == pid && c.token == token)", ".position(|c| c.token == token)"),
    ("first check reports no change", N, "                changed: true,", "                changed: false,"),
    ("dead registration kept", N, "        if kr == SEND_INVALID_DEST || is_dead(h, port) {\n            self.remove(h, i);", "        if false {\n            self.remove(h, i);"),
    ("cancel leaks the port right", N, "        if let Kind::Port(p) = c.kind {\n            h.deallocate(p);\n        }", "        if let Kind::Port(_p) = c.kind {\n        }"),
    ("unsupported routine not reported", N, "        h.unsupported(what);\n", ""),
    ("name outlives its last token", N, "                self.names.remove(n);", "                let _ = n;"),
    ("object filter ignored", D, "\n                    && (o.object.is_empty() || o.object == note.object)", ""),
    ("suspension ignored", D, "if !suspended || now || behavior == DN_DELIVER_IMMEDIATELY {", "if true {"),
    ("deliver-immediately post held", D, "if !suspended || now || behavior", "if !suspended || behavior"),
    ("coalesce holds every post", D, "                DN_COALESCE => {", "                9 => {"),
    ("held notes lost on resume", D, "                        self.flush(h, pid);\n", ""),
    ("eager first chunk not kept", P, "                    data: data.to_vec(),", "                    data: Vec::new(),"),
    ("non-owner may write", P, "        if b.owner != pid {", "        if false {"),
    ("stale change count accepted", P, "        if b.change != change {", "        if false {"),
    ("clear keeps old types", P, "        b.items.clear();", ""),
    ("waiting read never reaped", P, "            if alive {\n                i += 1;", "            if true {\n                i += 1;"),
    ("promise without provider accepted", P, "if promise && (!data.is_empty() || b.provider.is_none()) {", "if promise && !data.is_empty() {"),
    ("old promise port leaked", P, "        if let Some(p) = old {\n            h.deallocate(p);\n        }", "        let _ = old;"),
    ("size limit ignored", P, "                if it.data.len() + data.len() > ITEM_MAX {\n                    return PB_TOO_BIG;\n                }\n                it.data.extend_from_slice(data);\n            }", "                it.data.extend_from_slice(data);\n            }"),
]


def main():
    tmp = tempfile.mkdtemp(prefix="tirol-y03-mutants-")
    target = os.path.join(tmp, "target")
    try:
        for dep in ("kernel/memory", "kernel/mach", "runtime/mig"):
            shutil.copytree(os.path.join(ROOT, dep), os.path.join(tmp, dep),
                            ignore=shutil.ignore_patterns("target", "evidence"))
        crate = os.path.join(tmp, "system", "notify")
        shutil.copytree(HERE, crate, ignore=shutil.ignore_patterns("target", "evidence"))
        env = dict(os.environ, CARGO_TARGET_DIR=target)
        test = ["cargo", "test", "--quiet", "--locked"]
        base = subprocess.run(test, cwd=crate, env=env, capture_output=True)
        if base.returncode != 0:
            sys.exit("unmutated tests fail:\n" + base.stderr.decode()[-2000:])
        survivors = []
        for name, path, old, new in MUTANTS:
            p = os.path.join(crate, path)
            src = open(p).read()
            if src.count(old) != 1:
                sys.exit(f"mutant '{name}': pattern found {src.count(old)} times in {path}")
            open(p, "w").write(src.replace(old, new))
            try:
                r = subprocess.run(test, cwd=crate, env=env, capture_output=True, timeout=300)
                failed = r.returncode != 0
            except subprocess.TimeoutExpired:
                failed = True
            open(p, "w").write(src)
            print(f"{'killed' if failed else 'SURVIVED':8} {name}", flush=True)
            if not failed:
                survivors.append(name)
        print(f"{len(MUTANTS) - len(survivors)}/{len(MUTANTS)} mutants killed")
        sys.exit(1 if survivors else 0)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
