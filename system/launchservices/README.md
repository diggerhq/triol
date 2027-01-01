# Y04 LaunchServices

Run `system/launchservices/check.sh` from the repository root with a C11 compiler and Python 3.
The host runs the real CLI parser and registry. Its test runtime records dispatch attempts.
No host application runs. The recorder's T0 strings only test reason selection.

## Integration

N04 should supply validated immutable dictionaries for application bundles, retain their
strings and provide decoded local paths with the original URL. The view in bundle.h is
local to Y04. Counts must describe valid arrays, and strings must be NUL terminated.
Call ls_init once and register_bundle with fresh caller storage per app. Registration
publishes only after validation. The registry stores up to 64 apps with 64 document
bindings and 64 schemes each, and 128 types total. All calls are serialized.

Guest startup must supply workspace_shared with resolve, launch and unsupported callbacks.
Y01 must validate the executable against the guest bundle, activate the app and deliver
the original target, or return an error. A null target means activation alone. The
trusted runtime must trap unsupported requests with the current launch number. The CLI
stops on the first failure. No shell or host launch fallback exists.

## Speculative policy

ASCII case-insensitive matches. First registered scheme wins. Document Editor and Viewer
entries compete by shortest UTI distance, then Owner, Default, Alternate, then registration
order. LSItemContentTypes supersedes legacy extensions. Export alone grants no role.
Explicit -a accepts a bundle name, optional .app suffix or registered path and bypasses
automatic selection. Single-parent exported types support one extension. Duplicate IDs,
paths and conflicting type tags fail registration. No preferences, MIME or dynamic UTIs,
wildcards, filesystem discovery, running-app tracking or native framework ABI yet.

Original implementation based on public interface facts from Apple's
[Info Property List Key Reference](https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html),
[Uniform Type Identifiers](https://developer.apple.com/documentation/uniformtypeidentifiers)
and open(1) conventions. Synthetic expectations are project choices pending Mac measurement.
