# Q01 scene format (v1)

`scenes.txt` is the frozen scene set: 60 scenes, each 64×64. Two renderers read it: `tests/harness.c` (this library) and `tools/oracle_cairo.py` (the Cairo proxy oracle). Its sha256 is pinned in `reference/cairo/MANIFEST.json`, and `check.sh` refuses to grade if they differ. If you change a scene, re-freeze `reference/` and say why.

One command per line. `#` starts a comment. Numbers are decimal. Coordinates are CG user space: origin at the bottom left, y up. Every scene starts on a transparent 8-bit premultiplied RGBA canvas with the identity CTM.

```
scene NAME W H          start a scene
end                     finish it and write NAME.rgba / NAME.png
```

| Command | CoreGraphics call |
|---|---|
| `ctm a b c d tx ty` | `CGContextConcatCTM` |
| `translate x y`, `scale sx sy`, `rotate deg` | `CGContextTranslateCTM`, `ScaleCTM`, `RotateCTM` (degrees) |
| `save`, `restore` | `CGContextSaveGState`, `RestoreGState` |
| `fill r g b a`, `stroke r g b a` | `SetRGBFillColor`, `SetRGBStrokeColor` |
| `gray w a` | `SetGrayFillColor` |
| `lw w`, `miter m` | `SetLineWidth`, `SetMiterLimit` |
| `cap butt\|round\|square`, `join miter\|round\|bevel` | `SetLineCap`, `SetLineJoin` |
| `dash phase l1 l2 …` | `SetLineDash` (no lengths = solid) |
| `alpha a` | `SetAlpha` |
| `blend NAME` | `SetBlendMode`; NAME is the `kCGBlendMode` suffix in lower case (`normal`, `multiply`, … `plusdarker`, `pluslighter`) |
| `aa 0\|1` | `SetShouldAntialias` |
| `interp none\|default` | `SetInterpolationQuality` |
| `move x y`, `line x y`, `quad cx cy x y`, `curve c1x c1y c2x c2y x y`, `close` | path construction |
| `rect x y w h`, `ellipse x y w h` | `AddRect`, `AddEllipseInRect` |
| `arc cx cy r a0 a1 cw` | `AddArc` (degrees, `cw` 0/1) |
| `arcto x1 y1 x2 y2 r` | `AddArcToPoint` |
| `draw fill\|eofill\|stroke\|fillstroke\|eofillstroke` | `DrawPath` |
| `fillrect`, `strokerect`, `clearrect x y w h` | `FillRect`, `StrokeRect`, `ClearRect` |
| `clip`, `eoclip`, `cliprect x y w h` | `Clip`, `EOClip`, `ClipToRect` |
| `lgrad x0 y0 x1 y1 opts n (loc r g b a)×n` | `DrawLinearGradient` (DeviceRGB stops) |
| `rgrad x0 y0 r0 x1 y1 r1 opts n (loc r g b a)×n` | `DrawRadialGradient` |
| `image NAME x y w h` | `DrawImage` of a procedural image |
| `beginlayer`, `endlayer` | `BeginTransparencyLayer(NULL)`, `EndTransparencyLayer` |

`opts` is the `CGGradientDrawingOptions` bit mask (1 = before start, 2 = after end).

Procedural images are built in code, with no files:

- `checker`: 8×8 premultiplied RGBA, with a half-alpha green 2×2 block in the top-left corner.
- `ramp`: 16×16 RGB, no alpha.
- `mask`: an 8×8 gray image mask where value = (x+y)·255/14; it paints the fill colour.

With `--swap-fill-rule`, the harness swaps winding and even-odd in `draw` and `clip`/`eoclip`. That is the negative control.

The output `NAME.rgba` is the text line `W H\n` followed by W·H·4 bytes of premultiplied RGBA8, top row first.
