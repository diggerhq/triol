# C05 system release inventory

This isolated host crate measures a system-only C05 guest store and checks
an Ed25519 signature over its complete contents. It has no launcher hook.
There is no provisioned release public key or build record in this tree.
The public verifier returns `NoReleasePolicy`. Only unit tests supply a
temporary signing key, generated in memory and discarded.

## Check

Use Cargo, a C compiler, pkg-config and OpenSSL 3 development files.

```sh
./check.sh  # includes ARM64 tests, requires clang, ld64.lld and Python 3
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked -- "$BUILD_RECORD_SHA256" \
  /usr/lib/dyld="$SIGNED_DYLD" /usr/lib/libSystem.B.dylib="$LIBSYSTEM" >candidate.bin
```

The last command writes **unsigned** bytes for inspection. Supply all system
libraries in the release. Each thin ARM64 dylib must have an exact
LC_ID_DYLIB match. The inventory excludes application dependencies such as
Sparkle. C03 checks the interpreter signature and K08 checks the library
pages against a single SHA-256 ad hoc CodeDirectory. Unsigned inputs,
entitlements and nonempty CMS signatures are refused in this system role.
These checks do not confer build identity. The first argument
is a 64-digit hex SHA-256 of the release build record. Neither the command
nor an input manifest can set the verifier's release policy.

## Format and boundary

The signed bytes begin with `Tirol\0C05\0arm64\0system-inventory\0v1\0`
(each `\0` is one zero byte), the 32-byte build record digest and a u32
entry count. Entries in ascending UTF-8 path byte order encode a u8 role
(1 for /usr/lib/dyld, 2 for a library), u32 path length, path bytes,
u64 file length and SHA-256 of the complete file including its signature.
All integers are big endian. GuestStore enforces unique normalized paths
and bounds. Library paths must be under /usr/lib/ or /System/Library/.
No host path, slide or file discovery is involved in verification.

A release builder must establish the inputs and build record independently,
then sign the canonical inventory under its controlled release key. Never
sign an inventory just because a guest supplied it. Deployment must pin
the public key and expected record in trusted verifier code. Any release
change requires a new policy review. This check alone cannot establish
freshness, provenance of the build inputs or safe execution.

Before use for library validation, the loader still has to partition the
complete closure, reject any unaccounted images, independently authenticate
application code, enforce C03/K08 signatures and roles, and stage the same
immutable bytes. A path prefix does not confer trust. The result grants
no process flags, entitlements or platform identity.
