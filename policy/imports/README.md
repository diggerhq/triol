# I01 upstream import pipeline

Ticket I01 owns `policy/imports/`. Every import ticket (I02, I03, L14, S01, Q01…) brings upstream source in through this tool. It pins the source, gives every file an SPDX licence, rejects Apple proprietary content and writes an A11 sidecar, so `policy/provenance/check.py --repo` covers the import with no extra work. Engineering control, not legal advice.

## Use

```sh
# 1. Write a spec: policy/imports/specs/<name>.json (see specs/indium.json)
# 2. Import: fetch at the pinned commit, scan, write third_party/<name>/
python3 policy/imports/imports.py import policy/imports/specs/<name>.json
# 3. Re-verify later (CI): digests, deny scan, licences, A11 sidecar
python3 policy/imports/imports.py check third_party/<name>
# Review a raw tree before writing a spec
python3 policy/imports/imports.py scan <dir> [--spec <spec>]
# Image: aggregated NOTICE, LICENSES/ and the per-dylib licence report
python3 policy/imports/imports.py image third_party/a third_party/b --out <img>/licenses --dylibs <map.json>
python3 policy/imports/imports.py dylibs <map.json>
```

Add `--json` for machine-readable output. Exit 0 pass, 1 fail. Standard-library Python 3.10+.

## Spec

| Field | Meaning |
|---|---|
| `name`, `url` | `third_party/<name>/`, upstream origin |
| `type`, `revision` | `git` with a 40-hex commit (branches and tags refused), or `tarball` or `zip` with `sha256:<64 lowercase hex>` over the archive bytes. Bare digests are normalized for A11. |
| `approved_by` | Owner approval; cite the docs/decisions.md row |
| `exclude` | `[{glob, reason}]` files left out (binaries, denied files); recorded in PROVENANCE.json with their deny codes |
| `overrides` | `[{glob, license, evidence}]` for files the scan cannot decide; the evidence is recorded |
| `license_texts` | `{SPDX-id: {url, sha256}}` full texts fetched into `LICENSES/` when the tree only tags files |
| `modifications` | `[{patch, files, reason}]` patches applied after fetch; listed in NOTICE and PROVENANCE.json |

## What it writes

- `third_party/<name>/PROVENANCE.json`: A11 sidecar, one third-party record per licence with a sha256 per file (A11 fails any later edit as `DIGEST_MISMATCH`), plus an `import` block: url, revision, tree sha256, exclusions, modifications.
- `SPDX.json`: per-file report: path, sha256, SPDX id, how it was decided (`spdx-tag`, `licence-text`, `directory: <licence file>`, `override: …`), modified flag.
- `NOTICE`: upstream, revision, licences with their text file, every copyright line found.

## Licence scan

Per file, in order: `SPDX-License-Identifier` tag; licence grant in the header (fingerprints in `rules.json`); spec override; nearest `LICENSE`/`COPYING` up the tree. Nothing found is `LICENSE_UNKNOWN`. Each id must pass A11's allowlist (`policy/provenance/policy.json`); `LicenseRef-` and unlisted ids fail.

## Deny scan

Fails the import, naming each file:

| Code | What |
|---|---|
| `APPLE_DRIVER_LICENSE` | a file named `APPLE_DRIVER_LICENSE*`, every file in its directory tree, and text referencing it |
| `APPLE_NON_OPEN_TERMS` | Apple confidential, SLA, SDK agreement or OSReference header terms |
| `APPLE_FONT` | a font whose name table names Apple or an Apple family (SF, New York, Lucida Grande, Menlo, …); `FONT_UNVERIFIED` when the table cannot be read (WOFF) |
| `APPLE_MEDIA`, `APPLE_SOUND` | artwork, icons or sounds whose metadata names Apple; macOS alert sound names |
| `APPLE_BINARY`, `APPLE_BUNDLE`, `APPLE_SYSTEM_PATH` | Mach-O, fat, dyld cache, asset catalogs, `.dylib`/`.tbd`/`.dmg`/`.pkg`, `.framework`/`.app`/`.kext`/`.bundle` contents, `System/Library`, `Library/Fonts` |
| `BINARY` | any other prebuilt object (ELF, PE, metallib, SPIR-V, archives, bitcode): A11 keeps binaries out of the repo, so exclude them |

