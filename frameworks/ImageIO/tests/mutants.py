#!/usr/bin/env python3
"""Tirol ImageIO (Q04) negative controls: each mutant is a one-line source change that
re-introduces a plausible bug. The grader must FAIL on every mutant; a mutant that
passes means the tests cannot see that bug.

Usage: mutants.py FIXTURES   (after tools/build-deps.sh; uses build/mutants/)"""
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)

# (name, file, original text, replacement, what the grader should notice)
MUTANTS = [
    ("png_truncated_reads_complete", "src/png.c", "s->complete = end ? 1 : 0;", "s->complete = 1;",
     "truncated PNG must stay UnexpectedEOF"),
    ("jpeg_eof_tolerated", "src/jpeg.c", "e->hit_eof = true;", "(void)e;",
     "libjpeg's premature-EOF warning must fail the decode (with the completeness guard gone too)"),
    ("png_crc_ignored", "src/png.c", "if (whole && crc32(", "if (0 && crc32(", "bad critical CRC is InvalidData"),
    ("bmp_rows_not_flipped", "src/bmp.c", "uint32_t y = d.i.top_down ? r : h - 1 - r;", "uint32_t y = r;",
     "bottom-up BMP rows"),
    ("gif_disposal_ignored", "src/gif.c", "if (f->disposal == 2) {", "if (0) {", "GIF disposal 2 on read"),
    ("gif_write_disposal_old", "src/gif.c", "int disposal = (e->count > 1 || tr >= 0) ? 2 : 1;",
     "int disposal = tr >= 0 ? 2 : 1;", "GIF round trip with transparency"),
    ("tiff_not_unpremultiplied", "src/tiff.c", "unsigned x = (q[c] * 255u + a / 2) / a;", "unsigned x = q[c];",
     "TIFF unassociated alpha"),
    ("orientation6_as_8", "src/common.c", "case 6: sx = y; sy = b->h - 1 - x; break;",
     "case 6: sx = b->w - 1 - y; sy = x; break;", "thumbnail WithTransform"),
    ("png_trns_dropped", "src/png.c", "if (trns) png_set_tRNS_to_alpha(png);", "(void)trns;", "palette transparency"),
    ("cmyk_silent", "src/jpeg.c", '{ iio_unsupported("imageio_jpeg_cmyk"); return IIO_UNSUPPORTED; }',
     "{ return IIO_UNSUPPORTED; }", "unimplemented paths must emit T0 UNSUPPORTED"),
    ("heic_silent", "src/source.c", 'if (!s->codec && iio_looks_heif(in.p, in.n)) iio_unsupported("imageio_heic");', "",
     "deferred HEIC must trap, not look unknown"),
]

# jpeg_eof_tolerated only shows when the completeness guard is also gone: apply both.
# Alone, the completeness guard's removal is invisible: every codec also refuses truncated data.
GUARD = ("src/source.c", "  if (i >= s->scan.complete) return IIO_NEED_MORE;\n", "")


def build(name, edits):
    d = os.path.join(ROOT, "build", "mutants", name)
    shutil.rmtree(d, ignore_errors=True)
    for sub in ("src", "include", "tests", "tools", "vectors"):
        shutil.copytree(os.path.join(ROOT, sub), os.path.join(d, sub))
    os.makedirs(os.path.join(d, "build"))
    os.symlink(os.path.join(ROOT, "build", "prefix"), os.path.join(d, "build", "prefix"))
    for f, old, new in edits:
        p = os.path.join(d, f)
        s = open(p).read()
        if s.count(old) != 1:
            raise SystemExit("mutant %s: anchor not found exactly once in %s: %r" % (name, f, old))
        open(p, "w").write(s.replace(old, new))
    r = subprocess.run([os.path.join(d, "tools", "build.sh"), "plain"], capture_output=True, text=True)
    if r.returncode:
        raise SystemExit("mutant %s does not build:\n%s" % (name, r.stderr[-2000:]))
    return d


def main():
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    fx = os.path.abspath(sys.argv[1])
    survivors = []
    for name, f, old, new, why in MUTANTS:
        edits = [(f, old, new)] + ([GUARD] if name == "jpeg_eof_tolerated" else [])
        d = build(name, edits)
        r = subprocess.run([sys.executable, os.path.join(d, "tests", "grade.py"), os.path.join(d, "build", "plain", "bin", "probe"),
                            fx, os.path.join(d, "build", "grade")], capture_output=True, text=True)
        fails = [l for l in r.stdout.splitlines() if l.startswith("FAIL")]
        if '"checks"' not in r.stdout:
            raise SystemExit("mutant %s: grader did not finish:\n%s" % (name, r.stderr[-2000:]))
        killed = r.returncode != 0 and fails
        print("%s mutant %-30s %s" % ("KILLED " if killed else "SURVIVED", name, fails[0] if fails else "(grader passed: " + why + ")"),
              flush=True)
        if not killed:
            survivors.append(name)
    print('{"mutants": %d, "killed": %d, "survived": %r}' % (len(MUTANTS), len(MUTANTS) - len(survivors), survivors))
    return 1 if survivors else 0


if __name__ == "__main__":
    sys.exit(main())
