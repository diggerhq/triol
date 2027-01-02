# AppKit without the OpenGL backend

The combined host link reached the thread-local CGL pacing brackets in
NSApplication's window update method. The pinned Darling OpenGL backend
also loads native EGL and uses an ELF bridge. Ghostty's pinned ARM64
main executable has no direct OpenGL framework load. This experiment
asks which AppKit imports remain if OpenGL support is excluded entirely.

Use LLVM 21.1.8 and the [forwarding experiment](forwarding.md) output.

```sh
python3 -IB link/nongl.py "$scratch/src" "$scratch/forward" "$thin" "$scratch/nongl"
```

In fresh scratch only, omit six NSOpenGL objects. Rebuild NSApplication
and NSWindow from digest-checked pinned Cocotron sources. Exclude the
unpaced GL flush brackets, GL fullscreen updates, the opaque GL view
shortcut and GL context subwindows. Keep window update notifications,
the exception rethrow, regular backing flushes and the traversal of
layer-backed subwindows. The source ranges are specific to the two
recorded hashes. Review them again on any source change.

Use AppKit.inputs in place of the 397 forwarding objects, retaining later
additions. The isolated build 339942f2 has 391 objects and 5,361 direct
exports. It loses 31 NSOpenGL exports, 20 GL imports and six related
references. It has 1,029 flat imports and still covers Ghostty's 84
direct AppKit names and two re-exported keys. Its six weak names remain
absent. The original build and Ghostty binary are untouched.

This variant cannot serve clients requiring NSOpenGL. Other frameworks
may still require OpenGL. No graphics backend, Metal device, drawing,
window behavior or transitive loading was tested. Keep the diagnostic
images out of the guest.
