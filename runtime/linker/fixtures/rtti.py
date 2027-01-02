"""Generate a classic dylib RTTI name reference with the planner's Mach-O writer."""
from pathlib import Path
import runpy
import sys

gen = runpy.run_path(str(Path(__file__).resolve().parents[2] / "plan/fixtures/gen.py"))
out = Path(sys.argv[1]) / "marked"
out.mkdir(parents=True)
abi = "/usr/lib/libc++abi.dylib"
vtable = "__ZTVN10__cxxabiv117__class_type_infoE"
(out / "tplan").write_bytes(gen["exe"]())
(out / "libtplan.dylib").write_bytes(gen["lib"](
    rtti=b"3Foo", deps=[(gen["LC_LOAD_DYLIB"], abi)],
    binds=[("got", 32, 1, vtable, False, 16)],
    rebases_data=[(8, (1 << 63) | 0x1080)]))
(out / "libc++abi.dylib").write_bytes(gen["lib"](
    install=abi, exports={vtable: (0, 0x1000)}))
