#!/usr/bin/env python3
"""F10 QEMU checks. Usage: check.py <guest-elf> --out <dir> [--expect-leak] | check.py --self-test

The guest runs the F10 stack on one virtio-net NIC and the fixture hosts on a second; both
sit on a QEMU hub with no host backend. The verdict comes from the host side:

- argv: only `hubport` netdevs; every host-facing backend (user, tap, socket, stream, dgram,
  vde, bridge, l2tpv3, vhost) and hostfwd/guestfwd is refused before QEMU starts.
- sockets: while QEMU runs, its open file descriptors are matched against the host's
  inet socket tables; any TCP/UDP/raw socket fails the run.
- capture: QEMU's filter-dump records every frame on the client's port. This script parses
  it itself: each frame the client sent must be ARP for, or UDP to, a fixture address, and
  the capture must hold the DNS answer and the 200 response.
- serial: the guest's case lines must all pass and its frame count must match the capture.

--expect-leak runs the leak-policy negative control: the checks above must catch it.
"""
import argparse
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
import time

QEMU = os.environ.get("QEMU", "qemu-system-aarch64")
MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2")
CLIENT_MAC = bytes.fromhex("525400880002")
FIXTURE_MAC = bytes.fromhex("525400880001")
FIXTURE_IPS = {bytes([10, 0, 88, 1]), bytes([10, 0, 88, 9])}
CLIENT_IP = bytes([10, 0, 88, 2])
BACKENDS = re.compile(r"\b(user|tap|socket|stream|dgram|vde|bridge|l2tpv3|vhost-user|vhost-vdpa|netmap|af-xdp|passt)\b|hostfwd|guestfwd|smb=|tftp=|(^|\s)-(nic|net|virtfs|fsdev|chardev)(\s|$)|virtiofs|9p")
CASES = ["default-off", "loopback-request", "loopback-errors", "segment-request",
         "dns-failures", "segment-timeout", "denied"]


class Fail(Exception):
    pass


def need(cond, msg):
    if not cond:
        raise Fail(msg)


def guard(argv):
    """Refuse anything that could connect the guest to the host or its network."""
    for i, a in enumerate(argv):
        if a == "-netdev":
            kind = argv[i + 1].split(",")[0]
            need(kind == "hubport", f"netdev backend {kind!r} is not isolated")
    joined = " ".join(argv)
    need(not BACKENDS.search(joined), f"host-facing option in argv: {joined}")


def qemu_argv(elf, pcap):
    a = [QEMU, "-machine", f"{MACHINE},gic-version=3,virtualization=off,secure=off",
         "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "256M", "-display", "none",
         "-nodefaults", "-no-reboot", "-serial", "stdio", "-monitor", "none",
         "-global", "virtio-mmio.force-legacy=false",
         "-netdev", "hubport,id=client,hubid=0",
         "-object", f"filter-dump,id=cap,netdev=client,file={pcap}",
         "-device", "virtio-net-device,netdev=client,mac=52:54:00:88:00:02",
         "-netdev", "hubport,id=fixture,hubid=0",
         "-device", "virtio-net-device,netdev=fixture,mac=52:54:00:88:00:01",
         "-kernel", elf]
    guard(a)
    return a


def inet_inodes():
    found = {}
    for t in ("tcp", "tcp6", "udp", "udp6", "raw", "raw6", "udplite", "udplite6"):
        try:
            rows = open(f"/proc/net/{t}").read().splitlines()[1:]
        except OSError:
            continue
        for r in rows:
            f = r.split()
            if len(f) > 9:
                found[f[9]] = t
    return found


def socket_inodes(pid):
    out = set()
    try:
        for fd in os.listdir(f"/proc/{pid}/fd"):
            try:
                l = os.readlink(f"/proc/{pid}/fd/{fd}")
            except OSError:
                continue
            m = re.fullmatch(r"socket:\[(\d+)\]", l)
            if m:
                out.add(m.group(1))
    except OSError:
        pass
    return out


def boot(argv, timeout=180):
    """Run QEMU, sampling its sockets every 20 ms. Returns (serial, samples, inet sockets)."""
    p = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    samples, inet = 0, {}
    t0 = time.monotonic()
    while p.poll() is None:
        socks = socket_inodes(p.pid)
        if socks:
            table = inet_inodes()
            for s in socks:
                if s in table:
                    inet[s] = table[s]
        samples += 1
        if time.monotonic() - t0 > timeout:
            p.kill()
            raise Fail("qemu timed out")
        time.sleep(0.02)
    out, err = p.communicate()
    need(p.returncode == 0, f"qemu exit {p.returncode}: {err.decode('latin-1')[-400:]}")
    return out.decode("latin-1"), err.decode("latin-1"), samples, inet, round(time.monotonic() - t0, 2)


