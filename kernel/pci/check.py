#!/usr/bin/env python3
"""EC01 guest grader: boot the guest on QEMU virt (ACPI, no device tree) with
two PCIe root ports, an NVMe and a virtio-net-pci function, and compare every
`TIROL PCI` record with QEMU's own view of the bus (QMP query-pci, the same
data as HMP `info pci`, which is saved as evidence) after the guest has
programmed it. MSI-X vector counts are compared with the counts the device
properties below ask QEMU for. Negative controls mutate the firmware tables
through the input page and must end in the named refusal, not a hang.
"""
import argparse
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import time

MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2") + ",gic-version=3,virtualization=off,secure=off"
BASE = ["-cpu", "max", "-accel", "tcg", "-m", "512M", "-smp", "1", "-display", "none",
        "-monitor", "none", "-nic", "none", "-no-reboot"]
INPUT_ADDR = 0x41000000
NVME_VECTORS = 9
NET_VECTORS = 3
ROOT_PORT_VECTORS = 1
DEVICES = ["-device", "pcie-root-port,id=rp0,chassis=1,slot=0",
           "-device", f"nvme,bus=rp0,serial=ec01,msix_qsize={NVME_VECTORS}",
           "-device", "pcie-root-port,id=rp1,chassis=2,slot=1",
           "-device", f"virtio-net-pci,bus=rp1,vectors={NET_VECTORS}"]
# (vendor, device) -> expected MSI-X table size
MSIX = {(0x1b36, 0x0010): NVME_VECTORS, (0x1af4, 0x1041): NET_VECTORS,
        (0x1b36, 0x000c): ROOT_PORT_VECTORS}

# virt routes INTx pin P (0 = A) of root-bus slot S to SPI 3 + (S + P) % 4,
# INTID 35 + ..., through _PRT link devices L000-L003 (hw/arm/virt-acpi-build.c).
def virt_gsi(slot, pin=0):
    return 35 + (slot + pin) % 4


def nvme_intx(pci):
    """no-its: the NVMe's INTA, swizzled through its root port (device 0
    below it, so unchanged), must arrive as that port slot's SPI."""
    nvme, port = nvme_and_port(pci)
    return [f"TIROL PCI IRQ DELIVERED {nvme} intx pin=A intid={virt_gsi(port['slot'])} "
            "identify_vid=0x1b36", "T0 BOOT 14"]


def nvme_and_port(pci):
    for b in pci:
        for d in b["devices"]:
            for c in d.get("pci_bridge", {}).get("devices", []):
                if (c["id"]["vendor"], c["id"]["device"]) == (0x1b36, 0x0010):
                    return f"{c['bus']:02x}:{c['slot']:02x}.{c['function']}", d
    raise Fail("no NVMe below a root port in query-pci")


# case -> (mode byte, expected last records, or a function of query-pci)
NEGATIVE = {
    "mcfg-over-ram": ("r", ["TIROL PCI FAIL MCFG_OVERLAPS_RAM MCFG 0x40000000",
                            "T0 PANIC pci MCFG_OVERLAPS_RAM"]),
    "bar-no-fit": ("w", ["TIROL PCI FAIL BAR_NO_FIT 01:00.0 bar=0 size=0x4000 "
                         "window=0x10000000-0x10000fff of=00:01.0",
                         "T0 PANIC pci BAR_NO_FIT"]),
    "mcfg-bus-range": ("b", ["TIROL PCI FAIL CRS_BUS_RANGE DSDT 0x4010000000",
                             "T0 PANIC pci CRS_BUS_RANGE"]),
    # Not a failure: a platform without MCFG (Azure Arm64) boots with no PCI.
    "no-mcfg": ("m", ["TIROL PCI NONE reason=NO_MCFG", "T0 BOOT 14"]),
    # Not a failure: a GIC without an ITS (Azure Arm64) falls back to INTx,
    # and the NVMe's completion must still arrive, on its _PRT GSI.
    "no-its": ("i", nvme_intx),
    "iort-no-mapping": ("o", ["TIROL PCI FAIL IORT_NO_MAPPING 00:01.0",
                              "T0 PANIC pci IORT_NO_MAPPING"]),
    # DeviceIDs off by one: MSIs are dropped by the ITS, and the delivery
    # test must say so rather than pass on setup alone.
    "iort-wrong-devid": ("d", ["TIROL PCI FAIL LPI_NOT_DELIVERED 01:00.0",
                               "T0 PANIC pci LPI_NOT_DELIVERED"]),
}


class Fail(Exception):
    pass


class Qmp:
    def __init__(self, path, deadline):
        end = time.time() + deadline
        while True:
            try:
                self.s = socket.socket(socket.AF_UNIX)
                self.s.connect(path)
                break
            except OSError:
                if time.time() > end:
                    raise Fail("QMP socket never appeared")
                time.sleep(0.1)
        self.f = self.s.makefile("rw")
        self.f.readline()
        self.cmd("qmp_capabilities")

    def cmd(self, c, **args):
        self.f.write(json.dumps({"execute": c, "arguments": args}) + "\n")
        self.f.flush()
        while True:
            r = json.loads(self.f.readline())
            if "error" in r:
                raise Fail(f"QMP {c}: {r['error']}")
            if "return" in r:
                return r["return"]


