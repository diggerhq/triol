#!/usr/bin/env python3
"""K08 mutation sweep: plant each bug, run the host tests, require a failure, restore.
Run from kernel/codesign (check.sh does with MUTATE=1)."""
import os, pathlib, subprocess, sys

M = [
    ("src/process.rs", "if stop != e || !cd.page_matches(page, slice) {", "if stop != e {", "page hash not checked"),
    ("src/process.rs", "Mode::Enforce => self.kill(KILL_INVALID_PAGE),", "Mode::Enforce => PageVerdict::Tolerated,", "enforce does not kill"),
    ("src/process.rs", "Mode::Warn => {\n                self.flags &= !CS_VALID;", "Mode::Warn => {\n                self.flags &= !0;", "warn keeps CS_VALID"),
    ("src/process.rs", "                if executable {\n                    return self.invalid(Event::UnsignedExecPage { offset: at });", "                if false {\n                    return self.invalid(Event::UnsignedExecPage { offset: at });", "exec past code limit allowed"),
    ("src/process.rs", "                if mode == Mode::Enforce {\n                    return Err(ExecDenied(e));", "                if false {\n                    return Err(ExecDenied(e));", "enforce runs unsigned"),
    ("src/process.rs", "    v == Some(Value::Bool(true))", "    v.is_some()", "get-task-allow from any value"),
    ("src/blob.rs", "self.cd.flags & crate::flags::CS_ADHOC != 0 || self.cms.is_none_or(|c| c.is_empty())", "self.cd.flags & crate::flags::CS_ADHOC != 0", "ldid-style ad-hoc not recognised"),
    ("src/process.rs", "                    p.flags |= CS_RUNTIME_IMPLIES;", "", "runtime does not imply HARD/ENFORCEMENT/FORCED_LV (Mac)"),
    ("src/process.rs", "if self.flags & CS_KILL != 0 && self.mode == Mode::Enforce {", "if self.flags & CS_KILL != 0 {", "warn mode killed by MARKINVALID"),
    ("src/flags.rs", "CS_VALID | CS_SIGNED | CS_KILL | CS_NO_UNTRUSTED_HELPERS;", "CS_VALID | CS_SIGNED;", "exec flags not Mac-observed"),
    ("src/blob.rs", "            sig.check_special_slots(cd)?;", "            let _ = cd;", "special slots unchecked"),
    ("src/blob.rs", "if alt.hash_type.rank() > best.hash_type.rank() {", "if false {", "weakest CodeDirectory used"),
    ("src/blob.rs", "out.copy_from_slice(&d.as_bytes()[..20]);", "out.copy_from_slice(&d.as_bytes()[d.as_bytes().len() - 20..]);", "cdhash wrong bytes"),
    ("src/blob.rs", "(start + ps).min(self.code_limit)", "start + ps", "last page not short"),
    ("src/blob.rs", "        if n_code_slots as u64 != expected_slots {", "        if false {", "slot count unchecked"),
    ("src/blob.rs", "            if seen[..i].contains(&slot) {", "            if false {", "duplicate slots accepted"),
    ("src/blob.rs", "if primary.code_limit > range.offset as u64 {", "if false {", "code over signature accepted"),
    ("src/csops.rs", "        _ if !is_self => err(EPERM),", "        _ if false => err(EPERM),", "mutators on other processes"),
    ("src/csops.rs", "        buf[4..8].copy_from_slice(&(blob.len() as u32).to_be_bytes());\n        return err(ERANGE);", "        return err(ERANGE);", "ERANGE without length"),
    ("src/csops.rs", "            if buf.len() < h.len() {\n                return err(EINVAL);", "            if buf.len() < h.len() {\n                return err(ERANGE);", "short CDHASH errno not Mac-observed"),
    ("src/csops.rs", " || t[7] as i32 != p.pidversion", "", "audit token pid version ignored"),
    ("src/csops.rs", "            if flags & (CS_VALID | CS_DEBUGGED) == 0 {\n                return err(EINVAL);", "            if false {\n                return err(EINVAL);", "blobs from invalid process"),
    ("src/csops.rs", "            if want & !CS_SET_STATUS_ALLOWED != 0 {", "            if false {", "SET_STATUS any flag"),
    ("src/entitlements.rs", "            [0xff] => Value::Bool(true),", "            [_] => Value::Bool(true),", "BER boolean accepted"),
    ("src/entitlements.rs", "        if t != DER_OUTER || !rest.is_empty() {", "        if !rest.is_empty() {", "bare SET accepted"),
    ("src/sha.rs", "0x428a2f98, 0x71374491,", "0x428a2f99, 0x71374491,", "SHA-256 constant"),
    ("src/sha.rs", "let n = if rest.len() < B - L { B } else { 2 * B };", "let n = if rest.len() <= B - L { B } else { 2 * B };", "padding boundary"),
]

env = {k: v for k, v in os.environ.items() if k != "K08_REAL_DIR"}
survivors = []
for path, old, new, name in M:
    p = pathlib.Path(path)
    src = p.read_text()
    assert src.count(old) == 1, f"{name}: anchor count {src.count(old)}"
    p.write_text(src.replace(old, new))
    try:
        r = subprocess.run(["cargo", "test", "--locked", "-q"], capture_output=True, env=env)
    finally:
        p.write_text(src)
    caught = r.returncode != 0
    print(("caught  " if caught else "SURVIVED") + " " + name)
    if not caught:
        survivors.append(name)
print(f"mutants: {len(M) - len(survivors)}/{len(M)} caught")
sys.exit(1 if survivors else 0)
