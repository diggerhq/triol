"""Independent fixture writer. The standalone Info double uses key=value lines."""
import json
import pathlib
import plistlib
import sys

v = json.loads(pathlib.Path("tests/vector.json").read_text())
root = pathlib.Path(sys.argv[1])
base = root / "Contents"
for lang, text in v["resources"].items():
    folder = base / "Resources" / (lang + ".lproj")
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "hello.txt").write_text(text)
(root / "cases").write_text("".join(",".join(tags) + ":" + text + "\n"
                                   for tags, text in v["cases"]))
if len(sys.argv) == 3:
    (base / "Info.plist").write_bytes(plistlib.dumps(v["info"], fmt=plistlib.FMT_BINARY))
else:
    (base / "Info.plist").write_text("".join(f"{k}={s}\n" for k, s in v["info"].items()))
