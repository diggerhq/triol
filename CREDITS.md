# Tirol credits

Tirol's contributors build the Rust kernel and compatibility layer. We thank the following projects and their contributors for the software, tools and public interface documentation that make this work possible.

## Shell and command-line tools

- [Darling](https://github.com/darlinghq/darling/tree/2e20fd3dfb6c93ffa52a38288c779be77bd256a0) provides the userland build system, libraries including libSystem components, and tool sources used in the experimental guest. See the [submodule revisions](research/darling-userland/submodules.lock) and [library inventory](research/darling-userland/TABLE.md). Components have individual licences and copyright holders.
- [GNU Bash](https://www.gnu.org/software/bash/) is the work of the GNU Project, the Free Software Foundation and Bash contributors. The [interactive demo](examples/bash/README.md) uses Darling's [Bash 3.2 source](https://github.com/darlinghq/darling-bash/tree/6d6f512f726b7bedfbb209eb5d4f123bc187fa5a/bash-3.2) under [GPL-2.0-or-later](https://github.com/darlinghq/darling-bash/blob/6d6f512f726b7bedfbb209eb5d4f123bc187fa5a/bash-3.2/COPYING). The launcher sets PS1 without patching Bash.
- The [jq project](https://github.com/jqlang/jq/releases/tag/jq-1.8.2) publishes the macOS ARM64 executable used unchanged for [compatibility tests](qa/external/cases/jq-1.8.2-macos-arm64.json). See [jq's copying terms](https://github.com/jqlang/jq/blob/jq-1.8.2/COPYING).

## Source included in this repository

- Apple and the objc4 contributors provide the Objective-C runtime used by [Tirol's port](runtime/objc/README.md). See the [copyright notices](runtime/objc/upstream/NOTICE) and [APSL-2.0](runtime/objc/upstream/APPLE_LICENSE).
- Rich Felker, the musl contributors and the authors of the underlying math routines provide code for libm. See the [notices](runtime/libm/third_party/musl/NOTICE), [copyright details](runtime/libm/third_party/musl/COPYRIGHT) and [MIT licence](runtime/libm/third_party/musl/LICENSES/MIT.txt).

## Tools and references

[QEMU](https://www.qemu.org/) emulates the ARM64 machine. [Rust](https://www.rust-lang.org/) and [LLVM](https://llvm.org/) provide compiler and linker tools. Apple's published XNU and dyld interfaces inform compatibility work. The [reference index](docs/sources.md) lists those sources and related projects.

Tirol's [Apache licence](LICENSE) covers its own code. Upstream terms continue to apply to each component. Keep copyright notices, licence texts and any required corresponding source with distributions as applicable. Check the [provenance records](policy/provenance/README.md) and the exact build inputs before packaging.
