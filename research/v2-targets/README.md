# E01 — v2 app corpus

Owner path: `research/v2-targets/`. The frozen set of open-source Mac apps the
v2 gates measure against: pinned release archives (URL, size, sha256, tag
commit, licence blob) and, per app, an inventory that reproduces from the
archives with one command. No third-party bytes are committed; archives are
fetched at check time into a cache outside the repository.

## Run

```sh
research/v2-targets/check.sh            # tests + fetch ~580 MB, verify, re-inventory, diff
research/v2-targets/check.sh --offline  # tests and negative controls only
```

Needs `python3`, `7zz` (7-Zip 23+, for .zip/.dmg), `tar` with bzip2, and LLVM 19
`llvm-nm`/`llvm-objdump`. Cache: `$TIROL_V2_CACHE`, else
`~/.cache/tirol-v2-targets`; a cache inside the repository is refused.

The full check fails if any archive hash differs (`BAD_HASH`), any image links a
system install name not in `frameworks.json` (`UNKNOWN_FRAMEWORK`), an
`@rpath` name does not resolve inside the bundle (`UNRESOLVED_DYLIB`), the two
readers disagree on any imported symbol or its library (`READERS_DISAGREE`),
or a regenerated inventory is not byte-identical to `inventory/<id>.json`
(`DRIFT`).

## What an inventory holds

`inventory/<id>.json`, one per app, from `tools/inventory.py`:

- archive sha256, bundle id/version, Info.plist facts (principal class, main
  nib/storyboard, document types, LSUIElement, minimum OS)
- main executable: arches, arm64/arm64e, minimum OS and SDK, fixup format,
  code signature kind (`adhoc`, `linker-signed`, `developer-id`, `other`),
  flags, team id, entitlement keys (values reduced to booleans or types)
- every Mach-O image in the bundle by role (main, framework, dylib, XPC,
  helper, plug-in)
- per linked system library: imported symbol counts (total, Objective-C
  classes, ivars, Swift, C, weak)
- totals: Objective-C classes referenced/defined, selectors referenced, Swift
  symbols imported; `.metallib` files; SwiftUI/AppKit/WebKit/Metal use
- `eligible_gates` and `detail_sha256` (hash of the symbol-level detail,
  written with `--out DIR`)

Two readers: `tools/macho.py` (original, stdlib, reads the symbol table, the
chained-fixup import table and dyld-info bind opcodes) and LLVM
(`llvm-nm -m -u` plus `llvm-objdump --chained-fixups`). Every image must get
the same import set, bound to the same library, from both.

## Gates

An app is eligible for G6 if it is a command-line tool, G9 if it is an app
bundle, G10 if it ships a metallib or an image (Sparkle excluded) imports
`_MTL*` from Metal, G11 if a non-Sparkle image imports `WKWebView`.

| Gate | Apps | Count |
|---|---|---|
| G6 | swiftlint, xcbeautify, periphery, xcodegen, swiftgen, sourcery, xcodes-cli | 7 |
| G9 | all 27 apps | 27 |
| G10 | stats, whisky, iina, ghostty, iterm2 | 5 |
| G11 | amethyst, hammerspoon, stats, sequel-ace, finicky, textmate, markedit, fsnotes, macvim, iina, netnewswire, vienna, iterm2 | 13 |