def run(qemu, elf, mode, out, case, deadline=60, devices=DEVICES):
    d = tempfile.mkdtemp(prefix="ec01-")
    page = os.path.join(d, "page.bin")
    with open(page, "wb") as f:
        f.write(b"PCI-MODE" + mode.encode() + b"\0" * 7)
    serial = os.path.join(d, "serial.txt")
    sock = os.path.join(d, "qmp.sock")
    cmd = [qemu, "-machine", MACHINE, *BASE, "-kernel", elf, *devices,
           "-serial", f"file:{serial}", "-qmp", f"unix:{sock},server=on,wait=off",
           "-device", f"loader,file={page},addr={INPUT_ADDR:#x},force-raw=on"]
    t0 = time.time()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    pci = hmp = None
    try:
        q = Qmp(sock, 10)
        lines = []
        while time.time() - t0 < deadline:
            with open(serial, errors="replace") as f:
                text = f.read()
            lines = text.splitlines()
            if text.endswith("\n") and any(l.startswith(("T0 BOOT", "T0 PANIC")) for l in lines):
                break
            if p.poll() is not None:
                break
            time.sleep(0.2)
        else:
            raise Fail(f"{case}: no T0 BOOT or T0 PANIC within {deadline}s (hang)")
        pci = q.cmd("query-pci")
        hmp = q.cmd("human-monitor-command", **{"command-line": "info pci"})
    finally:
        p.kill()
        p.wait()
    wall = time.time() - t0
    with open(os.path.join(out, f"serial-{case}.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")
    return lines, pci, hmp, wall


def flatten(buses):
    """query-pci -> {bdf: device dict}."""
    out = {}

    def walk(devs):
        for d in devs:
            bdf = f"{d['bus']:02x}:{d['slot']:02x}.{d['function']}"
            out[bdf] = d
            if "pci_bridge" in d:
                walk(d["pci_bridge"].get("devices", []))

    for b in buses:
        walk(b["devices"])
    return out


def records(lines):
    fns, bars, bridges, msix = {}, {}, {}, {}
    for l in lines:
        w = l.split()
        if l.startswith("TIROL PCI FN "):
            v, d = w[4].split(":")
            kv = dict(x.split("=") for x in w[5:])
            fns[w[3]] = (int(v, 16), int(d, 16), int(kv["class"], 16))
        elif l.startswith("TIROL PCI BAR "):
            kv = dict(x.split("=") for x in w[6:] if "=" in x)
            bars[(w[3], int(w[4]))] = (w[5], "pref" in w, int(kv["size"], 16), int(kv["addr"], 16))
        elif l.startswith("TIROL PCI BRIDGE "):
            kv = dict(x.split("=") for x in w[4:])
            bridges[w[3]] = kv
        elif l.startswith("TIROL PCI MSIX "):
            msix[w[3]] = int(w[4].split("=")[1])
    return fns, bars, bridges, msix


def rng(r):
    return "-" if r["base"] > r["limit"] else f"{r['base']:#x}-{r['limit']:#x}"


def grade_positive(lines, pci):
    if not lines or lines[-1] != "T0 BOOT 14":
        raise Fail(f"positive: last line {lines[-1:]!r}, want T0 BOOT 14")
    if "TIROL PCI FIRMWARE dtb=erased" not in lines[0]:
        raise Fail("positive: the guest did not erase the device tree first")
    want = flatten(pci)
    fns, bars, bridges, msix = records(lines)
    if set(fns) != set(want):
        raise Fail(f"functions: guest {sorted(fns)} QEMU {sorted(want)}")
    n = 0
    for bdf, d in want.items():
        v, dev, cls = fns[bdf]
        if (v, dev) != (d["id"]["vendor"], d["id"]["device"]):
            raise Fail(f"{bdf}: id {v:04x}:{dev:04x} QEMU {d['id']}")
        if cls >> 8 != d["class_info"]["class"]:
            raise Fail(f"{bdf}: class {cls:06x} QEMU {d['class_info']}")
        qbars = {r["bar"]: r for r in d["regions"]}
        gbars = {i: b for (f, i), b in bars.items() if f == bdf}
        if set(qbars) != set(gbars):
            raise Fail(f"{bdf}: BARs guest {sorted(gbars)} QEMU {sorted(qbars)}")
        for i, r in qbars.items():
            kind, pref, size, addr = gbars[i]
            if size != r["size"]:
                raise Fail(f"{bdf} bar {i}: size {size:#x} QEMU {r['size']:#x}")
            if (kind == "io") != (r["type"] == "io") or pref != r.get("prefetch", False):
                raise Fail(f"{bdf} bar {i}: kind {kind} pref={pref} QEMU {r}")
            if kind == "mem64" and not r.get("mem_type_64"):
                raise Fail(f"{bdf} bar {i}: guest says 64-bit, QEMU not")
            # The guest leaves expansion ROMs disabled; QEMU reports -1.
            qa = r["address"]
            if kind == "rom":
                if qa != -1:
                    raise Fail(f"{bdf} ROM decoding at {qa:#x}, guest left it off")
            elif qa != addr:
                raise Fail(f"{bdf} bar {i}: guest {addr:#x} QEMU decodes at {qa:#x}")
            n += 1
        if "pci_bridge" in d:
            b = d["pci_bridge"]["bus"]
            g = bridges.get(bdf)
            if g is None:
                raise Fail(f"{bdf}: QEMU bridge, guest has no BRIDGE record")
            if g["bus"] != f"{b['secondary']}-{b['subordinate']}":
                raise Fail(f"{bdf}: buses {g['bus']} QEMU {b['secondary']}-{b['subordinate']}")
            for k, q in (("io", "io_range"), ("mem", "memory_range"), ("pref", "prefetchable_range")):
                if g[k] != rng(b[q]):
                    raise Fail(f"{bdf}: {k} window {g[k]} QEMU {rng(b[q])}")
        exp = MSIX.get((v, dev))
        if exp is not None and msix.get(bdf) != exp:
            raise Fail(f"{bdf}: MSI-X vectors {msix.get(bdf)} want {exp}")
    irq = grade_its(lines, want, msix)
    return {"functions": len(want), "bars": n, "bridges": len(bridges), "msix": msix, **irq}


def grade_its(lines, want, msix):
    """Every MSI-X function mapped through the ITS with DeviceID = RID (QEMU's
    IORT is an identity map), disjoint LPI ranges of the right size, and the
    NVMe's admin completion delivered as the first of its LPIs."""
    gic = [l for l in lines if l.startswith("TIROL PCI IRQ GIC ")]
    if len(gic) != 1 or not gic[0].endswith(" its=1 iort=1 mode=its"):
        raise Fail(f"irq: GIC record {gic!r}, want one ITS, mode=its")
    mapped, used = {}, set()
    for l in lines:
        if l.startswith("TIROL PCI MSI "):
            w = l.split()
            kv = dict(x.split("=") for x in w[4:])
            bus, rest = w[3].split(":")
            dev, fn = rest.split(".")
            rid = int(bus, 16) << 8 | int(dev, 16) << 3 | int(fn)
            if int(kv["devid"], 16) != rid:
                raise Fail(f"irq: {w[3]} DeviceID {kv['devid']} want RID {rid:#x}")
            a, b = (int(x) for x in kv["lpi"].split("-"))
            lpis = set(range(a, b + 1))
            if a < 8192 or lpis & used:
                raise Fail(f"irq: {w[3]} LPIs {kv['lpi']} overlap or below 8192")
            used |= lpis
            mapped[w[3]] = (int(kv["vectors"]), a)
    if {k: v for k, (v, _) in mapped.items()} != msix:
        raise Fail(f"irq: mapped {mapped} but MSI-X functions {msix}")
    nvme = next(b for b, d in want.items() if (d["id"]["vendor"], d["id"]["device"]) == (0x1b36, 0x0010))
    rec = f"TIROL PCI IRQ DELIVERED {nvme} msix vector=0 intid={mapped[nvme][1]} identify_vid=0x1b36"
    if rec not in lines:
        raise Fail(f"irq: no {rec!r}")
    return {"lpis": len(used), "delivered": rec}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("out")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    qemu = os.environ.get("QEMU", "qemu-system-aarch64")
    version = subprocess.run([qemu, "--version"], capture_output=True, text=True).stdout.splitlines()[0]
    results = {}
    ok = True
    try:
        lines, pci, hmp, wall = run(qemu, a.elf, "n", a.out, "boot")
        with open(os.path.join(a.out, "qemu-info-pci.txt"), "w") as f:
            f.write(hmp)
        with open(os.path.join(a.out, "qemu-query-pci.json"), "w") as f:
            json.dump(pci, f, indent=1)
        detail = grade_positive(lines, pci)
        results["boot"] = {"result": "pass", "wall_s": round(wall, 2), **detail}
        print(f"PASS boot: {detail['functions']} functions, {detail['bars']} BARs and "
              f"{detail['bridges']} bridges match QEMU query-pci; MSI-X {detail['msix']}; "
              f"{detail['lpis']} LPIs mapped; {detail['delivered']}")
    except Fail as e:
        ok = False
        results["boot"] = {"result": "fail", "why": str(e)}
        print(f"FAIL boot: {e}")
    for name, (mode, want) in NEGATIVE.items():
        try:
            lines, qpci, _, wall = run(qemu, a.elf, mode, a.out, name)
            if callable(want):
                want = want(qpci)
            if lines[-len(want):] != want:
                raise Fail(f"last lines {lines[-len(want):]!r}, want {want!r}")
            results[name] = {"result": "pass", "wall_s": round(wall, 2), "record": want[0]}
            print(f"PASS {name}: {want[0]}")
        except Fail as e:
            ok = False
            results[name] = {"result": "fail", "why": str(e)}
            print(f"FAIL {name}: {e}")
    with open(os.path.join(a.out, "results.json"), "w") as f:
        json.dump({"ticket": "EC01", "qemu": version, "machine": MACHINE,
                   "devices": DEVICES, "cases": results}, f, indent=1)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
