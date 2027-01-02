# CoreVideo display-link experiment

Use the pinned N01-2 source checkout, a new work directory, the unchanged
thin ARM64 Ghostty executable and a scratch root containing the actual
Tirol SDK dylibs at their install paths. Run from research/cocotron-appkit
with Clang and LLVM tools on PATH.

```sh
python3 link/corevideo.py "$src" "$work" "$thin" --compile-only
python3 link/corevideo.py "$src" "$work-strict" "$thin" --sdk "$sdk"
```

The first command compiles Darling's unchanged CVDisplayLink.mm and an
independent client. It checks all seven required imports at ordinal 17.
With no providers, the strict link must fail for active displays, display
modes, CF runtime allocation and thread creation. Dead stripping removes
the unrelated OpenGL display-mask lookup. Clang 21.1.8 and LLD reported
41 external names in this control.

The second command additionally requires CoreGraphics, CoreFoundation,
libobjc and libSystem. It checks direct exports, load paths and two-level
chained imports on the resulting framework and client. The framework only
exports this display-link subset. Neither command installs or launches it.

For a separate signed guest test, exit 37 requires two start/stop cycles
with three or more callbacks each and a quiet interval after each stop.
Exits 80 through 86 identify creation, display selection, registration,
start, stop, callback validation and post-stop delivery respectively.
Linking alone gives no evidence of guest scheduling or screen refresh.

Darling 2e20fd3d uses GPL-3.0 per its README and LICENSE. Its CoreVideo
source stays in scratch. No upstream code or binaries are distributed here.

The source SDK supplies the nested CoreServices framework search path
for CarbonCore/Files.h. The separate --sdk root supplies the linker's
-syslibroot for transitive reexports. A manual ARM64 provider link against
the signed library tree produced seven exports and 41 bindings split
across CoreGraphics (4), CoreFoundation (7), libobjc (2) and libSystem
(28). The linker warned that libdyld targets 26.4 while this link targets
14. The scratch SDK run completed the standalone client link and import
checks with nine imports, including the seven CoreVideo calls.

The signed lifecycle client with a 16 KiB page-zero segment ran on both
standard C05 layouts with the #694 kernel. Both exited 83 before the first
callback. The trace showed bsdthread_create (360) returning ENOSYS (78),
pthread_create returning EAGAIN (35) and CVDisplayLinkStart returning
kCVReturnError (-6660).

Separately, host startup checks for unchanged Ghostty and Sparkle with the
CoreVideo provider stopped at missing Metal (ordinal 19) on both layouts.
These checks do not launch Ghostty.
