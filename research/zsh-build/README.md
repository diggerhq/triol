# I05-2 · zsh 5.9 cross-build investigation

**Blocked before configure** on main `127b4d32`. Run `research/zsh-build/build.sh`
on Linux with Python 3, tar, xz and network access. It prints the new scratch
directory and keeps the full I01 log there. The Debian mirror serves the
unpatched upstream release archive pinned in `zsh.json`. No upstream code,
Darling sysroot or binaries are stored here.

I01 verified the archive digest. Its first scan flagged Doc/help/true as an
unverified font. Excluding that optional help page leaves only licence failures.
The second scan ends with

```
FAIL LICENSE_UNKNOWN Src/main.c: licence 'NOASSERTION'
FAIL (1542 errors)
```

The release's LICENCE gives the Zsh Development Group grant with individual
file exceptions. I01 has no approved mapping for that grant. The owner of
policy/imports and policy/provenance needs to review the grant and exceptions
before the import can produce PROVENANCE.json, SPDX.json and NOTICE. Do not
substitute a licence from a bundled shell function or the Darling aggregate scan.

There is a second dependency. `git ls-files '*.tbd'` is empty on this base.
L04 produces a dylib, and C04 describes a flat libSystem with six exports.
Neither supplies the requested link interfaces. The untested continuation of
build.sh expects absolute paths without spaces in DARLING_SYSROOT (I02 open
headers), DARLING_LD (I02 ld64) and TIROL_TBDS (main's libSystem.tbd and
libsystem_kernel.tbd, TAPI v4). It preserves each config.cache, configure.log
and make.log, compares two builds and generates imports.json. No configure
cache, zsh binary or actual zsh import ranking exists yet. A failed link
cannot supply a final executable's library ordinals.

## Helpers

The candidate repos are pinned by I02's submodules.lock. Each external tool
needs the missing Tirol umbrella link input before its import set can be
measured. These are prerequisites, not observed compile failures.

| CLI | Darling source candidate | Blocker |
|---|---|---|
| echo | shell_cmds | libSystem.tbd for standalone echo, no shell builtin substitution |
| ls | file_cmds | libSystem.tbd for directory and metadata calls |
| cat | file_cmds | libSystem.tbd for file I/O |
| grep | grep | libSystem.tbd for regex and stdio |
| mkdir | file_cmds | libSystem.tbd for directory creation |

## Offline verifier

Run `research/zsh-build/check.sh` with clang, ld64.lld, Python 3 and PyYAML.
It links an original probe twice, compares bytes, checks all three imports,
removes one export and rejects an invented row. The test TBDs exist only in
scratch. To audit real linked images against a complete main TBD set, run

```sh
python3 -I imports.py --tbd libSystem.tbd --tbd libsystem_kernel.tbd zsh ls > imports.json
python3 -I imports.py --tbd libSystem.tbd --tbd libsystem_kernel.tbd zsh ls --verify imports.json
```

Repeat --tbd for additional reexported libraries. Provider means the image's
two-level library ordinal. Export status includes arm64 macOS reexports from
that provider. Missing rows come first, ranked by number of distinct consumers,
then install name and symbol. Input must be unstripped thin arm64 macOS
executables with LC_BUILD_VERSION, LC_SYMTAB and only the two expected direct
dependencies. This checks undefined nlist entries, not runtime binding or
implementation behaviour. The supplied TBDs determine coverage.

## Mac reference · pending

Coordinator only, after a real build. Run `./capture.sh /absolute/zsh new-directory`
on the approved arm64 Mac, perform the I05-1 session and exit. Keep the raw
transcript with the binary hash and OS version for I05-1 normalization. No
Mac capture or guest execution was performed here.
