"""Compare the shipped base's ABI facts (Darling) with the comparator's (swift-corelibs).

args: DARLING_FACTS COMPARATOR_FACTS
Every fact both vectors carry must agree; runtime ids are compared on the
type names both pin. A disagreement fails (and goes to the coordinator before
any base change). Dispatch-site counts differ by design and are reported only.
"""
import json, sys

SHARED = ["type_id_field", "init_cfinfo_64", "string_flag_bits",
          "string_inline_field", "string_inline_values", "class_table_size"]

d, c = (json.load(open(p)) for p in sys.argv[1:3])
bad = []
for k in SHARED:
    if k not in d or k not in c:
        bad.append(f"{k}: missing from {'darling' if k not in d else 'comparator'}")
    elif d[k] != c[k]:
        bad.append(f"{k}: darling {d[k]} != comparator {c[k]}")
common = sorted(set(d["runtime_ids"]) & set(c["runtime_ids"]))
for t in common:
    if d["runtime_ids"][t] != c["runtime_ids"][t]:
        bad.append(f"runtime id {t}: darling {d['runtime_ids'][t]} != comparator {c['runtime_ids'][t]}")
if len(common) < 5:
    bad.append(f"only {len(common)} runtime ids in common")
for b in bad:
    print("R03 compare bases: " + b)
if bad:
    print("R03 compare bases: FAIL")
    sys.exit(1)
print(f"R03 compare bases: PASS ({len(SHARED)} facts, {len(common)} shared type ids; "
      f"objc dispatch sites darling {d.get('objc_dispatch_sites')} vs comparator {c.get('objc_dispatch_sites')}, info only)")