The corpus has 34 pinned apps (≥ 20). The ticket asks for about 20 per gate;
G6, G10 and G11 are short of that because few open-source Mac apps ship
signed arm64 release archives that use Metal or WebKit. Project-owned Xcode
builds (the other half of the ticket's corpus) need a Mac and are not in this
freeze; they can be added as entries with a pinned digest once built.

## Corpus

| id | upstream | licence | kind | min OS | signature | images | system libs | imports | gates |
|---|---|---|---|---|---|---|---|---|---|
| `maccy` | [p0deje/Maccy](https://github.com/p0deje/Maccy) `2.8.0` | MIT | app | 14.0.0 | developer-id | 6 | 50 | 3150 | G9 |
| `alttab` | [lwouis/alt-tab-macos](https://github.com/lwouis/alt-tab-macos) `v11.13.0` | GPL-3.0-or-later | app | 12.0.0 | developer-id | 5 | 53 | 2611 | G9 |
| `aerospace` | [nikitabobko/AeroSpace](https://github.com/nikitabobko/AeroSpace) `v0.23.0-Beta` | MIT | app | 13.0.0 | other | 2 | 34 | 1782 | G9 |
| `amethyst` | [ianyh/Amethyst](https://github.com/ianyh/Amethyst) `v0.25.1` | MIT | app | 12.0.0 | developer-id | 6 | 43 | 2999 | G9, G11 |
| `hammerspoon` | [Hammerspoon/hammerspoon](https://github.com/Hammerspoon/hammerspoon) `1.1.1` | MIT | app | 13.0.0 | developer-id | 100 | 59 | 6282 | G9, G11 |
| `keepingyouawake` | [newmarcel/KeepingYouAwake](https://github.com/newmarcel/KeepingYouAwake) `1.6.8` | MIT | app | 11.0.0 | developer-id | 7 | 20 | 868 | G9 |
| `rectangle` | [rxhanson/Rectangle](https://github.com/rxhanson/Rectangle) `v2.0.7` | MIT | app | 14.0.0 | developer-id | 6 | 43 | 2245 | G9 |
| `hiddenbar` | [dwarvesf/hidden](https://github.com/dwarvesf/hidden) `v1.15.0` | MIT | app | 13.0.0 | developer-id | 6 | 39 | 1502 | G9 |
| `ice` | [jordanbaird/Ice](https://github.com/jordanbaird/Ice) `0.11.12` | GPL-3.0-only | app | 14.0.0 | developer-id | 6 | 47 | 2692 | G9 |
| `xcodes-app` | [XcodesOrg/XcodesApp](https://github.com/XcodesOrg/XcodesApp) `v4.2.1b43` | MIT | app | 14.6.0 | developer-id | 12 | 44 | 4947 | G9 |
| `stats` | [exelban/stats](https://github.com/exelban/stats) `v3.1.6` | MIT | app | 12.0.0 | developer-id | 17 | 52 | 7435 | G9, G10, G11 |
| `monitorcontrol` | [MonitorControl/MonitorControl](https://github.com/MonitorControl/MonitorControl) `v4.4.0` | MIT | app | 11.0.0 | developer-id | 7 | 48 | 1674 | G9 |
| `meetingbar` | [leits/MeetingBar](https://github.com/leits/MeetingBar) `v5.0.0` | Apache-2.0 | app | 12.0.0 | developer-id | 2 | 43 | 2053 | G9 |
| `sequel-ace` | [sequel-ace/Sequel-Ace](https://github.com/sequel-ace/Sequel-Ace) `production/6.1.0-20117` | MIT | app | 13.5.0 | developer-id | 10 | 49 | 3943 | G9, G11 |
| `lulu` | [objective-see/LuLu](https://github.com/objective-see/LuLu) `v4.6.0` | GPL-3.0-only | app | 11.0.0 | developer-id | 3 | 16 | 599 | G9 |
| `finicky` | [johnste/finicky](https://github.com/johnste/finicky) `v4.2.2` | MIT | app | 12.0.0 | developer-id | 1 | 8 | 200 | G9, G11 |
| `whisky` | [Whisky-App/Whisky](https://github.com/Whisky-App/Whisky) `v2.3.5` | GPL-3.0-only | app | 14.0.0 | developer-id | 9 | 42 | 3678 | G9, G10 |
| `textmate` | [textmate/textmate](https://github.com/textmate/textmate) `v2.0.23` | GPL-3.0-or-later | app | 10.12.0 | developer-id | 10 | 24 | 2693 | G9, G11 |
| `markedit` | [MarkEdit-app/MarkEdit](https://github.com/MarkEdit-app/MarkEdit) `v1.38.0` | MIT | app | 26.0.0 | developer-id | 3 | 45 | 2861 | G9, G11 |
| `codeedit` | [CodeEditApp/CodeEdit](https://github.com/CodeEditApp/CodeEdit) `v0.3.6` | MIT | app | 13.0.0 | developer-id | 9 | 63 | 6417 | G9 |
| `fsnotes` | [glushchenko/fsnotes](https://github.com/glushchenko/fsnotes) `v7.6.5` | MIT | app | 12.4.0 | developer-id | 2 | 46 | 2002 | G9, G11 |
| `macvim` | [macvim-dev/macvim](https://github.com/macvim-dev/macvim) `release-184` | Vim | app | 11.0.0 | developer-id | 7 | 22 | 1410 | G9, G11 |
| `iina` | [iina/iina](https://github.com/iina/iina) `v1.5.2` | GPL-3.0-only | app | 12.0.0 | developer-id | 54 | 73 | 6732 | G9, G10, G11 |
| `netnewswire` | [Ranchero-Software/NetNewsWire](https://github.com/Ranchero-Software/NetNewsWire) `mac-7.4.1` | MIT | app | 15.0.0 | developer-id | 24 | 53 | 7043 | G9, G11 |
| `vienna` | [ViennaRSS/vienna-rss](https://github.com/ViennaRSS/vienna-rss) `v/3.10.8` | Apache-2.0 | app | 11.0.0 | developer-id | 6 | 43 | 1811 | G9, G11 |
| `swiftlint` | [realm/SwiftLint](https://github.com/realm/SwiftLint) `0.65.1` | MIT | cli | 13.0.0 | linker-signed | 1 | 15 | 1784 | G6 |
| `xcbeautify` | [cpisciotta/xcbeautify](https://github.com/cpisciotta/xcbeautify) `3.2.1` | MIT | cli | 14.0.0 | linker-signed | 1 | 16 | 1095 | G6 |
| `periphery` | [peripheryapp/periphery](https://github.com/peripheryapp/periphery) `3.8.0` | MIT | cli | 15.0.0 | developer-id | 2 | 25 | 1806 | G6 |
| `xcodegen` | [yonaskolb/XcodeGen](https://github.com/yonaskolb/XcodeGen) `2.49.1` | MIT | cli | 14.0.0 | linker-signed | 1 | 17 | 1564 | G6 |
| `swiftgen` | [SwiftGen/SwiftGen](https://github.com/SwiftGen/SwiftGen) `6.6.3` | MIT | cli | 11.0.0 | linker-signed | 1 | 26 | 1419 | G6 |
| `sourcery` | [krzysztofzablocki/Sourcery](https://github.com/krzysztofzablocki/Sourcery) `2.4.1` | MIT | cli | 13.0.0 | linker-signed | 1 | 22 | 1495 | G6 |
| `xcodes-cli` | [XcodesOrg/xcodes](https://github.com/XcodesOrg/xcodes) `2.2.1` | MIT | cli | 13.0.0 | developer-id | 1 | 21 | 2382 | G6 |
| `ghostty` | [ghostty-org/ghostty](https://github.com/ghostty-org/ghostty) `v1.4.0` | MIT | app | 13.0.0 | developer-id | 7 | 56 | 3745 | G9, G10 |
| `iterm2` | [gnachman/iTerm2](https://github.com/gnachman/iTerm2) `v3.7.11` | GPL-2.0-or-later | app | 13.0.0 | developer-id | 23 | 85 | 10541 | G9, G10, G11 |

## Selection rules

- Open source, licence on the policy allowlist (`policy/provenance/policy.json`),
  release archive published by the project itself (GitHub release asset, or the
  vendor URL for ghostty and iTerm2), arm64 slice present, not encrypted.
- No Apple apps or binaries; nothing from the App Store.
- MacVim uses the Vim licence, which is not on the allowlist: its provenance
  record is `pending` until the owner decides.
- Excluded after review: CotEditor (its images are CC BY-NC-ND 4.0).
- A holdout per gate is kept outside Git by the coordinator; nothing here names it.

## Files

- `corpus.json`: the pins. `tools/pin.py` (maintainer, uses `gh api`) resolves
  seeds to release assets, tag commits and licence blobs; `tools/acquire.py
  --pin` fills sha256 and checks it against GitHub's asset digest when present.
- `frameworks.json`: reviewed system install names with a category
  (public-framework, private-framework, swift-runtime, usr-lib). Adding a name
  is a reviewed change; private frameworks are listed so gates can see them.
- `tools/acquire.py`, `tools/inventory.py`, `tools/macho.py`: fetch/verify,
  inventory, reader.
- `tests/test_v2_targets.py`: reader tests on synthetic Mach-O, pin/registry
  consistency, and the two negative controls (a fabricated bundle linking
  `TirolNoSuch.framework` → `UNKNOWN_FRAMEWORK`; an archive with a wrong hash →
  `BAD_HASH`).
