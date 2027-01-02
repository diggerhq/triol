# Ghostty CMS host diagnostic

The expected result for Ghostty 1.4.0 is **Unsupported**. The detached
signature and SHA-256 timestamp imprint match, but the timestamp signer
uses SHA-1. A passing test confirms that the diagnostic denies trust.
The crate is its own Cargo workspace and has no launcher integration.

## Replay

From the repository root, use Rust and Cargo, a C compiler, pkg-config,
OpenSSL 3 development files, Python 3, curl and 7-Zip with DMG support.
Tested on Linux with Cargo 1.90.0, openssl crate 0.10.83 and libcrypto 3.5.10.
For a nonstandard OpenSSL installation, put its pkgconfig directory on
`PKG_CONFIG_PATH`.

```sh
python3 -B integration/ghostty/cms/replay.py --download
python3 -B integration/ghostty/cms/replay.py
cargo clippy --manifest-path integration/ghostty/cms/Cargo.toml --locked --all-targets -- -D warnings
```

The first command permits acquisition through [probe.py](../probe.py).
The second requires the cached DMG. Both check the archive and ARM64 slice
against [baseline.json](../baseline.json), use a temporary directory and
run all three tests, including the otherwise ignored release test. The
release is never executed. Cargo may fetch locked crates on first use.
For just the synthetic framing and malformed-input tests, run
`cargo test --locked --manifest-path integration/ghostty/cms/Cargo.toml`.

## What the result means

The verifier reparses the same image, checks its code pages and requires
a single SHA-256 CodeDirectory. It checks that one complete BER sequence
occupies the CMS input before OpenSSL decodes it. It checks the detached
signature, selected Developer ID leaf extensions, the certificate OU against
the claimed team and the RFC 3161 imprint over the signature bytes.
Tests cover truncated and extra data, a mismatched team, a missing token,
a wrong imprint, a changed directory, a different buffer and a changed page.

OpenSSL's `NO_SIGNER_CERT_VERIFY` isolates signature integrity. Embedded
certificates and team IDs remain untrusted. The SHA-1 token stops before
timestamp signature verification. Even a supported digest cannot produce
an authenticated signer. Independent Apple trust anchors, issuer and
application policy, trusted timestamp validation and revocation policy
remain unresolved. This diagnostic does not verify external bundle seals,
nested code or entitlement authorization.
