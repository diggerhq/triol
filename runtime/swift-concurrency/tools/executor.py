"""Select Swift's dispatch_async_f fallback on R02 without changing the import."""
import json
from pathlib import Path
import sys

source = Path(sys.argv[1]) / "DispatchGlobalExecutor.cpp"
out = Path(sys.argv[2])
text = source.read_text()
call = "dispatch_async_swift_job(queue, job, qos);"
if text.count(call) != 1:
    sys.exit("Review Swift job submission against the R02 interface")
start = text.rindex("#if defined(__APPLE__)", 0, text.index(call))
end = text.index("#endif", text.index(call)) + len("#endif")
if not text[end:].lstrip().startswith("dispatch_async_f(queue, job,"):
    sys.exit("No upstream dispatch_async_f fallback")
# Preserve line numbers, upstream notices and the separate timer availability check.
adapted = out / source.name
adapted.write_text(text[:start] + "\n" * text[start:end].count("\n") + text[end:])
overlay = {"version": 0, "use-external-names": False, "roots": [
    {"type": "file", "name": str(source), "external-contents": str(adapted)}
]}
(out / "executor.json").write_text(json.dumps(overlay))
