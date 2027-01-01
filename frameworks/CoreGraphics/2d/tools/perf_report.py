"""Q01: join the CG and Cairo fill-rate runs into one perf row. Original code (Q01).
Usage: perf_report.py CG.json CAIRO.json|missing OUT.json
The only gate is the bench work guard, plus a floor of 1 canvas Mpix/s per
workload. The floor catches pathological (e.g. quadratic) regressions and is
not a speed target; the numbers vary with the host."""
import json, os, platform, sys

cg_path, cairo_path, out_path = sys.argv[1:]
cg = json.load(open(cg_path))
cairo = json.load(open(cairo_path)) if os.path.exists(cairo_path) else None
ref = {w["name"]: w["mpix_per_s"] for w in cairo["workloads"]} if cairo else {}
FLOOR = 1.0
rows, bad = [], []
for w in cg["workloads"]:
    c = ref.get(w["name"])
    rows.append({"name": w["name"], "cg_mpix_per_s": w["mpix_per_s"], "cg_ms_per_frame": w["ms_per_frame"],
                 "cairo_mpix_per_s": c, "cg_over_cairo": round(w["mpix_per_s"] / c, 4) if c else None,
                 "guard": w["guard"]})
    if w["guard"] != "pass" or w["mpix_per_s"] < FLOOR:
        bad.append(w["name"])
res = {"v": 0, "host": {"machine": platform.machine(), "system": platform.system(), "cpus": os.cpu_count()},
       "canvas": cg["canvas"], "unit": cg["unit"], "floor_mpix_per_s": FLOOR,
       "cairo_version": cairo["cairo_version"] if cairo else None, "workloads": rows,
       "status": "fail" if bad else "pass"}
json.dump(res, open(out_path, "w"), indent=1)
print("perf: " + ", ".join(f"{r['name']} {r['cg_mpix_per_s']:.0f}" + (f" ({r['cg_over_cairo']:.2f}x cairo)" if r["cg_over_cairo"] else "")
                          for r in rows) + f" canvas Mpix/s -> {res['status']}")
sys.exit(1 if bad else 0)
