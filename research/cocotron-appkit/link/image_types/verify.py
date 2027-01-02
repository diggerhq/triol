# SPDX-License-Identifier: Apache-2.0
"""Host controls for pinned thumbnail geometry and CoreTypes declarations."""
from pathlib import Path
import sqlite3
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from prepare import pinned
from link.coretypes_registry import build

src, out = (Path(a).resolve() for a in sys.argv[1:])
out.mkdir()
darling = src / "darling"
db = out / "launchservices.db"
build(darling, db)
conn = sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)
for tag, value, identifier, parent, other in (
    ("public.mime-type", "image/png", "public.png", "public.image", "public.movie"),
    ("public.filename-extension", "mp4", "public.mpeg-4", "public.movie", "public.image"),
):
    rows = conn.execute("""SELECT type_identifier, conforms_to FROM uti
        JOIN uti_tag t ON t.uti=uti.id JOIN uti_conforms c ON c.uti=uti.id
        WHERE tag=? AND value=?""", (tag, value)).fetchall()
    if (identifier, parent) not in rows or (identifier, other) in rows:
        raise ValueError(rows)
conn.close()
text = pinned(darling / "src/frameworks/ImageIO/src/CGImageSource.m",
              "9c6b980fcad7977237b8e7e09c37af59f72295e206d25b1fd2b8d19359c404c7")
code = text[text.index("static void orientedSource"):text.index("/* A bitmap context for a thumbnail")]
test = out / "geometry.c"
test.write_text("""#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <assert.h>
""" + code + """
int main(void) {
    const char *expect[] = {"abcdef","cbafed","fedcba","defabc","adbecf","daebfc","fcebda","cfbead"};
    for (int o = 1; o <= 8; ++o) {
        size_t width = o >= 5 ? 2 : 3;
        for (size_t i = 0; i < 6; ++i) {
            size_t x, y;
            orientedSource(o, 3, 2, i % width, i / width, &x, &y);
            assert(x < 3 && y < 2 && "abcdef"[3*y+x] == expect[o-1][i]);
        }
    }
    size_t w, h;
    thumbnailSize(2, 1, 1, false, &w, &h);
    assert(w == 1 && h == 1);
    thumbnailSize(3, 2, 10, true, &w, &h);
    assert(w == 3 && h == 2);
}
""")
subprocess.run(["cc", test, "-lm", "-o", out / "geometry"], check=True)
subprocess.run([out / "geometry"], check=True)
print("PASS PNG/MP4 declarations, orientations 1–8, scaling and no enlargement")
