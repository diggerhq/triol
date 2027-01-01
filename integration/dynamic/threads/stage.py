"""Install the threaded C06-1 profile in an unpacked #352 guest tree."""
from pathlib import Path
import shutil

here = Path(__file__).resolve().parent


def stage():
    if Path(".git").exists() or not (Path(".l056-stage").is_file() or Path(".c0611-stage").is_file()):
        raise RuntimeError("Expected a disposable C06 or L05-6 stage")
    kernel = Path("integration/dynamic/kernel")
    guest = kernel / "src/guest.rs"
    source = guest.read_text()
    hook = "let task = from_prepared("
    if source.count(hook) != 1 or "pthread::prepare(" in source:
        raise RuntimeError("Expected C06-1 before B07 handoff")
    adapter = kernel / "src/guest/pthread.rs"
    shutil.copyfile(here / "pthread.rs", adapter)
    guest.write_text(source.replace(hook, "pthread::prepare(&mut space, &mut be);\n        " + hook))
    return adapter


if __name__ == "__main__":
    stage()
