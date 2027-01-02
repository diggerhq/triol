"""Host controls using real shared libraries, never linked into the guest."""
from pathlib import Path
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
llvm, other, vulkan = sys.argv[1:]
with tempfile.TemporaryDirectory() as temp:
    exe = Path(temp)/"check"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I", here,
                    "-x", "c", "-", "-ldl", "-o", exe], check=True, text=True, input='''
#include "dependencies.h"
int main(int argc, char **argv) {
    return argc == 3 ? inspectDependencies(argv[1], argv[2]) : 127;
}
''')
    missing = str(Path(temp)/"absent")
    for left, right, status, first, second in [
        (llvm, vulkan, 0, "LLVM major\n21\n", "Vulkan symbol found"),
        (missing, vulkan, 1, "open failed", "Vulkan symbol found"),
        (vulkan, vulkan, 2, "symbol failed", "Vulkan symbol found"),
        (other, vulkan, 3, "LLVM major", "Vulkan symbol found"),
        (llvm, missing, 16, "LLVM major\n21\n", "open failed"),
        (llvm, llvm, 32, "LLVM major\n21\n", "symbol failed"),
        (missing, missing, 17, "open failed", "open failed"),
        (vulkan, llvm, 34, "symbol failed", "symbol failed"),
    ]:
        result = subprocess.run([exe, left, right], capture_output=True, text=True)
        log = result.stderr
        start = log.find(first)
        if (result.returncode != status or start < 0 or second not in log[start + len(first):]
                or "no loader error" in log):
            raise RuntimeError((left, right, result.returncode, log))
        print("PASS", status, first.strip().replace("\n", " "), second)
