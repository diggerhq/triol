# SPDX-License-Identifier: Apache-2.0
"""Same-name Clang modules that put the shared Foundation's interop on the SDK.

The shared Foundation (#857) is built against a minimal sysroot, so its Clang
interop modules (TirolURLInterop, TirolDateInterop, ...) declare their own
narrow NSString, NSURL, NSDate and so on. SwiftUI's Darwin compile also sees
the SDK's AppKit and Foundation headers, and Clang rejects the two as different
definitions of one class. Here each interop module keeps its name and its
helpers, but its header imports the SDK Foundation first and drops every
NS-named declaration, so the Swift references in Foundation.swiftmodule
resolve to the SDK's single definition.
"""

import re
import shutil
import sys
from pathlib import Path

SDK_HEADER = "Foundation/Foundation.h"
# Module maps with these names stand for the SDK itself; the SDK's modules
# satisfy them, so the shim leaves them out.
SDK_MODULES = {"Foundation", "ObjectiveC", "CoreFoundation", "Dispatch"}
# The SDK profiles have no Darwin module of their own, and Foundation.swiftmodule
# requires one, so swift_data/darwin's libc module stays, header unchanged.
RETAINED = {"Darwin"}

_NS = r"_?NS[A-Za-z0-9_]*"
_IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
_ATTRIBUTES = re.compile(r"__attribute__\s*\(\(.*?\)\)|NS_[A-Z_]+\([^()]*\)", re.S)


def _block_end(text, start):
    end = re.compile(r"^\s*@end\b.*$\n?", re.M).search(text, start)
    if not end:
        raise ValueError(f"no @end after {text[start:start + 60]!r}")
    return end.end()


def _statement_end(text, start):
    depth = 0
    for i in range(start, len(text)):
        c = text[i]
        if c in "{(":
            depth += 1
        elif c in "})":
            depth -= 1
        elif c == ";" and depth == 0:
            end = i + 1
            return end + 1 if text[end:end + 1] == "\n" else end
    raise ValueError(f"unterminated statement {text[start:start + 60]!r}")


def _declared(statement):
    """The name a typedef, enum or extern statement declares."""
    body = _ATTRIBUTES.sub(" ", statement).rstrip().rstrip(";")
    body = re.sub(r"\{.*\}", " ", body, flags=re.S)
    body = re.sub(r"\([^()]*\)\s*$", "", body)
    names = _IDENT.findall(body)
    return names[-1] if names else ""


def strip(text, sdk_header=SDK_HEADER):
    """Header text with the SDK import and without NS-named redeclarations."""
    out = []
    pos = 0
    head = re.compile(
        r"^[ \t]*(?:"
        r"(?:__attribute__\s*\(\(.*?\)\)\s*)?@interface\s+(?P<cls>" + _NS + r")\s*(?P<after>[:<{\n])"
        r"|@protocol\s+(?P<proto>" + _NS + r")\b(?!\s*[;,])"
        r'|(?P<stmt>typedef\b|extern\b(?!\s*")|enum\b|NS_ENUM\b|NS_OPTIONS\b|FOUNDATION_EXPORT\b)'
        r")",
        re.M,
    )
    while True:
        m = head.search(text, pos)
        if not m:
            out.append(text[pos:])
            break
        if m.group("stmt"):
            end = _statement_end(text, m.start())
            if re.fullmatch(_NS, _declared(text[m.start():end])):
                out.append(text[pos:m.start()])
            else:
                out.append(text[pos:end])
            pos = end
            continue
        out.append(text[pos:m.start()])
        pos = _block_end(text, m.end())
    return f"#import <{sdk_header}>\n" + "".join(out)


_MODULE = re.compile(r"(?:framework\s+)?module\s+(\w+)\s*(\[[^\]]*\]\s*)*\{(.*?)\}", re.S)
# requires keeps the module's feature list (TirolCoding: requires objc) as is.
_MEMBER = re.compile(
    r'\s*(?:header\s+"[^"]+"|export\s+\*|link\s+"[^"]+"'
    r"|requires\s+!?\w+(?:\s*,\s*!?\w+)*(?=\s|$))\s*"
)


def modules(text):
    """The module map with SDK-named modules removed."""
    kept = []
    rest = _MODULE.sub("", text)
    if rest.strip():
        raise ValueError(f"unsupported module map text {rest.strip()[:60]!r}")
    for m in _MODULE.finditer(text):
        if _MEMBER.sub("", m.group(3)).strip():
            raise ValueError(f"unsupported member in module {m.group(1)}: {m.group(3).strip()!r}")
        if m.group(1) not in SDK_MODULES:
            kept.append(m.group(0).strip() + "\n")
    return "".join(kept)


def build(directories, destination, sdk_header=SDK_HEADER):
    """Shim copies of each include directory under destination, in order."""
    result = []
    for index, source in enumerate(directories):
        source = Path(source)
        target = Path(destination) / f"{index}-{source.name}"
        shutil.copytree(source, target, ignore=shutil.ignore_patterns("*.swift*", "*.o", "*.a"))
        kept = set()
        for modulemap in sorted(target.rglob("module.modulemap")):
            text = modulemap.read_text()
            for m in _MODULE.finditer(text):
                if m.group(1) in RETAINED:
                    kept.update((modulemap.parent / h).resolve() for h in re.findall(r'header\s+"([^"]+)"', m.group(3)))
            modulemap.write_text(modules(text))
        for header in sorted(target.rglob("*.h")):
            if header.resolve() not in kept:
                header.write_text(strip(header.read_text(), sdk_header))
        result.append(target)
    return result


def foundation_owned(name):
    """Whether a `$s10Foundation` symbol belongs to Foundation. SwiftUI's
    extensions of Foundation types, such as the AttributeScopes.SwiftUIAttributes
    keys (`$s10Foundation15AttributeScopesO7SwiftUIE...`), are SwiftUI's."""
    prefix = "_$s10Foundation"
    if not name.startswith(prefix):
        return False
    rest = name[len(prefix):]
    length = re.match(r"\d+", rest)
    if not length:
        return True
    rest = rest[length.end() + int(length.group()):]
    return not re.match(r"[OVCP]7SwiftUIE", rest)


def flags(directories):
    """Compiler flags for shim directories: -I for each, and the module map
    only where one exists (swift_string/shared has a header and no map)."""
    result = []
    for directory in directories:
        result.extend(["-I", str(directory)])
        if (Path(directory) / "module.modulemap").exists():
            result.extend(["-Xcc", f"-fmodule-map-file={directory}/module.modulemap"])
    return result


if __name__ == "__main__":
    for path in sys.argv[1:]:
        print(strip(Path(path).read_text()), end="")