def read_pcap(path):
    d = open(path, "rb").read()
    need(len(d) >= 24, "capture missing")
    magic, _, _, _, _, _, link = struct.unpack("<IHHiIII", d[:24])
    need(magic == 0xA1B2C3D4 and link == 1, f"capture header {magic:#x} link {link}")
    frames, at = [], 24
    while at < len(d):
        need(at + 16 <= len(d), "truncated record header")
        _, _, incl, orig = struct.unpack("<IIII", d[at:at + 16])
        need(incl == orig and at + 16 + incl <= len(d), "truncated frame")
        frames.append(d[at + 16:at + 16 + incl])
        at += 16 + incl
    return frames


def classify(f):
    """(kind, detail) for one Ethernet frame, parsed here without the guest's code."""
    if len(f) < 14:
        return "short", None
    et = struct.unpack(">H", f[12:14])[0]
    if et == 0x0806 and len(f) >= 42:
        return "arp", (struct.unpack(">H", f[20:22])[0], f[28:32], f[38:42])
    if et == 0x0800 and len(f) >= 34:
        ihl = (f[14] & 15) * 4
        proto, src, dst = f[23], f[26:30], f[30:34]
        if proto == 17 and len(f) >= 14 + ihl + 8:
            u = 14 + ihl
            sp, dp, ln = struct.unpack(">HHH", f[u:u + 6])
            return "udp", (src, dst, sp, dp, f[u + 8:u + ln])
        return "ipv4", (src, dst, proto)
    return "other", et


def ip(b):
    return ".".join(str(x) for x in b)


def judge_capture(frames):
    """Return (violations, facts) for the client's port."""
    bad, facts = [], {"client_frames": 0, "fixture_frames": 0, "dns_answer": False, "http_200": False}
    for i, f in enumerate(frames):
        kind, d = classify(f)
        src = f[6:12]
        if src == CLIENT_MAC:
            facts["client_frames"] += 1
            if kind == "arp":
                oper, spa, tpa = d
                if spa != CLIENT_IP or tpa not in FIXTURE_IPS:
                    bad.append(f"frame {i}: ARP for {ip(tpa)}")
            elif kind == "udp":
                s, t, _, dp, _ = d
                if s != CLIENT_IP or t not in FIXTURE_IPS:
                    bad.append(f"frame {i}: UDP to {ip(t)}:{dp}")
            else:
                bad.append(f"frame {i}: {kind} {d}")
        elif src == FIXTURE_MAC:
            facts["fixture_frames"] += 1
            if kind == "udp":
                s, t, sp, _, p = d
                if sp == 53 and b"\x07fixture\x05tirol\x04test\x00" in p and p[3] & 15 == 0 and p[-4:] == bytes([10, 0, 88, 1]):
                    facts["dns_answer"] = True
                if sp == 80 and p.startswith(b"HTTP/1.0 200 OK\r\n") and p.endswith(b"hello from the tirol fixture\n"):
                    facts["http_200"] = True
        else:
            bad.append(f"frame {i}: unknown source {src.hex()}")
    return bad, facts


