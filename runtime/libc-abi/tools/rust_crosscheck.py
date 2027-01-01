#!/usr/bin/env python3
"""Independent cross-check of vectors/layout.json against rust-lang/libc.

  rust_crosscheck.py LIBC_SRC_DIR OUT_DIR [--mutate KEY=VALUE]

Generates a no_std crate of compile-time assertions (offset_of!/size_of!) from
the oracle, builds rust-lang/libc (inspected as data, never vendored here) and
the assertions for aarch64-apple-darwin with rustc. It compiles only if that
independent implementation agrees with every checkable oracle fact. --mutate
changes one expectation to show a wrong fact fails. Needs rustc 1.90 with the
aarch64-apple-darwin std component. Not part of check.sh (needs the crate).
Original (Apache-2.0)."""
import argparse, json, pathlib, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent.parent
# Rust libc spells the stat timespec members as time_t + nsec pairs.
RENAME = {("stat", "st_atimespec"): "st_atime", ("stat", "st_mtimespec"): "st_mtime",
          ("stat", "st_ctimespec"): "st_ctime", ("stat", "st_birthtimespec"): "st_birthtime"}
RTYPE = {"stat": "libc::stat", "timespec": "libc::timespec", "dirent": "libc::dirent",
         "tm": "libc::tm", "fd_set": "libc::fd_set", "locale_t": "libc::locale_t"}
OPAQUE_FIELDS = {"fd_set"}  # fds_bits is private in Rust libc
# DT_WHT is not defined by Rust libc 0.2.169; __sFILE/__sbuf are opaque there.
CONSTS = ["DT_UNKNOWN", "DT_FIFO", "DT_CHR", "DT_DIR", "DT_BLK", "DT_REG", "DT_LNK", "DT_SOCK",
          "FD_SETSIZE", "LC_ALL", "LC_COLLATE", "LC_CTYPE", "LC_MONETARY", "LC_NUMERIC",
          "LC_TIME", "LC_MESSAGES", "LC_COLLATE_MASK", "LC_CTYPE_MASK", "LC_MESSAGES_MASK",
          "LC_MONETARY_MASK", "LC_NUMERIC_MASK", "LC_TIME_MASK", "LC_ALL_MASK"]


def facts(oracle):
    for name, rt in RTYPE.items():
        t = oracle["types"][name]
        yield f"{name}.size", f"core::mem::size_of::<{rt}>()", t["size"]
        yield f"{name}.align", f"core::mem::align_of::<{rt}>()", t["align"]
        if name in OPAQUE_FIELDS:
            continue
        for f in t["fields"]:
            rf = RENAME.get((name, f["name"]), f["name"])
            yield f"{name}.{f['name']}.offset", f"core::mem::offset_of!({rt}, {rf})", f["offset"]
            if (name, f["name"]) in RENAME:
                continue  # Rust splits the timespec into two fields
            yield (f"{name}.{f['name']}.size",
                   f"{{ let u = core::mem::MaybeUninit::<{rt}>::uninit(); "
                   f"core::mem::size_of_val(unsafe {{ &(*u.as_ptr()).{rf} }}) }}", f["size"])
    for c in CONSTS:
        yield f"const.{c}", f"libc::{c} as u64", oracle["consts"][c]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("libc_src")
    ap.add_argument("out")
    ap.add_argument("--mutate", action="append", default=[])
    a = ap.parse_args()
    oracle = json.loads((HERE / "vectors" / "layout.json").read_text())
    mut = dict(m.split("=", 1) for m in a.mutate)
    out = pathlib.Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    lines = ["#![no_std]", "#![allow(unused_unsafe)]", "extern crate libc;"]
    n = 0
    for key, expr, want in facts(oracle):
        want = int(mut.get(key, want))
        lines.append(f"const _: () = assert!(({expr}) as u64 == {want}, {json.dumps(key)});")
        n += 1
    (out / "xcheck.rs").write_text("\n".join(lines) + "\n")
    tgt = "--target=aarch64-apple-darwin"
    subprocess.run(["rustc", "--edition=2021", "--crate-type=rlib", "--crate-name=libc", tgt,
                    "--cap-lints=allow", "-o", str(out / "liblibc.rlib"),
                    str(pathlib.Path(a.libc_src) / "src" / "lib.rs")], check=True)
    r = subprocess.run(["rustc", "--edition=2021", "--crate-type=rlib", tgt, "-L", str(out),
                        "--extern", f"libc={out / 'liblibc.rlib'}", "-o", str(out / "libxcheck.rlib"),
                        str(out / "xcheck.rs")], capture_output=True, text=True)
    if r.returncode:
        failed = sorted({l.split("panicked:", 1)[1].strip() for l in r.stderr.splitlines()
                         if "panicked:" in l})
        print(r.stderr[-3000:], file=sys.stderr)
        print(f"rust-libc crosscheck: FAIL ({n} assertions) {' '.join(failed)}")
        sys.exit(1)
    print(f"rust-libc crosscheck: PASS {n} assertions")


if __name__ == "__main__":
    main()
