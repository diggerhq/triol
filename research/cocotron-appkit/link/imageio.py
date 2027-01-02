"""Host-only ImageIO subset for the pinned QuartzCore and AppKit consumers."""
import hashlib
import shlex
import subprocess

from link.onyx import O2, diagnostic, digest, measure, output, require, verify

IO = "/System/Library/Frameworks/ImageIO.framework/Versions/A/ImageIO"
QUARTZ_NAMES = {"_CGImageDestinationAddImage", "_CGImageDestinationCreateWithData",
                "_CGImageDestinationFinalize", "_CGImageSourceCreateImageAtIndex",
                "_CGImageSourceCreateWithData"}
NAMES = QUARTZ_NAMES | {"_CGImageSourceCopyPropertiesAtIndex", "_CGImageSourceGetCount",
                        "_kCGImageDestinationLossyCompressionQuality", "_kCGImagePropertyDPIHeight",
                        "_kCGImagePropertyDPIWidth"}


def native_heif(text):
    # The upstream factories already decline HEIC and AVIF without a backend.
    # Exclude the ELF loader, retaining the internal capability table and checks.
    start = text.index("static pthread_once_t backend_once")
    end = text.index("static bool formatAvailable", start)
    text = text[:start] + text[end:]
    for line, count in [("#include <elfcalls.h>", 1), ("extern struct elf_calls *_elfcalls;", 1),
                        ("    pthread_once(&backend_once, loadBackend);", 2)]:
        require(line, text.count(line), count)
        text = text.replace(line, "")
    for guard in ("if (!host.open)", "return host.supported && host.supported(type);"):
        require(guard, text.count(guard), 1)
    return text


def build(a, onyx, onyx_exports):
    w = a.work
    dar = a.src/"darling/src"
    codec = dar/"libtexturecodec"
    io = dar/"frameworks/ImageIO"
    profile = measure.load("profile.json")
    # Keep codec objects separate from the original AppKit objects.
    scratch = w/"imageio"
    scratch.mkdir()
    headers = measure.header_map(str(a.src), str(scratch), profile)
    flags = ["-DDARLING", "-DDTC_API=", f"-ffile-prefix-map={a.src}=/tirol-src",
             "-I", io/"include", "-I", io/"src", "-I", codec/"include",
             "-I", dar/"startup/mldr/host-heif", "-I", dar/"startup/mldr/elfcalls"]

    def compile_one(path):
        args = list(flags)
        p = profile
        if path.suffix == ".c":
            p = dict(profile, appkit=dict(profile["appkit"], prefix=[]))
        if path.parent == codec/"src":
            args.append("-fvisibility=hidden")
        obj = scratch/(path.name + ".o")
        cmd = measure.command(str(a.src), str(scratch), p, None, "clang", str(path), str(obj), args + headers)
        subprocess.run(cmd, check=True)
        return obj

    units = sorted((io/"src").glob("*.[mc]"))
    decoder = sorted((codec/"src").glob("astc_*.c"))
    require("unit counts", (len(units), len(decoder)), (7, 6))
    heif = io/"src/ImageIOHEIF.m"
    require("HEIF source", digest(heif),
            "37a7ebf38f1e8e81b25e43f699f6ab8bf04a034d43212beb50e4ed466889cdba")
    original = compile_one(heif)
    before = set(output("llvm-nm", "-ju", original))
    native = scratch/"native.m"
    native.write_text(native_heif(heif.read_text()))
    units[units.index(heif)] = native
    objects = [compile_one(p) for p in units + decoder]
    after = set(output("llvm-nm", "-ju", scratch/"native.m.o"))
    require("removed ELF loader imports", before - after, {"__elfcalls", "_pthread_once"})
    require("added imports", after - before, set())
    names = scratch/"exports.txt"
    names.write_text("".join(n + "\n" for n in sorted(NAMES)))
    args = ["-dead_strip", "-exported_symbols_list", names, *objects, onyx]
    (w/"ImageIO.inputs").write_text(shlex.join(map(str, args)) + "\n")
    info, exports, binds = diagnostic(w, IO, args, [], ("1", "1"))
    require("ImageIO API", exports, NAMES)
    require("ELF import", "__elfcalls" in {n for n, _, _ in binds}, False)
    names = sorted(n for n, _, _ in binds)
    require("ImageIO requests", hashlib.sha256("".join(n + "\n" for n in names).encode()).hexdigest(),
            "8cba9a2bcc9a9733de0fbff6ce973dbff65b92687b067e83f9ffc654aa63f36e")
    verify(info, binds, names, [(O2, onyx_exports, 26)])
    stripped = {"_OFDCreatePDFDataFromURL", "_CGImageCreateCopyWithAlphaInfo",
                "_CGImageDestinationCopyImageFormats"}
    require("private placeholders", stripped & set(output("llvm-nm", "-j", w/"ImageIO")), set())
    return exports
