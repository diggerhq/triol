"""Q01: time the tests/bench.c workloads in Cairo, for a relative fill-rate figure.
Original code (Q01). Usage: bench_cairo.py OUT.json. It gives Cairo the same
512x512 canvas, the same shapes and at least 0.3 s / 5 frames each. Cairo is
y-down here, which does not matter for timing. Not a gate."""
import json, math, sys, time
import cairo

W = H = 512


def rect(cr):
    cr.set_source_rgba(0.2, 0.4, 0.8, 1); cr.rectangle(0, 0, W, H); cr.fill()


def circle(cr):
    cr.set_source_rgba(0.8, 0.2, 0.1, 1); cr.arc(256, 256, 200, 0, 2 * math.pi); cr.fill()


def star(cr):
    cr.set_source_rgba(0.9, 0.5, 0, 0.8)
    for i in range(5):
        a = math.pi / 2 + i * 4 * math.pi / 5
        (cr.line_to if i else cr.move_to)(256 + 240 * math.cos(a), 256 + 240 * math.sin(a))
    cr.close_path(); cr.set_fill_rule(cairo.FILL_RULE_EVEN_ODD); cr.fill()


def circles(cr):
    for i in range(64):
        cr.set_source_rgba((i % 4) / 3, (i % 3) / 2, (i % 5) / 4, 0.5)
        cr.arc((i % 8) * 56 + 60, (i // 8) * 56 + 60, 60, 0, 2 * math.pi); cr.fill()


def gradient(cr):
    g = cairo.LinearGradient(0, 0, W, H)
    g.add_color_stop_rgba(0, 1, 0, 0, 1); g.add_color_stop_rgba(1, 0, 0, 1, 1)
    g.set_extend(cairo.EXTEND_PAD); cr.set_source(g); cr.paint()


WORK = [("rect_opaque", rect), ("circle_aa", circle), ("star_evenodd_alpha", star),
        ("circles64_alpha", circles), ("linear_gradient", gradient)]


def main():
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, W, H)
    out = []
    for name, fn in WORK:
        frames, t0 = 0, time.perf_counter()
        while True:
            cr = cairo.Context(surf)
            cr.set_operator(cairo.OPERATOR_CLEAR); cr.paint(); cr.set_operator(cairo.OPERATOR_OVER)
            fn(cr); surf.flush(); frames += 1
            t = time.perf_counter() - t0
            if t >= 0.3 and frames >= 5:
                break
        mpix = W * H * frames / t / 1e6
        print(f"cairo: {name:20s} {mpix:8.1f} canvas Mpix/s  {t / frames * 1e3:7.3f} ms/frame")
        out.append({"name": name, "frames": frames, "seconds": round(t, 4), "mpix_per_s": round(mpix, 2)})
    json.dump({"v": 0, "cairo_version": cairo.cairo_version_string(), "workloads": out}, open(sys.argv[1], "w"))


if __name__ == "__main__":
    main()
