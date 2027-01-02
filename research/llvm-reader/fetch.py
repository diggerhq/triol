"""Unpack checksum-pinned public sources into a fresh scratch tree."""
import hashlib
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)
pins = [line.split("\t") for line in (here.parents[1]/"runtime/swift/pins.tsv").read_text().splitlines()
        if line.startswith(("oss\t", "llvm\t"))]
for name, commit in (("Libinfo", "39b70c515baee5b609e7e91693edbd934b6845a1"),
                     ("copyfile", "9f91eb6ced021952278816cdc76ad68da8631ccb")):
    pins.append(("oss", name, "https://github.com/apple-oss-distributions/"+name, "", commit))

checks = {name: digest for digest, name in
          (line.split() for line in (here/"archives.sha256").read_text().splitlines())}
for kind, name, url, tag, commit in pins:
    dest = out/("src" if kind == "llvm" else "oss/"+name)
    archive = out/(name+".tar.gz")
    if not archive.exists():
        url = url.replace("https://github.com/", "https://codeload.github.com/")+"/tar.gz/"+commit
        subprocess.run(["curl", "-fsSL", "--retry", "2", "-o", archive, url], check=True)
    with archive.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != checks[archive.name]:
            raise SystemExit(f"checksum mismatch {archive}")
    dest.mkdir(parents=True)
    parts = []
    if kind == "llvm":
        parts = [f"{name}-{commit}/{sub}" for sub in
                 ("llvm", "cmake", "libcxx", "libcxxabi", "runtimes", "libunwind", "third-party")]
    subprocess.run(["tar", "xzf", archive, "--strip-components=1", "-C", dest, *parts], check=True)
    print(name, commit, flush=True)
