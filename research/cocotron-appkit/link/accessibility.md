# AppKit accessibility server

The next AppKit error after the type class in MacWorkspace was
`NSAccessibilityPostNotificationWithUserInfo`. Use LLVM 21.1.8 and the
[414-object baseline](README.md) to isolate this dependency.

```sh
python3 -IB link/accessibility.py "$scratch/src" "$scratch/work" "$scratch/ax"
```

The diagnostic builds NSAccessibilityServer.m from the pinned Cocotron
tree, plus the eight HIServices AX units and two LaunchServices units
from pinned Darling in scratch. The server, AXTransport.c and
LSAccessibility.c carry GPL-3.0-or-later notices.

LaunchServices 7b639691 exports the accessibility port check-in call
and retains 29 flat imports. HIServices 4f5fd950 binds that call and
retains 98 flat imports. Include the LaunchServices provider when
relinking HIServices.inputs. For combined links merge the corresponding
.api lists, include each object once, and add NSAccessibilityServer.m.o
to the AppKit inputs.

AppKit ddd88356 retains all baseline exports and adds ten. It replaces
seven unresolved references with local definitions and binds ten AX
calls through HIServices. Eight additional runtime references leave
1,061 flat imports in isolation. The combined result depends on the
available CoreFoundation, Objective-C and system providers.

Host linking only. No server started, no accessibility requests were
sent and no diagnostic images belong in the guest.
