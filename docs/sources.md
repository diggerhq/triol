# Reference index and evidence policy

Checked for planning on 31 December 2026. These are starting references. Pin each exact revision, SDK and toolchain during discovery. Project reports have not been reproduced here.

## Platform and correctness

- [QEMU ARM virt](https://www.qemu.org/docs/master/system/arm/virt.html) documents machine versioning, device tree conventions and the need to select a 64-bit CPU. [Generic loader](https://www.qemu.org/docs/master/system/generic-loader.html) documents test data injection.
- [Rust bare-metal AArch64](https://doc.rust-lang.org/rustc/platform-support/aarch64-unknown-none.html) explains the target and soft-float variant. [Apple arm64 calling conventions](https://developer.apple.com/documentation/xcode/writing-arm64-code-for-apple-platforms) cover Apple-specific procedure calls. Validate syscall entry independently.
- [XNU BSD system calls](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/syscalls.master), [Mach traps](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/kern/syscall_sw.c), [Mach VM messages](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/mach/mach_vm.defs) and [dyld](https://github.com/apple-oss-distributions/dyld) expose different boundaries. The table does not specify the entire application ABI.
- [Go 1.12 release notes](https://go.dev/doc/go1.12#darwin) describe moving Darwin system calls through libSystem. [One XNU test](https://github.com/apple-oss-distributions/xnu/blob/main/tests/vfs/open_symlink.c) references macosx.internal and DarwinTest. Avoid assuming that published tests build externally.

## Baselines and workload candidates

- [PureDarwin ARM64 VM](https://puredarwin.org/handbook/targets/arm64-virt.html) and [release caveats](https://puredarwin.org/handbook/release-notes/2026.12.html) describe an open Darwin stack and a QEMU serial shell. Validate the pinned revision, console, acceleration and actual applications.
- [Scion](https://github.com/inigo99/scion) advertises Mac CLI smoke tests. [Darling](https://github.com/darlinghq/darling) is another runtime comparator. Verify availability and exact supported architecture before ranking.
- [jq upstream downloads](https://jqlang.org/download/) offer a possible third-party target for transformations. No specific release or dependency closure has been accepted. Prefer a smaller candidate for the first trial where justified.

## Original implementation and third-party material

- [APSL 2.0](https://opensource.org/license/APSL-2.0) sections 1.4, 2.2 and 2.3 matter for externally deployed covered modifications, including some network-service use. Check source headers and individual dependencies as well. Separate interface facts, independent original code, and licensed reused code. Translating code into Rust is not evidence of independence.
- [Xcode and Apple SDKs Agreement](https://www.apple.com/legal/sla/docs/xcode.pdf) and [Apple Media Services terms](https://www.apple.com/legal/internet-services/itunes/us/terms.html) impose distinct conditions on tools and App Store applications. Public documentation alone does not grant redistribution rights. Keep Apple development tools on authorized hosts. Review licenses for the exact artifacts and deployment with counsel before external use.
- Source tracking is an engineering control, not a legal opinion. A11 records authorship, origin, permitted use and approval status before external content enters the repository. Review any formal clean-room policy with counsel before exposing implementation workers to restricted source. If imposing that separation, curate the source list and branch visibility before running agents.
