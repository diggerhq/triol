# qa/visual — visual comparator and input replay (E03)

Host-side tools that V01 (boot screen), X01 (compositor), G7 and later UI tickets use to grade what a screen shows. Python 3 standard library only.

| Tool | What it does |
|---|---|
| `compare.py` | Perceptual image comparator with named regions, per-region tolerance, an anti-aliasing mask, a font (text) mask and ignore masks. Names every failing region and, for a moved control, the offset. |
| `axdiff.py` | Accessibility-tree differ. Names every missing, extra, changed, moved or reordered node by path, e.g. `window[main]/button[ok]`, and the compare region it maps to. |
| `inputscript.py` | The portable input-script format (`tirol-input` v0), its validator, the replay engine both runners share, and `grade`, which compares two runs capture by capture (pixels and AX tree). |
| `png.py`, `color.py` | PNG codec and sRGB→Oklab. |
| `raster.py`, `demo.py` | Test material, all original: a small 2D rasterizer with three interchangeable anti-aliasing patterns and a stroke font, and a demo window that yields draw ops, AX tree and regions from one state. |
| `fake_app.py` | **Test configuration only**: a fake of the demo app behind the replay backend. It is not evidence of a Mac or a Tirol guest. |

## Check

```sh
qa/visual/check.sh     # from the repository root, ~25 s, no network, no QEMU
```

Runs the unit tests, the vectors in `vectors/cases.json` against the committed `evidence/selftest.json`, validates the demo script, then replays it through two fake runners that differ only in anti-aliasing and grades them.

## Comparator

```sh
python3 -m qa.visual.compare EXPECTED.png ACTUAL.png --regions SPEC.json --out VERDICT.json --diff DIFF.png
# PASS | FAIL button:ok (103 px, max delta 44.56, first at [122, 110], shifted by [0, 1]); text:ok (...)
```

Exit 0 pass, 1 fail, 2 bad input. The verdict JSON has per-region `pixels`, `aa` (pixels accepted only through the AA allowance), `bad`, `max_delta`, `first_bad`, `status`, an optional `hint.shifted_by`, the `failed` list and both images' sha256. The diff PNG marks bad pixels red and AA-tolerated ones amber.

Regions spec (`v` 0):

```json
{"v": 0, "defaults": {"delta": 2.0},
 "regions": [{"name": "button:ok", "rect": [119, 109, 52, 22], "kind": "default"},
             {"name": "text:ok", "rect": [137, 115, 16, 10], "kind": "text"},
             {"name": "clock", "rect": [200, 0, 40, 20], "kind": "ignore"}]}
```

A pixel belongs to the **last** region that contains it, else to `(background)`. Names are what failures report, so use `role:id` of the control (as the AX tree) and `text:<id>` for its label.

### Tolerance

Distances are Euclidean in Oklab scaled by 100 (black vs white = 100; ~1 is one just-noticeable step), after compositing alpha over mid grey. A pixel passes when

1. `d <= delta`, or
2. it is on an edge — the largest distance from it to one of its 8 neighbours, in the expected or the actual image, is `>= edge_min` — and `d <= delta + aa_ratio × that contrast`.

A region fails when more than `max_bad` pixels fail.

| Parameter | default | `text` | `strict` |
|---|---|---|---|
| `delta` | 2.0 | 2.0 | 2.0 |
| `edge_min` | 10 | 10 | 10 |
| `aa_ratio` | 0.35 | 0.45 | 0 |
| `max_bad` | 0 | 0 | 0 |

`ignore` regions are not compared. Any parameter can be overridden in `defaults` or per region.

Why this holds both ways: anti-aliasing changes the **coverage** of edge pixels, i.e. a fraction of the local contrast. On the positive vectors the worst AA-only pixel uses 0.30 of local contrast in text regions (limit 0.45) and 0.18 elsewhere (limit 0.35). A one-pixel shift of a hard edge moves a whole contrast step (ratio 1.0); a shifted soft edge always has a pixel whose coverage changes by at least half the contrast; a swapped glyph or missing control puts full-contrast ink where there was none, often away from any edge.

### Limits

- Many sub-pixel features meeting in one pixel (a hub of 12 hairlines) can exceed the allowance on a pair that differs only in AA. Give such spots their own region with a `max_bad` budget.
- Whole-pixel gamma or colour-management differences are not anti-aliasing: they fail by design. A reference captured with another colour profile must be converted first.
- Subpixel (LCD) text anti-aliasing is out of scope; captures must use greyscale AA.
- The comparator is O(pixels) in pure Python, about 0.2 s for 240×150. Full-screen 2× captures (~5 Mpx) take tens of seconds; compare regions or downscale both sides by the same integer factor if that matters.

## AX trees

```sh
python3 -m qa.visual.axdiff EXPECTED.ax.json ACTUAL.ax.json [--frame-tol 1] [--out DIFF.json]
# MISSING window[main]/button[ok]   ... FAIL 1 difference(s)
```

