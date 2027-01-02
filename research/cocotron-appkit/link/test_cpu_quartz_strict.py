"""Exercise the strict linker on small, original ARM64 host fixtures."""
from contextlib import redirect_stderr
import io
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.cpu_quartz_strict import link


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

            provider = library("inc.dylib", compile_unit("inc", "int inc(int n){return n+1;}"))
            other = library("dec.dylib", compile_unit("dec", "int dec(int n){return n-1;}"))
            caller = compile_unit("call", "extern int inc(int); int step(int n){return inc(n);}")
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
