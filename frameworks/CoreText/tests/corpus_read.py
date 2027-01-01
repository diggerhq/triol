"""Shared reader for tests/corpus/corpus.txt (see the header of that file)."""

def read(path):
    cases, cur = [], None
    font = size = cascade = None
    for raw in open(path, encoding="utf-8"):
        line = raw.rstrip("\n")
        if line.startswith("#") or not line.strip():
            continue
        if line.startswith("case "):
            cur = {"id": line[5:], "pieces": []}
            font = size = cascade = None
        elif line.startswith("p "):
            head, text = line[2:].split("| ", 1)
            f = dict(kv.split("=", 1) for kv in head.split())
            if "font" in f:
                font, s = f["font"].rsplit("@", 1)
                size = float(s)
            cur["pieces"].append({"text": text, "font": font, "size": size,
                                  "run": f.get("run", font), "level": int(f["level"]),
                                  "kern": float(f.get("kern", 0))})
        elif line == "end":
            cases.append(cur)
    return cases
