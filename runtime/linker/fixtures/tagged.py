"""Original executable data references encoded as chained 64-bit offsets."""
from pathlib import Path
import runpy
import struct
import sys

gen = runpy.run_path(str(Path(__file__).resolve().parents[2] / "plan/fixtures/gen.py"))


def emit(case, high=0x80, target=0x1080, string=False, reserved=0, width=0x100):
    out = Path(sys.argv[1]) / case
    out.mkdir(parents=True)
    data = bytearray(gen["exe"](chained=True, rtti=b"sample", rebases_data=[(0, target)]))
    field = data.index(b"__const_weak\0")
    struct.pack_into("<Q", data, field + 40, width)
    if string:
        text = data.index(b"__const\0")
        struct.pack_into("<16s", data, text, b"__cstring")
        struct.pack_into("<I", data, text + 64, 2)
        struct.pack_into("<16s", data, field, b"__data")
    else:
        struct.pack_into("<16s", data, field, b"__const")
        data = data.replace(gen["name16"]("__DATA"), gen["name16"]("__DATA_CONST"))
    assert struct.unpack_from("<Q", data, 0x4100)[0] == target
    struct.pack_into("<Q", data, 0x4100, target | high << 36 | reserved << 44)
    (out / "tplan").write_bytes(data)
    (out / "libtplan.dylib").write_bytes(gen["lib"]())


emit("constant")
emit("string", string=True)
emit("other-tag", high=0x81)
emit("code", target=0x1000)
emit("past-end", target=0x10a0)
emit("short-slot", width=7)
emit("reserved", reserved=1)
