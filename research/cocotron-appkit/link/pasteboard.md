# Clipboard and desktop dependencies

These independent ARM64 host checks use LLVM 21.1.8 and the
[414-object AppKit baseline](README.md). Use fresh output directories.

```sh
python3 -IB link/pasteboard.py "$scratch/src" "$scratch/work" "$scratch/board"
python3 -IB link/local_panels.py "$scratch/src" "$scratch/work" "$thin" "$scratch/panels"
```

The first check builds the pinned Darling Pasteboard.c in scratch
(GPL-3.0-or-later). Three calls bind to HIServices. GetScriptManagerVariable
binds to CarbonCore from Script.cpp. For combined builds, add the single
CarbonCore export to the existing Script.cpp object, which also needs
UCKeyTranslate. Add Pasteboard.c.o and the three API names to HIServices.
The isolated providers retain 43 and 32 flat imports respectively.
Omitting HIServices must fail the binding check.

The second check measures a narrower AppKit without the desktop D-Bus
integrations in NSStatusItemNotifier.m and DarlingPortalFileChooser.m.
Only hash-checked scratch copies change. Remove the private tray attach
method and its only caller. Keep the status item object, but no tray icon
can be published. Both open and save panels keep custom display handling
and local AppKit fallbacks. The host portal paths are unavailable.
Restoring the NSOpenPanel portal branch must fail the comparison.

Both checks preserve 5,444 exports. The second also checks the unchanged
Ghostty ARM64 slice for 84 direct and two re-exported names. To combine,
replace only the four recompiled objects listed in AppKit.inputs by
matching their basenames. The diagnostic images use dynamic lookup and
must stay on the host. No clipboard data, dialogs or tray icons were tested.

Append `--local-reveal` to the local_panels.py command to rebuild a fifth
object, MacWorkspace.m. This removes the optional host file manager
call that still blocks a strict link when LaunchServices lacks the private
symbol. The file viewer event and the existing attempt to open enclosing
folders remain. This check does not establish that a viewer exists or a
folder opens. LaunchServices dependencies need separate verification.

The baseline comparison must lose exactly the three strong desktop
imports and the weak `__LSOpenFileOnHost` import. All other bindings and
exports must match. Restore the weak call and declaration to check that
the comparison rejects them. Keep these artifacts outside the guest.
