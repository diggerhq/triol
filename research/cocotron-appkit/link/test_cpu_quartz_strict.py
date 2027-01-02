"""Exercise the strict linker on small, original ARM64 host fixtures."""
from contextlib import redirect_stderr
import io
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.cpu_quartz_strict import link, check_image
from link.metal_device import METAL
from link.check import probe


class StrictReplay(unittest.TestCase):
    def test_explicit_provider(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            sdk = root/"sdk"
            sdk.mkdir()

            def compile_unit(name, code):
                obj = root/(name + ".o")
                subprocess.run(["clang", "-target", "arm64-apple-macos11", "-x", "c",
                                "-c", "-", "-o", obj], input=code, text=True, check=True)
                return obj

            def library(name, obj, *flags):
                path = sdk/name
                subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                                "11", "11", "-dylib", "-fixup_chains", "-install_name",
                                "/usr/lib/" + name, obj, *flags, "-o", path], check=True)
                return path

            coalesced = compile_unit("weak", "__attribute__((weak)) int increment(int x){return x+1;}"
                                     "int inc(int x){return increment(x);}")
            metal = library("Metal", coalesced, "-install_name", METAL)
            with self.assertRaisesRegex(ValueError, "ordinal -3"):
                check_image(metal)
            self.assertEqual(check_image(metal, metal_sdk=sdk), [("_increment", METAL)])
            with self.assertRaisesRegex(ValueError, "ordinal -3"):
                check_image(metal, METAL, metal_sdk=sdk)
            with self.assertRaisesRegex(ValueError, "ordinal -3"):
                check_image(library("other", coalesced), metal_sdk=sdk)
            directory = sdk/"usr/lib"
            directory.mkdir(parents=True)
            abi = library("libc++abi.dylib", compile_unit("abi",
                "__attribute__((weak)) void _ZdlPv(void *p){}"
                "__attribute__((weak)) void unrelated(void){}"), "-adhoc_codesign")
            installed = directory/abi.name
            external = library("external", compile_unit("drop",
                "extern void _ZdlPv(void *); void drop(void *p){_ZdlPv(p);}"),
                "-install_name", METAL, abi)
            unknown = library("unknown", compile_unit("unknown",
                "extern void unrelated(void); void invoke(void){unrelated();}"),
                "-install_name", METAL, abi)
            with self.assertRaises(FileNotFoundError):
                check_image(external, metal_sdk=sdk)
            abi.rename(installed)
            self.assertEqual(check_image(external, metal_sdk=sdk), [("__ZdlPv", "/usr/lib/libc++abi.dylib")])
            with self.assertRaisesRegex(ValueError, "ordinal -3"):
                check_image(unknown, metal_sdk=sdk)
            alias = library("other-abi.dylib", root/"abi.o")
            indirect = library("unloaded", root/"drop.o", "-install_name", METAL, alias)
            with self.assertRaisesRegex(ValueError, "ordinal -3"):
                check_image(indirect, metal_sdk=sdk)
            empty = library("libc++abi.dylib", compile_unit("empty", "int empty;"), "-adhoc_codesign")
            installed.write_bytes(empty.read_bytes())
            with self.assertRaisesRegex(ValueError, "non-strict import __ZdlPv"):
                check_image(external, metal_sdk=sdk)
            unsigned = library("libc++abi.dylib", root/"abi.o", "-no_adhoc_codesign")
            installed.write_bytes(unsigned.read_bytes())
            with self.assertRaisesRegex(ValueError, "ABI signature"):
                check_image(external, metal_sdk=sdk)
            if shutil.which("ldid"):
                subprocess.run(["ldid", "-S", "-Cadhoc", installed], check=True)
                self.assertEqual(probe.macho.read(installed.read_bytes())["signature"]["kind"], "adhoc")
                self.assertEqual(check_image(external, metal_sdk=sdk), [("__ZdlPv", "/usr/lib/libc++abi.dylib")])
            installed.write_bytes(metal.read_bytes())
            with self.assertRaisesRegex(ValueError, "ABI provider"):
                check_image(external, metal_sdk=sdk)
            provider = library("inc.dylib", compile_unit("inc", "int inc(int n){return n+1;}"))
            other = library("dec.dylib", compile_unit("dec", "int dec(int n){return n-1;}"))
            caller = compile_unit("call", "extern int inc(int); int step(int n){return inc(n);}")
            flat_metal = library("flat-metal", caller, "-install_name", METAL, "-undefined", "dynamic_lookup")
            with self.assertRaisesRegex(ValueError, "ordinal -2"):
                check_image(flat_metal, metal_sdk=sdk)
            link(root, sdk, [caller], [metal], allow_metal_coalescing=True)
            self.assertEqual((root/"strict.bindings").read_text(), "_inc\t" + METAL + "\n")
            (root/"QuartzCore.strict").unlink()
            flat = library("flat.dylib", caller, "-undefined", "dynamic_lookup")
            with self.assertRaisesRegex(ValueError, "non-strict import _inc"):
                link(root, sdk, [caller], [flat])
            with redirect_stderr(io.StringIO()), self.assertRaises(subprocess.CalledProcessError):
                link(root, sdk, [caller], [other])
            self.assertIn("undefined symbol: _inc", (root/"strict.errors").read_text())
            self.assertFalse((root/"QuartzCore.strict").exists())
            link(root, sdk, [caller], [provider])
            self.assertEqual((root/"strict.bindings").read_text(), "_inc\t/usr/lib/inc.dylib\n")


if __name__ == "__main__":
    unittest.main()
