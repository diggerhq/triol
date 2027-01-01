#!/usr/bin/env python3
"""Compile the X04 keyboard layouts from the pinned xkeyboard-config subset.

Original code (Apache-2.0). Reads only desktop/input/third_party/xkeyboard-config (imported
through I01 with PROVENANCE.json). Parses the subset of the xkb symbols language those files
use (include with merge modes, key / replace key / override key, symbols[Group1], type
annotations; actions, overlays and modifier_map are skipped), merges group 1 per level as
libxkbcommon does (a later definition overrides the levels it names and keeps the others;
`replace key` drops the old key), and resolves keysym names through an original table of the
keysyms these layouts use. Unknown keysym names, unknown key names and missing include files
are errors.

  xkbgen.py --json OUT.json      layouts as JSON (the host model reads this)
  xkbgen.py --write              write src/layouts_gen.rs and src/keys_gen.rs
  xkbgen.py --check              fail if either file differs from what this tool writes
"""
import argparse
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
XKC = os.path.join(ROOT, "third_party", "xkeyboard-config")
sys.path.insert(0, HERE)
import keytable  # noqa: E402

# Layouts X04 ships. `symbols` follows xkeyboard-config's rules for model pc105 ("pc" first).
# `physical` picks the keyboard type macOS reports (ISO swaps TLDE/LSGT key codes).
LAYOUTS = [
    {"id": "us", "symbols": ["pc", "macintosh_vndr/us(extended)"], "physical": "ansi",
     "mac_source": "U.S."},
    {"id": "de", "symbols": ["pc", "macintosh_vndr/de(basic)"], "physical": "iso",
     "mac_source": "German"},
    {"id": "jp", "symbols": ["pc", "macintosh_vndr/jp(usmac)"], "physical": "jis",
     "mac_source": "Japanese - Romaji / ABC on a JIS keyboard"},
]

