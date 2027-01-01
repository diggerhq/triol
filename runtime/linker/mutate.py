#!/usr/bin/env python3
"""Plant one bug at a time in a scratch copy of src/lib.rs and require `cargo test` to fail.

Each mutant disables one loader check or step. A surviving mutant means a check has no
negative control. Run: python3 -I mutate.py   (exit 0 = every mutant killed)
"""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
MUTANTS = [
    ("signature bounds skipped", "metadata.signature = Some(u64::from(offset)..end);",
     "metadata.signature = Some(u64::from(offset)..end); continue;"),
    ("signature overlap accepted", "disjoint_signature(area, signature)?;", ""),
    ("duplicate metadata accepted", "*seen || size != 16", "size != 16"),
    ("oversized metadata accepted", "*seen || size != 16", "*seen || size < 16"),
    ("before linkedit accepted", "u64::from(offset) < segment.fileoff", "false"),
    ("virtual tail accepted", "segment.fileoff.checked_add(segment.filesize)", "segment.fileoff.checked_add(segment.vmsize)"),
    ("duplicate UUID accepted", "seen_uuid || size != 24", "size != 24"),
    ("wrong UUID size accepted", "seen_uuid || size != 24", "seen_uuid"),
    ("ignored sequence unchecked", ".filter(|_| img.ignored == im.ignored)", ""),
    ("actual ignored IDs unchecked", "img.ignored.iter().chain(&im.ignored)", "im.ignored.iter()"),
    ("unsupported mechanism omitted", "img.unsupported.first()", "img.unsupported.first().filter(|_| false)"),
    ("unmeasured command accepted",
     "!MEASURED_IGNORED.contains(&cmd)", "false"),
    ("plan not compared with bytes", "if !same || (ii == 0)", "if false && (ii == 0)"),
    ("segment alignment unchecked", "if s.va % page != 0 || (!partial_ok && s.vmsize % page != 0) {", "if false {"),
    ("overlap unchecked", "if va < ova.saturating_add(olen) && ova < va.saturating_add(len) {", "if false {"),
    ("write into non-writable segment", "m.perm & 2 != 0 && addr >= m.va", "addr >= m.va"),
    ("write past segment end", ".is_some_and(|e| e <= m.va + m.len)", ".is_some_and(|_| true)"),
    ("misaligned location", "if f.addr % PTR != 0 {", "if false {"),
    ("unknown image index", "let Some(li) = imgs.get(f.image) else", "let Some(li) = imgs.get(f.image).or(imgs.first()) else"),
    ("rebase value unchecked", "if !points_into(li, *value) {", "if false {"),
    ("bind value unchecked", "if !points_into(src, *value) {", "if false {"),
    ("unresolved strong bind accepted", "if !weak_import || *value != 0 {", "if false {"),
    ("duplicate location accepted", "seen.windows(2).any(|w| w[0] == w[1])", "false"),
    ("initializer outside code accepted", "if !ok || plan.init_order[..ii].contains(pi) {", "if false {"),
    ("segment bytes not copied", "&bytes[off..off + n]", "&bytes[off..off]"),
    ("fixup value not written", "&value.to_le_bytes()", "&0u64.to_le_bytes()"),
    ("initializers rerun", "if self.init != InitState::Pending {", "if false {"),
    ("fault leaves init pending", "self.init = InitState::Started;", "self.init = InitState::Pending;"),
    ("call before init", "if self.init != InitState::Done {\n            return Err(LoadError::NotInitialized);",
     "if false {\n            return Err(LoadError::NotInitialized);"),
    ("init order reversed", "for &(image, pc) in &self.init_order {", "for &(image, pc) in self.init_order.iter().rev() {"),
]


def main():
    src = open(os.path.join(HERE, "src/lib.rs")).read()
    repo = os.path.dirname(os.path.dirname(HERE))
    target = os.path.join(HERE, "target", "mutants-target")
    survivors = []
    with tempfile.TemporaryDirectory() as tmp:
        # Mirror the paths the manifest and tests use: runtime/linker, runtime/plan, kernel/memory.
        os.makedirs(os.path.join(tmp, "runtime"))
        os.makedirs(os.path.join(tmp, "kernel"))
        os.symlink(os.path.join(repo, "runtime/plan"), os.path.join(tmp, "runtime/plan"))
        os.symlink(os.path.join(repo, "kernel/memory"), os.path.join(tmp, "kernel/memory"))
        os.symlink(os.path.join(repo, "kernel/codesign"), os.path.join(tmp, "kernel/codesign"))
        os.symlink(os.path.join(repo, "runtime/libsystem"), os.path.join(tmp, "runtime/libsystem"))
        work = os.path.join(tmp, "runtime/linker")
        shutil.copytree(HERE, work, ignore=shutil.ignore_patterns("target"))
        env = dict(os.environ, CARGO_TARGET_DIR=target)
        subprocess.run(["cargo", "test", "--offline", "--locked", "-q"], cwd=work, env=env, check=True)
        # A build failure must never be credited as a test kill.
        def classify():
            result = subprocess.run(["cargo", "test", "--offline", "--locked", "-q"], cwd=work, env=env,
                                    capture_output=True)
            if result.returncode == 0:
                return "SURVIVED"
            if b"test result: FAILED" in result.stdout and b"could not compile" not in result.stderr:
                return "killed"
            return "invalid"

        with open(os.path.join(work, "src/lib.rs"), "w") as f:
            f.write(src + '\ncompile_error!("deliberate build control");\n')
        if classify() != "invalid":
            print("ERROR build failure credited as a result")
            return 2
        print("PASS build failure excluded")
        for name, old, new in MUTANTS:
            if src.count(old) != 1:
                print(f"ERROR mutant '{name}': pattern found {src.count(old)} times")
                return 2
            with open(os.path.join(work, "src/lib.rs"), "w") as f:
                f.write(src.replace(old, new))
            status = classify()
            if status == "invalid":
                print(f"ERROR mutant {name}: no failing test result")
                return 2
            print(f"{status:8} {name}")
            if status == "SURVIVED":
                survivors.append(name)
    print(f"{len(MUTANTS) - len(survivors)}/{len(MUTANTS)} mutants killed")
    return 1 if survivors else 0


if __name__ == "__main__":
    sys.exit(main())