Apple-copyrighted code under an open licence (the MIT Metal samples in indium) passes: the scan denies terms and binaries, not the name.

## Per-dylib report

A map `{"dylibs": {"libxpc.dylib": ["third_party/darling-libxpc/src/**", "runtime/xpc/**"]}}` (the build emits it from its link inputs) gives each dylib its licences (from `SPDX.json`, else A11 records), its copyleft class (`strong` GPL/AGPL, `weak` LGPL/MPL/APSL/EPL/CDDL, `permissive`) and fails `COPYLEFT_CONFLICT` for combinations in `rules.json` (GPL with APSL, GPL-2.0-only with Apache-2.0, …). `image` writes it as `dylib-licenses.json` and `.md` next to `NOTICE`.

## Check

```sh
policy/imports/check.sh            # unit tests + vector scans, offline (CI)
policy/imports/check.sh --online   # also re-imports indium and compares its tree digest
```

Positive: `vectors/positive.json` (synthetic) imports and passes; `specs/indium.json` at `27ca5c6` imports 1057 files (0BSD 1032, MPL-2.0 17, MIT 8), 152 prebuilt metallib/SPIR-V files excluded, tree sha256 `a665efff…47a5`, output in `evidence/indium/`. Negative control: `vectors/negative.json` (synthetic driver-licence file, generated "SF Pro" sfnt, generated Mach-O dylib and executable) is rejected with every file named; `test_control_fails_without_rules` shows it is the rules that reject it.

## ZIP imports (I01-1)

I01 verifies the download before opening it. Entries may be stored or deflated. ZIP defaults to `strip: 0`
(tarballs default to 1). Optional `subset` lists exact file paths after
stripping. All listed files must exist. Only selected files enter the usual
scan, exclusions and tree hash. I01 checks every entry for unsafe names,
links and special files even when selecting a subset. Limits are 64 MiB
downloaded, 64 MiB per file, 256 MiB total expanded and 10,000 entries.

For U04-2-1 at `9292e7eb`, change only `"type": "tarball"` to
`"type": "zip"` in `import/ucd-15.1.0.json` and remove the obsolete
workaround note. Keep the revision, subset, strip and licence text pins.
Replace the fetch.py invocation from the repository root with

```sh
d=frameworks/AppKit/linebreak-ucd
python3 -I policy/imports/imports.py import "$d/import/ucd-15.1.0.json" --dest "$d/third_party/ucd"
```

## Zsh 5.9 (I01-1-1)

`specs/zsh.json` reproduces I05-2 (#424, e7eaa63b), including its two exclusions.
The grant in LICENCE requires preservation of two paragraphs and explicitly
defers to individual files. We use `LicenseRef-Zsh` to preserve that distinction
from MIT. Only trees governed by that grant use the extra fingerprints. Some
notices extend beyond the header, including the Berkeley terms in compat.c
and the FAQ grant. Mixed grants use AND. For Misc/make-zsh-urls we select
the offered zsh terms. Unrecognised restrictive headers and contradictory
tags or overrides fail closed. This is a phrase scan, not legal review.

From the repository root, run the production check in a temporary directory:

```sh
python3 policy/imports/imports.py --root "$(mktemp -d)" import policy/imports/specs/zsh.json
```

At base 7242232c A11 blocks the import. Even LICENCE alone needs review
(`LICENSE_ESCALATE`). The seven missing identifiers are listed in
`verify_zsh.py`. The importer does not approve them. Run
`python3 policy/imports/verify_zsh.py` to exercise the pinned import with
those identifiers added to a test-only policy in memory. It checks the tree
digest and 20 manually selected notices in `vectors/zsh.json`, changes a GPL
completion's report entry and replaces the main.c notice. No source is kept.
Independent verification and approval remain with the coordinator and A11.
