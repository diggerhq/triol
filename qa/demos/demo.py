"""E07 milestone demo capture: bind each rung's recording or screenshots to an A08 challenge.

Flow (the evaluator runs every step; the implementer of a rung never does):

  issue    draw a one-shot ticket (32-byte seed) for a rung and append it to the ledger
  capture  run the guest through the A08 T0 runner with the ticket's seed; write a bundle:
           run.json (A08 record), demo.cast (asciicast v2 of the serial console, derived from
           the record), transcript.txt, screen-N.png (QEMU screendumps via tap.py), bundle.json
  accept   verify a bundle against the ledger and append accept (with the evaluator's grade)
           or reject (with a reason); a ticket can be accepted once
  verify   check one bundle without writing anything
  index    re-verify every submission in the ledger and write INDEX.md and index.json

A capture from an earlier run carries an earlier ticket's challenge. That ticket is already
consumed, so the bundle is rejected as stale_challenge; moved to a new ticket it is rejected as
wrong_challenge, because the A08 record's seed no longer matches the ticket.
"""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import struct
import sys
import zlib

from qa.runner import t0

HERE = Path(__file__).resolve().parent
TAP = HERE / "tap.py"
KIND = "tirol-e07-demo"
V = 0
GRADES = ("pass", "fail", "pending")
BOUND_GRADES = ("pass", "pending")  # grades that claim a fresh run
SCREEN_RE = re.compile(r"^E07 SCREEN ([1-9][0-9]{0,3}) (0|[1-9][0-9]*) ([1-9][0-9]{0,4})x([1-9][0-9]{0,4}) ([0-9a-f]{64})$")
CAST_SIZE = (120, 40)


def sha256_file(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def now():
    return datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0).isoformat()


def load_rungs(path=HERE / "rungs.json"):
    return {r["rung"]: r for r in json.loads(Path(path).read_text())["rungs"]}


# -- ledger ----------------------------------------------------------------------------------

def read_ledger(path):
    path = Path(path)
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]


def append_ledger(path, entry):
    line = json.dumps(entry, sort_keys=True, separators=(",", ":")) + "\n"
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o644)
    with os.fdopen(fd, "a") as f:
        f.write(line)


def tickets(ledger):
    return {e["ticket"]: e for e in ledger if e["op"] == "issue"}


def issue(ledger_path, rung, by, seed=None, rungs=None):
    rungs = rungs or load_rungs()
    if rung not in rungs:
        raise ValueError(f"unknown rung {rung}")
    seed = os.urandom(32) if seed is None else bytes(seed)
    known = tickets(read_ledger(ledger_path))
    ticket = f"r{rung}-{secrets.token_hex(4)}"
    while ticket in known:
        ticket = f"r{rung}-{secrets.token_hex(4)}"
    challenge = t0.derive_challenge(seed).hex()
    if any(t["challenge"] == challenge for t in known.values()):
        raise ValueError("seed already issued")
    append_ledger(ledger_path, {"op": "issue", "ticket": ticket, "rung": rung, "seed": seed.hex(),
                                "challenge": challenge, "by": by, "at": now()})
    return ticket


# -- artifacts -------------------------------------------------------------------------------

def serial_bytes(record):
    return b"".join(bytes.fromhex(e[2]) for e in record["events"] if e[0] == "serial")


def stderr_text(record):
    return b"".join(bytes.fromhex(e[2]) for e in record["events"] if e[0] == "stderr").decode("ascii", "replace")


def screen_notes(record):
    notes = []
    for line in stderr_text(record).splitlines():
        m = SCREEN_RE.match(line)
        if m:
            notes.append({"n": int(m[1]), "offset": int(m[2]), "width": int(m[3]), "height": int(m[4]),
                          "pixel_sha256": m[5]})
    return notes


def make_cast(record, rung, ticket):
    """asciicast v2 of the serial console; a pure function of the A08 record."""
    header = {"version": 2, "width": CAST_SIZE[0], "height": CAST_SIZE[1],
              "title": f"Tirol rung {rung} ({ticket})", "env": {"TERM": "tirol-serial"},
              "tirol": {"kind": KIND, "ticket": ticket, "challenge": record["challenge"],
                        "serial_sha256": record["serial_sha256"]}}
    lines = [json.dumps(header, sort_keys=True)]
    for channel, t, data in record["events"]:
        if channel == "serial":
            text = bytes.fromhex(data).decode("utf-8", "replace").replace("\r\n", "\n").replace("\n", "\r\n")
            lines.append(json.dumps([t, "o", text]))
    return ("\n".join(lines) + "\n").encode()


