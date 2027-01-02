# WebKit process registration and attribution

Original scratch tooling. No SDK or upstream sources included. Use Darling
2e20fd3dfb6c93ffa52a38288c779be77bd256a0 (GPL-3.0, individual file notices
apply, including GPL-3.0-or-later LSRunning.m, LSBundleProxy.m and AXTransport.c).
Do not distribute generated sources or images as project code. ABI and call
order from darling-webkit 30ac25c3, PAL LaunchServicesSPI.h, ApplicationServicesSPI.h,
AuxiliaryProcessMac.mm, WebProcessCocoa.mm and WebChromeClientCocoa.mm.
The caller registers with null arguments, updates a string and a boolean,
then checks the actual display name. The original setter only accepts type.

## Host behavior

From this directory use Clang 21.1.8, Python 3.12, Linux Swift 6.4.2
CoreFoundation, GNUstep Base 1.29 and libobjc2 2.3. SWIFT is lib/swift,
BASE and OBJC are prefixes with include and lib directories. Use fresh paths.

```sh
python3 -B host.py "$DARLING" "$FRESH" "$SWIFT" "$BASE" "$OBJC"
```

The host harness compiles selected functions from the generated sources.
It substitutes Linux CFSTR macros for file-scope constants, excludes unrelated
process file queries and uses test-only AX callbacks and process path lookup.
It checks rejection before registration, reentrant filtering, PSN and ASN
identity, background status, copied metadata, wrong value types and foreign
writes, quarantine strings, bundle ID from an app fixture versus bare tool
and invalid PID, and AX dispatch before and after resume. No Mach messages,
real audit tokens, XPC, WebKit build, login persistence or guest evidence.

## Retained SDK recipe

```sh
python3 -B prepare.py "$DARLING" "$FRESH"
# Relink scratch images as below, retaining the original inputs separately.
python3 -B sdk.py "$LS807" "$HI829" "$OLD_CARBON" "$SDK" "$CHECK"
# After adding the optional AX change, use another output directory.
python3 -B sdk.py "$LS807" "$HI829" "$OLD_CARBON" "$SDK" "$AX_CHECK" --ax
```

Use the original compile commands with -fblocks, original source directories
on the include path, same target and SDK. Keep each install ID, flags, order,
dependencies and exported names. Union each .add file into its own export
list. Use strict links with -dead_strip, -fixup_chains and -adhoc_codesign.
Do not include any stub framework or use dynamic lookup.

* Start from #807 LaunchServices ce70f304 (43 exports). Replace LSRunning.m.o
  and add LSBundleProxy.m.o from FRESH. Retain constants.c.o once. Use
  Foundation, CoreFoundation, objc and libSystem. The concrete proxy uses
  audit_token_to_pid and proc_pidpath, checks the executable against the
  bundle and avoids the forwarding LSApplicationProxy subclass. PID lookup
  alone does not authenticate token generation. Check those two dependencies.
  XPC remains the default on arm64. Only for the standalone process profile
  pass -DTIROL_STANDALONE to LSRunning.m. This explicitly selects a local PID
  ASN without a daemon transaction. There is no fallback on server error.
  Metadata is process local. Mask 1 prevents new check-ins. Mask 4 has no
  notification subscriptions to release in this profile.
* Start from #829 nested HIServices bb2633f9 (28 exports). Add daemon.c,
  link against the new LS and retain the shared marker dylib. Do not add
  HIServices.c. Its registration and AX notification are stubs. Standalone
  daemon mode sets LS background type, with no WindowServer denial facility.
* For CarbonCore add the pinned CarbonCore/CoreServicesPriv.cpp if absent.
  Its check-fix table is empty. Disable is consequently inert and the host
  test confirms only the unchanged false query. No active fix was tested.
* Separately replace AXTransport.c.o from FRESH and union AX.add into HI.
  Suspension gates new local and remote provider requests with CannotComplete.
  It does not cancel in-flight calls or notify an external accessibility daemon.

Link the three nested providers directly for the WebKit consumer. sdk.py
checks exact added exports, retained marker dependency, three baseline
substitutions and strong import ordinals on a tiny ARM64 client. It does
not edit the SDK. Retained images and signed execution are still required.
