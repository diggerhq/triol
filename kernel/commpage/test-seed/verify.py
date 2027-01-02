"""Run K10-1's own grader, then challenge it with a shifted seed."""
from pathlib import Path
import runpy
import subprocess

guest = runpy.run_path("guest.py")
boot = guest["boot"]
work = guest["work"]
elf = work / "target" / guest["target"] / "debug/tirol-dynamic"


def check_default():
    symbols = subprocess.check_output(["llvm-nm", "-C", elf], text=True)
    assert "Rndr" in symbols, "expected unstripped RNDR kernel"
    if "TestSeed" in symbols:
        raise ValueError("TestSeed in default kernel")


# K10-1 finishes with an unseeded image on cortex-a76.
check_default()
print("PASS default ELF has RNDR and no TestSeed")
boot.__globals__["cpu"] = "max"
positive = guest["positive"]
for data in positive(boot("real-seed", "k10-1-test-seed")):
    assert guest["first_difference"](data) is None
    print("PASS all segments", data[:16].hex())
try:
    check_default()
except ValueError as error:
    print("PASS seeded ELF rejected:", error)
else:
    raise SystemExit("symbol check missed seeded kernel")

# Consume one extra word per launch in the temporary guest only.
source = Path(guest["kernel"]) / "src/guest.rs"
text = source.read_text()
assert text.count("seed: Default::default(),") == 1
source.write_text(text.replace("seed: Default::default(),", """seed: {
    use tirol_commpage::entropy::{Source, TestSeed};
    let mut seed = TestSeed::default();
    seed.next().unwrap();
    seed
},"""))
for data in positive(boot("wrong-seed", "k10-1-test-seed")):
    assert guest["first_difference"](data) == "rfc8439_block0"
    print("PASS shifted seed rejected at rfc8439_block0", data[:16].hex())