def png_encode(w, h, rgb):
    raw = b"".join(b"\0" + rgb[y * w * 3:(y + 1) * w * 3] for y in range(h))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def png_decode(data):
    """Decodes the PNGs png_encode writes (RGB8, filter 0); anything else is an error."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    pos, idat, w = 8, b"", None
    while pos < len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        if zlib.crc32(kind + body) != struct.unpack(">I", data[pos + 8 + n:pos + 12 + n])[0]:
            raise ValueError("PNG CRC")
        if kind == b"IHDR":
            w, h, depth, color, _, _, inter = struct.unpack(">IIBBBBB", body)
            if (depth, color, inter) != (8, 2, 0):
                raise ValueError("unsupported PNG")
        elif kind == b"IDAT":
            idat += body
        pos += 12 + n
    raw, stride = zlib.decompress(idat), w * 3 + 1
    if len(raw) != stride * h or any(raw[y * stride] for y in range(h)):
        raise ValueError("unsupported PNG rows")
    return w, h, b"".join(raw[y * stride + 1:(y + 1) * stride] for y in range(h))


def pixel_sha256(w, h, rgb):
    return hashlib.sha256(f"tirol-e07-rgb8 {w}x{h}\n".encode() + rgb).hexdigest()


# -- capture ---------------------------------------------------------------------------------

def expected_lines(rung_def, expect_file=None):
    if expect_file:
        lines = json.loads(Path(expect_file).read_text())
        name = str(expect_file)
    elif isinstance(rung_def["expect"], list):
        lines, name = rung_def["expect"], f"rung {rung_def['rung']}"
    elif rung_def["expect"]:
        lines, name = t0.SEQUENCES[rung_def["expect"]], rung_def["expect"]
    else:
        raise ValueError(f"rung {rung_def['rung']} has no T0 transcript yet; pass --expect-file")
    if not (isinstance(lines, list) and lines and all(isinstance(x, str) for x in lines)):
        raise ValueError("expected sequence must be a JSON list of record lines")
    if not any("CHALLENGE" in x for x in lines):
        raise ValueError("expected sequence never echoes CHALLENGE; a capture could not be bound")
    return list(lines), name


def capture(ledger_path, ticket, out, *, command=None, qemu=None, input_addr=0x50000000, ram=512,
            at=None, expect_file=None, timeout=30.0, stand_in=None, rungs=None):
    """Run once under the ticket's seed and write a bundle directory `out` (must not exist)."""
    rungs = rungs or load_rungs()
    ledger = read_ledger(ledger_path)
    tk = tickets(ledger).get(ticket)
    if tk is None:
        raise ValueError(f"ticket {ticket} not in ledger")
    if any(e["op"] == "accept" and e["ticket"] == ticket for e in ledger):
        raise ValueError(f"ticket {ticket} already consumed; issue a fresh one")
    rung = rungs[tk["rung"]]
    expected, expect_name = expected_lines(rung, expect_file)
    at = rung["at"] if at is None else at
    if rung["artifact"] in ("screenshot", "both") and not (qemu and at):
        raise ValueError(f"rung {rung['rung']} needs screenshots: use --qemu with a checkpoint (--at)")
    out = Path(out)
    out.mkdir(parents=True)  # refuses an existing directory: never mix runs
    seed = bytes.fromhex(tk["seed"])
    stale = [bytes.fromhex(t["challenge"]) for t in tickets(ledger).values() if t["ticket"] != ticket]
    preflight = None
    if qemu:
        template, profile = t0.qemu_command(qemu, input_addr, ram)
        preflight = t0.qemu_preflight(template[0], profile["machine"])
        if at:
            sock = Path("/tmp") / f"tirol-e07-{secrets.token_hex(6)}.qmp"
            i = template.index("-display")
            template[i:i] = ["-device", "ramfb", "-qmp", f"unix:{sock},server=on,wait=off"]
            tap = [sys.executable, "-I", str(TAP), "--qmp", str(sock), "--dir", str(out.resolve())]
            for p in at:
                tap += ["--at", p]
            template = tap + ["--"] + template
            profile = dict(profile, tap="qa/demos/tap.py", at=list(at), tap_sha256=sha256_file(TAP))
    else:
        template, profile = list(command), {"name": "process"}
    profile = dict(profile, e07_rung=rung["rung"], e07_expect=expect_name)
    try:
        record = t0.run(template, out / "run.json", expected=expected, profile=profile, timeout=timeout,
                        seed=seed, stale=stale, preflight=preflight)
    finally:
        if qemu and at:
            sock.unlink(missing_ok=True)
    screens = []
    for note in screen_notes(record):
        ppm = out / f"screen-{note['n']}.ppm"
        w, h, rgb = _parse_ppm(ppm.read_bytes())
        png = out / f"screen-{note['n']}.png"
        png.write_bytes(png_encode(w, h, rgb))
        ppm.unlink()
        screens.append({"n": note["n"], "file": png.name, "sha256": sha256_file(png),
                        "pixel_sha256": note["pixel_sha256"]})
    cast = make_cast(record, rung["rung"], ticket)
    (out / "demo.cast").write_bytes(cast)
    (out / "transcript.txt").write_bytes(serial_bytes(record))
    manifest = {"v": V, "kind": KIND, "rung": rung["rung"], "ticket": ticket, "stand_in": stand_in,
                "record": "run.json", "record_sha256": sha256_file(out / "run.json"),
                "cast": "demo.cast", "cast_sha256": hashlib.sha256(cast).hexdigest(),
                "transcript": "transcript.txt", "screens": screens, "created_at": now()}
    (out / "bundle.json").write_text(json.dumps(manifest, indent=1, sort_keys=True) + "\n")
    return manifest, record


