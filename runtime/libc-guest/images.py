"""Run in the pinned L05 build container, with the disposable ticket tree as cwd."""
import json
from pathlib import Path
import re
import subprocess as sp

here = Path("runtime/libc-guest")
stdio = Path("runtime/libc-stdio")
strings = Path("runtime/libc-strings")
native = Path("fixtures/native")
out = Path("images")
out.mkdir(exist_ok=True)
sdk = "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include"
target = ["clang", "--target=arm64-apple-macos14", "-O1", "-ffreestanding", "-fno-builtin",
          "-fno-stack-protector", "-fno-unwind-tables", "-nostdinc", "-D_FORTIFY_SOURCE=0", "-Iimages",
          "-isystem", sp.check_output(["clang", "-print-resource-dir"], text=True).strip()+"/include",
          "-isystem", "/src/"+sdk, "-isystem", "/bld/"+sdk, "-w"]


def compile_one(path, name, *flags):
    obj = out/(name+".o")
    sp.run([*target, *flags, "-c", path, "-o", obj], check=True)
    return obj


def archive(name, objs):
    lib = out/(name+".a")
    lib.unlink(missing_ok=True)
    sp.run(["llvm-ar", "rcs", lib, *objs], check=True)
    return lib


def rows(paths):
    return [line for p in paths for line in p.read_text().splitlines()
            if line and not line.startswith("#")]


def adapt(path, name, start, end, replacement):
    s = path.read_text()
    i = s.index(start)
    dest = out/name
    dest.write_text(s[:i] + replacement + s[s.index(end, i):])
    return dest


def nm(*args):
    return sp.check_output(["llvm-nm", *args], text=True).splitlines()


def link(name, objects, libs):
    image = out/name
    cmd = ["/usr/lib/llvm-19/bin/ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
           "-e", "_start", "-dead_strip", "-no_fixup_chains", "-no_uuid",
           "-no_adhoc_codesign", "-o", image, *objects, *libs]
    # Ask the linker which imports survived archive extraction and dead stripping.
    sp.run([*cmd, "-undefined", "dynamic_lookup"], check=True)
    missing = sorted(set(nm("-uj", image)) - {"dyld_stub_binder"})
    assert missing and all(re.fullmatch(r"[a-zA-Z0-9_.$]+", x) for x in missing)
    asm = out/(name+".s")

    def traps(symbols):
        asm.write_text(".section __MISSING,__traps,regular,pure_instructions\n.p2align 12\n" +
                       "".join(f".globl {x}\n{x}:\n brk #0x506\n .space 4092\n" for x in symbols))
        return compile_one(asm, name+"-traps")

    omit = "_libSystem_atfork_child"
    assert omit in missing
    neg = sp.run([*cmd, traps(x for x in missing if x != omit)], capture_output=True, text=True)
    (out/(name+".negative")).write_text(neg.stderr)
    assert neg.returncode and "undefined symbol: "+omit in neg.stderr, neg.stderr
    sp.run([*cmd, traps(missing)], check=True)
    assert not nm("-uj", image)
    symbols = {s: int(addr, 16) for addr, kind, s in
               (line.split()[:3] for line in nm("-gU", image) if len(line.split()) >= 3)}
    required = {"__libc_initializer", "_main", "_write", "_exit", "_malloc"}
    if name != "diagnostic":
        required.add("___pthread_init")
    if name in ("stdio", "mutant"):
        required.add("_snprintf")
    assert required <= symbols.keys() - set(missing), required - (symbols.keys() - set(missing))
    hits = {symbols[s]: s for s in missing}
    assert len(hits) == len(missing)
    image.with_suffix(".json").write_text(json.dumps(
        dict(v=0, entry=symbols["_start"], traps=hits), indent=2))
    print(name, len(hits), "traps, omission rejected", omit, flush=True)


