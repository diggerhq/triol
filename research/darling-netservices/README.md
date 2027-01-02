# N01-3-1-1 · Darling NetServices and SPNEGO

Claimed on worker/N01-3-1-1 at cbbd705c under the [brief](../../first-wave/next/N01-3-1-1.md).
The [replay](results.json) retains all 510 N01-3-1 objects and adds three thin
arm64 Mach-O objects. Four of 517 units still fail (JavaScriptGlue,
CFSocketStream at SecureTransportPriv, CFBasicHashFindBucket and GSFFIInvocation).
The N01-3 closure moves from 624 to 650 unresolved names (+29, −3).
No link, ABI compatibility, authentication or network behavior was tested.

## Replay

From this directory with Python 3.10+, git, CA certificates and LLVM/Clang
19.1.7 (Debian trixie clang-19 and llvm-19):

```sh
./check.sh
JOBS=12 ./check.sh --full
```

The offline check validates the recorded counts, symbols and controls and runs
a real I01 import of an unlicensed header, expecting LICENSE_UNKNOWN.
The full check needs network and disposable disk. It archives N01, N01-3
and N01-3-1 at the commits in check.sh and replays build.py. All three TSVs
and the JSON summary must match #373 except the compiler packaging banner.
Only the three failed jobs are retried using the same compile_one object
checks and llvm-nm. The #320 extractor and closure run over the updated pool.
Exact replay includes the I01 tree hashes, closure input digests, external
definitions of each recovered unit, first errors and unresolved set differences.

## Overlay and control discrepancy

[headers.json](headers.json) maps pinned git blobs into separate I01 scratch
imports, including the upstream licences. Only the imported trees enter the
new include paths. Apple mDNSResponder 107.4 carries both the BSD-3-Clause
dns_sd.h with the expected const char * TXT callback and an APSL-2.0
DNSServiceDiscovery.h with a Mach branch under mDNSWindows. The modern
header used elsewhere by #373 expects const unsigned char * instead.
CFNetServices.c also needs #373's DNS_SD_SUPPORT=1 for the error converter.

The requested negative control fails as specified. With only dns_sd.h
removed, CFNetServices.c reports missing dns_sd.h in CFNetworkInternal.h
and DeprecatedDNSServiceDiscovery.c still compiles. Its only direct include
is DeprecatedDNSServiceDiscovery.h, which includes DNSServiceDiscovery.h.
Removing just **DNSServiceDiscovery.h** restores both original first errors.
The replay tests both omissions independently. Coordinator decision needed
on accepting this correction to the brief.

spnegoKrb.cpp selects the upstream direct-call profile
(DYNAMICALLY_LOAD_KERBEROS=0) so seven krb5 and five GSS imports remain
visible. It reuses #373's cdsa and asn paths. Heimdal's BSD-3-Clause GSS
header and generated OID header use the upstream LICENSE. The scratch
Kerberos umbrella includes GSS, and krb5-types.h supplies stdint.h.
The small original Kerberos/krb5.h declares only opaque handles, integers,
the unknown name type and the seven C functions used here, based on public
[MIT krb5 interface facts](https://github.com/krb5/krb5/blob/563595a632411857e839344c5ca47b14e3749b95/src/include/krb5/krb5.hin).
I01 reported LICENSE_UNKNOWN for MIT's krb5.hin and OpenVision gssapi.hin.
Neither template was imported or assigned a substitute licence. No function
implementation, SDK header or third-party file is committed.