# ---------------------------------------------------------------- keysyms (original table)
# Keysym name -> Unicode scalar, for the names these layouts use. Values are the character
# each keysym stands for (X11 protocol appendix A: Latin-1 keysyms equal their code point;
# U+XXXX names are handled below). Dead keys map to their spacing accent and are marked dead.
ASCII = {
    "space": " ", "exclam": "!", "quotedbl": '"', "numbersign": "#", "dollar": "$",
    "percent": "%", "ampersand": "&", "apostrophe": "'", "parenleft": "(", "parenright": ")",
    "asterisk": "*", "plus": "+", "comma": ",", "minus": "-", "period": ".", "slash": "/",
    "colon": ":", "semicolon": ";", "less": "<", "equal": "=", "greater": ">",
    "question": "?", "at": "@", "bracketleft": "[", "backslash": "\\", "bracketright": "]",
    "asciicircum": "^", "underscore": "_", "grave": "`", "braceleft": "{", "bar": "|",
    "braceright": "}", "asciitilde": "~",
}
LATIN1 = {
    "nobreakspace": 0xA0, "exclamdown": 0xA1, "cent": 0xA2, "sterling": 0xA3,
    "currency": 0xA4, "yen": 0xA5, "brokenbar": 0xA6, "section": 0xA7, "diaeresis": 0xA8,
    "copyright": 0xA9, "ordfeminine": 0xAA, "guillemotleft": 0xAB, "notsign": 0xAC,
    "hyphen": 0xAD, "registered": 0xAE, "macron": 0xAF, "degree": 0xB0, "plusminus": 0xB1,
    "twosuperior": 0xB2, "threesuperior": 0xB3, "acute": 0xB4, "mu": 0xB5, "paragraph": 0xB6,
    "periodcentered": 0xB7, "cedilla": 0xB8, "onesuperior": 0xB9, "masculine": 0xBA,
    "guillemotright": 0xBB, "onequarter": 0xBC, "onehalf": 0xBD, "threequarters": 0xBE,
    "questiondown": 0xBF, "Agrave": 0xC0, "Aacute": 0xC1, "Acircumflex": 0xC2,
    "Atilde": 0xC3, "Adiaeresis": 0xC4, "Aring": 0xC5, "AE": 0xC6, "Ccedilla": 0xC7,
    "Egrave": 0xC8, "Eacute": 0xC9, "Ecircumflex": 0xCA, "Ediaeresis": 0xCB, "Igrave": 0xCC,
    "Iacute": 0xCD, "Icircumflex": 0xCE, "Idiaeresis": 0xCF, "ETH": 0xD0, "Ntilde": 0xD1,
    "Ograve": 0xD2, "Oacute": 0xD3, "Ocircumflex": 0xD4, "Otilde": 0xD5, "Odiaeresis": 0xD6,
    "multiply": 0xD7, "Oslash": 0xD8, "Ugrave": 0xD9, "Uacute": 0xDA, "Ucircumflex": 0xDB,
    "Udiaeresis": 0xDC, "Yacute": 0xDD, "THORN": 0xDE, "ssharp": 0xDF, "agrave": 0xE0,
    "aacute": 0xE1, "acircumflex": 0xE2, "atilde": 0xE3, "adiaeresis": 0xE4, "aring": 0xE5,
    "ae": 0xE6, "ccedilla": 0xE7, "egrave": 0xE8, "eacute": 0xE9, "ecircumflex": 0xEA,
    "ediaeresis": 0xEB, "igrave": 0xEC, "iacute": 0xED, "icircumflex": 0xEE,
    "idiaeresis": 0xEF, "eth": 0xF0, "ntilde": 0xF1, "ograve": 0xF2, "oacute": 0xF3,
    "ocircumflex": 0xF4, "otilde": 0xF5, "odiaeresis": 0xF6, "division": 0xF7,
    "oslash": 0xF8, "ugrave": 0xF9, "uacute": 0xFA, "ucircumflex": 0xFB, "udiaeresis": 0xFC,
    "yacute": 0xFD, "thorn": 0xFE, "ydiaeresis": 0xFF,
}
OTHER = {
    "EuroSign": 0x20AC, "trademark": 0x2122, "oneeighth": 0x215B, "threeeighths": 0x215C,
    "fiveeighths": 0x215D, "seveneighths": 0x215E, "leftarrow": 0x2190, "uparrow": 0x2191,
    "rightarrow": 0x2192, "downarrow": 0x2193, "lstroke": 0x142, "Lstroke": 0x141,
    "tslash": 0x167, "Tslash": 0x166, "idotless": 0x131, "dstroke": 0x111, "hstroke": 0x127,
    "Hstroke": 0x126, "eng": 0x14B, "ENG": 0x14A, "kra": 0x138, "Greek_OMEGA": 0x3A9,
    "doublelowquotemark": 0x201E, "singlelowquotemark": 0x201A,
    "leftdoublequotemark": 0x201C, "rightdoublequotemark": 0x201D,
    "leftsinglequotemark": 0x2018, "rightsinglequotemark": 0x2019, "emdash": 0x2014,
    "endash": 0x2013, "ellipsis": 0x2026, "dagger": 0x2020,
}
KEYPAD = {
    "KP_0": "0", "KP_1": "1", "KP_2": "2", "KP_3": "3", "KP_4": "4", "KP_5": "5",
    "KP_6": "6", "KP_7": "7", "KP_8": "8", "KP_9": "9", "KP_Decimal": ".",
    "KP_Separator": ",", "KP_Add": "+", "KP_Subtract": "-", "KP_Multiply": "*",
    "KP_Divide": "/", "KP_Equal": "=",
}
# Dead keysym -> spacing accent character (what the key produces alone).
DEAD = {
    "dead_grave": 0x60, "dead_acute": 0xB4, "dead_circumflex": 0x5E, "dead_tilde": 0x7E,
    "dead_diaeresis": 0xA8, "dead_cedilla": 0xB8, "dead_macron": 0xAF,
    "dead_abovering": 0x2DA, "dead_caron": 0x2C7, "dead_breve": 0x2D8,
    "dead_doubleacute": 0x2DD, "dead_ogonek": 0x2DB, "dead_abovedot": 0x2D9,
    "dead_belowdot": 0x323, "dead_hook": 0x309, "dead_horn": 0x31B,
}
# Keysyms with no character: the key table (keytable.py) gives these keys their NSEvent.
NOCHAR_RE = re.compile(
    r"^(NoSymbol|VoidSymbol|KP_(Home|Up|Prior|Left|Begin|Right|End|Down|Next|Insert|Delete|"
    r"Enter)|Shift_[LR]|Control_[LR]|Alt_[LR]|Meta_[LR]|Super_[LR]|Hyper_[LR]|Caps_Lock|"
    r"ISO_Level3_Shift|ISO_Level5_Shift|Mode_switch|BackSpace|Tab|ISO_Left_Tab|Return|"
    r"Escape|Delete|Insert|Home|End|Prior|Next|Up|Down|Left|Right|Print|Execute|Sys_Req|"
    r"Pause|Break|Scroll_Lock|Num_Lock|Menu|Multi_key|Clear|Help|F\d+|XF86\w+|Terminate_Server|"
    r"Eisu_toggle|Zenkaku_Hankaku|Kanji|Muhenkan|Henkan|Hiragana_Katakana|Romaji|"
    r"Hangul|Hangul_Hanja)$")

