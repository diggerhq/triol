"""Lower a tirol-window-script (JSON) to the line format read by tests/probe.c.

    python3 tools/script_lines.py SCRIPT.json > script.txt

One op per line, space separated, free text (titles) last.
"""
import json
import sys

FLAGS = {"cannot_become_key": 1, "cannot_become_main": 2, "hides_on_deactivate": 4}


def lines(script):
    out = []
    for a in script["apps"]:
        out.append(f"app {a['id']} {a.get('policy', 'regular')}")
        for title, items in a.get("menu", []):
            out.append(f"menu {a['id']} {title}")
            for it in items:
                out.append(f"item {a['id']} {it}")
    for st in script["steps"]:
        op = st["op"]
        if op == "map":
            x, y, w, h = st["frame"]
            fl = sum(FLAGS[f] for f in st.get("flags", []))
            out.append(f"map {st['app']} {st['win']} {x} {y} {w} {h} {st.get('level', 0)} "
                       f"{fl} {st.get('inset', 0)} {st['title']}")
        elif op == "begin_sheet":
            w, h = st["size"]
            out.append(f"sheet {st['app']} {st['win']} {st['parent']} {w} {h} {st['title']}")
        elif op == "end_sheet":
            out.append(f"end_sheet {st['win']}")
        elif op == "set_level":
            out.append(f"level {st['win']} {st['level']}")
        elif op == "set_flags":
            out.append(f"flags {st['win']} {sum(FLAGS[f] for f in st['flags'])}")
        elif op == "set_position":
            out.append(f"pos {st['win']} {st['x']} {st['y']}")
        elif op == "order":
            out.append(f"order {st['win']} {st['mode']} {st.get('rel', '-')}")
        elif op == "make_key":
            out.append(f"key {st['win']}")
        elif op == "activate":
            out.append(f"activate {st['app']}")
        elif op == "set_policy":
            out.append(f"policy {st['app']} {st['policy']}")
        elif op == "fullscreen":
            out.append(f"fullscreen {st['win']} {int(st['on'])}")
        elif op == "unsupported":
            out.append(f"unsupported {st['win']} {st['request']}")
        elif op == "checkpoint":
            out.append(f"checkpoint {st['name']}")
        else:
            raise SystemExit(f"script_lines: unknown op {op}")
    return out


if __name__ == "__main__":
    with open(sys.argv[1]) as f:
        print("\n".join(lines(json.load(f))))
