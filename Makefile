TARGET := aarch64-unknown-none-softfloat
BOOT := kernel/boot/Cargo.toml
IMAGE := kernel/image/Cargo.toml
FLAGS := --offline --locked
ELF := build/kernel/$(TARGET)/debug/tirol-boot
PANIC := build/panic/$(TARGET)/debug/tirol-boot
RAM ?= 512
RUNS ?= 10

.PHONY: check fmt test kernel boot panic smoke bench plan provenance reference verify doctor

doctor:
	rustc -Vv
	cargo --version
	python3 --version
	$(or $(QEMU),qemu-system-aarch64) --version

check:
	cargo check $(FLAGS) --manifest-path $(BOOT) --target $(TARGET) --target-dir build/kernel
	cargo check $(FLAGS) --manifest-path $(IMAGE) --target $(TARGET) --target-dir build/image

fmt:
	cargo fmt --manifest-path $(BOOT) -- --check
	cargo fmt --manifest-path $(IMAGE) -- --check

test:
	cargo test $(FLAGS) --manifest-path $(BOOT) --lib --target-dir build/kernel
	cargo test $(FLAGS) --manifest-path $(IMAGE) --lib --target-dir build/image
	python3 -m unittest -v qa.runner.test_boot
	qa/runner/check.sh

kernel:
	cargo build $(FLAGS) --manifest-path $(BOOT) --target $(TARGET) --target-dir build/kernel

boot: kernel
	python3 -m qa.runner.boot $(ELF) --ram $(RAM)

panic:
	cargo build $(FLAGS) --manifest-path $(BOOT) --target $(TARGET) --target-dir build/panic --features force-panic
	python3 -m qa.runner.boot $(PANIC) --expect-panic

smoke: kernel panic
	python3 -m qa.runner.boot $(ELF) --ram 256
	python3 -m qa.runner.boot $(ELF) --ram 512
	python3 -m qa.runner.boot $(ELF) --reject-granule

bench:
	@python3 -m tools.bench --runs $(RUNS)

plan:
	python3 dispatch.py check
	python3 tools/render_plan.py --check
	python3 planning/selftest.py

provenance:
	python3 policy/provenance/test_check.py
	python3 policy/provenance/check.py --repo

reference:
	qa/reference/check.sh

verify: provenance reference fmt check test smoke plan
