"""Independently reproduce dynamic.tsv with CPython 3.12+ (PEP 669)."""
import hashlib
import inspect
import json
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from scan import acquire, calls, macho, write


def capture(img, digest):
    # Observe the upstream append line without changing the reader or its result.
    lines, start = inspect.getsourcelines(calls._sweep)
    emit, = (start+i for i, line in enumerate(lines) if "out.append((site," in line)
    rows = []
    monitor = sys.monitoring
    tool = monitor.PROFILER_ID

    def observe(code, line):
        if line != emit:
            return monitor.DISABLE
        scope = sys._getframe(1).f_locals
        if not scope["name"] and scope["site"] == "objc-call":
            kind, detail = scope["tgt"]
            arg, target = "objc2", "-"
            if kind == "thunk":
                lang, reg = detail
                arg, target = f"{lang}{reg}", hex(scope["r"][1])
            rows.append((hex(scope["pc"]), arg, digest, target))

    monitor.use_tool_id(tool, "dynamic-site-audit")
    try:
        monitor.register_callback(tool, monitor.events.LINE, observe)
        monitor.set_local_events(tool, calls._sweep.__code__, monitor.events.LINE)
        result = calls.scan_image(img)
    finally:
        monitor.set_local_events(tool, calls._sweep.__code__, 0)
        monitor.register_callback(tool, monitor.events.LINE, None)
        monitor.free_tool_id(tool)
    # scan_image discards its first sweep when it discovers thunks.
    count = result.count(("objc-call", None))
    return rows[-count:] if count else []


if __name__ == "__main__":
    cache = acquire.default_cache()
    acquire.check_cache(cache)
    with open(acquire.CORPUS) as f:
        app = next(e for e in json.load(f)["apps"] if e["id"] == "iterm2")
    with zipfile.ZipFile(acquire.fetch(app, cache)) as archive:
        data = archive.read("iTerm.app/Contents/MacOS/iTerm2")
    rows = capture(calls.Image(data, macho), hashlib.sha256(data).hexdigest())
    write("dynamic.tsv", ("pc", "argument", "sha256", "target"), rows, check=True)
    print(f"Matched {len(rows)} upstream dynamic sites")
