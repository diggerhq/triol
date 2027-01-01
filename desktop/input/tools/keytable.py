"""X04 key table: one row per physical key the translator knows. Original data (Apache-2.0).

Columns: evdev code (Linux input-event-codes numbering, a public ABI fact), HID keyboard
usage (USB HID Usage Tables, page 0x07), macOS virtual key code (the public `kVK_*` values),
xkb key name (checked against the pinned xkeyboard-config `keycodes/evdev` by xkbgen.py),
QEMU qcode (checked at run time: QEMU itself turns the qcode into the evdev code the guest
reads), and a class:

  char    characters come from the compiled layout (levels 1-4)
  pad     keypad: characters from the layout's NumLock level, NSNumericPadKeyMask set
  fixed   a fixed character (Return, Tab, ...), same on every layout
  fn      a function key: NSF7xx private-use character, NSFunctionKeyMask set
  mod     a modifier: flagsChanged only
  ime     a Japanese input-mode key (Eisu / Kana): goes to the input-method hook
  media   volume and mute: an NSSystemDefined event (subtype 8, aux control button) whose
          data1 carries the NX_KEYTYPE_* value in the last column, not a key event

Keys not listed (PROG1, Henkan, F21..F23, ...) have no Mac equivalent: the translator reports
them as unsupported. F24 is the harness end marker (drive.py), never an NSEvent.

ISO and ANSI/JIS keyboards differ in one place: on an ISO keyboard macOS reports the key left
of 1 (evdev GRAVE) as kVK_ISO_Section (0x0A) and the key right of left Shift (evdev 102ND) as
kVK_ANSI_Grave (0x32). `mac` holds the ANSI value; layout.rs swaps the pair for ISO layouts.
"""

