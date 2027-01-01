#!/usr/bin/env python3
"""L02 mutants: each replaces one behaviour of guest/dyld.c with a plausible bug and reruns
run.py against the same vectors. Every mutant must make run.py print RESULT FAIL; a mutant
that passes means the vectors do not cover that behaviour.

Usage: mutants.py [--out DIR] [--only NAME]. Prints "KILLED name" / "SURVIVED name", then
"RESULT PASS" only if every mutant was killed. Original code, Apache-2.0.
"""
import argparse
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(HERE, "guest", "dyld.c")

# (name, old text, new text): the old text must occur exactly once.
MUTANTS = [
    ("no_interposing",
     "if (ip_replacee[i] == addr && ip_owner[i] != user) return ip_replacement[i];",
     "if (user == -2) return ip_replacement[i];"),
    ("no_umbrella_reexport_search",
     "if (im->deps[d].kind == DEP_REEXPORT && find_in_image(",
     "if (0 && find_in_image("),
    ("lazy_symbols_not_checked_at_load",
     "if (do_bind_stream(ii, im->lazy_off, im->lazy_size, lazy ? 3 : 1, ~0ul)) return 1;",
     "if (!lazy && do_bind_stream(ii, im->lazy_off, im->lazy_size, 1, ~0ul)) return 1;"),
    ("weak_first_definition_wins",
     "    if (!s.weak) {\n      *out = s;",
     "    if (1) {\n      *out = s;"),
    ("unload_keeps_mapping",
     "  dunmap(im->map_lo, im->map_len);\n  u32 k = 0;",
     "  u32 k = 0;"),
    ("rpath_only_from_requesting_image",
     "a >= 0 && nc < MAX_IMAGES; a = imgs[a].parent)",
     "a >= 0 && nc < MAX_IMAGES; a = -1)"),
    ("format6_target_as_vmaddr",
     "u64 v = pfmt == 2 ? target + im->slide : im->mh + target;",
     "u64 v = target + im->slide;"),
    ("bare_loader_path_rpath_ignored",
     'if (starts(name, "@loader_path/") || seq(name, "@loader_path"))',
     'if (starts(name, "@loader_path/"))'),
    ("failed_dlopen_not_rolled_back",
     "      if (im->mapped) dunmap(im->map_lo, im->map_len);\n      im->used = 0;",
     "      im->used = 0;"),
    ("noload_not_counted",
     "    imgs[have].refs++; /* RTLD_NOLOAD",
     "    if (!(mode & RTLD_NOLOAD)) imgs[have].refs++; /* RTLD_NOLOAD"),
]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "out", "mutants"))
    ap.add_argument("--only")
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    src = open(SRC).read()
    survived = 0
    for name, old, new in MUTANTS:
        if a.only and name != a.only:
            continue
        if src.count(old) != 1:
            print("BROKEN %s: pattern occurs %d times" % (name, src.count(old)))
            survived += 1
            continue
        mdir = os.path.join(out, name)
        os.makedirs(mdir)
        path = os.path.join(mdir, "dyld.c")
        open(path, "w").write(src.replace(old, new))
        env = dict(os.environ, DYLD_GUEST_SRC=path)
        r = subprocess.run([sys.executable, os.path.join(HERE, "tools", "run.py"), "--out", os.path.join(mdir, "run"),
                            "--timeout", "60"], env=env, capture_output=True, text=True)
        open(os.path.join(mdir, "log.txt"), "w").write(r.stdout + r.stderr)
        fails = [l for l in r.stdout.splitlines() if l.startswith("FAIL ")]
        if "RESULT FAIL" in r.stdout:
            print("KILLED %s (%s)" % (name, fails[0][:100] if fails else "?"))
        else:
            survived += 1
            print("SURVIVED %s" % name)
        sys.stdout.flush()
    print("RESULT " + ("PASS" if not survived else "FAIL"))
    return 1 if survived else 0


if __name__ == "__main__":
    sys.exit(main())
