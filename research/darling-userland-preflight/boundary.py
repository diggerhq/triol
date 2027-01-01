"""Independent A12 graph boundary. Original synthetic inputs, Apache-2.0."""
from pathlib import Path
import json
import subprocess
import sys

out = Path("boundary")
out.mkdir(exist_ok=True)
flags = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
         "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info"]
links = []
store = []
for i in range(1, 33):
    name = f"/usr/lib/boundary{i}.dylib"
    dylib = str(out / f"{i}.dylib")
    subprocess.run(flags + ["-dylib", "-install_name", name, "-o", dylib,
                            "probe/probe.o"], check=True)
    links.extend(["-needed_library", dylib])
    store.extend(["--image", f"{name}={dylib}", "--slide", f"{name}={0x400000000+i*0x100000:x}"])
    if i < 31:
        continue
    exe = str(out / "main")
    subprocess.run(flags + ["-pagezero_size", "0x4000", "-o", exe, "probe/probe.o"] + links,
                   check=True)
    result = subprocess.run(["runtime/start/target/debug/tstart", "--out", str(out),
                             "--main", "/bin/main", "--image", f"/bin/main={exe}",
                             "--interp", "/usr/lib/dyld=c05/build/dyld",
                             "--slide", "/bin/main=0x100000000", "--arg", "main"] + store,
                            stdout=subprocess.PIPE, text=True)
    record = json.loads(result.stdout)
    print(i+1, record.get("status"), record.get("reason"), record.get("detail"))
    if i == 31:
        if result.returncode != 0 or record["status"] != "ok":
            sys.exit("32-image plan failed")
    elif (result.returncode != 1 or record.get("reason") != "too_many_images"
          or name not in record["detail"]):
        sys.exit("missing A12 image 33 refusal")