# evdev, hid, mac, xkb, qcode, class, fixed-char-or-None
KEYS = [
    (1, 0x29, 0x35, "ESC", "esc", "fixed", 0x1B),
    (2, 0x1E, 0x12, "AE01", "1", "char", None),
    (3, 0x1F, 0x13, "AE02", "2", "char", None),
    (4, 0x20, 0x14, "AE03", "3", "char", None),
    (5, 0x21, 0x15, "AE04", "4", "char", None),
    (6, 0x22, 0x17, "AE05", "5", "char", None),
    (7, 0x23, 0x16, "AE06", "6", "char", None),
    (8, 0x24, 0x1A, "AE07", "7", "char", None),
    (9, 0x25, 0x1C, "AE08", "8", "char", None),
    (10, 0x26, 0x19, "AE09", "9", "char", None),
    (11, 0x27, 0x1D, "AE10", "0", "char", None),
    (12, 0x2D, 0x1B, "AE11", "minus", "char", None),
    (13, 0x2E, 0x18, "AE12", "equal", "char", None),
    (14, 0x2A, 0x33, "BKSP", "backspace", "fixed", 0x7F),
    (15, 0x2B, 0x30, "TAB", "tab", "fixed", 0x09),
    (16, 0x14, 0x0C, "AD01", "q", "char", None),
    (17, 0x1A, 0x0D, "AD02", "w", "char", None),
    (18, 0x08, 0x0E, "AD03", "e", "char", None),
    (19, 0x15, 0x0F, "AD04", "r", "char", None),
    (20, 0x17, 0x11, "AD05", "t", "char", None),
    (21, 0x1C, 0x10, "AD06", "y", "char", None),
    (22, 0x18, 0x20, "AD07", "u", "char", None),
    (23, 0x0C, 0x22, "AD08", "i", "char", None),
    (24, 0x12, 0x1F, "AD09", "o", "char", None),
    (25, 0x13, 0x23, "AD10", "p", "char", None),
    (26, 0x2F, 0x21, "AD11", "bracket_left", "char", None),
    (27, 0x30, 0x1E, "AD12", "bracket_right", "char", None),
    (28, 0x28, 0x24, "RTRN", "ret", "fixed", 0x0D),
    (29, 0xE0, 0x3B, "LCTL", "ctrl", "mod", None),
    (30, 0x04, 0x00, "AC01", "a", "char", None),
    (31, 0x16, 0x01, "AC02", "s", "char", None),
    (32, 0x07, 0x02, "AC03", "d", "char", None),
    (33, 0x09, 0x03, "AC04", "f", "char", None),
    (34, 0x0A, 0x05, "AC05", "g", "char", None),
    (35, 0x0B, 0x04, "AC06", "h", "char", None),
    (36, 0x0D, 0x26, "AC07", "j", "char", None),
    (37, 0x0E, 0x28, "AC08", "k", "char", None),
    (38, 0x0F, 0x25, "AC09", "l", "char", None),
    (39, 0x33, 0x29, "AC10", "semicolon", "char", None),
    (40, 0x34, 0x27, "AC11", "apostrophe", "char", None),
    (41, 0x35, 0x32, "TLDE", "grave_accent", "char", None),
    (42, 0xE1, 0x38, "LFSH", "shift", "mod", None),
    (43, 0x31, 0x2A, "BKSL", "backslash", "char", None),
    (44, 0x1D, 0x06, "AB01", "z", "char", None),
    (45, 0x1B, 0x07, "AB02", "x", "char", None),
    (46, 0x06, 0x08, "AB03", "c", "char", None),
    (47, 0x19, 0x09, "AB04", "v", "char", None),
    (48, 0x05, 0x0B, "AB05", "b", "char", None),
    (49, 0x11, 0x2D, "AB06", "n", "char", None),
    (50, 0x10, 0x2E, "AB07", "m", "char", None),
    (51, 0x36, 0x2B, "AB08", "comma", "char", None),
    (52, 0x37, 0x2F, "AB09", "dot", "char", None),
    (53, 0x38, 0x2C, "AB10", "slash", "char", None),
    (54, 0xE5, 0x3C, "RTSH", "shift_r", "mod", None),
    (55, 0x55, 0x43, "KPMU", "kp_multiply", "pad", None),
    (56, 0xE2, 0x3A, "LALT", "alt", "mod", None),
    (57, 0x2C, 0x31, "SPCE", "spc", "char", None),
    (58, 0x39, 0x39, "CAPS", "caps_lock", "mod", None),
    (59, 0x3A, 0x7A, "FK01", "f1", "fn", 0xF704),
    (60, 0x3B, 0x78, "FK02", "f2", "fn", 0xF705),
    (61, 0x3C, 0x63, "FK03", "f3", "fn", 0xF706),
    (62, 0x3D, 0x76, "FK04", "f4", "fn", 0xF707),
    (63, 0x3E, 0x60, "FK05", "f5", "fn", 0xF708),
    (64, 0x3F, 0x61, "FK06", "f6", "fn", 0xF709),
    (65, 0x40, 0x62, "FK07", "f7", "fn", 0xF70A),
    (66, 0x41, 0x64, "FK08", "f8", "fn", 0xF70B),
    (67, 0x42, 0x65, "FK09", "f9", "fn", 0xF70C),
    (68, 0x43, 0x6D, "FK10", "f10", "fn", 0xF70D),
    (69, 0x53, 0x47, "NMLK", "num_lock", "pad", 0xF739),
    (71, 0x5F, 0x59, "KP7", "kp_7", "pad", None),
    (72, 0x60, 0x5B, "KP8", "kp_8", "pad", None),
    (73, 0x61, 0x5C, "KP9", "kp_9", "pad", None),
    (74, 0x56, 0x4E, "KPSU", "kp_subtract", "pad", None),
    (75, 0x5C, 0x56, "KP4", "kp_4", "pad", None),
    (76, 0x5D, 0x57, "KP5", "kp_5", "pad", None),
    (77, 0x5E, 0x58, "KP6", "kp_6", "pad", None),
    (78, 0x57, 0x45, "KPAD", "kp_add", "pad", None),
    (79, 0x59, 0x53, "KP1", "kp_1", "pad", None),
    (80, 0x5A, 0x54, "KP2", "kp_2", "pad", None),
    (81, 0x5B, 0x55, "KP3", "kp_3", "pad", None),
    (82, 0x62, 0x52, "KP0", "kp_0", "pad", None),
    (83, 0x63, 0x41, "KPDL", "kp_decimal", "pad", None),
    (86, 0x64, 0x0A, "LSGT", "less", "char", None),
    (87, 0x44, 0x67, "FK11", "f11", "fn", 0xF70E),
    (88, 0x45, 0x6F, "FK12", "f12", "fn", 0xF70F),
    (89, 0x87, 0x5E, "AB11", "ro", "char", None),
    (95, 0x8C, 0x5F, "JPCM", None, "pad", None),
    (96, 0x58, 0x4C, "KPEN", "kp_enter", "pad", 0x03),
    (97, 0xE4, 0x3E, "RCTL", "ctrl_r", "mod", None),
    (98, 0x54, 0x4B, "KPDV", "kp_divide", "pad", None),
    (100, 0xE6, 0x3D, "RALT", "alt_r", "mod", None),
    (102, 0x4A, 0x73, "HOME", "home", "fn", 0xF729),
    (103, 0x52, 0x7E, "UP", "up", "fn", 0xF700),
    (104, 0x4B, 0x74, "PGUP", "pgup", "fn", 0xF72C),
    (105, 0x50, 0x7B, "LEFT", "left", "fn", 0xF702),
    (106, 0x4F, 0x7C, "RGHT", "right", "fn", 0xF703),
    (107, 0x4D, 0x77, "END", "end", "fn", 0xF72B),
    (108, 0x51, 0x7D, "DOWN", "down", "fn", 0xF701),
    (109, 0x4E, 0x79, "PGDN", "pgdn", "fn", 0xF72D),
    (110, 0x49, 0x72, "INS", "insert", "fn", 0xF746),
    (111, 0x4C, 0x75, "DELE", "delete", "fn", 0xF728),
    (113, 0x7F, 0x4A, "MUTE", "audiomute", "media", 7),
    (114, 0x81, 0x49, "VOL-", "volumedown", "media", 1),
    (115, 0x80, 0x48, "VOL+", "volumeup", "media", 0),
    (117, 0x67, 0x51, "KPEQ", "kp_equals", "pad", None),
    (122, 0x90, 0x68, "HNGL", "lang1", "ime", None),
    (123, 0x91, 0x66, "HJCV", "lang2", "ime", None),
    (124, 0x89, 0x5D, "AE13", "yen", "char", None),
    (125, 0xE3, 0x37, "LWIN", "meta_l", "mod", None),
    (126, 0xE7, 0x36, "RWIN", "meta_r", "mod", None),
    (127, 0x65, 0x6E, "COMP", "compose", "fn", 0xF735),
    (138, 0x75, 0x72, "HELP", "help", "fn", 0xF746),
    (183, 0x68, 0x69, "FK13", "f13", "fn", 0xF710),
    (184, 0x69, 0x6B, "FK14", "f14", "fn", 0xF711),
    (185, 0x6A, 0x71, "FK15", "f15", "fn", 0xF712),
    (186, 0x6B, 0x6A, "FK16", "f16", "fn", 0xF713),
    (187, 0x6C, 0x40, "FK17", "f17", "fn", 0xF714),
    (188, 0x6D, 0x4F, "FK18", "f18", "fn", 0xF715),
    (189, 0x6E, 0x50, "FK19", "f19", "fn", 0xF716),
    (190, 0x6F, 0x5A, "FK20", "f20", "fn", 0xF717),
]

# Harness end marker: delivered by drive.py after each script, consumed by the guest harness.
END_MARKER = (194, "f24")

# Modifier keys: evdev -> (name, device-independent flag, device-dependent flag).
# Flags: NSEventModifierFlag* values; device bits as in IOKit's IOLLEvent.h (NX_DEVICE*).
MODS = {
    42: ("shift", 0x20000, 0x0002),
    54: ("shift", 0x20000, 0x0004),
    29: ("control", 0x40000, 0x0001),
    97: ("control", 0x40000, 0x2000),
    56: ("option", 0x80000, 0x0020),
    100: ("option", 0x80000, 0x0040),
    125: ("command", 0x100000, 0x0008),
    126: ("command", 0x100000, 0x0010),
    58: ("capslock", 0x10000, 0),
}
NONCOALESCED = 0x100  # NX_NONCOALSESCEDMASK: set on every event macOS posts
NUMERIC_PAD = 0x200000
FUNCTION = 0x800000


def by_evdev():
    return {k[0]: k for k in KEYS}
