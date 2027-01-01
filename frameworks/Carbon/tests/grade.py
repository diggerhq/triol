"""Grade one app trace: fail on any T0 UNSUPPORTED or T0 PANIC record, a
bad line, a missing end, or no hot key delivered while another window had
focus. Usage: grade.py <trace>"""
import sys


def main(path):
    lines = open(path).read().splitlines()
    bad = [l for l in lines if l.startswith(("T0 UNSUPPORTED", "T0 PANIC", "bad ", "unknown "))]
    if bad:
        print("FAIL", bad[0], file=sys.stderr)
        return 1
    if not lines or lines[-1] != "end":
        print("FAIL no end", file=sys.stderr)
        return 1
    if not any(l.startswith("app hotkey pressed") and "focus=editor" in l for l in lines):
        print("FAIL no global hot key while another window had focus", file=sys.stderr)
        return 1
    if not any(l.startswith("current id=com.apple.keylayout.") for l in lines):
        print("FAIL no input source ID", file=sys.stderr)
        return 1
    print("grade: pass")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
