# SPDX-License-Identifier: Apache-2.0
"""Build disposable overlays. Never change the pinned source directory."""
import hashlib
from pathlib import Path
import sys

src, out = (Path(p).resolve() for p in sys.argv[1:])
here = Path(__file__).resolve().parent
pins = {
    "TextInputSources.c": "3a3dd251146f63be5f5b618980c912774345d531cebb685f1ed2d89407d5ecf2",
    "TextServices.c": "683b98e3199d08812e443c26536301b0c98b3385be469a4a283b7cdbe539ba2d",
    "DateTimeUtils.cpp": "34ff457c96a4b6508e152a6c6235690b72622a52888a3845a87613c695ed1a6e",
    "Debugging.cpp": "1496c08cde4614c8b5d5aa63812805a8478edbc43dea74eee48758a26bb9a4c5",
}


def load(name):
    folder = "Carbon/HIToolbox/src" if name.endswith(".c") else "CoreServices/src/CarbonCore"
    path = src / folder / name
    data = (path if path.exists() else src / name).read_bytes()
    if hashlib.sha256(data).hexdigest() != pins[name]:
        raise ValueError(f"unexpected Darling source {name}")
    return data.decode()


def body(text, name, replacement):
    start = text.index("{", text.index(name + "(")) + 1
    end = text.index("\n}", start)
    return text[:start] + "\n    " + replacement + text[end:]


tis, tsm, date, debug = map(load, pins)
out.mkdir()
for name, args in {"Set": "propertySize, propertyData", "Get": "bufferSize, actualSize, propertyBuffer",
                   "Remove": ""}.items():
    start = tsm.index("{", tsm.index(f"OSStatus TSM{name}DocumentProperty(")) + 1
    tsm = (tsm[:start] + "\n\tif (!docID && propertyTag == kTSMDocumentEnabledInputSourcesPropertyTag)"
           + f"\n\t\treturn password_{name.lower()}({args});" + tsm[start:])
point = tsm.index("OSStatus TSMSetDocumentProperty(")
tsm = tsm[:point] + (here / "password.h").read_text() + "\n" + tsm[point:]
point = tsm.index("#include <pthread.h>")
tsm = tsm[:point] + "#include <HIToolbox/TextInputSources.h>\n#include <CoreFoundation/CFNumber.h>\n" + tsm[point:]
(out / "TextServices.c").write_text(tsm)
methods = []
for source, filename, name, call in (
    (date, "DateTimeUtils.cpp", "UCConvertCFAbsoluteTimeToLongDateTime", "legacy_date(in, out)"),
    (debug, "Debugging.cpp", "GetMacOSStatusCommentString", "legacy_comment(err)"),
):
    point = source.index("\n", source.index("#include "))
    patched = body(source, name, f"return {call};")
    start = patched.rindex("\n", 0, patched.index(name + "("))
    methods.append(patched[start:patched.index("\n}", start) + 2])
    (out / filename).write_text(patched[:point] + "\n" + (here / "legacy.h").read_text() + patched[point:])

# Compile the pinned property code and filter for Linux CF tests. Supply
# the current layout as data to the filter, without a window server.
props = tsm[tsm.index("struct TSMProperty"):tsm.index("UInt32 TSMGetDeadKeyState")]
filter_code = tis[tis.index("struct FilterMatch"):tis.index("TISInputSourceRef TISCopyCurrentASCIICapableKeyboardInputSource")]
(out / "arm.inc").write_text(props + filter_code + "\n".join(methods) + "\n")
filter_code = filter_code.replace("Boolean includeAllInstalled", "CFDictionaryRef current")
start = filter_code.index("TISInputSourceRef current =")
filter_code = filter_code[:start] + filter_code[filter_code.index("if (!current)", start):]
filter_code = filter_code.replace("List(void)", "List(CFDictionaryRef current)").replace(
    "List(filter, false)", "List(filter, current)")
(out / "host.inc").write_text(props + filter_code + "\n".join(methods) + "\n")
