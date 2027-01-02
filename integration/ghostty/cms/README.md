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
run all four tests, including the two otherwise ignored release tests. The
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

## Developer ID path

The diagnostic accepts only a three-certificate path. It selects the leaf
by CMS issuer and serial, checks the team OU, requires a critical Developer
ID Application marker, digitalSignature and codeSigning only, and rejects
unknown critical extensions. The G2 issuer must be a CA with path length
zero, certificate and CRL signing usage and the noncritical Developer ID
issuer marker. OpenSSL checks both issuer relationships and certificate
signatures. The root is identified by its pin without relying on its SHA-1
self-signature. No OS trust settings are read or changed.

The pins are SHA-256 digests of complete DER certificates downloaded
independently from [Apple PKI](https://www.apple.com/certificateauthority/)
on 2027-01-02. Replay uses these pins offline.

- [Apple Root CA](https://www.apple.com/appleca/AppleIncRootCertificate.cer)
  `b0b1730ecbc7ff4505142c49f1295e6eda6bcaed7e2c68c5be91b5a11001f024`
- [Developer ID G2](https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer)
  `f16cd3c54c7f83cea4bf1a3e6a0819c8aaa8e4a1528fd144715f350643d2df3a`

The public diagnostic checks all three validity windows at host time.
Replay uses 2027-01-01 00:00 UTC independently of the CMS timestamp.
Controls cover the inclusive leaf boundaries, one second outside each,
changed certificates, a wrong issuer, a different EKU and an unknown
critical extension.

OpenSSL's `NO_SIGNER_CERT_VERIFY` isolates the detached signature check.
The separate fixed path check confers no launch authority. The SHA-1
timestamp token stops before timestamp signature verification. Trusted TSA
time, revocation and an independent team and bundle authorization policy
remain unresolved. No authenticated signer can be returned. The diagnostic
does not verify external bundle seals, nested code or entitlement grants.