def _parse_ppm(data):
    sys.path.insert(0, str(HERE))
    try:
        import tap as tapmod  # noqa: PLC0415 - the same parser the tap used
    finally:
        sys.path.pop(0)
    return tapmod.parse_ppm(data)


# -- verify ----------------------------------------------------------------------------------

def reject(reason, detail=""):
    return {"status": "rejected", "reason": reason, "detail": detail}


def verify(bundle, ledger, rungs=None, ticket=None, spent=None, grade=None):
    """Pure check of one bundle directory against the ledger. Never writes.

    `ticket` is the ticket the evaluator issued for this grading round (None: the bundle's own).
    `spent` lists ledger entries that count as earlier submissions (default: the whole ledger).
    `grade`: for pass or pending the guest must have echoed the challenge on serial, and before every
    screendump, or nothing proves the run is fresh (unbound_challenge, screen_before_challenge). A fail
    grade needs no such proof.
    """
    rungs = rungs or load_rungs()
    bundle = Path(bundle)
    try:
        raw = (bundle / "bundle.json").read_bytes()
        m = json.loads(raw)
    except (OSError, ValueError) as exc:
        return reject("bad_bundle", str(exc))
    info = {"bundle_sha256": hashlib.sha256(raw).hexdigest(), "rung": m.get("rung"),
            "ticket": m.get("ticket"), "stand_in": m.get("stand_in")}
    if m.get("v") != V or m.get("kind") != KIND:
        return dict(reject("bad_bundle", "not a v0 E07 bundle"), **info)
    try:
        rec_bytes = (bundle / m["record"]).read_bytes()
        record = json.loads(rec_bytes)
    except (OSError, ValueError, KeyError) as exc:
        return dict(reject("bad_bundle", f"record: {exc}"), **info)
    if hashlib.sha256(rec_bytes).hexdigest() != m["record_sha256"]:
        return dict(reject("tampered_record", "run.json hash differs from bundle.json"), **info)
    try:
        verdict, problems = t0.replay(record)
    except (KeyError, ValueError, TypeError) as exc:
        verdict, problems = None, [f"{type(exc).__name__}: {exc}"]
    if problems:
        return dict(reject("record_not_reproduced", "; ".join(problems)), **info)
    info.update(challenge=record["challenge"], verdict=verdict)
    spent = ledger if spent is None else spent
    accepted = {e["ticket"]: e for e in reversed(spent) if e["op"] == "accept"}
    tk = tickets(ledger).get(m["ticket"])
    if tk is None:
        return dict(reject("unknown_ticket", m["ticket"]), **info)
    if m["ticket"] in accepted:
        return dict(reject("stale_challenge", f"ticket {m['ticket']} was already accepted for "
                                              f"{accepted[m['ticket']]['bundle']}"), **info)
    if ticket is not None and ticket != m["ticket"]:
        order = [e["ticket"] for e in ledger if e["op"] == "issue"]
        older = ticket in order and order.index(m["ticket"]) < order.index(ticket)
        return dict(reject("stale_challenge" if older else "wrong_ticket",
                           f"this round's ticket is {ticket}, the capture ran under {m['ticket']}"), **info)
    if tk["rung"] != m["rung"] or record["profile"].get("e07_rung") != m["rung"]:
        return dict(reject("wrong_rung", f"ticket is for rung {tk['rung']}"), **info)
    if record["seed"] != tk["seed"] or record["challenge"] != tk["challenge"]:
        return dict(reject("wrong_challenge", "A08 record was not run with this ticket's challenge"), **info)
    if not any("CHALLENGE" in x for x in record["expected"]):
        return dict(reject("unbound_sequence", "expected sequence never echoes the challenge"), **info)
    try:
        cast = (bundle / m["cast"]).read_bytes()
        transcript = (bundle / m["transcript"]).read_bytes()
    except (OSError, KeyError) as exc:
        return dict(reject("bad_bundle", str(exc)), **info)
    if cast != make_cast(record, m["rung"], m["ticket"]) or hashlib.sha256(cast).hexdigest() != m["cast_sha256"]:
        return dict(reject("tampered_cast", "demo.cast is not the record's serial console"), **info)
    if transcript != serial_bytes(record):
        return dict(reject("tampered_cast", "transcript.txt is not the record's serial console"), **info)
    notes = {n["n"]: n for n in screen_notes(record)}
    listed = {s["n"]: s for s in m.get("screens", [])}
    if set(notes) != set(listed):
        return dict(reject("tampered_screen", f"screens in record {sorted(notes)} vs bundle {sorted(listed)}"), **info)
    if rungs[m["rung"]]["artifact"] in ("screenshot", "both") and not notes:
        return dict(reject("missing_screen", "screenshot rung without a screendump in the run"), **info)
    echo = serial_bytes(record).find(record["challenge"].encode())
    for n, s in sorted(listed.items()):
        try:
            png = (bundle / s["file"]).read_bytes()
            w, h, rgb = png_decode(png)
        except (OSError, ValueError, KeyError, zlib.error, struct.error) as exc:
            return dict(reject("tampered_screen", f"screen {n}: {exc}"), **info)
        if (pixel_sha256(w, h, rgb) != notes[n]["pixel_sha256"] or s["pixel_sha256"] != notes[n]["pixel_sha256"]
                or (w, h) != (notes[n]["width"], notes[n]["height"])):
            return dict(reject("tampered_screen", f"screen {n} pixels differ from the dump taken in the run"), **info)
        if grade in BOUND_GRADES and 0 <= echo and not echo < notes[n]["offset"]:
            return dict(reject("screen_before_challenge", f"screen {n} taken before the guest echoed the challenge"), **info)
    if grade in BOUND_GRADES and echo < 0:
        return dict(reject("unbound_challenge", "the guest never echoed this ticket's challenge on serial"), **info)
    info["challenge_echoed"] = echo >= 0
    return dict({"status": "ok", "reason": "", "detail": ""}, **info)


