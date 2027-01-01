#!/usr/bin/env python3
"""Planted bugs: each must make `cargo test` fail. Proves the tests can fail."""
import pathlib, shutil, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
MUTANTS = [
    ("store not persisted", "src/sm.rs",
     "        let bytes = store::encode(db).map_err(|_| SmError::InternalFailure)?;",
     "        let bytes = store::encode(&db[..0]).map_err(|_| SmError::InternalFailure)?;"),
    ("login ignores approval", "src/sm.rs",
     "filter(|r| r.approved && pick(r))", "filter(|r| pick(r))"),
    ("unregister leaves job loaded", "src/sm.rs",
     "        if self.launchd.loaded(dom, &db[i].label) {", "        if false && self.launchd.loaded(dom, &db[i].label) {"),
    ("no trap for unknown symbols", "src/symbols.rs",
     "    IMPLEMENTED.contains(&symbol)", "    !symbol.is_empty()"),
    ("daemons approved at registration", "src/sm.rs",
     "approved: kind != Kind::Daemon,", "approved: true,"),
    ("path components not checked", "src/sm.rs",
     "!s.is_empty() && s.len() <= 255 && s != \".\" && s != \"..\" && !s.contains(['/', '\\0'])",
     "!s.is_empty()"),
    ("corrupt store lines skipped", "src/store.rs",
     "        out.push(record(line).ok_or(StoreError::Corrupt)?);",
     "        if let Some(r) = record(line) { out.push(r); }"),
    ("legacy disable of absent item fails", "src/sm.rs",
     "                Err(SmError::JobNotFound) => Ok(()),", "                Err(SmError::JobNotFound) => Err(SmError::JobNotFound),"),
    ("failed launchd load kept", "src/sm.rs",
     "                    db.pop();\n", ""),
    ("login replays other users", "src/sm.rs",
     "self.replay(|r| r.uid == uid && r.kind != Kind::Daemon)", "self.replay(|r| { let _ = uid; r.kind != Kind::Daemon })"),
    ("trap name not truncated", "src/symbols.rs", "    out.truncate(32);\n", ""),
]

def cargo(args, cwd, target):
    return subprocess.run(["cargo", *args, "-q", "--target-dir", target], cwd=cwd, capture_output=True)


def main():
    killed = 0
    with tempfile.TemporaryDirectory() as tmp:
        target = str(pathlib.Path(tmp) / "target")
        # The unmutated tree must build and pass, or every mutant would look killed.
        if cargo(["test"], ROOT, target).returncode != 0:
            print("BASELINE FAILED: cargo test fails without mutations")
            return 2
        for name, rel, old, new in MUTANTS:
            work = pathlib.Path(tmp) / "crate"
            shutil.rmtree(work, ignore_errors=True)
            shutil.copytree(ROOT, work, ignore=shutil.ignore_patterns("target", "evidence"))
            # Outside the repository cargo would not see the pinned toolchain.
            shutil.copy(ROOT.parent.parent / "rust-toolchain.toml", work)
            f = work / rel
            src = f.read_text()
            if src.count(old) != 1:
                print(f"STALE   {name}: pattern not found once in {rel}")
                return 2
            f.write_text(src.replace(old, new))
            # A mutant that does not compile proves nothing about the tests.
            if cargo(["test", "--no-run"], work, target).returncode != 0:
                print(f"NOBUILD {name}")
                return 2
            ok = cargo(["test"], work, target).returncode != 0
            killed += ok
            print(f"{'killed ' if ok else 'SURVIVED'} {name}")
    print(f"{killed}/{len(MUTANTS)} killed")
    return 0 if killed == len(MUTANTS) else 1

if __name__ == "__main__":
    sys.exit(main())
