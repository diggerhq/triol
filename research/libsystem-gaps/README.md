# I07 · libSystem export gaps

[Claimed brief](../../first-wave/next/I07.md) on `worker/I07`. Static research only.

## Verify

Run from the repository root on Linux. Python 3.10+ and PyYAML suffice for
the offline check. The short binary replay adds Git, curl, unwrapped clang,
ld64.lld and access to GitHub. No Mac, SDK, QEMU or runtime edits are needed.

```sh
d=research/libsystem-gaps
"$d/check.sh"
"$d/replay.sh"                    # frozen jq, #435 four and #439 spawn
python3 "$d/gaps.py"              # regenerate gaps.tsv on stdout
python3 "$d/gaps.py" /path/to/an/arm64-macos-executable
```

[The table](gaps.tsv) has one row per distinct guest, symbol and import
ordinal destination. Read **status** as direct export evidence at the
expected provider. Read **binding** separately. For example, jq requests
`__DefaultRuneLocale` from libSystem.B. The #229 libc exports it, but
protected C04 has no re-export to that library. The same applies to
`_pthread_join` (#211) and `_malloc` (#193). Main's L04 and L12 exports also
need a route when requested through libSystem. A direct match says nothing
about an implementation or its dependencies. In particular #437 observes
unsupported paths in both `_dispatch_time` and `_dispatch_after`.

* The A03 reader in research/targets/tools/machoprobe.py handles classic
  binds and chained imports. We also read external undefined nlists, including
  dash's link-only dyld_stub_binder. Thin arm64 macOS executables only.
  Weak demands count too. Flat lookup (-2) stays explicit. Other special
  ordinals are outside this profile. This is an inventory, not C05 validation.
* For an explicit component ordinal only that install name counts. For the
  umbrella, use protected C04 first, then the proposed #379 routing with the
  additions in freeze.py. Flat rows show proposed owners without a resolved
  ordinal. A wrong-dylib warning means another image exports that spelling.
  In particular #379 assigns _vfork to L04 while #229 exports it from libc.
  Routing is a reviewable proposal, not a measurement of Darwin internals.
* Only direct exports from the generated single-target arm64-macos v4 TBDs
  count. The #229 reexports section alone cannot supply _memcpy and friends.
  `--data DIR` selects another copy of the snapshot for experiments. New
  names outside the frozen routes get a unique provider hint if available
  and remain unassigned. Missing means absent from this pinned provider set.
* The actual #434 dash build uses a link-only overlay after the strict link
  fails. #435 and #439 also supply link interfaces for absent functions.
  None of these input stubs contribute provider evidence. #437 uses probe
  declarations and dynamic lookup to expose all four tests' imports. C06's
  fixture dylib covers only its own explicit ordinals.

## Worker return

I07, `worker/I07`, base aa8d826c19746caf7c1bfa0f4362abfeadb0a585.
Result commit and immutable evidence links in PR #443. Only this directory
changed. Static research passes for the measured images. No guest gate claim.

| Input | Main provider | Candidate | Missing |
|---|---:|---:|---:|
| jq 1.8.2 | 69 | 54 | 12 |
| dash 0.5.12 | 29 | 40 | 20 |
| four | 3 | 2 | 1 |
| spawn | 7 | 2 | 12 |
| probe, jobctl and c06prog controls | 7 | 0 | 0 |
| dispatch_after | 0 | 8 | 6 |
| dispatch_timer | 2 | 12 | 12 |
| dispatch_read | 5 | 11 | 23 |
| dispatch_deadname | 2 | 16 | 22 |
| echo | 5 | 5 | 1 |
| ls | 22 | 54 | 15 |
| cat | 17 | 18 | 1 |
| Total | 168 | 222 | 125 |

Of 515 demands, 102 have a direct match on main, including 20 of jq's
135. Of the 125 missing rows, 83 are distinct symbols. For spawn the 12
missing names are spawn, action and attribute functions. The K11-4 probe
uses raw BSD 244, so its two matched imports do not prove spawn support.

[Input hashes and ordinals](data/inputs.json) describe **these builds**.
Dash and jq match the frozen inputs. The three Darling tools are fresh
builds of #430's targets. Only cat matches the [#430 hashes](https://github.com/diggerhq/triol/blob/bf58df140a9124fca97271ea7947b6fefc143408/integration/rung5/draft/images.json).
Echo and ls differ for an undetermined reason. Do not use them as reference
replacements. #430 stops at A12 encryption metadata before binding. Its
zero-import control stops at dependency 33. #437 stops at flat lookup.
Neither result identifies a first missing two-level export.
[Zsh #424](https://github.com/diggerhq/triol/pull/424) and
[tcsh #434](https://github.com/diggerhq/triol/pull/434) stopped at I01
licence review before producing executables. Their import counts remain
unknown. Rerun gaps.py on the binaries when available.

### Rebuild the evidence

Linux x86-64, unwrapped LLVM 21.1.8 including llvm-readtapi, cc, make,
Python with PyYAML, Git, curl and tar. Large builds additionally require
Podman and its Docker CLI, network and several GB of scratch. They use
Debian trixie and LLVM 19. From the repo root with fresh scratch paths:

```sh
d=$PWD/research/libsystem-gaps
"$d/large.sh" /tmp/c229 libc
"$d/large.sh" /tmp/r5 tools
"$d/rebuild.sh" /tmp/b4 /tmp/c229/runtime/libc/build/bld/src/external/libc/libsystem_c.dylib
(cd /tmp/b4 && python3 -B "$d/freeze.py" verify /tmp/r5/out/build)
diff -qr "$d/data" /tmp/b4/verify
python3 -B "$d/gaps.py" --data /tmp/b4/verify | diff -u "$d/gaps.tsv" -
"$d/check.sh" /tmp/b4/images/{dash,jq,four,spawn,probe,jobctl,c06prog,dispatch_*} \
  /tmp/r5/out/build/src/external/{shell_cmds/echo,file_cmds/ls,text_cmds/cat}
python3 policy/provenance/check.py --repo
```

The byte comparison detects toolchain drift. Compare rows separately.
The short replay verifies 162 rows. Removing _pthread_join in a temporary
TBD makes it missing, moving it to malloc flags the wrong dylib, and a
renamed install name is rejected. No mutations touch the checked-in files.

### Sources and follow-up

Full pins are in rebuild.sh and large.sh. #342 generates and compares each
TBD with the real dylib. Main supplies protected C04, L04, L12 and C06.
Candidates are #229 libc (matches its 9923d653 digest), #211 pthread,
#193 malloc and #388 dispatch, with #235's interface distinguishing the
two added timer demands. Ownership uses #379 and [explicit additions](freeze.py).
Guest inputs come from the jq manifest, #434, #435, #439, #425, #437 and
#430. Original Apache-2.0 support and interface observations only. No
upstream code or binaries included. See the jq manifest, I01 locks and
I02 per-component inventory for upstream licensing. No licence changes.

* Propose **I07-1** in runtime/libutil for _humanize_number at the exact
  libutil1.0 install name. Check ls size formatting against I02 after L05.
* Propose **I07-2** in runtime/ncurses for _tgetent, _tgetstr, _tgoto and
  _tputs at libncurses.5.4. Test terminal capabilities with K14 and L05.
* Adopt #437's proposed **K04-2-2** in integration/dispatch-guest for all
  18 distinct test-helper names listed under that owner. These are harness
  functions. I03 headers, L05 and L09 precede a strict link.
* Coordinator to review _vfork routing and arrange independent rerun and
  merge after prerequisites. No accepted artifacts or shared contracts changed.
