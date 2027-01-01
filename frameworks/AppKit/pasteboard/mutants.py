#!/usr/bin/env python3
"""Planted bugs. Each must make `cargo test` fail; a surviving mutant is a gap
in the tests. Runs on a scratch copy; never edits src/ in place."""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent

MUTANTS = [
    ("src/pasteboard.rs", "Err(PB_NO_TYPE) => Ok(None),", "Err(PB_NO_TYPE) => Ok(Some(Vec::new())),", "unprovided type reads empty, not nil"),
    ("src/pasteboard.rs", "self.data_for_item(0, ty)", "self.data_for_item(1, ty)", "dataForType reads the wrong item"),
    ("src/pasteboard.rs", "        format!(\"/{index}/{ty}\")", "        format!(\"/{index}{ty}\")", "item encoding loses its separator"),
    ("src/pasteboard.rs", "if o.change == p.change && p.board", "if p.board", "promise answered for a stale change"),
    ("src/pasteboard.rs", "PB_STALE => Err(Error::Stale),", "PB_STALE => Ok(()),", "stale write reported as success"),
    ("src/pasteboard.rs", "if let Some(l) = uti::legacy_name(t) {", "if let Some(l) = uti::legacy_name(t).filter(|_| false) {", "legacy names not listed"),
    ("src/pasteboard.rs", "if opts.file_urls_only && !url.starts_with(\"file://\")", "if false", "file-URL-only option ignored"),
    ("src/pasteboard.rs", "                        .any(|c| uti::conforms_to(kind, c))", "                        .any(|_| true)", "content type filter ignored"),
    ("src/pasteboard.rs", "return Err(unsupported(&mut self.host, \"pb_current_host_only\"));", "return self.clear_contents();", "unsupported option silently succeeds"),
    ("src/uti.rs", "parents(ty).iter().any(|p| conforms_to(p, to))", "parents(ty).iter().any(|p| *p == to)", "conformance not transitive"),
    ("src/uti.rs", "(PNG, &[IMAGE]),", "(PNG, &[DATA]),", "PNG not an image"),
    ("src/drag.rs", "    } else if opt {\n        mask & COPY", "    } else if opt {\n        mask", "Option does not narrow to copy"),
    ("src/drag.rs", "answer.count_ones() == 1 && answer & mask == answer", "answer & mask != 0", "answer outside mask accepted"),
    ("src/drag.rs", "            if op == NONE {\n                ep.call(pid, &Msg::Exited(i).encode());\n            } else if", "            if false {\n            } else if", "refused drop still performed"),
    ("src/drag.rs", "if let Some((1, 1)) = ep", "if let Some((1, _)) = ep", "failed perform reported as success"),
    ("src/drag.rs", "let ctx = if pid == s.source_pid {", "let ctx = if pid != s.source_pid {", "dragging context inverted"),
    ("src/drag.rs", "if let Some((pid, w)) = s.target.filter(|t| Some(*t) != now) {", "if let Some((pid, w)) = s.target.filter(|_| false) {", "no exit when leaving a window"),
    ("src/drag.rs", "        if !r.0.is_empty() {\n            return Err(0xff);\n        }", "", "trailing bytes accepted"),
    ("src/promise.rs", "if parent != dest_dir.trim_end_matches('/') || leaf.is_empty() {", "if leaf.is_empty() {", "promised file outside destination accepted"),
    ("src/promise.rs", "if s == PB_UNSUPPORTED {\n        return Err(unsupported(pb.host(), \"pb_paste_location\"));\n    }", "", "missing paste location not trapped"),
    ("src/plist.rs", "'&' => out.push_str(\"&amp;\"),", "", "plist does not escape &"),
]


def main():
    target = os.environ.get("CARGO_TARGET_DIR", str(HERE / "target" / "mutants"))
    survived = 0
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp) / "crate"
        shutil.copytree(HERE, work, ignore=shutil.ignore_patterns("target", "evidence"))
        for i, (f, old, new, what) in enumerate(MUTANTS, 1):
            p = work / f
            orig = p.read_text()
            if orig.count(old) != 1:
                print(f"mutant {i}: pattern not found once in {f}: {what}")
                return 2
            p.write_text(orig.replace(old, new))
            r = subprocess.run(
                ["cargo", "test", "--offline", "-q"],
                cwd=work,
                env={**os.environ, "CARGO_TARGET_DIR": target},
                capture_output=True,
            )
            p.write_text(orig)
            ok = r.returncode != 0
            survived += not ok
            print(f"mutant {i:2}: {'killed' if ok else 'SURVIVED'}  {what}")
    print(f"mutants: {len(MUTANTS) - survived}/{len(MUTANTS)} killed")
    return 1 if survived else 0


if __name__ == "__main__":
    sys.exit(main())
