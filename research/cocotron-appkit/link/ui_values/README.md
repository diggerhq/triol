# SwiftUI value types for Ghostty

From research/cocotron-appkit with Swift 6.4.2 on x86-64 Linux, Python 3
and LLVM 21.1.8, use the pinned ARM64 slice from integration/ghostty.

    python3 -IB link/ui_values/check.py --thin /path/to/ghostty-arm64

The Swift 6 native client checks SubmitTriggers sendability and imports
a separate resilient module. It exercises case
distinctions, hashable coordinate spaces, option membership and proposal
round trips. A scratch change that replaced every DropProposal operation
with cancel failed Client.swift at the first round trip.

The checker verifies the slice digest and SwiftUI load at ordinal 22.
It matches all 31 strong imports in the eleven listed families against
public ARM64 Mach-O object definitions. The existing swift_interface helper
retargets the Linux standard library interface for this object check.

The declarations are original Apache-2.0 research code based on public
SwiftUI API shapes and the repository's measured imports. Submit trigger
bits and case order are local choices. The check does not establish raw
value compatibility, runtime layout, view behavior or guest execution.
No framework is installed. Keep the diagnostic object out of the guest.
