"""Build a scratch SQLite input for read-only LaunchServices UTI probes."""
import argparse
from contextlib import closing
import hashlib
from pathlib import Path
import plistlib
import sqlite3


def pinned(path, digest):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise SystemExit(f"unexpected Darling input {path}")
    return data


def values(value):
    return [value] if isinstance(value, str) else value


def populate(db, declarations):
    with db:
        for entry in declarations:
            row = db.execute("INSERT INTO uti(type_identifier, description) VALUES (?, ?)",
                             (entry["UTTypeIdentifier"], entry["UTTypeDescription"]))
            key = row.lastrowid
            for parent in values(entry.get("UTTypeConformsTo", [])):
                db.execute("INSERT INTO uti_conforms(uti, conforms_to) VALUES (?, ?)",
                           (key, parent))
            for tag, items in entry.get("UTTypeTagSpecification", {}).items():
                db.executemany("INSERT INTO uti_tag(uti, tag, value) VALUES (?, ?, ?)",
                               ((key, tag, item) for item in values(items)))


def verify(db):
    def first(sql, *args):
        row = db.execute(sql, args).fetchone()
        return row[0] if row else None

    plain = "public.plain-text"
    mime = "public.mime-type"
    extension = "public.filename-extension"
    lookup = """SELECT type_identifier FROM uti JOIN uti_tag t ON uti.id=t.uti
                WHERE tag=? AND value=? ORDER BY uti.id"""
    checks = [
        first("SELECT count(*) FROM uti") == 154,
        first("SELECT id FROM uti WHERE type_identifier=?", plain) is not None,
        first("""WITH RECURSIVE parents(name) AS (
                    SELECT ? UNION SELECT conforms_to FROM parents p
                    JOIN uti ON type_identifier=p.name JOIN uti_conforms c ON c.uti=uti.id
                 ) SELECT 1 FROM parents WHERE name='public.data'""", plain) == 1,
        first(lookup, extension, "TXT") == plain,
        first("""SELECT value FROM uti_tag t JOIN uti ON t.uti=uti.id
                 WHERE type_identifier=? AND tag=? ORDER BY t.id""", plain, mime) == "text/plain",
        first(lookup, mime, "text/plain") == plain,
        first(lookup, extension, "nonexistent-tirol-extension") is None,
        first("PRAGMA integrity_check") == "ok",
    ]
    if not all(checks):
        raise ValueError(f"CoreTypes registry checks failed {checks}")


def build(darling, output):
    root = darling / "src/frameworks/CoreServices"
    plist = pinned(root / "CoreTypes/Info.plist",
                   "f85b0b20c6168ee7f03dfdac1e49cb50f9ab012c2c1a1ea84cb0a5547011c96f")
    schema = pinned(root / "src/LaunchServices/launchservicesd/schema.sql",
                    "6684034c7597de6e6ff9535d245047b2932caa877ca305e988baef403798e183")
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(schema.decode())
        try:
            verify(db)
        except ValueError:
            pass
        else:
            raise RuntimeError("empty schema passed the registry checks")
        populate(db, plistlib.loads(plist)["UTExportedTypeDeclarations"])
        verify(db)
        payload = db.serialize()
    with output.open("xb") as f:
        f.write(payload)
    with closing(sqlite3.connect(output.resolve().as_uri() + "?mode=ro", uri=True)) as db:
        verify(db)
    print(f"154 CoreTypes entries verified read-only, {len(payload)} bytes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("darling", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.darling, args.output)
