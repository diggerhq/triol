"""Generate borrowed N04 views from original synthetic plist dictionaries."""
import json
import pathlib
import plistlib
import subprocess
import sys

data = json.loads(pathlib.Path("tests/vector.json").read_text())
assert data["v"] == 0
build = pathlib.Path(sys.argv[1])


def node(value, key=None):
    fields = [] if key is None else [".key=" + json.dumps(key)]
    if isinstance(value, str):
        fields += [".kind=STRING", ".text=" + json.dumps(value)]
    else:
        if isinstance(value, dict):
            fields.append(".kind=DICT")
            children = [node(v, k) for k, v in value.items()]
        else:
            fields.append(".kind=ARRAY")
            children = [node(v) for v in value]
        fields += [f".count={len(children)}",
                   ".children=(const Value[]){" + ",".join(children) + "}"]
    return "{" + ",".join(fields) + "}"


if len(sys.argv) == 2:
    with (build / "views.h").open("w") as out:
        print("static const Value infos[] = {", file=out)
        for app in data["apps"]:
            path = "/Applications/" + app["CFBundleName"] + ".app"
            print(node(plistlib.loads(plistlib.dumps(app)), path), file=out, end=",\n")
        print("};", file=out)
else:
    for args, code, output, *errors in data["cases"]:
        p = subprocess.run([build / "open", *args], capture_output=True, text=True)
        expected = output + "\n" if output else ""
        if (p.returncode != code or p.stdout != expected or
                (errors[0] not in p.stderr if errors else p.stderr != "")):
            raise SystemExit(f"unexpected result {p!r}")
        print("open", args, code, repr(p.stdout or p.stderr))
