# S02 · Security trust and keychain

Speculative first slice. Test keychains only. The host controls exercise explicit
anchors and per-user encrypted storage. No guest or Mac parity claim.

From the repo root, run `frameworks/Security/trust/check.sh` with a C11 compiler,
Clang (Mach-O assembler), Python 3.10+, pkg-config, OpenSSL 3 CLI and libcrypto
development files. Add `--online` for the pinned inputs and root-store check.
Tests create random temporary P-256 certificates and keys under a private
directory and remove them on exit. The vectors pin policy inputs, not key bytes.

## Import boundary

Run `python3 frameworks/Security/trust/imports.py /tmp/new-s02` with a fresh
destination to retain I01 outputs. Each JSON recipe maps a basename to the raw
GitHub source path and expected SHA-256. The five unmodified Apple Security
translation units (APSL-2.0) and NSS certdata (MPL-2.0) are staged separately
with SPDX license texts, NOTICE, SPDX.json and PROVENANCE.json under third_party.
The NSS license override covers only LICENSE because I01 matches the AGPL
reference in the secondary-license definition. No Apple source is linked here.
Public status values follow base/SecBase.h at the apple.json revision.

Run `python3 frameworks/Security/trust/roots.py /tmp/new-s02/third_party/s02-nss/certdata.txt > roots.pem`
to build the TLS subset. Only the exact snapshot is accepted. Join by issuer
and serial, require server-auth trusted delegator and explicit absence of a
server distrust date. Omit dated roots conservatively. This does not replicate
all Mozilla policy. The synthetic chain uses its own explicit CA instead.

## Limits

* trust.c uses OpenSSL 3 for DER, randomness and a direct TLS-server leaf
  with explicit anchors and time. No hostname check, revocation, intermediates
  or Apple policy engine. Expiry maps to the public constant provisionally.
* items.c is for single-writer test directories only. Use independent random
  AES-256-GCM and HMAC-SHA256 keys per user. The harness supplies identity,
  one entitled group and both keys. NUL-terminated tuple fields are 1–255
  bytes each. Values are 1–4096 bytes. Files contain v0 byte, 12-byte random
  nonce, 16-byte tag and ciphertext. The keyed filename binds the tuple.
  No key provisioning, crash recovery, rollback protection, update or delete.
* guest.S is a standalone arm64 trap object for the listed symbols. Tests
  inspect machine code only. No CF bridge or guest framework is linked.
  Reproduce the missing prerequisites with `test -d frameworks/crypto &&
  test -d frameworks/Foundation/core` at the PR base (exit 1).
