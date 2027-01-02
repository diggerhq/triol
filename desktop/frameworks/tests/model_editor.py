"""Test configuration only: an original in-process fake of a document editor.

It follows the H04 workflow steps so the harness and its negative controls can
be exercised without a guest. Its observations carry guest=False, so the
harness can never grade it as a pass. Mutations model real bugs:
  drop-key      the last typed key is lost before save
  stale-reopen  reopen shows an empty untitled document
  bad-exit      quit exits 1
  trap          the save step hits a T0 UNSUPPORTED trap
  flaky         every other run drops a key
"""
import hashlib
import os
import tempfile

_count = {"n": 0}


def run(workflow, mutate=None):
    _count["n"] += 1
    d = tempfile.mkdtemp(prefix="h04-model-")
    path = os.path.join(d, workflow["file"])
    steps = [{"step": "launch", "facts": {"windows": 1, "front_title": "untitled"}}]
    text = ""
    for ch in workflow["text"]:
        text += ch
    if mutate == "drop-key" or (mutate == "flaky" and _count["n"] % 2 == 0):
        text = text[:-1]
    steps.append({"step": "type", "facts": {"text": text}})
    if mutate == "trap":
        steps.append({"step": "save", "unsupported": "NSSavePanel -beginSheetModalForWindow:completionHandler:"})
    else:
        with open(path, "wb") as f:
            f.write(text.encode())
        data = open(path, "rb").read()
        steps.append({"step": "save", "facts": {"front_title": workflow["file"],
                                                 "file_sha256": hashlib.sha256(data).hexdigest(),
                                                 "file_bytes": len(data)}})
    code = 1 if mutate == "bad-exit" else 0
    steps.append({"step": "quit", "facts": {"exit_status": code, "running": False}})
    if mutate == "stale-reopen" or mutate == "trap":
        steps.append({"step": "reopen", "facts": {"front_title": "untitled", "text": ""}})
    else:
        steps.append({"step": "reopen", "facts": {"front_title": workflow["file"],
                                                   "text": open(path, "rb").read().decode()}})
    steps.append({"step": "quit2", "facts": {"exit_status": 0, "running": False}})
    return {"target": "model", "guest": False, "app_sha256": None, "steps": steps}
