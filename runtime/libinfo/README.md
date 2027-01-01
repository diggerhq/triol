L11 claimed by cs_ayzqkz56fad4qmnw on worker/L11 for Mohamed Habib.

# L11 · libinfo and notify

`/usr/lib/system/libsystem_info.dylib` for Tirol: user and group look-ups
from the Tirol directory store, host and address look-ups through the guest
resolver files, and the `notify_*` client over `mach_msg` to notifyd.
Original C, no SDK, no imports.

```sh
runtime/libinfo/check.sh     # everything; exit 0 = pass
python3 -IB mutants.py       # 18 planted bugs, each must fail (check.sh runs it)
```

Needs cc, clang, ld64.lld, llvm-nm, llvm-objdump (LLVM 21.1.8 tested) and
python3. Build output goes to a temporary directory (`L11_OUT=dir` keeps it).

Local result on Linux x86-64, 2027-01-01:

    PASS host tests, probe vector, mutants, arm64 libsystem_info link, imports, exports and traps

| Step | Evidence |
|---|---|
| host | `tests/test.c` against the fixtures under `tests/fixtures/etc`, with the L04 file calls shimmed to host files (7-byte reads, so lines span refills) and a fake notifyd (`tests/fake_notifyd.c`) that asserts every request byte. Also under ASan and UBSan. |
| probe | `probe.c` output equals `expected.txt` byte for byte. |
| mutants | 18 planted bugs (errno leak, version ignored, overflow, truncated line kept, IPv6 order, pool leak, first-check, stale notifyd port, reply id unchecked, …), all caught. |
| arm64 | Freestanding build for `arm64-apple-macos14`, linked against L04 (built from `runtime/libsystem_kernel`) and a liblaunch stand-in. Imports are exactly `imports.txt` (L04's `___open_nocancel`, `___read_nocancel`, `___close_nocancel`, `___error`, `_mach_msg`, `_mig_get_reply_port`, `_mig_dealloc_reply_port`; liblaunch's `_bootstrap_look_up`, `_bootstrap_port`), exports exactly `exports.txt`. The probe links against it. |
| traps | `tests/traps.py`: each of the 26 unsupported exports starts `mov x16, #id; brk #0x4c05`. |

Negative controls: an absent user, uid or group returns NULL with errno
unchanged (the shim sets errno on every file call to prove it is restored);
malformed, wrong-version, overflowing, overlong, NUL-holding and truncated
records never match; a read error mid-file is "not found"; `getaddrinfo`
rejects 12 bad numeric forms and bad flags, family, socktype, hints and
services; cancelled or unknown notify tokens give `INVALID_TOKEN`.

## Implemented

- `getpwnam`, `getpwuid`, `getgrnam`, `getgrgid`. Results are static and
  replaced only by a successful look-up.
- `gethostbyname` (IPv4), `getaddrinfo`, `freeaddrinfo`, `gai_strerror`,
  `h_errno`. Numeric IPv4/IPv6, `NULL` node (loopback or `AI_PASSIVE`
  any), hosts file names (case-insensitive, all matching lines, IPv6 first),
  numeric or `/etc/services` ports, `AI_CANONNAME`, `AI_NUMERICHOST`,
  `AI_NUMERICSERV`, `AI_V4MAPPED`/`AI_ALL`. Datagram before stream when no
  socket type is given. A fixed pool of 32 results; overflow is `EAI_MEMORY`.
- `notify_register_check`, `notify_post`, `notify_check`, `notify_cancel`,
  `notify_is_valid_token`. 64 tokens per process. The first check after
  registering reports 1.
- Every entry point leaves errno as the caller had it.
- Single-threaded CLI profile, like L10: one shared reader, no locks.