DEAD_FLAG = 0x8000_0000
NONE = 0


def keysym(name):
    """Keysym name -> (encoded u32, description). Raises on an unknown name."""
    if name in ASCII:
        return ord(ASCII[name])
    if len(name) == 1 and 0x21 <= ord(name) < 0x7F:
        return ord(name)
    if name in LATIN1:
        return LATIN1[name]
    if name in OTHER:
        return OTHER[name]
    if name in KEYPAD:
        return ord(KEYPAD[name])
    if name in DEAD:
        return DEAD_FLAG | DEAD[name]
    m = re.fullmatch(r"U\+?([0-9A-Fa-f]{4,6})", name)
    if m:
        return int(m.group(1), 16)
    if re.fullmatch(r"[0-9]", name):
        return ord(name)
    if NOCHAR_RE.match(name):
        return NONE
    raise KeyError(name)


# ---------------------------------------------------------------- parser

TOKEN = re.compile(r'"[^"]*"|<[^>]+>|[A-Za-z_][A-Za-z0-9_+]*|[0-9]+|[{}\[\]();=,.!+-]')


def strip_comments(text):
    text = re.sub(r"/\*.*?\*/", " ", text, flags=re.S)
    return re.sub(r"(//|#)[^\n]*", " ", text)


def tokens(text):
    return TOKEN.findall(strip_comments(text))


def parse_file(path):
    """{section name: [statements]}, plus the default section's name."""
    toks = tokens(open(path, encoding="utf-8").read())
    sections, default, i = {}, None, 0
    while i < len(toks):
        flags = []
        while i < len(toks) and toks[i] != "xkb_symbols":
            flags.append(toks[i])
            i += 1
        if i >= len(toks):
            break
        name = toks[i + 1].strip('"')
        assert toks[i + 2] == "{", (path, name)
        depth, j = 1, i + 3
        while depth:
            depth += {"{": 1, "}": -1}.get(toks[j], 0)
            j += 1
        sections[name] = statements(toks[i + 3:j - 1], path, name)
        if "default" in flags and default is None:
            default = name
        i = j + 1 if j < len(toks) and toks[j] == ";" else j
    if default is None:
        default = next(iter(sections))
    return sections, default


def statements(toks, path, section):
    out, i = [], 0
    while i < len(toks):
        t = toks[i]
        if t in ("include", "augment", "override", "replace") and i + 1 < len(toks) \
                and toks[i + 1].startswith('"'):
            mode = {"include": "override", "augment": "augment"}.get(t, t)
            out.append(("include", mode, toks[i + 1].strip('"')))
            i += 2
            continue
        mode = "override"
        if t in ("replace", "override", "augment") and i + 1 < len(toks) and toks[i + 1] == "key":
            mode, i = t, i + 1
            t = toks[i]
        if t == "key" and i + 1 < len(toks) and toks[i + 1].startswith("<"):
            name = toks[i + 1][1:-1]
            assert toks[i + 2] == "{", (path, section, name)
            depth, j = 1, i + 3
            while depth:
                depth += {"{": 1, "}": -1}.get(toks[j], 0)
                j += 1
            out.append(("key", mode, name, key_symbols(toks[i + 3:j - 1])))
            i = j
            continue
        # name[...], key.type, modifier_map, virtual_modifiers ...: skip to ';'
        while i < len(toks) and toks[i] != ";":
            if toks[i] == "{":
                depth = 1
                i += 1
                while depth:
                    depth += {"{": 1, "}": -1}.get(toks[i], 0)
                    i += 1
                continue
            i += 1
        i += 1
    return out


def key_symbols(body):
    """Group-1 symbol list of a key body, or None if it only sets type/actions/overlays."""
    i = 0
    while i < len(body):
        if body[i] == "[":
            prev = body[i - 1] if i else ","
            prev2 = body[i - 3] if i >= 3 else ""
            # `[ ... ]` bare, or `symbols[Group1]= [ ... ]`; skip `actions[...]= [ ... ]`
            j = body.index("]", i)
            if prev in (",", "{") or i == 0:
                return [t for t in body[i + 1:j] if t != ","]
            if prev == "=" and prev2 != "actions" and body[i - 5:i - 4] == ["symbols"]:
                return [t for t in body[i + 1:j] if t != ","]
            i = j + 1
            continue
        i += 1
    return None