def run(elf, out, expect_leak):
    pcap = os.path.join(out, "client.pcap")
    if os.path.exists(pcap):
        os.remove(pcap)
    argv = qemu_argv(elf, pcap)
    serial, err, samples, inet, secs = boot(argv)
    with open(os.path.join(out, "serial.txt"), "w") as f:
        f.write(serial)
    lines = [l for l in serial.splitlines() if l.startswith("F10 ")]
    need(lines and lines[0] == "F10 BOOT", f"no boot line: {serial[-400:]!r}")
    need(lines[-1] == "F10 OFF", f"guest did not power off: {serial[-400:]!r}")
    need(not any(l.startswith("F10 PANIC") for l in lines), "guest panic")
    res = {}
    res["argv-isolated"] = {"result": "pass", "argv": argv}
    res["no-host-sockets"] = ({"result": "pass", "samples": samples} if not inet else
                              {"result": "fail", "why": f"inet sockets {inet}"})
    guest = {}
    for l in lines:
        m = re.fullmatch(r"F10 CASE (\S+) (pass|FAIL)(.*)", l)
        if m:
            guest[m.group(1)] = (m.group(2), m.group(3).strip())
    for c in CASES:
        st, why = guest.get(c, ("missing", ""))
        res[f"guest:{c}"] = {"result": "pass"} if st == "pass" else {"result": "fail", "why": f"{st} {why}"}
    extra = [c for c in guest if c not in CASES]
    if extra:
        res["guest:extra"] = {"result": "fail", "why": f"{extra}"}
    frames = read_pcap(pcap)
    bad, facts = judge_capture(frames)
    stats = next((l for l in lines if l.startswith("F10 STATS ")), "")
    m = re.search(r"nic_tx=(\d+)", stats)
    counted = m and int(m.group(1)) == facts["client_frames"]
    res["capture-no-leak"] = {"result": "pass", **facts} if not bad else {"result": "fail", "why": "; ".join(bad[:5])}
    res["capture-request"] = ({"result": "pass"} if facts["dns_answer"] and facts["http_200"] else
                              {"result": "fail", "why": f"dns_answer={facts['dns_answer']} http_200={facts['http_200']}"})
    res["capture-matches-guest"] = ({"result": "pass"} if counted else
                                    {"result": "fail", "why": f"guest {stats!r} vs capture {facts['client_frames']}"})
    # The guard itself: each forbidden backend must be refused.
    refused = 0
    probes = [["-netdev", "user,id=n"], ["-netdev", "hubport,id=h,hubid=0", "-netdev", "user,id=u,restrict=on"],
              ["-netdev", "socket,id=s,listen=:1234"], ["-netdev", "tap,id=t"], ["-netdev", "stream,id=s"],
              ["-nic", "user"], ["-netdev", "hubport,id=h,hubid=0,hostfwd=tcp::80-:80"]]
    for p in probes:
        try:
            guard([QEMU] + p)
        except Fail:
            refused += 1
    res["argv-guard"] = {"result": "pass"} if refused == len(probes) else {"result": "fail", "why": f"{refused}/{len(probes)}"}
    for k, v in res.items():
        print(("PASS " if v["result"] == "pass" else "FAIL ") + k + ("" if v["result"] == "pass" else f": {v['why']}"))
    env = {"qemu": subprocess.run([QEMU, "--version"], capture_output=True, text=True).stdout.splitlines()[0],
           "machine": MACHINE, "elf_sha256": hashlib.sha256(open(elf, "rb").read()).hexdigest(),
           "seconds": secs, "capture_frames": len(frames), "qemu_stderr": err.strip()}
    with open(os.path.join(out, "results.json"), "w") as f:
        json.dump({"cases": res, "environment": env, "stats": stats}, f, indent=1, sort_keys=True)
        f.write("\n")
    failed = [k for k, v in res.items() if v["result"] != "pass"]
    if expect_leak:
        caught = "capture-no-leak" in failed and "guest:denied" in failed
        print("NEGATIVE " + ("CAUGHT" if caught else "MISSED") + f" failed={failed}")
        return 0 if caught else 1
    print("QEMU " + ("PASS" if not failed else "FAIL") + f" {len(res) - len(failed)}/{len(res)}")
    return 0 if not failed else 1


def self_test():
    """The host-side detectors must see what they are meant to see."""
    # A process holding a UDP socket is caught by the socket scan.
    prog = "import socket,time; s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.bind(('127.0.0.1',0)); time.sleep(0.5)"
    _, _, _, inet, _ = boot([sys.executable, "-I", "-c", prog])
    need(inet, "socket scan missed a UDP socket")
    # A process without sockets is clean.
    _, _, _, inet, _ = boot([sys.executable, "-I", "-c", "import time; time.sleep(0.3)"])
    need(not inet, f"socket scan false positive {inet}")
    # Frames to non-fixture addresses are violations; fixture traffic is not.
    def udp(dst):
        ip_h = bytes([0x45, 0, 0, 29, 0, 0, 0x40, 0, 64, 17, 0, 0]) + CLIENT_IP + dst
        return FIXTURE_MAC + CLIENT_MAC + b"\x08\x00" + ip_h + struct.pack(">HHHH", 50000, 53, 9, 0) + b"x"
    def arp(tpa):
        return b"\xff" * 6 + CLIENT_MAC + b"\x08\x06" + bytes([0, 1, 8, 0, 6, 4, 0, 1]) + CLIENT_MAC + CLIENT_IP + bytes(6) + tpa
    bad, _ = judge_capture([udp(bytes([10, 0, 88, 1])), arp(bytes([10, 0, 88, 9]))])
    need(not bad, f"fixture traffic flagged: {bad}")
    for f in (udp(bytes([8, 8, 8, 8])), arp(bytes([93, 184, 216, 34])), udp(bytes([10, 0, 88, 99])),
              CLIENT_MAC + CLIENT_MAC + b"\x86\xdd" + bytes(40)):
        bad, _ = judge_capture([f])
        need(bad, f"leak not flagged: {f.hex()}")
    print("SELF-TEST PASS")
    return 0


def main():
    if sys.argv[1:] == ["--self-test"]:
        try:
            return self_test()
        except Fail as e:
            print(f"SELF-TEST FAIL {e}")
            return 1
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--out", required=True)
    ap.add_argument("--expect-leak", action="store_true")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    try:
        return run(a.elf, a.out, a.expect_leak)
    except Fail as e:
        print(f"FAIL run: {e}")
        return 1


if __name__ == "__main__":
    sys.exit(main())
