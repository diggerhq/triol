# SPDX-License-Identifier: Apache-2.0
"""Run a separate Linux client and inspect ARM64 code without staging it."""
import argparse
from pathlib import Path
import subprocess
import tempfile
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import HERE, SOURCE, imports, output, probe, underlying_flags
from link.swift_interface import prepare


def check(thin, work, uuid, headers, url):
    required = imports(thin, bool(headers), bool(uuid))
    sources = [SOURCE] + ([uuid] if uuid else [])
    common = ["-enable-library-evolution", "-module-name", "Foundation", "-parse-as-library"]
    # Explicit path avoids picking up Linux Foundation from the driver search path.
    lib = work / "libResourceTest.so"
    subprocess.run(["swiftc", *common, "-emit-library", "-emit-module", "-emit-module-path",
                    work / "Foundation.swiftmodule", *sources, "-o", lib], check=True)
    client = work / "client"
    for src in [HERE / "Client.swift"] + ([uuid.with_name("Client.swift")] if uuid else []):
        subprocess.run(["swiftc", "-I", work, lib, src, "-o", client], check=True)
        subprocess.run([client], check=True, timeout=30)

    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    interop = ["-disable-objc-interop"]
    if headers:
        # Keep Linux Foundation separate from the test module of the same name.
        local = work / "host"
        local.mkdir()
        host = local / "libLocaleTest.so"
        subprocess.run(["swiftc", "-module-name", "LocaleTest", "-emit-library", "-emit-module",
                        "-emit-module-path", local / "LocaleTest.swiftmodule",
                        HERE / "locale/Locale.swift", "-o", host], check=True)
        subprocess.run(["swiftc", "-I", local, HERE / "locale/Client.swift", host,
                        "-o", client], check=True)
        subprocess.run([client], check=True, timeout=30)
        inc = work / "include"
        inc.mkdir()
        for path in headers.resolve().iterdir():
            if path.name not in ("dispatch", "module.modulemap"):
                (inc / path.name).symlink_to(path)
        interop = ["-enable-objc-interop", "-I", HERE / "locale", "-Xcc", f"-I{inc}"]
        sources.append(HERE / "locale/Locale.swift")
    frontend = ["swiftc", "-frontend", "-O", "-target", target, "-I", work,
             *interop, "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import"]
    swift = [*frontend, *common, *sources]
    obj, ir = work / "Localization.o", work / "Localization.ll"
    for action, dest in [("-emit-object", obj), ("-emit-ir", ir)]:
        subprocess.run([*swift, action, "-o", dest], check=True)
    public = {r.split()[-1] for r in output("llvm-nm", "-gmU", obj) if "private external" not in r}
    probe.require_equal("missing ARM64 definitions", sorted(required - public), [])
    definitions = ir.read_text().splitlines()
    for name in required:
        if "4UUIDV" in name or not name.endswith(("tcfC", "yySSF", "So8NSLocaleCyF")):
            continue
        line, = (r for r in definitions if r.startswith("define ") and f'@"{name[1:]}"(' in r)
        attr = "sret(" if name.endswith("tcfC") else "swiftself"
        result = "swiftcc ptr" if name.endswith("So8NSLocaleCyF") else "swiftcc void"
        probe.require_equal(name, result in line and attr in line, True)
    print(f"PASS {len(required)} strong ordinal-4 definitions, indirect results and mutating receivers")
    if url:
        probe.require_equal("default flags", underlying_flags(None, True), [])
        for underlying in (False, True):
            inc = url / "underlying" if underlying else url
            flags = underlying_flags(inc, True) if underlying else ["-I", inc]
            for locale in (False, True):
                out = work / f"url-{underlying}-{locale}"
                out.mkdir()
                # Search the ARM64 module before the Linux test module.
                compiler = [*frontend[:2], "-I", out, *frontend[2:]]
                units = [SOURCE, url / "URL.swift"]
                if uuid:
                    units.append(uuid)
                if locale:
                    units.append(HERE / "locale/Locale.swift")
                library = [*compiler, *common, *flags, *units]
                obj = out / "Foundation.o"
                for mode, dest in [("-emit-object", obj), ("-emit-module", out / "Foundation.swiftmodule")]:
                    subprocess.run([*library, mode, "-o", dest], check=True)
                expected = imports(thin, locale, bool(uuid), True)
                defined = {r.split()[-1] for r in output("llvm-nm", "-gmU", obj)
                           if "private external" not in r}
                probe.require_equal("missing combined names", sorted(expected - defined), [])
                client = out / "Consumer.o"
                subprocess.run([*compiler, "-I", inc, "-module-name", "URLConsumer",
                                "-parse-as-library", "-emit-object", url / "Consumer.swift",
                                "-o", client], check=True)
                method, = (n for n in expected if "14resourceValues7forKeys" in n)
                probe.require_equal("consumer imports method", method in output("llvm-nm", "-ju", client), True)
                print(f"PASS {len(expected)} definitions and URL client, underlying={underlying}, locale={locale}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    parser.add_argument("--uuid", type=Path)
    parser.add_argument("--locale-headers", type=Path)
    parser.add_argument("--url", type=Path)
    args = parser.parse_args()
    if args.url and not args.locale_headers:
        parser.error("--url needs --locale-headers for Objective-C interop")
    with tempfile.TemporaryDirectory() as work:
        check(args.thin, Path(work), args.uuid, args.locale_headers, args.url)