def accept(bundle, ledger_path, ticket, grade, evaluator, note="", rungs=None):
    """Grade the capture submitted for `ticket` (this round's ticket); append accept or reject."""
    if grade not in GRADES:
        raise ValueError(f"grade must be one of {GRADES}")
    result = verify(bundle, read_ledger(ledger_path), rungs, ticket=ticket, grade=grade)
    rel = os.path.relpath(Path(bundle).resolve(), Path(ledger_path).resolve().parent)
    entry = {"bundle": rel, "bundle_sha256": result.get("bundle_sha256"), "ticket": result.get("ticket"),
             "for_ticket": ticket, "rung": result.get("rung"), "evaluator": evaluator, "at": now()}
    if result["status"] == "ok":
        entry.update(op="accept", grade=grade, note=note)
    else:
        entry.update(op="reject", reason=result["reason"], detail=result["detail"], note=note)
    append_ledger(ledger_path, entry)
    return entry, result


# -- index -----------------------------------------------------------------------------------

def build_index(ledger_path, rungs=None):
    """Re-verify every submission (bundle paths are relative to the ledger) and return the rows."""
    root = Path(ledger_path).parent
    rungs = rungs or load_rungs()
    ledger = read_ledger(ledger_path)
    rows = []
    for i, e in enumerate(ledger):
        if e["op"] not in ("accept", "reject"):
            continue
        path = Path(root) / e["bundle"]
        now_ = verify(path, ledger, rungs, ticket=e["for_ticket"], spent=ledger[:i], grade=e.get("grade"))
        if e["op"] == "accept":
            status = "accepted" if now_["status"] == "ok" and now_["bundle_sha256"] == e["bundle_sha256"] else "rejected"
            reason = "" if status == "accepted" else (now_["reason"] or "changed_after_acceptance")
        else:
            status, reason = "rejected", e["reason"]
        m = {}
        try:
            m = json.loads((path / "bundle.json").read_text())
        except (OSError, ValueError):
            pass
        v = now_.get("verdict") or {}
        rows.append({"rung": e.get("rung"), "title": rungs.get(e.get("rung"), {}).get("title", "?"),
                     "ticket": e.get("for_ticket"), "ran_under": e.get("ticket"), "bundle": e["bundle"], "status": status, "reason": reason,
                     "grade": e.get("grade", "-") if status == "accepted" else "-",
                     "evaluator": e["evaluator"], "note": e.get("note", ""), "at": e["at"],
                     "a08": f"{v.get('class', '?')} {v.get('reason', '')}".strip(),
                     "challenge": now_.get("challenge", ""), "echoed": now_.get("challenge_echoed", False),
                     "stand_in": m.get("stand_in"), "cast": m.get("cast"),
                     "screens": [s["file"] for s in m.get("screens", [])]})
    return rows


