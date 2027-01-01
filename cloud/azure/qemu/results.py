"""AZ01: write results.json from the Azure run's evidence (host.json, VM meta, A08 records)."""
import json, os, sys

ev, price = sys.argv[1], float(sys.argv[2])
az_t = open(f"{ev}/azure.ticket").read().strip()
ci_t = open(f"{ev}/ci.ticket").read().strip()
host = json.load(open(f"{ev}/azure-{az_t}/host.json"))
meta = json.load(open(f"{ev}/azure-{az_t}/vm.json"))
az = json.load(open(f"{ev}/azure-{az_t}.bundle/run.json"))
ci = json.load(open(f"{ev}/ci-{ci_t}/run.json"))

def t0(rec):
    serial = b"".join(bytes.fromhex(e[2]) for e in rec["events"] if e[0] == "serial")
    lines = serial.decode(errors="replace").splitlines()
    return [l.replace(rec["challenge"], "CHALLENGE") for l in lines if l.startswith("T0 ")]

minutes = (meta["deleted_at"] - meta["created_at"]) / 60
out = {
    "v": 0, "ticket": "AZ01",
    "vm": {"size": meta["size"], "region": meta["region"], "resource_group": meta["rg"], "image": meta["image"],
           "os": host["os"], "kernel": host["uname"], "vcpus": host["nproc"]},
    "accel": host["accel"], "kvm_dev": host["kvm_dev"], "kvm_usable": host["kvm_usable"], "qemu": host["qemu"],
    "wall_seconds": {"vm_lifetime": meta["deleted_at"] - meta["created_at"], **host["seconds"]},
    "cost_usd": {"vm_minutes": round(minutes, 1), "price_per_hour": price,
                 "estimate": round(minutes / 60 * price, 4),
                 "note": "retail Linux price; OS disk and public IP for the same minutes add < $0.01"},
    "check_sh": "pass" if host["check_rc"] == 0 else f"fail ({host['check_rc']})",
    "t0_verdict": az["verdict"],
    "azure_ticket": az_t, "ci_ticket": ci_t,
    "t0_matches_ci": t0(az) == t0(ci) and bool(t0(az)),
    "vm_gone": meta["resources_left"] == [],
}
json.dump(out, open(os.path.join(os.path.dirname(ev), "results.json"), "w"), indent=1)
print(json.dumps(out, indent=1))