# ---------------------------------------------------------------- merge

class Compiler:
    def __init__(self, base, names):
        self.base = base
        self.names = names
        self.files = {}
        self.used = set()
        self.dropped = set()

    def section(self, ref):
        m = re.fullmatch(r"([A-Za-z0-9_/]+)(?:\(([A-Za-z0-9_]+)\))?", ref)
        if not m:
            raise ValueError(f"bad include {ref!r}")
        fname, sec = m.group(1), m.group(2)
        path = os.path.join(self.base, "symbols", fname)
        if not os.path.isfile(path):
            raise FileNotFoundError(f"include {ref!r}: symbols/{fname} not imported")
        if path not in self.files:
            self.files[path] = parse_file(path)
        sections, default = self.files[path]
        sec = sec or default
        if sec not in sections:
            raise KeyError(f"include {ref!r}: no section {sec!r}")
        self.used.add(f"symbols/{fname}")
        return sections[sec]

    def compile(self, ref, keys=None, mode="override"):
        keys = {} if keys is None else keys
        for part in re.split(r"(?=[+|])", ref):
            m = mode
            if part[:1] in "+|":
                m = "override" if part[0] == "+" else "augment"
                part = part[1:]
            self.apply(self.section(part), keys, m)
        return keys

    def apply(self, stmts, keys, outer):
        for st in stmts:
            if st[0] == "include":
                self.compile(st[2], keys, "augment" if outer == "augment" else st[1])
                continue
            _, mode, xname, syms = st
            if xname not in self.names:
                # xkbcommon drops symbols for keys the keycodes section lacks (<NFER> ...)
                self.dropped.add(xname)
                continue
            name = self.names[xname]  # evdev code: aliases (<AC12> = <BKSL>) merge
            if syms is None:
                continue
            if outer == "augment":
                mode = "augment"
            old = keys.get(name)
            if mode == "replace" or old is None:
                keys[name] = list(syms)
                continue
            width = max(len(old), len(syms))
            new = []
            for lv in range(width):
                a = old[lv] if lv < len(old) else "NoSymbol"
                b = syms[lv] if lv < len(syms) else "NoSymbol"
                if mode == "augment":
                    new.append(a if a != "NoSymbol" else b)
                else:
                    new.append(b if b != "NoSymbol" else a)
            keys[name] = new


def evdev_names(base):
    """<NAME> -> evdev code from the pinned keycodes/evdev (xkb code - 8), aliases resolved."""
    codes, aliases = {}, {}
    for path in ("keycodes/evdev", "keycodes/aliases"):
        text = strip_comments(open(os.path.join(base, path), encoding="utf-8").read())
        for m in re.finditer(r"<([^>]+)>\s*=\s*(\d+)\s*;", text):
            codes.setdefault(m.group(1), int(m.group(2)) - 8)
        for m in re.finditer(r"alias\s*<([^>]+)>\s*=\s*<([^>]+)>\s*;", text):
            aliases.setdefault(m.group(1), m.group(2))
    for a, t in aliases.items():
        if t in codes:
            codes.setdefault(a, codes[t])
    return codes


def build(base=XKC):
    names = evdev_names(base)
    errors = []
    table = {}
    for k in keytable.KEYS:
        evdev, _, _, xkb, _, cls, _ = k
        if names.get(xkb) != evdev:
            errors.append(f"key table: <{xkb}> is evdev {names.get(xkb)} in keycodes/evdev, "
                          f"table says {evdev}")
        table[evdev] = k
    out = []
    used = set()
    for spec in LAYOUTS:
        comp = Compiler(base, names)
        keys = {}
        for ref in spec["symbols"]:
            comp.compile(ref, keys)
        used |= comp.used
        rows = []
        for code, syms in sorted(keys.items()):
            k = table.get(code)
            if k is None or k[5] not in ("char", "pad"):
                continue
            levels = []
            for s in syms[:4]:
                try:
                    levels.append(keysym(s))
                except KeyError:
                    errors.append(f"{spec['id']}: <{xkb}> unknown keysym {s!r}")
                    levels.append(NONE)
            levels += [NONE] * (4 - len(levels))
            if k[5] == "pad":
                # Mac keypads are always numeric: the NumLock level, else level 1.
                c = levels[1] or levels[0]
                levels = [c, c, c, c]
            xkb = k[3]
            rows.append({"xkb": xkb, "evdev": k[0], "levels": levels, "syms": syms[:4]})
        missing = [k[3] for k in keytable.KEYS if k[5] == "char" and k[0] not in keys
                   and not (spec["physical"] != "jis" and k[3] in ("AB11", "AE13"))]
        for m in missing:
            errors.append(f"{spec['id']}: no symbols for <{m}>")
        out.append(dict(spec, keys=rows))
    if errors:
        raise SystemExit("xkbgen: " + "\n  ".join(errors))
    return {"format": "tirol-x04-layouts", "v": 0, "source": "third_party/xkeyboard-config",
            "files": sorted(used), "layouts": out}