def render_index(rows, rungs=None):
    rungs = rungs or load_rungs()
    out = ["# Tirol milestone demos (E07)", "",
           "Generated by `python3 -m qa.demos.demo index`; do not edit. Every capture below was re-verified "
           "against the ticket ledger when this page was written: its A08 record replays, it ran under its "
           "ticket's challenge, the cast and screenshots are the ones from that run, and the ticket was "
           "accepted once. Grades are the evaluator's; the A08 column is the runner's machine verdict.", "",
           "## Ladder", "", "| Rung | Demo | Artifact | Latest accepted | Grade |", "|---|---|---|---|---|"]
    for n, r in sorted(rungs.items()):
        best = [x for x in rows if x["rung"] == n and x["status"] == "accepted"]
        last = best[-1] if best else None
        link = f"[{last['ticket']}](#{last['ticket']})" if last else "—"
        out.append(f"| {n} | {r['title']} | {r['artifact']} | {link} | {last['grade'] if last else '—'} |")
    out += ["", "## Submissions", "",
            "| Rung | Ticket | Status | Grade | A08 verdict | Challenge echoed | Artifacts | Evaluator |",
            "|---|---|---|---|---|---|---|---|"]
    for x in rows:
        arts = [f"[cast]({x['bundle']}/{x['cast']})"] if x["cast"] else []
        arts += [f"[{s}]({x['bundle']}/{s})" for s in x["screens"]]
        status = x["status"] + (f" `{x['reason']}`" if x["reason"] else "")
        ran = f" (ran under {x['ran_under']})" if x["ran_under"] and x["ran_under"] != x["ticket"] else ""
        out.append(f"| {x['rung']} | {x['ticket']}{ran} | {status} | {x['grade']} | `{x['a08']}` | "
                   f"{('yes' if x['echoed'] else 'no') if x['status'] == 'accepted' else '—'} | {' '.join(arts) or '—'} | {x['evaluator']} |")
    for x in rows:
        if x["status"] != "accepted":
            continue
        out += ["", f"### {x['ticket']}", "",
                f"Rung {x['rung']}: {x['title']}. Challenge `{x['challenge']}`, accepted {x['at']}. A08 verdict `{x['a08']}`."]
        if x["stand_in"]:
            out.append(f"Stand-in run: {x['stand_in']}.")
        if x["note"]:
            out.append(f"Evaluator note: {x['note']}")
        for s in x["screens"]:
            out += ["", f"![{x['ticket']} {s}]({x['bundle']}/{s})"]
        out += ["", f"Serial console: [{x['bundle']}/transcript.txt]({x['bundle']}/transcript.txt) "
                f"(play the cast with `asciinema play {x['bundle']}/{x['cast']}`)."]
    return "\n".join(out) + "\n"


