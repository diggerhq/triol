# SPDX-License-Identifier: Apache-2.0
"""Build provider inputs without changing either source checkout."""
import hashlib
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import measure


def pinned(path, sha):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != sha:
        raise ValueError(path)
    return data.decode()


def prepare(src, out):
    out.mkdir()
    dar = src / "darling/src"
    io = dar / "frameworks/ImageIO"
    unit = pinned(io / "src/CGImageSource.m",
                  "9c6b980fcad7977237b8e7e09c37af59f72295e206d25b1fd2b8d19359c404c7")
    ca = pinned(src / "darling-cocotron/QuartzCore/CAContext.m",
                "8e0effe93c92ac050ec6771cb704c8ddef0a471bc54c8c821636299aa7a9a66d")

    def edit(old, new):
        nonlocal unit
        if unit.count(old) != 1:
            raise ValueError(old)
        unit = unit.replace(old, new)

    edit("@interface _O2ImageSource", '#include "dispatch.inc"\n@interface _O2ImageSource')
    edit("O2ImageSourceRef source = ImageIOASTCSourceCreate", """unsigned mode = decodingPolicy(options);
    if (mode & Restricted)
        return restrictedSource(provider, options);
    O2ImageSourceRef source = ImageIOASTCSourceCreate""")
    edit("source = ImageIOHEIFSourceCreate(provider, options);",
         "if (!(mode & Software)) source = ImageIOHEIFSourceCreate(provider, options);")
    for method in ("createImageAtIndex", "copyPropertiesAtIndex"):
        key = next(line for line in unit.splitlines() if f"[self {method}:" in line)
        edit(key, "   if (!mayDecode(self, options)) return NULL;\n" + key)
    # Thumbnail decoding uses NULL options internally. Check the request before
    # that call without forwarding thumbnail options to the codec.
    key = "    O2ImageRef image = (O2ImageRef)CGImageSourceCreateImageAtIndex(self, index, NULL);"
    edit(key, "    if (!mayDecode(self, options)) return NULL;\n" + key)
    unit += """
__attribute__((visibility("hidden")))
bool tirolMayCopySource(CGImageSourceRef source, CFDictionaryRef options)
{
    return mayDecode(source, options);
}
"""
    destination = pinned(io / "src/CGImageDestination.m",
                         "96649c654071efe101eb02e13777bc26eb8436042d4c28a4bf9bfa71dec57252")
    key = "   CFDictionaryRef original=imageSource"
    if destination.count(key) != 1:
        raise ValueError(key)
    destination = destination.replace(key, """   extern bool tirolMayCopySource(CGImageSourceRef, CFDictionaryRef);
   if (!tirolMayCopySource(imageSource, properties)) {
       objc_setAssociatedObject((id)self, &ImageIOFailureKey, (id)kCFBooleanTrue, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
       return;
   }
""" + key)
    start = unit.index("// Decoding is always in software")
    end = unit.index("// Private, called by Mail", start)
    edit(unit[start:end], """OSStatus CGImageSourceDisableHardwareDecoding(void)
{
    enablePolicy(Software);
    return noErr;
}

OSStatus CGImageSourceEnableRestrictedDecoding(void)
{
    enablePolicy(Restricted | Software);
    return noErr;
}

""")
    key, = [s for s in ca.splitlines() if s.startswith("NSString *const kCAContextCIFilterBehavior =")]
    profile = measure.load("profile.json")
    flags = ["-DDARLING", "-DDTC_API=", "-I", HERE, "-I", io/"include", "-I", io/"src",
             "-I", dar/"libtexturecodec/include", *measure.header_map(str(src), str(out), profile)]
    for name, text in [("CGImageSource", unit), ("CGImageDestination", destination),
                       ("FilterKey", "#import <Foundation/NSString.h>\n" + key + "\n")]:
        path = out / (name + ".m")
        path.write_text(text)
        subprocess.run(measure.command(str(src), str(out), profile, None, "clang",
                                       str(path), str(path) + ".o", flags), check=True)


if __name__ == "__main__":
    prepare(*(Path(p).resolve() for p in sys.argv[1:]))
