"""Host-only Fontconfig provider experiment for Onyx2D."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import subprocess
import sys
import tarfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.onyx import O2, ONYX, diagnostic, digest, link, measure, output, require, verify
from link.engines import FT, VERSION

ARCHIVE = "95013637eff5f81d4871dd16cd098c273264c16d0f9f0b27cc43b81b2794bee3"
FC = "/usr/lib/libfontconfig.1.dylib"
CONFIG = """
#define ALIGNOF_VOID_P 8
#define FC_VERSION_MAJOR 2
#define FC_VERSION_MINOR 18
#define FC_VERSION_MICRO 4
#define HAVE_USELOCALE 1
#define FC_GPERF_SIZE_T size_t
#define FLEXIBLE_ARRAY_MEMBER
#define FC_DEFAULT_FONTS "/Library/Fonts"
#define FC_FONTPATH "/Library/Fonts"
#define FC_CACHEDIR "/var/cache/fontconfig"
#define FC_TEMPLATEDIR "/usr/share/fontconfig/conf.avail"
#define FONTCONFIG_PATH "/etc/fonts"
#define CONFIGDIR "/etc/fonts/conf.d"
#define PACKAGE "fontconfig"
#define PACKAGE_NAME "fontconfig"
#define PACKAGE_VERSION "2.18.4"
#define PACKAGE_STRING "fontconfig 2.18.4"
#include "config-fixups.h"
"""
FEATURES = """ENABLE_FREETYPE USE_ICONV HAVE_PTHREAD HAVE_STDATOMIC_PRIMITIVES
HAVE_C99_VSNPRINTF HAVE_UNISTD_H HAVE_SYS_STAT_H HAVE_SYS_TYPES_H HAVE_SYS_MMAN_H
HAVE_FCNTL_H HAVE_DIRENT_H HAVE_MMAP HAVE_MKSTEMP HAVE_MKDTEMP
HAVE_GETPAGESIZE HAVE_LINK HAVE_RANDOM HAVE_RAND HAVE_LSTAT HAVE_READLINK
HAVE_STRDUP HAVE_STRTOL HAVE_STRTOD HAVE_STRERROR_R HAVE_REALPATH HAVE_FSTATFS
HAVE_SYS_MOUNT_H HAVE_SYS_PARAM_H HAVE_GETOPT HAVE_DECL_FTELLO"""


def build(a):
    w = a.work
    require("Fontconfig release", digest(a.archive), ARCHIVE)
    w.mkdir()
    with tarfile.open(a.archive) as release:
        release.extractall(w, filter="data")
    src = w/"fontconfig-2.18.4"
    (w/"config.h").write_text(CONFIG + "".join(f"#define {f} 1\n" for f in FEATURES.split()))
    (w/"fontconfig").mkdir()
    api = (src/"fontconfig/fontconfig.h.in").read_text()
    for key, value in zip(("CACHE_VERSION", "CACHE_SNAP_VERSION", "NEXT_CACHE_VERSION",
                           "CACHE_MIN_COMPAT_VERSION"), ("12", "0", "0", "9")):
        api = api.replace(f"@{key}@", value)
    (w/"fontconfig/fontconfig.h").write_text(api)
    (w/"fcstdint.h").write_bytes((src/"src/fcstdint.h.in").read_bytes())
    resource = output("clang", "-print-resource-dir")[0]
    headers = a.darling/"Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include"
    cc = ["clang", "-target", "arm64-apple-macos11", "-nostdinc", "-isystem", resource+"/include",
          "-isystem", headers, "-I", w, "-I.", "-Isrc", "-I", a.ft, "-I", a.expat, "-DHAVE_CONFIG_H",
          "-O2", "-fno-stack-protector", "-fno-builtin", f"-ffile-prefix-map={w}=/fc"]

    def run(*args):
        subprocess.run(args, cwd=src, check=True)

    def generate(tool, *args):
        run(sys.executable, "-IB", tool, *args)

    generate("src/makealias.py", "src", w/"fcalias.h", w/"fcaliastail.h",
             w/"fontconfig/fontconfig.h", "src/fcdeprecate.h", "fontconfig/fcprivate.h")
    generate("src/makealias.py", "src", w/"fcftalias.h", w/"fcftaliastail.h",
             "fontconfig/fcfreetype.h")
    generate("fc-case/fc-case.py", "fc-case/CaseFolding.txt", "--template",
             "fc-case/fccase.tmpl.h", "--output", src/"fc-case/fccase.h")
    generate("fc-const/fc-const.py", "fc-const/fcconst.list", "src/fcobjs.h",
             "--output", w/"fcconst.h")
    generate("fc-genericfamily/fc-genericfamily.py", "-d", "fc-genericfamily",
             "-o", w/"fcgenericfamily.gperf")
    orth = re.findall(r"'([^']+\.orth)'", (src/"fc-lang/meson.build").read_text())
    generate("fc-lang/fc-lang.py", *orth, "--template", "fc-lang/fclang.tmpl.h",
             "--output", w/"fclang.h", "--directory", "fc-lang")
    run(*cc, "-E", "-P", "src/fcobjshash.gperf.h", "-o", w/"objects.i")
    generate("src/cutout.py", w/"objects.i", w/"fcobjshash.gperf")
    for name in ("fcobjshash", "fcgenericfamily"):
        run("gperf", "--pic", "-m", "100", w/(name+".gperf"), "--output-file", w/(name+".h"))
    units = re.findall(r"^  '(\w+\.c)',", (src/"src/meson.build").read_text(), re.M) + ["fcpat.c"]
    require("source count", (len(units), len(set(units))), (30, 30))

    def compile_one(unit):
        obj = w/(unit+".o")
        run(*cc, "-c", "src/"+unit, "-o", obj)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, units))


def check_fc(info, binds, names, ft):
    require("Fontconfig FreeType requests", {n for n in names if n.startswith("_FT_")} - ft, set())
    require("XML requests", len([n for n in names if n.startswith("_XML_")]), 11)
    verify(info, binds, names, [(FT, ft, 19)])


def run(a):
    require("Darling", output("git", "-C", a.darling, "rev-parse", "HEAD"),
            [measure.load("pins.json")["darling"]["rev"]])
    flat = a.onyx/"Onyx2D.flat"
    require("Onyx2D imports", digest(flat), ONYX)
    demand = set(flat.read_text().splitlines())
    required = {n for n in demand if n.startswith("_Fc")}
    require("Fontconfig demand", len(required), 35)
    objects = sorted(a.onyx.glob("*.o"))
    require("Onyx2D units", len(objects), 101)
    libft = a.engines/Path(FT).name
    require("FreeType", digest(libft), "826923ee903fb0664c0aa18bae1c3d7f8b4f4a94a76b818a5d132c430a3dc0c0")
    ft = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", libft)
          if line.startswith("0x")}
    units = build(a)
    allow = a.work/"fontconfig.txt"
    allow.write_text("".join(n + "\n" for n in sorted(required)))
    info, fc, binds = diagnostic(a.work, FC, ["-exported_symbols_list", allow, *units],
                                 [libft], ("18", "18"))
    require("Fontconfig exports", fc, required)
    names = {n for n, _, _ in binds}
    require("Fontconfig requests", len(names), 124)
    requests = a.work/"requests.txt"
    requests.write_text("".join(n + "\n" for n in sorted(names)))
    require("request set", digest(requests),
            "f44afd83a9dc46ee5ff86183be24c24324dd0fa5789ba3f56ff1025109f9c0cd")
    check_fc(info, binds, names, ft)
    info, _, binds = link(a.work, O2, objects, [libft, a.work/Path(FC).name], VERSION)
    verify(info, binds, demand, [(FT, ft, 46), (FC, fc, 35)],
           weak_flat={"___darling_vchroot_expand"})



if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("archive", "darling", "ft", "expat", "onyx", "engines", "work"):
        parser.add_argument(arg, type=lambda s: Path(s).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
