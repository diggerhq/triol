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
