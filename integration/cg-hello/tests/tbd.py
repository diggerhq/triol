"""Temporary link surface until L15-4. Never installed in the guest."""
from pathlib import Path
import subprocess
import sys

provider, declarations, output = map(Path, sys.argv[1:])
symbols = subprocess.check_output(["llvm-nm", "-gU", "-j", provider], text=True)
exports = set(symbols.splitlines())
# Only admit link-only additions also declared by the pinned X02 test SDK.
missing = {"_snprintf", "_unlink", "dyld_stub_binder"} - exports
if not missing.issubset(declarations.read_text().splitlines()):
    sys.exit("X02 test SDK changed")
print("Test-only libSystem additions:", sorted(missing))


def write_tbd(dest, path, names):
    symbols = ", ".join(repr(name) for name in sorted(names))
    dest.write_text(f"""--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '{path}'
exports:
  - targets: [ arm64-macos ]
    symbols: [ {symbols} ]
...
""")


write_tbd(output, "/usr/lib/libSystem.B.dylib", exports | missing)

# Only these framework imports are allowed. No runtime implementations.
for framework, names in {
    "CoreFoundation": "CFStringCreateWithCString CFDictionaryCreate CFAttributedStringCreate CFRelease kCFTypeDictionaryKeyCallBacks kCFTypeDictionaryValueCallBacks",
    "CoreGraphics": "CGColorSpaceCreateDeviceRGB CGBitmapContextCreate CGColorSpaceRelease CGContextSetRGBFillColor CGContextFillRect CGRectMake CGContextSetTextPosition CGContextRelease",
    "CoreText": "CTFontCreateWithName kCTFontAttributeName CTLineCreateWithAttributedString CTLineDraw",
}.items():
    path = f"/System/Library/Frameworks/{framework}.framework/{framework}"
    write_tbd(output.with_name(framework + ".tbd"), path, ("_" + n for n in names.split()))