def build():
    kernel = Path("runtime/libsystem_kernel")
    sp.run(["python3", "-I", kernel/"tools/gen.py", "gen"], check=True)
    sources = list(Path("gen").glob("*.S")) + [Path("gen/mig.c"), kernel/"src/errno.S",
                                              kernel/"src/mach_msg.c"]
    k = archive("kernel", [compile_one(p, p.name, "-I"+str(kernel/"src")) for p in sorted(sources)])
    pthread = archive("pthread", [compile_one(p, p.name, "-Iruntime/libpthread/include")
                                  for p in sorted(Path("runtime/libpthread/src").glob("*.c"))])
    malloc = archive("malloc", [compile_one(Path("runtime/libmalloc/src")/(n+".c"), n)
                                for n in ["zone", "scalable", "nano"]])
    platform = archive("platform", [compile_one(here/"platform.c", "platform")])
    # Only the inputs to the final link, in Ninja order (exclude dyld variants).
    rule = next(line for line in Path("/bld/build.ninja").open()
                if line.startswith("build src/external/libc/libsystem_c.dylib "))
    objs = [Path("/bld")/x for x in rule.split() if x.endswith(".o")]
    assert len(objs) == 593, len(objs)
    libc = archive("system_c", objs)
    libs = [malloc, pthread, k, libc, platform]
    st = adapt(stdio/"runner.c", "stdio.c", "    int fd = open(argv[1]", "    o_s(\"{",
               "    strcpy(vec, argv[1]);\n")
    std = compile_one(st, "stdio", "-DTIROL_DARWIN", '-DRUNNER_LABEL="L05"')
    inc = "-I"+str(strings/"src")
    sr = adapt(strings/"src/runner.c", "strings.c", "    FILE *in = fopen(vec_path",
               "        lineno++;", "    {\n        strcpy(line, vec_path);\n")
    sr.write_text(sr.read_text().replace("    fclose(in);", ""))
    prov = adapt(strings/"src/prov_libc.c", "provider.c", "#undef SET", "#undef SET",
                 "    SET(strnstr); SET(fls); SET(strtonum); SET(qsort_r); SET(heapsort); SET(mergesort);\n")
    ss = [compile_one(sr, "strings", inc), compile_one(prov, "provider", inc,
          '-DPROV_LIBC="L05"', "-DPROV_LIBC_STRLCPY"), compile_one(strings/"src/shim_none.c", "shim", inc)]
    probe = compile_one(native/"src/probe.c", "probe", "-D_POSIX_C_SOURCE=200809L")
    mutant = compile_one(stdio/"neg/shim_snprintf.c", "truncated")
    for name, objects, cases in [
        ("stdio", [std], [["stdio", r] for r in rows([stdio/"vectors.tsv"])]),
        ("strings", ss, [["strings", r] for r in rows([strings/"vectors"/(x+".tsv")
                         for x in ["conversions", "strings", "ctype", "sort"]])]),
        ("probe", [probe], [c["argv"] for c in json.loads((native/"cases.json").read_text())["cases"]]),
    ]:
        if name == "probe":
            ids = [c["id"] for c in json.loads((native/"cases.json").read_text())["cases"]]
        else:
            ids = [a[-1].split("\t")[0] for a in cases]
        (out/(name+".cases")).write_text(json.dumps(ids))
        assert all(len(a[-1].encode()) < 8192 for a in cases)
        (out/"args.h").write_text("static char *cases[]["+str(max(map(len,cases))+1)+"]={\n"+
            "".join("{"+",".join(json.dumps(arg, ensure_ascii=False) for arg in args)+",0},\n"
                    for args in cases)+"};\n")
        start = compile_one(here/"start.c", "start")
        link(name, [start, *objects], libs)
        if name == "stdio":
            link("mutant", [start, std, mutant], libs)
            diag = compile_one(here/"start.c", "diag", "-DLIBC_ONLY_DIAGNOSTIC")
            link("diagnostic", [diag, std], libs)


if __name__ == "__main__":
    build()
