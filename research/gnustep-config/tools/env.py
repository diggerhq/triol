"""Compile environment shared by the generator, the checker and compile.py.

Same target and header environment as N01 (research/foundation-choice,
worker/N01 afc9315): clang -target arm64-apple-macosx11 -nostdinc over the
pinned Darling open SDK headers, Apple objc4-951.7 public runtime headers as
the R01 stand-in. Nothing here runs target code.
"""
import os, re, subprocess

TARGET = "arm64-apple-macosx11"
CC = os.environ.get("CC", "clang")


def base_flags(src, work):
    """-I/-isystem list for the pinned inputs under src (fetch.sh layout)."""
    dout = os.path.join(src, "darling")
    sdk = os.path.join(dout, "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk")
    res = subprocess.check_output([CC, "-print-resource-dir"], text=True).strip()
    objinc = os.path.join(work, "objc4-include")
    os.makedirs(objinc, exist_ok=True)
    link = os.path.join(objinc, "objc")
    if not os.path.islink(link):
        os.symlink(os.path.join(src, "objc4", "runtime"), link)
    return (["-target", TARGET, "-nostdinc", "-fblocks", "-fexceptions",
             "-isystem", res + "/include", "-isystem", sdk + "/usr/include",
             "-isystem", dout + "/src/include", "-isystem", dout + "/framework-include",
             "-isystem", dout + "/framework-private-include"], ["-I", objinc])


def clang_version():
    return subprocess.run([CC, "--version"], capture_output=True, text=True).stdout.splitlines()[0]


def compile_text(text, lang, flags, cwd, extra=()):
    """Syntax-only compile of text; returns (ok, stderr)."""
    r = subprocess.run([CC] + flags + list(extra) + ["-fsyntax-only", "-ferror-limit=0", "-x", lang, "-"],
                       input=text, capture_output=True, text=True, cwd=cwd, timeout=120)
    return r.returncode == 0, r.stderr


def eval_constants(exprs, prologue, flags, cwd, lang="c"):
    """Evaluate integer constant expressions at compile time.

    Each expression goes into a _Static_assert that is false by construction
    (expr == -12345); clang's diagnostic prints the evaluated left side. This is
    autoconf's cross-compile idea (answer with the compiler, never run) in one pass.
    """
    body = [prologue]
    for i, e in enumerate(exprs):
        body.append('_Static_assert((long long)(%s) == -12345, "GSQ_%d");' % (e, i))
    ok, err = compile_text("\n".join(body) + "\n", lang, flags, cwd)
    out = {}
    # Parse per diagnostic block: message id, then the 'evaluates to' note.
    blocks = re.split(r"\n(?=<stdin>:\d+:\d+: error:)", err)
    for b in blocks:
        mid = re.search(r'GSQ_(\d+)', b)
        val = re.search(r"expression evaluates to '(-?\d+) == -12345'", b)
        if mid and val:
            out[exprs[int(mid.group(1))]] = int(val.group(1))
    missing = [e for e in exprs if e not in out]
    if missing:
        raise RuntimeError("could not evaluate %s:\n%s" % (missing, err[:4000]))
    return out
