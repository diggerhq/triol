# AppKit without sound file playback

Run after the optional nongl.py build, with a new scratch directory.

```sh
python3 -IB link/playback.py "$src" "$nongl" "$thin" "$work"
```

Ghostty requires NSSound and imports the Swift overlay's beep method.
Dropping NSSound would break this client. In a scratch copy of the
digest-checked NSSound.m, select the existing unavailable-engine branch
and exclude its AudioToolbox callbacks and file type queries. Only the
four local conditionals change. The compiler and SDK still target ARM64.

The private engine initializer returns nil. File and data initialization
therefore fail, audio file formats are unavailable, and playback is
unsupported. The separate NSBeep entry point in NSGraphics.m still sends
beep to the current display. Neither the Swift overlay nor audible output
is tested here.

The diagnostic replaces one of 391 objects, preserves all 5,361 direct
exports, and removes 22 audio bindings and one mutex binding. All other
bindings must be identical. Restoring the original sound object must fail
the removed bindings check. Do not stage this diagnostic in the guest.