def write_index(ledger_path, rungs=None):
    """Write INDEX.md and index.json next to the ledger."""
    rows = build_index(ledger_path, rungs)
    root = Path(ledger_path).parent
    (root / "INDEX.md").write_text(render_index(rows, rungs))
    (root / "index.json").write_text(json.dumps({"v": V, "kind": "tirol-e07-index", "rows": rows},
                                                indent=1, sort_keys=True) + "\n")
    return rows


# -- CLI -------------------------------------------------------------------------------------

def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--ledger", type=Path, required=True)
    sub = p.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("issue")
    s.add_argument("--rung", type=int, required=True)
    s.add_argument("--by", required=True, help="evaluator issuing the ticket")
    s = sub.add_parser("capture")
    s.add_argument("--ticket", required=True)
    s.add_argument("--out", type=Path, required=True, help="new bundle directory")
    s.add_argument("--qemu", type=Path, help="kernel ELF: run QEMU virt TCG (A08 profile)")
    s.add_argument("--input-addr", type=lambda x: int(x, 0), default=0x50000000)
    s.add_argument("--ram", type=int, default=512)
    s.add_argument("--at", action="append", help="serial line prefix for a screendump (default: the rung's)")
    s.add_argument("--expect-file")
    s.add_argument("--timeout", type=float, default=30)
    s.add_argument("--stand-in", help="say what this run stands in for, when it is not the rung's real guest")
    s.add_argument("command", nargs=argparse.REMAINDER)
    for name in ("accept", "verify"):
        s = sub.add_parser(name)
        s.add_argument("bundle", type=Path)
        s.add_argument("--ticket", required=name == "accept", help="the ticket issued for this round")
        s.add_argument("--grade", required=name == "accept", choices=GRADES)
        if name == "accept":
            s.add_argument("--evaluator", required=True)
            s.add_argument("--note", default="")
    sub.add_parser("index", help="write INDEX.md and index.json next to the ledger")
    a = p.parse_args(argv)
    try:
        if a.cmd == "issue":
            print(issue(a.ledger, a.rung, a.by))
        elif a.cmd == "capture":
            command = a.command[1:] if a.command[:1] == ["--"] else a.command
            if bool(command) == bool(a.qemu):
                raise ValueError("give either --qemu ELF or -- COMMAND {challenge}")
            m, record = capture(a.ledger, a.ticket, a.out, command=command or None, qemu=a.qemu,
                                input_addr=a.input_addr, ram=a.ram, at=a.at, expect_file=a.expect_file,
                                timeout=a.timeout, stand_in=a.stand_in)
            v = record["verdict"]
            print(f"{a.out}: A08 {v['class']} {v['reason']}, {len(m['screens'])} screen(s)")
        elif a.cmd == "verify":
            r = verify(a.bundle, read_ledger(a.ledger), ticket=a.ticket, grade=a.grade)
            print(f"{a.bundle}: {r['status']} {r['reason']} {r['detail']}".rstrip())
            return 0 if r["status"] == "ok" else 1
        elif a.cmd == "accept":
            entry, r = accept(a.bundle, a.ledger, a.ticket, a.grade, a.evaluator, a.note)
            print(f"{a.bundle}: {entry['op']} {entry.get('reason', entry.get('grade'))}")
            return 0 if entry["op"] == "accept" else 1
        elif a.cmd == "index":
            rows = write_index(a.ledger)
            print(f"{a.ledger.parent}/INDEX.md: {sum(r['status'] == 'accepted' for r in rows)} accepted, "
                  f"{sum(r['status'] == 'rejected' for r in rows)} rejected")
    except (ValueError, OSError, t0.HarnessError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