def rust(data):
    lines = [
        "// @generated by desktop/input/tools/xkbgen.py from the pinned xkeyboard-config",
        "// subset in third_party/xkeyboard-config (see PROVENANCE.json). Do not edit.",
        "// Files: " + ", ".join(data["files"]),
        "use crate::layout::{KeyLevels, Layout, Physical};",
        "",
    ]
    for lay in data["layouts"]:
        name = lay["id"].upper()
        lines.append(f"const {name}_KEYS: &[KeyLevels] = &[")
        for r in lay["keys"]:
            lv = ", ".join(f"0x{v:08x}" for v in r["levels"])
            lines.append(f"    KeyLevels {{ evdev: {r['evdev']}, levels: [{lv}] }}, "
                         f"// <{r['xkb']}> {' '.join(r['syms'])}")
        lines.append("];")
        lines.append(f"pub const {name}: Layout = Layout {{ id: \"{lay['id']}\", "
                     f"physical: Physical::{lay['physical'].capitalize()}, keys: {name}_KEYS }};")
        lines.append("")
    ids = ", ".join(lay["id"].upper() for lay in data["layouts"])
    lines.append(f"pub const ALL: &[Layout] = &[{ids}];")
    return "\n".join(lines) + "\n"


def rust_keys():
    rows = []
    for evdev, hid, mac, xkb, qcode, cls, fixed in sorted(keytable.KEYS):
        c = {"char": "Char", "mod": "Mod", "ime": "Ime"}.get(cls)
        if c is None:
            c = {"pad": "Pad", "fixed": "Fixed", "fn": "Fn", "media": "Media"}[cls]
            c += f"(0x{fixed or 0:x})"
        rows.append(f"    Key {{ evdev: {evdev}, hid: 0x{hid:02x}, mac: 0x{mac:02x}, "
                    f"class: Class::{c} }}, // <{xkb}>")
    mods = [f"    Mod {{ evdev: {e}, flag: 0x{f:x}, device: 0x{d:x} }}, // {n}"
            for e, (n, f, d) in sorted(keytable.MODS.items())]
    return "\n".join([
        "// @generated by desktop/input/tools/xkbgen.py from tools/keytable.py. Do not edit.",
        "use crate::keys::{Class, Key, Mod};",
        "",
        "pub const KEYS: &[Key] = &[", *rows, "];",
        "pub const MODS: &[Mod] = &[", *mods, "];",
        f"pub const END_MARKER: u16 = {keytable.END_MARKER[0]};",
        f"pub const NONCOALESCED: u64 = 0x{keytable.NONCOALESCED:x};",
        f"pub const NUMERIC_PAD: u64 = 0x{keytable.NUMERIC_PAD:x};",
        f"pub const FUNCTION: u64 = 0x{keytable.FUNCTION:x};",
    ]) + "\n"


GENERATED = {"layouts_gen.rs": lambda d: rust(d), "keys_gen.rs": lambda d: rust_keys()}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--json")
    ap.add_argument("--write", action="store_true", help="write src/*_gen.rs")
    ap.add_argument("--check", action="store_true")
    a = ap.parse_args()
    data = build()
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=1, sort_keys=True)
            f.write("\n")
    for name, make in GENERATED.items():
        path = os.path.join(ROOT, "src", name)
        text = make(data)
        if a.write:
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
        if a.check and (not os.path.isfile(path) or open(path, encoding="utf-8").read() != text):
            raise SystemExit(f"xkbgen: src/{name} is stale; run tools/xkbgen.py --write")
    n = {lay["id"]: len(lay["keys"]) for lay in data["layouts"]}
    print(f"xkbgen: layouts {n} from {len(data['files'])} symbol files")


if __name__ == "__main__":
    main()
