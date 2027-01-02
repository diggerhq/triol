"""Check the extra AE exports dynamically requested by Foundation."""
import argparse
from pathlib import Path
import re
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.apple_events import AE, CARBON, CC, EVENTS, FLAT, RESOURCES
from link.check import digest, measure, output
from link.onyx import diagnostic, require, verify

HANDLERS = {"_AEInstallEventHandler", "_AERemoveEventHandler"}
RECEIVER = set("""_CFBundleGetIdentifier _CFBundleGetMainBundle _CFRunLoopGetMain
_CFRunLoopPerformBlock _CFRunLoopWakeUp __xpc_type_connection _atoi _dispatch_async
_kCFRunLoopCommonModes _xpc_connection_create _xpc_dictionary_set_value _xpc_endpoint_create""".split())


def check_requests(source, client, direct):
    requested = set(re.findall(r'dlsym\(h, "([A-Za-z0-9_]+)"\)', source))
    require("Foundation handler requests", len(requested), 5)
    require("probe requests", set(re.findall(r'dlsym\(ae, "([A-Za-z0-9_]+)"\)', client)), requested)
    require("missing dynamic handlers", {"_" + n for n in requested} - direct, set())


def run(src, base, work):
    work.mkdir()
    require("baseline AE imports", digest(base/"AE.flat"), FLAT[AE])
    require("baseline AE exports", set((base/"AE.api").read_text().splitlines()), EVENTS)
    inputs = shlex.split((base/"AE.inputs").read_text())
    require("AE link options", inputs[3:], ["-dead_strip", "-exported_symbols_list",
                                           str(base/"AE.api"), str(base/"CarbonCore")])
    api = work/"AE.api"
    api.write_text("\n".join(sorted(EVENTS | HANDLERS)) + "\n")
    inputs[5] = str(api)
    info, direct, binds = diagnostic(work, AE, inputs, [], ("1", "1"))
    require("handler exports", direct, EVENTS | HANDLERS)
    client = Path(__file__).with_suffix(".c")
    manager = src/"darling-foundation/src/NSAppleEventManagerHandlers.m"
    check_requests(manager.read_text(), client.read_text(), direct)
    verify(info, binds, {n for n, _, _ in binds}, [(CC, CARBON | RESOURCES, 13)])
    expected = set((base/"AE.flat").read_text().splitlines()) | RECEIVER
    require("receiver imports", sorted((work/"AE.flat").read_text().splitlines()), sorted(expected))
    (work/"AE.inputs").write_text(shlex.join(inputs) + "\n")

    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = ["-DDARLING", *measure.header_map(str(src), str(work), profile)]
    obj = work/"ae_handlers.o"
    subprocess.run(measure.command(str(src), str(work), profile, None, "clang",
                                   str(client), str(obj), flags), check=True)
    require("handler client", set(output("llvm-nm", "-u", obj)),
            {"_dlopen", "_dlsym", "_dlclose", "_AEGetEventHandler"})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
