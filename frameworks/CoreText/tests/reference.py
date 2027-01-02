#!/usr/bin/env python3
"""Independent reference layout for the Q03 corpus.

Shares no code with the C implementation: run boundaries and bidi levels come from the
corpus annotations, each run is shaped by the stock `hb-shape` CLI (HarfBuzz, cluster
level 2 = characters, unhinted font units), runs are reordered with UAX #9 rule L2,
and units are converted to points with size/upem.
usage: reference.py <corpus.txt> <font-dir>"""
import json, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import corpus_read

def ps_names(fontdir):
    out = {}
    for f in sorted(os.listdir(fontdir)):
        p = os.path.join(fontdir, f)
        info = subprocess.run(["hb-info", p], capture_output=True, text=True, check=True).stdout
        ps = upem = None
        for l in info.splitlines():
            if l.startswith("Postscript name:"):
                ps = l.split(":", 1)[1].strip()
            if l.startswith("Units-Per-EM:"):
                upem = int(l.split(":", 1)[1].strip())
        out.setdefault(ps, (p, upem))
    return out

def u16len(s):
    return len(s.encode("utf-16-le")) // 2

def shape(path, text, before, after, rtl):
    cmd = ["hb-shape", "--output-format=json", "--cluster-level=2", "--no-glyph-names",
           "--direction=" + ("rtl" if rtl else "ltr"), "--language=en",
           "--text-before=" + before, "--text-after=" + after, path, "--text=" + text]
    return json.loads(subprocess.run(cmd, capture_output=True, text=True, check=True).stdout)

def main():
    corpus, fontdir = sys.argv[1], sys.argv[2]
    fonts = ps_names(fontdir)
    res = []
    for case in corpus_read.read(corpus):
        # Merge adjacent pieces that one run would cover.
        runs = []
        for p in case["pieces"]:
            k = (p["run"], p["size"], p["level"], p["kern"])
            if runs and runs[-1]["k"] == k:
                runs[-1]["text"] += p["text"]
            else:
                runs.append({"k": k, "text": p["text"]})
        full = "".join(r["text"] for r in runs)
        off = 0
        for r in runs:
            r["start"] = off
            off += len(r["text"])
        out = []
        for r in runs:
            ps, size, level, kern = r["k"]
            path, upem = fonts[ps]
            s = size / upem
            before, after = full[:r["start"]], full[r["start"] + len(r["text"]):]
            gl = shape(path, r["text"], before, after, level % 2 == 1)
            # cluster values are code point indices into the run text; convert to UTF-16
            # indices into the whole line.
            base = u16len(before)
            cp2u = [base + u16len(r["text"][:i]) for i in range(len(r["text"]) + 1)]
            out.append({"font": ps, "size": size, "rtl": level % 2 == 1, "level": level,
                        "range": [base, u16len(r["text"])],
                        "glyphs": [g["g"] for g in gl], "idx": [cp2u[g["cl"]] for g in gl],
                        "off": [[g["dx"] * s, g["dy"] * s] for g in gl],
                        "adv": [[g["ax"] * s + kern, g["ay"] * s] for g in gl]})
        # Rule L2 on whole runs.
        levels = [r["level"] for r in out]
        if levels:
            lowest_odd = min([l for l in levels if l % 2] or [max(levels) + 1])
            for lv in range(max(levels), lowest_odd - 1, -1):
                i = 0
                while i < len(out):
                    if out[i]["level"] < lv:
                        i += 1
                        continue
                    j = i
                    while j < len(out) and out[j]["level"] >= lv:
                        j += 1
                    out[i:j] = out[i:j][::-1]
                    i = j
        pen = 0.0
        for r in out:
            r["pos"] = []
            for (dx, dy), (ax, ay) in zip(r.pop("off"), r["adv"]):
                r["pos"].append([pen + dx, dy])
                pen += ax
            del r["level"]
        res.append({"case": case["id"], "width": pen, "runs": out})
    json.dump(res, sys.stdout, indent=0)
    print()

main()
