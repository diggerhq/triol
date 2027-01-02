"""Build a chained executable with a bundled provider and two initializer offsets."""
from pathlib import Path
import runpy
import struct
import sys

gen = runpy.run_path(str(Path(__file__).resolve().parents[2] / "plan/fixtures/gen.py"))
out = Path(sys.argv[1]) / "bundle"
out.mkdir(parents=True)
install = "@rpath/libsample.dylib"
paths = [gen["cstr_cmd"](0x8000001c, [12], p)
         for p in ("/first", "@executable_path/../Frameworks")]
data = bytearray(gen["exe"](
    deps=[(gen["LC_LOAD_DYLIB"], install)], extra_cmds=paths,
    chained=True, weak_stream=b"", init_ptrs=0, rtti=struct.pack("<II", 0x1010, 0x1000),
    binds=[("got", 0, -3, "_candidate", False, 0)]))
pos = data.index(b"__const\0")
data[pos:pos+16] = b"__init_offsets".ljust(16, b"\0")
struct.pack_into("<QII", data, pos+40, 8, 0x1080, 2)
struct.pack_into("<I", data, pos+64, 0x16)
(out / "tplan").write_bytes(data)
(out / "libsample.dylib").write_bytes(gen["lib"](
    install=install, chained=True, weak_stream=b"",
    binds=[("got", 0, -3, "_candidate", False, 0)], exports={"_candidate": (4, 0x1010)}))
