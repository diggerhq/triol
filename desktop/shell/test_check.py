"""Self-tests for the X03 grader: a clean sim run passes, and each single
mutation of its records or frames fails for the stated reason.

Usage: python3 -I test_check.py SIM_BINARY
"""
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402

RUN_X, RUN_W, RUN_H = 2, 4, 24


def main():
    sim = sys.argv[1]
    layout = check.load("vectors/layout.json")
    replay, profile = check.load("vectors/replay.json"), check.load("expect/profile.json")
    ch = os.urandom(16)
    with tempfile.TemporaryDirectory() as work:
        lines, paths = check.run_sim(sim, check.input_page(replay, ch), work)
        frames = check.load_frames(paths)

    def grade(ls=None, fr=None):
        return check.grade(lines if ls is None else ls, frames if fr is None else fr, profile, layout, ch)

    def paint_run_bar(fr, app_index):
        # Draw a running bar the shell did not draw: a display-only stale app.
        px = bytearray(fr["px"])
        y0 = layout["rail"]["tile_y0"] + app_index * layout["rail"]["step"] + (layout["rail"]["tile"] - RUN_H) // 2
        rgb = bytes.fromhex(layout["palette"]["RUNNING"])
        for y in range(y0, y0 + RUN_H):
            for x in range(RUN_X, RUN_X + RUN_W):
                o = (y * fr["w"] + x) * 3
                px[o:o + 3] = rgb
        return dict(fr, px=bytes(px))

    fails = 0

    def expect(name, res, verdict, needle=None):
        nonlocal fails
        ok = res["verdict"] == verdict and (needle is None or any(needle in r for r in res["reasons"]))
        fails += not ok
        print(("ok  " if ok else "FAIL") + f" {name}: {res['verdict']} {res['reasons'][:2]}")

    expect("unmodified", grade(), "PASS")
    expect("SKETCH exit record dropped", grade(ls=[l for l in lines if l != "T0 EXIT 3 0"]), "FAIL",
           "SKETCH")
    expect("rail shows quit SKETCH (pixels only)",
           grade(fr={**frames, 11: paint_run_bar(frames[11], 1)}), "FAIL",
           "quit app still shown as running: SKETCH (ck 11, rail pixel")
    expect("END missing", grade(ls=[l for l in lines if l != "T0 END"]), "FAIL")
    expect("untyped output after BOOT", grade(ls=lines[:2] + ["hello"] + lines[2:]), "FAIL")
    expect("checkpoint frame missing", grade(fr={k: v for k, v in frames.items() if k != 7}), "FAIL")
    wrong = os.urandom(16)
    expect("challenge mismatch", check.grade(lines, frames, profile, layout, wrong), "FAIL",
           "challenge mismatch")
    print("X03 GRADER SELF-TEST " + ("PASS" if not fails else "FAIL"))
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