Unsupported, trapping with x16 = id: `getpwnam_r` 1101, `getpwuid_r` 1102,
`getgrnam_r` 1103, `getgrgid_r` 1104, `getpwent`/`setpwent`/`endpwent`
1105–1107, `getgrent`/`setgrent`/`endgrent` 1108–1110, `getgrouplist` 1111,
`gethostbyname2` 1112, `gethostbyaddr` 1113, `getnameinfo` 1114,
`getservbyname` 1115, `getservbyport` 1116, `getprotobyname` 1117,
`getprotobynumber` 1118, `notify_register_dispatch` 1120,
`notify_register_mach_port` 1121, `notify_register_signal` 1122,
`notify_register_file_descriptor` 1123, `notify_get_state` 1124,
`notify_set_state` 1125, `notify_suspend` 1126, `notify_resume` 1127.
Symbols outside both lists stay unresolved.

## Boundaries (proposed v0, for the coordinator)

**Directory store** `/etc/tirol/directory.v0`, one record per line, `#`
comments, first valid match per key wins, lines over 1023 bytes ignored:

    v=0|user|name|passwd|uid|gid|class|change|expire|gecos|dir|shell
    v=0|group|name|passwd|gid|member,member

Numbers are unsigned decimal up to 2^32-1 (nobody is 4294967294). The guest
image builder would write it; a directory daemon can replace the file later
without changing this library's callers.

**Resolver** reads `/etc/hosts` and `/etc/services` in the usual formats. No
DNS transport exists: names not in the hosts file are `EAI_NONAME` /
`HOST_NOT_FOUND`.

**notifyd wire, Tirol v0** (Y03 is the server owner). Service
`com.apple.system.notification_center` via `bootstrap_look_up`. One
synchronous `mach_msg` (SEND|RCV) per call with the MIG reply port;
`msgh_bits` COPY_SEND/MAKE_SEND_ONCE, no descriptors. All fields
little-endian u32.

    request  (292 bytes): header(24) version=0 token name_len name[256, zero-padded]
    reply    ( 40 bytes): header(24) version=0 status token check
    msgh_id  request 0x4c1100+op, reply request+100
    op       1 register_check(name) -> token   2 post(name)
             3 check(token) -> check (1 if posted since last check; clears)
             4 cancel(token)

`status` is a `NOTIFY_STATUS_*` value. A dead server port
(`MACH_SEND_INVALID_DEST`) drops the cached port and the next call looks it up
again; receive errors drop the reply port. Bytes for
`register_check("dev.tirol.a")` are pinned in `tests/test.c`.

## Stubs

- **Y01** (PR #194, not on main): no liblaunch client. `tests/launch_stub.c`
  is a link-only `/usr/lib/system/libxpc.dylib` exporting `_bootstrap_port`
  and `_bootstrap_look_up` (traps with id 1199 if called). Host tests use
  `tests/fake_notifyd.c` for both look-up and notifyd.
- **Y03** (notifyd) absent: the server side exists only as the host fake.

## Blocked

- **Reference Mac.** Build `clang -arch arm64 -DTIROL_PROBE_SDK probe.c -o l11-probe`
  on the reference profile, record OS build, toolchain and binary hash, run
  once and keep stdout. Grade the unchanged binary in Tirol against it.
  `expected.txt` is the host result on the fixtures and a hypothesis for
  the Mac, not reference evidence.
- **Guest run.** Needs the integrated loader plus liblaunch (Y01) and
  notifyd (Y03) in the guest. No T0 transcript yet.

## Unknowns

- Darwin constants and layouts (`AF_INET6` 30, `EAI_*`, `AI_*`,
  `NOTIFY_STATUS_*`, struct offsets) are from public interface knowledge and
  unchecked against an SDK; `_Static_assert`s pin the layouts.
- Order of `getaddrinfo` results (IPv6 first, datagram first), the error for
  an unknown service (`EAI_SERVICE` here), a family mismatch on a numeric
  host (`EAI_NONAME` here), `gai_strerror` texts other than `EAI_NONAME`,
  and whether errno survives these calls on the Mac. The probe prints each.
- `inet_aton` forms such as `127.1` are rejected here (strict dotted quad).
- Trap code: `brk #0x4c05` is L04's MIG code, reused as L10 did; the L04
  harness would render it `mig_<id>`. There is no trap-code registry.

Original generated C, Python, shell, fixtures and vectors under repository
Apache-2.0. No third-party source, notices, SDK files or binaries imported.