A node is `{"role", "id"?, "title"?, "value"?, "frame"?: [x,y,w,h], "enabled"?, "focused"?, "attrs"?: {...}, "children"?: [...]}`; roles are lower-case (`window`, `button`, `textfield`, `checkbox`, `statictext`, `image`, `progressindicator`, …) and frames are viewport points. Children match by `id` when both sides have one, else by `(role, title)` in order. Kinds: `missing` (with `region` = `role:id`), `extra`, `role`, `attr`, `frame` (beyond `--frame-tol`), `order`.

## Input scripts

```json
{"format": "tirol-input", "v": 0, "name": "...", "viewport": {"w": 240, "h": 150, "scale": 1},
 "steps": [
  {"op": "wait", "until": {"exists": "window[main]/button[ok]"}, "timeout_ms": 2000},
  {"op": "pointer", "action": "click", "x": 100, "y": 35, "button": "left", "count": 1},
  {"op": "text", "text": "ADA"},
  {"op": "key", "key": "Space", "mods": []},
  {"op": "scroll", "x": 90, "y": 84, "dx": 0, "dy": -3, "unit": "line"},
  {"op": "wait", "until": {"attr": "**/statictext[status]", "name": "value", "equals": "CLICKED"}, "timeout_ms": 2000},
  {"op": "capture", "name": "done"}]}
```

- `key`: `a`–`z`, `0`–`9`, `Return Tab Escape Space Backspace Delete Left Right Up Down Home End PageUp PageDown F1`–`F12`; `mods` from `shift ctrl alt cmd` (the guest maps `cmd` to its primary modifier). Layout-independent: a key names the key, `text` names characters.
- `text`: printable characters, delivered as text input (IME-free), never as key codes.
- `pointer`: `move|down|up|click`, `left|right|middle`, `count` 1–3. Coordinates are points in the viewport (the target window's content area), top-left origin; the runner multiplies by `scale`.
- `scroll`: `dx`/`dy` in `line` or `pixel` units; positive `dy` scrolls content up (toward the end).
- `wait`: the **only** way to let time pass. Polls the AX tree until the condition holds or `timeout_ms` (≤ 60 000) passes; a timeout fails the run. There is no sleep op on purpose.
- `capture`: saves `captures/<name>.png` and `captures/<name>.ax.json`.
- Conditions: `{"exists": SEL}`, `{"absent": SEL}`, `{"focused": SEL}`, `{"attr": SEL, "name": "title|value|enabled|focused", "equals": X}`, `{"all": [...]}`, `{"any": [...]}`, `{"not": C}`.
- Selectors: `/`-separated segments `role[key]`, where `key` matches `id` or `title`; `role` alone matches any key, `*` any role, `**` zero or more levels. The first segment matches the root.

`script_sha256` is the sha256 of the canonical JSON (sorted keys, no spaces), so both runners can prove they ran the same script.

### Runners

A runner subclasses `inputscript.Backend` (`key`, `text`, `pointer`, `scroll`, `ax`, `capture`, `now_ms`, `sleep_ms`, `describe`) and calls `replay(script, backend, run_dir)`. The run directory holds `transcript.json` (script hash, runner description, per-step status and time, capture hashes) and `captures/`. Runner exceptions are recorded as `error`, never hidden; a non-empty run directory is refused.

```sh
python3 -m qa.visual.inputscript check SCRIPT.json
python3 -m qa.visual.inputscript replay SCRIPT.json --fake-demo --out RUN     # test configuration only
python3 -m qa.visual.inputscript grade MAC_RUN GUEST_RUN --regions SPEC.json [--out GRADE.json]
```

`--regions` takes one spec for every capture, or `{"captures": {"name": SPEC}}`. E03 ships no Mac or Tirol backend: the Mac side belongs to the capture owner (A09/C01, needs a Mac), the guest side to the display tickets (V01, X01).

## Vectors and evidence

- `vectors/cases.json`: 5 positive AA-only pairs, 11 negatives (frame shifted one row, one row deleted, one control moved one row or pixel, four glyph swaps O→Q, V→U, O→D, E→F, three missing controls) and two tolerance controls (AA mask off ⇒ the positive fails; an ignore mask hides only its region). Each negative lists the regions that must fail, and for missing controls the AX path that must be reported.
- `vectors/bad-scripts.json`: 15 scripts the validator must reject, with the expected error.
- `vectors/demo-script.json`, `vectors/demo-regions.json`: the end-to-end script and the regions spec.
- `evidence/selftest.json`: every vector's verdict and the sha256 of every rendered image; `selftest` fails if a run differs. Regenerate with `python3 -m qa.visual.selftest --write` and review the diff.
- `evidence/*.png`: the reference render, and actual + diff images for one positive and three negatives.

All images are rendered by `raster.py` from `demo.py`. No screenshots, fonts or artwork from anyone else.
