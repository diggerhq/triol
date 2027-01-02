# N07 · URL loading and CFNetwork

Speculative first slice: NSURLSession semantics as a host C library
(`include/tn_cfnetwork.h`) over libcurl's multi API with OpenSSL and nghttp2.
No guest build and no Mac parity claim yet; the expected transcript follows
Apple's public documentation and still needs a Mac capture (N07-3).

From the repo root run `frameworks/CFNetwork/check.sh`. It needs a C11 compiler,
Clang (Mach-O assembler for the guest traps), pkg-config, libcurl built on
OpenSSL with HTTP2, libssl/libcrypto, the openssl CLI, Python 3.10+ and
`nghttpd`. On Debian trixie:
`apt-get install clang libcurl4-openssl-dev libssl-dev openssl pkg-config nghttp2-server python3`.
Loopback only: the check makes a throwaway P-256 test CA, serves three TLS
listeners from `tests/server.py` (CA-signed, self-signed, wrong hostname) and
one HTTP/2 listener from `nghttpd`, and removes everything on exit.
`--online` also stages the pinned curl and nghttp2 sources through I01.

## What the check proves

* `tests/unit.c`: cookie store (RFC 6265 domain/path/expiry/Secure rules),
  URL cache (freshness, no-store, validators, LRU), URL resolution, error names.
* `tests/fetch.c` drives one session through 20 scenarios and prints a
  transcript (`tests/expected.txt`, ports stripped): 302/301 redirects with
  cookies set on every hop, a download task (SHA-256 of the file, temp file
  removed after `did_finish_downloading`), an upload task, 303 POST→GET,
  cache hits, ETag revalidation (304 → cached 200), no-store, cache-only
  miss (-1008), more than 16 redirects (-1007), a refused redirect, cancels
  (-999), HTTP/2 over ALPN, an untrusted certificate and a hostname mismatch
  (both -1202 `NSURLErrorServerCertificateUntrusted`) and a delegate
  overriding trust with UseCredential.
* `tests/grade.py` re-checks the claims in `tests/vectors.json` against the
  transcript, with the download and upload digests recomputed independently.
* `tests/mutants.py` builds 9 broken variants (trust accepts all, curl's own
  verification instead of the trust hook, cookie path ignored, Max-Age=0 not
  deleting, 303 keeping POST, no redirect limit, cache never fresh, no-store
  ignored, download file kept); each must fail the transcript.
* `guest/guest.S` + `tests/traps.py`: 21 public CFNetwork C entry points as an
  arm64 Mach-O object, each `svc #0x1051` (C06 T0 UNSUPPORTED) then `brk #0x4e07`.

## Design

* One curl easy handle per hop; redirects are followed by the session, not
  curl, so `will_redirect` sees every hop and cookies are stored from each.
* Server trust: curl's peer verification is off; an OpenSSL verify callback
  hands the DER chain and host to `tn_trust_fn` (the S02 boundary) and then to
  the delegate's `server_trust`. Reject → -1202, cancel → -999. TLS session
  resumption is off so every connection is evaluated.
* Cancels requested inside callbacks are applied after curl returns.
* `tn_session_step(s, ms)` is the run-loop hook: one bounded pump of the multi
  handle. The N03 run loop is stubbed by `tests/runloop.c`.

## Stubs and limits

* N03 run loop: `tests/runloop.{h,c}` polls sources until idle.
* S02 trust: `tests/trust_stub.c` verifies with an OpenSSL X509_STORE (server
  purpose, hostname/IP check) instead of S02's evaluator.
* K06 sockets: host sockets via libcurl.
* curl/nghttp2: the host check links Debian's libcurl 8.14.1 and
  libnghttp2 1.64.0; `imports/` pins the same versions for a guest build.
  I01 accepts nghttp2 but refuses curl until `curl` is on the licence allowlist.
* No Objective-C classes (NSURLSession, NSURLRequest, NSHTTPCookieStorage,
  NSURLCache); the C API carries their semantics for a later binding.
* Not implemented: proxies, authentication other than server trust, disk
  cache, background sessions, streams, WebSocket, HTTP/3, metrics.
